// SPDX-License-Identifier: GPL-3.0-or-later
//! Validation of untrusted, native bibliographic proposals before cataloger review.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use elzevir_domain::{
    capture::{StatedText, capture_isbn},
    catalog::AgentKind,
};
use serde_json::Deserializer;
use thiserror::Error;

pub mod capture;
pub mod provider;
pub mod subjects;
pub mod suggestions;

mod wire;

/// Maximum number of bytes in the entire JSON document, including whitespace.
pub const MAX_PROPOSAL_BYTES: usize = 16 * 1024;
const MAX_VALUES: usize = 32;
const MAX_TEXT_BYTES: usize = 512;

/// A proposed heading for a Work contribution. It carries no local authority ID.
#[derive(Clone, PartialEq, Eq)]
pub struct Contribution {
    /// The native agent class of the proposed heading.
    pub kind: AgentKind,
    /// The heading as supplied by the source.
    pub heading: String,
}

/// Validated values for review, in their original bibliographic order.
#[derive(Clone, PartialEq, Eq)]
pub struct Proposal {
    work_title: Option<String>,
    contributions: Vec<Contribution>,
    isbns: Vec<String>,
    stated: BTreeMap<StatedText, String>,
    languages: Vec<String>,
}

// A successful reply can carry private text just as easily as a refused one.
impl fmt::Debug for Contribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Contribution")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proposal")
            .field("has_title", &self.work_title.is_some())
            .field("contribution_count", &self.contributions.len())
            .field("isbn_count", &self.isbns.len())
            .field("stated", &self.stated.keys())
            .field("language_count", &self.languages.len())
            .finish_non_exhaustive()
    }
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

    /// What the publication states about the Instance, each as one text.
    #[must_use]
    pub fn stated(&self) -> &BTreeMap<StatedText, String> {
        &self.stated
    }

    /// Codes of the languages the text is in, as the model judged them.
    #[must_use]
    pub fn languages(&self) -> &[String] {
        &self.languages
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
            stated: proposal.stated,
            languages: proposal.languages,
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
    /// A title or heading is blank, too large or contains unsafe formatting.
    #[error("invalid bibliographic text")]
    InvalidText,
    /// The identifier is outside the ISBN lexical or check-digit rules.
    #[error("invalid proposed ISBN")]
    InvalidIsbn,
    /// Equivalent ISBNs occur more than once.
    #[error("duplicate proposed ISBN")]
    DuplicateIsbn,
    /// A language is not a three-letter code, or occurs more than once.
    #[error("invalid proposed language")]
    InvalidLanguage,
    /// No bibliographic value was supplied.
    #[error("empty bibliographic proposal")]
    Empty,
}

fn check_text(text: &str) -> Result<(), ProposalError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(ProposalError::InvalidText);
    }
    let mut blank = true;
    for c in text.chars() {
        // Refuse line breaks and explicit directional formatting before human review.
        if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            return Err(ProposalError::InvalidText);
        }
        // Join and direction marks can be meaningful within multilingual text.
        if !c.is_whitespace()
            && !matches!(
                c,
                '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}'
            )
        {
            blank = false;
        }
    }
    if blank {
        return Err(ProposalError::InvalidText);
    }
    Ok(())
}

fn check_languages(codes: &[String]) -> Result<(), ProposalError> {
    let mut seen = BTreeSet::new();
    let code = |text: &str| text.len() == 3 && text.bytes().all(|b| b.is_ascii_lowercase());
    if codes.iter().all(|text| code(text) && seen.insert(text)) {
        Ok(())
    } else {
        Err(ProposalError::InvalidLanguage)
    }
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
    if work.contribution.len() > MAX_VALUES
        || work.language.len() > MAX_VALUES
        || instance.identified_by.len() > MAX_VALUES
    {
        return Err(ProposalError::TooManyValues);
    }
    let stated: BTreeMap<StatedText, String> = [
        (StatedText::Edition, instance.edition_statement),
        (StatedText::Place, instance.provision_activity.place),
        (StatedText::Publisher, instance.provision_activity.agent),
        (StatedText::Date, instance.provision_activity.date),
        (StatedText::Extent, instance.extent),
        (StatedText::Series, instance.series_statement),
    ]
    .into_iter()
    .filter_map(|(text, value)| Some((text, value?)))
    .collect();
    if work.title.is_none()
        && work.contribution.is_empty()
        && work.language.is_empty()
        && instance.identified_by.is_empty()
        && stated.is_empty()
    {
        return Err(ProposalError::Empty);
    }
    for text in work.title.iter().chain(stated.values()) {
        check_text(text)?;
    }
    check_languages(&work.language)?;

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
        let isbn = capture_isbn(&text).ok_or(ProposalError::InvalidIsbn)?;
        if !seen.insert(isbn.clone()) {
            return Err(ProposalError::DuplicateIsbn);
        }
        isbns.push(isbn);
    }
    Ok(Proposal {
        work_title: work.title,
        contributions,
        isbns,
        stated,
        languages: work.language,
    })
}
