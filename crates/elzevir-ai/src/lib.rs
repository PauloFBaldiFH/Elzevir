// SPDX-License-Identifier: GPL-3.0-or-later
//! Validation of untrusted, native bibliographic proposals before cataloger review.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{AgentKind, isbn13};
use serde_json::Deserializer;
use thiserror::Error;

pub mod capture;
pub mod provider;
pub mod suggestions;

mod wire;

/// Maximum number of bytes in the entire JSON document, including whitespace.
pub const MAX_PROPOSAL_BYTES: usize = 16 * 1024;
const MAX_VALUES: usize = 32;
const MAX_TEXT_BYTES: usize = 512;

/// A proposed heading for a Work contribution. It carries no local authority ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contribution {
    /// The native agent class of the proposed heading.
    pub kind: AgentKind,
    /// The heading as supplied by the source.
    pub heading: String,
}

/// Validated values for review, in their original bibliographic order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    work_title: Option<String>,
    contributions: Vec<Contribution>,
    isbns: Vec<String>,
}

impl Proposal {
    /// Preferred title of the Work, if proposed.
    #[must_use]
    pub fn work_title(&self) -> Option<&str> {
        self.work_title.as_deref()
    }

    /// Proposed contributions to the Work.
    #[must_use]
    pub fn contributions(&self) -> &[Contribution] {
        &self.contributions
    }

    /// Canonical ISBN-13 identifiers of the Instance.
    #[must_use]
    pub fn isbns(&self) -> &[String] {
        &self.isbns
    }
}

impl From<Proposal> for elzevir_domain::capture::CaptureFields {
    fn from(proposal: Proposal) -> Self {
        Self {
            work_title: proposal.work_title,
            contributions: proposal
                .contributions
                .into_iter()
                .map(|c| (c.kind, c.heading))
                .collect(),
            isbns: proposal.isbns,
        }
    }
}

/// Reasons for refusing a proposal. Messages contain no provider content.
#[derive(Debug, PartialEq, Eq, Error)]
pub enum ProposalError {
    /// The raw response exceeded the byte limit before decoding.
    #[error("proposal exceeds the byte limit")]
    TooLarge,
    /// Invalid JSON or a shape outside the supported bibliographic subset.
    #[error("invalid bibliographic proposal structure")]
    InvalidStructure,
    /// A collection exceeded the supported number of values.
    #[error("too many proposed values")]
    TooManyValues,
    /// A title or heading is blank, too large or contains a control character.
    #[error("invalid bibliographic text")]
    InvalidText,
    /// The identifier is outside the ISBN lexical or check-digit rules.
    #[error("invalid proposed ISBN")]
    InvalidIsbn,
    /// Equivalent ISBNs occur more than once.
    #[error("duplicate proposed ISBN")]
    DuplicateIsbn,
    /// No bibliographic value was supplied.
    #[error("empty bibliographic proposal")]
    Empty,
}

fn check_text(text: &str) -> Result<(), ProposalError> {
    if text.len() > MAX_TEXT_BYTES || text.trim().is_empty() || text.chars().any(char::is_control) {
        return Err(ProposalError::InvalidText);
    }
    Ok(())
}

/// Validates a proposal for one Work and Instance. Partial proposals are accepted.
/// Enforces the byte budget before decoding or allocating response fields.
///
/// # Errors
///
/// Returns a content-free error for invalid, unsupported or excessive input.
pub fn validate_proposal(bytes: &[u8]) -> Result<Proposal, ProposalError> {
    if bytes.len() > MAX_PROPOSAL_BYTES {
        return Err(ProposalError::TooLarge);
    }
    let mut decoder = Deserializer::from_slice(bytes);
    let wire::Document { work, instance } =
        wire::object(&mut decoder).map_err(|_| ProposalError::InvalidStructure)?;
    decoder.end().map_err(|_| ProposalError::InvalidStructure)?;
    if work.contribution.len() > MAX_VALUES || instance.identified_by.len() > MAX_VALUES {
        return Err(ProposalError::TooManyValues);
    }
    if let Some(title) = &work.title {
        check_text(title)?;
    } else if work.contribution.is_empty() && instance.identified_by.is_empty() {
        return Err(ProposalError::Empty);
    }

    let contributions = work
        .contribution
        .into_iter()
        .map(|agent| {
            let (kind, heading) = match agent {
                wire::Agent::Person(name) => (AgentKind::Person, name),
                wire::Agent::Organization(name) => (AgentKind::Organization, name),
            };
            check_text(&heading)?;
            Ok(Contribution { kind, heading })
        })
        .collect::<Result<_, ProposalError>>()?;

    let mut isbns = Vec::with_capacity(instance.identified_by.len());
    let mut seen = BTreeSet::new();
    for wire::Identifier::Isbn(text) in instance.identified_by {
        if !text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'X' | b'x' | b' ' | b'-'))
        {
            return Err(ProposalError::InvalidIsbn);
        }
        let isbn = isbn13(&text).ok_or(ProposalError::InvalidIsbn)?;
        if !seen.insert(isbn.clone()) {
            return Err(ProposalError::DuplicateIsbn);
        }
        isbns.push(isbn);
    }
    Ok(Proposal {
        work_title: work.title,
        contributions,
        isbns,
    })
}
