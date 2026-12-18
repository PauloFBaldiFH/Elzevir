// SPDX-License-Identifier: GPL-3.0-or-later
//! A first patron recipe for a set captured for patrons (ADR 0020, decision
//! 6; spec `import-recipe.md`, "Writing patrons", point 13).
//!
//! The proposal reads the members in manifest order, once each, until one
//! has a primary key candidate: a column filled and unique on every row
//! that is not wholly blank. That member becomes the patron member and its
//! leftmost candidate its primary key. A column gets a patron target from
//! its header through the thesaurus, or, when the header names none, from
//! its cells when more than half of the filled ones read as a CPF or as an
//! e-mail address. A target goes to the first column that earns it. Every
//! other decision, the agency, the enrolment date, the branch and the
//! category stay `pending` or empty, so the draft cannot be written before
//! the operator reviews it. No cell is kept: uniqueness is counted on
//! 128-bit digests, as the rehearsal does.
use std::collections::HashSet;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{
    Decision, Engine, Format, PENDING, RecipeError, Source,
    convert::{Staged, member},
    patrons::{
        Choice, PATRON_TARGETS, PatronMapping, PatronOnly, PatronRecipe, Pending, VERSION_PATRONS,
    },
    propose::PrimaryCandidate,
    rehearse::MAX_KEY_ENTRIES,
};
use crate::import::{
    evidence::{reads_as_cpf, reads_as_email},
    table::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS},
    thesaurus,
};

/// What a proposed target was read from.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// The column's header, through the header thesaurus.
    Header,
    /// More than half of the filled cells are CPFs with valid check digits.
    Cpf,
    /// More than half of the filled cells are e-mail addresses.
    Email,
}

/// A target the proposal wrote, and why.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proposed {
    /// One-based column of the patron member.
    pub position: usize,
    /// The patron field.
    pub target: &'static str,
    /// What it was read from.
    pub evidence: Evidence,
}

/// A proposed patron draft and what the operator may still change.
#[derive(Serialize, Debug)]
pub struct PatronProposal {
    /// The draft: a version 4 recipe with patrons only.
    pub recipe: PatronRecipe,
    /// Every single-column key of the patron member, the kept one first.
    pub primary_candidates: Vec<PrimaryCandidate>,
    /// The targets written into the draft, in position order.
    pub proposed: Vec<Proposed>,
}

/// Why no patron draft was proposed. Names a place, never a value.
#[derive(Debug, thiserror::Error)]
pub enum PatronProposalError {
    /// The draft breaks a recipe rule, such as a member past the limit.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// A member cannot be read, is too large, or has a row of another width.
    #[error("member {member} cannot be read at row {row}")]
    Table {
        /// One-based member.
        member: usize,
        /// One-based logical row, the header being row 1.
        row: u64,
    },
    /// A member's header differs from the staged one.
    #[error("member {member} has another header than when it was staged")]
    Header {
        /// One-based member.
        member: usize,
    },
    /// No member has a column filled and unique on every row.
    #[error("no member has a column that can identify each patron")]
    NoKey,
}

impl PatronProposal {
    /// Makes another offered candidate the primary key of the draft.
    /// # Errors
    /// Refuses a key that was not offered, and leaves the draft as it was.
    pub fn keep_primary(&mut self, candidate: &PrimaryCandidate) -> Result<(), RecipeError> {
        let refused = RecipeError::Key {
            member: candidate.member,
            problem: super::KeyProblem::Primary,
        };
        if !self.primary_candidates.contains(candidate) {
            return Err(refused);
        }
        let mut draft = self.recipe.clone();
        let Some(member) = candidate
            .member
            .checked_sub(1)
            .and_then(|index| draft.source.members.get_mut(index))
        else {
            return Err(refused);
        };
        member.primary_key = Some(candidate.columns.clone());
        draft.validate()?;
        self.recipe = draft;
        Ok(())
    }
}

/// What one pass over a member saw in each column.
struct Profile {
    /// Filled cells.
    filled: u64,
    cpf: u64,
    email: u64,
    /// Cell digests while the column may still be a key; `None` once a
    /// repeat, a blank in a row with data, or the digest budget rules it out.
    seen: Option<HashSet<[u8; 16]>>,
}

impl Profile {
    fn new() -> Self {
        Self {
            filled: 0,
            cpf: 0,
            email: 0,
            seen: Some(HashSet::new()),
        }
    }

    fn observe(&mut self, cell: &str, budget: &mut u64) {
        let trimmed = cell.trim();
        if trimmed.is_empty() {
            self.seen = None;
            return;
        }
        self.filled += 1;
        self.cpf += u64::from(reads_as_cpf(trimmed));
        self.email += u64::from(reads_as_email(trimmed));
        let Some(seen) = &mut self.seen else {
            return;
        };
        if let Some(left) = budget.checked_sub(1)
            && seen.insert(digest(trimmed))
        {
            *budget = left;
        } else {
            self.seen = None;
        }
    }

    fn key(&self) -> bool {
        self.filled > 0 && self.seen.is_some()
    }

    fn detected(&self) -> Option<(&'static str, Evidence)> {
        let most = |count: u64| count.saturating_mul(2) > self.filled;
        if most(self.cpf) {
            Some(("cpf", Evidence::Cpf))
        } else if most(self.email) {
            Some(("email", Evidence::Email))
        } else {
            None
        }
    }
}

/// Proposes a patron draft for the members of one verified batch, in
/// manifest order. `open` gives a member's decoded rows with the header
/// first, in the reader the batch was staged with.
/// # Errors
/// Refuses a member that cannot be read or whose header changed, a set
/// where no member has a key candidate, and a draft that fails the recipe's
/// own validation.
pub fn propose_patrons<R, E, F>(
    staged: &[Staged<'_>],
    mut open: impl FnMut(usize) -> Result<R, F>,
) -> Result<PatronProposal, PatronProposalError>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let mut budget = MAX_KEY_ENTRIES;
    for (number, member) in (1..).zip(staged) {
        let rows = open(number).map_err(|_| PatronProposalError::Table {
            member: number,
            row: 1,
        })?;
        let profiles = read(number, member.header, rows, &mut budget)?;
        let keys: Vec<usize> = (1..)
            .zip(&profiles)
            .filter(|(_, profile)| profile.key())
            .map(|(position, _)| position)
            .collect();
        let Some(&key) = keys.first() else {
            continue;
        };
        return draft(staged, number, member.header, &profiles, key, &keys);
    }
    Err(PatronProposalError::NoKey)
}

/// Reads one member to its end.
fn read<R, E>(
    number: usize,
    header: &[String],
    rows: R,
    budget: &mut u64,
) -> Result<Vec<Profile>, PatronProposalError>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let table = |row| PatronProposalError::Table {
        member: number,
        row,
    };
    let mut rows = rows.into_iter();
    let Some(Ok(first)) = rows.next() else {
        return Err(table(1));
    };
    if first.is_empty() || first.len() > MAX_TABLE_COLUMNS {
        return Err(table(1));
    }
    if first != header {
        return Err(PatronProposalError::Header { member: number });
    }
    let mut profiles: Vec<Profile> = first.iter().map(|_| Profile::new()).collect();
    for (row, cells) in (2..).zip(rows) {
        let cells = cells.map_err(|_| table(row))?;
        if row > MAX_TABLE_ROWS || cells.len() != profiles.len() {
            return Err(table(row));
        }
        // A wholly blank row is blank, as in the rehearsal, and says
        // nothing about a key.
        if cells.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        for (profile, cell) in profiles.iter_mut().zip(&cells) {
            profile.observe(cell, budget);
        }
    }
    Ok(profiles)
}

fn draft(
    staged: &[Staged<'_>],
    number: usize,
    header: &[String],
    profiles: &[Profile],
    key: usize,
    keys: &[usize],
) -> Result<PatronProposal, PatronProposalError> {
    let mut used: Vec<&'static str> = Vec::new();
    let mut proposed = Vec::new();
    let mut columns = Vec::with_capacity(header.len());
    for ((position, label), profile) in (1..).zip(header).zip(profiles) {
        let found = thesaurus::patron_lookup(label)
            .filter(|field| PATRON_TARGETS.contains(field))
            .map(|target| (target, Evidence::Header))
            .or_else(|| profile.detected())
            .filter(|(target, _)| !used.contains(target));
        let target = match found {
            Some((target, evidence)) => {
                used.push(target);
                proposed.push(Proposed {
                    position,
                    target,
                    evidence,
                });
                target
            }
            None => PENDING,
        };
        columns.push(Decision {
            position,
            target: target.to_owned(),
        });
    }
    let mut members: Vec<_> = staged.iter().map(member).collect();
    if let Some(patron) = number
        .checked_sub(1)
        .and_then(|index| members.get_mut(index))
    {
        patron.primary_key = Some(vec![key]);
    }
    let recipe = PatronRecipe {
        recipe: Format::ElzevirImport,
        version: VERSION_PATRONS,
        engine: Engine::current(),
        source: Source { members },
        mapping: PatronOnly {
            patrons: PatronMapping {
                member: number,
                agency: None,
                branch: Choice::Pending(Pending::Pending),
                category: Choice::Pending(Pending::Pending),
                enrolled: None,
                columns,
            },
        },
    };
    recipe.validate()?;
    Ok(PatronProposal {
        recipe,
        primary_candidates: keys
            .iter()
            .map(|&column| PrimaryCandidate {
                member: number,
                columns: vec![column],
            })
            .collect(),
        proposed,
    })
}

/// A short digest of a cell, so that values are not held.
fn digest(value: &str) -> [u8; 16] {
    let full = Sha256::digest(value.as_bytes());
    let mut short = [0; 16];
    short.copy_from_slice(full.get(..16).unwrap_or(&[0; 16]));
    short
}
