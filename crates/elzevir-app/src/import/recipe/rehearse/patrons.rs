// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron member in a rehearsal (spec `import-recipe.md`, "Writing
//! patrons", point 5): counts and reasons, never a cell, a patron header or a
//! value of a map.
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::super::patron_rows::{PatronProjector, PatronReason, PatronRow};
use super::super::patrons::{PatronMapping, PatronRecipe};
use super::super::{Column, Member, Status};
use super::columns::{Accepted, ColumnCount, Diagnosis, Side};
use super::{Budget, MAX_KEY_ENTRIES, RehearsalError, Tuple, present};

/// How many rows were refused for one reason.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ReasonCount {
    /// Why.
    pub reason: PatronReason,
    /// Rows refused for it; a row counts once, for its first reason.
    pub rows: u64,
}

/// The first refused row of the patron member.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstRefused {
    /// Logical row, counting the header as 1.
    pub row: u64,
    /// Why it was refused.
    pub reason: PatronReason,
}

/// What the rehearsal found in the patron member.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PatronCount {
    /// 1-based patron member.
    pub member: usize,
    /// Rows read, the header left out.
    pub rows: u64,
    /// Rows whose cells are all missing.
    pub blank: u64,
    /// Rows that would be registrations; 0 while the mapping is a draft.
    pub valid: u64,
    /// Refused rows by reason, in reason order.
    pub refused: Vec<ReasonCount>,
    /// The refused row with the lowest number.
    pub first_refused: Option<FirstRefused>,
}

impl PatronCount {
    /// Rows refused for any reason.
    #[must_use]
    pub fn refused_rows(&self) -> u64 {
        self.refused.iter().map(|count| count.rows).sum()
    }
}

/// The rehearsal of a recipe captured for patrons.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PatronRehearsal {
    /// Digest of the canonical recipe rehearsed.
    pub recipe_sha256: String,
    /// Status of the recipe; a draft's rows are counted but not checked.
    pub status: Status,
    /// The patron member.
    pub patrons: PatronCount,
    /// What keeps the values of each column from their destination.
    pub columns: Vec<ColumnCount>,
}

impl PatronRehearsal {
    /// Whether the recipe may be offered for writing: complete, at least one
    /// valid row and no refused row.
    #[must_use]
    pub fn offerable(&self) -> bool {
        self.status == Status::Complete && offerable(&self.patrons)
    }
}

/// Whether a patron count lets the recipe be offered.
pub(super) fn offerable(count: &PatronCount) -> bool {
    count.valid > 0 && count.refused.is_empty()
}

/// Rehearses a recipe captured for patrons: the patron member is read once.
///
/// # Errors
/// Refuses an invalid recipe, a member that cannot be read, a row of
/// another width, a header that differs from the recipe, and key tuples
/// past [`MAX_KEY_ENTRIES`].
pub fn rehearse_patrons<R, E, F>(
    recipe: &PatronRecipe,
    open: impl FnOnce(usize) -> Result<R, F>,
) -> Result<PatronRehearsal, RehearsalError>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    rehearse_patrons_with(recipe, open, MAX_KEY_ENTRIES)
}

/// [`rehearse_patrons`] with another bound on held key tuples, for tests.
///
/// # Errors
/// As [`rehearse_patrons`].
pub fn rehearse_patrons_with<R, E, F>(
    recipe: &PatronRecipe,
    open: impl FnOnce(usize) -> Result<R, F>,
    key_entries: u64,
) -> Result<PatronRehearsal, RehearsalError>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    recipe.validate()?;
    let mapping = &recipe.mapping.patrons;
    let number = mapping.member;
    let member = number
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .ok_or(RehearsalError::Table {
            member: number,
            row: 1,
        })?;
    let rows = open(number).map_err(|_| RehearsalError::Table {
        member: number,
        row: 1,
    })?;
    let mut side = PatronSide::new(number, mapping, member);
    let mut diagnosis = Diagnosis::new(number, member, &Side::Patrons(mapping), std::iter::empty());
    let mut budget = Budget { left: key_entries };
    let mut rows = rows.into_iter();
    let Some(Ok(header)) = rows.next() else {
        return Err(RehearsalError::Table {
            member: number,
            row: 1,
        });
    };
    if header.len() != member.columns.len()
        || header
            .iter()
            .zip(&member.columns)
            .any(|(text, column)| *text != column.header)
    {
        return Err(RehearsalError::Header { member: number });
    }
    let mut row = 1_u64;
    for cells in rows {
        row += 1;
        let cells = cells.map_err(|_| RehearsalError::Table {
            member: number,
            row,
        })?;
        if cells.len() != member.columns.len() {
            return Err(RehearsalError::Table {
                member: number,
                row,
            });
        }
        let accepted = Accepted {
            patron: side.observe(row, &cells, &mut budget)?,
            ..Accepted::default()
        };
        diagnosis.observe(row, &cells, accepted);
    }
    Ok(PatronRehearsal {
        recipe_sha256: recipe.recipe_sha256()?,
        status: recipe.status(),
        patrons: side.finish(),
        columns: diagnosis.finish().collect(),
    })
}

/// The patron member while it is read.
pub(super) struct PatronSide<'r> {
    count: PatronCount,
    columns: &'r [Column],
    projector: Option<PatronProjector<'r>>,
    /// Reasons by row, gathered before they are counted, so that a row that
    /// two later rows share a card number or CPF with counts once.
    reasons: BTreeMap<u64, PatronReason>,
    keys: HashMap<Tuple, u64>,
    cards: HashMap<Tuple, u64>,
    cpfs: HashMap<Tuple, u64>,
}

impl<'r> PatronSide<'r> {
    pub(super) fn new(number: usize, mapping: &'r PatronMapping, member: &'r Member) -> Self {
        Self {
            count: PatronCount {
                member: number,
                rows: 0,
                blank: 0,
                valid: 0,
                refused: Vec::new(),
                first_refused: None,
            },
            columns: &member.columns,
            projector: PatronProjector::new(mapping, member),
            reasons: BTreeMap::new(),
            keys: HashMap::new(),
            cards: HashMap::new(),
            cpfs: HashMap::new(),
        }
    }

    /// The 1-based patron member.
    pub(super) const fn member(&self) -> usize {
        self.count.member
    }

    /// Counts one row; checks it only when the mapping is complete. Returns
    /// whether the row's own cells make a registration.
    pub(super) fn observe(
        &mut self,
        row: u64,
        cells: &[String],
        budget: &mut Budget,
    ) -> Result<bool, RehearsalError> {
        self.count.rows += 1;
        let Some(projector) = &self.projector else {
            if self
                .columns
                .iter()
                .zip(cells)
                .all(|(column, cell)| present(column, cell).is_none())
            {
                self.count.blank += 1;
            }
            return Ok(false);
        };
        let patron = match projector.project(row, cells) {
            PatronRow::Blank => {
                self.count.blank += 1;
                return Ok(false);
            }
            PatronRow::Refused(reason) => {
                self.reasons.insert(row, reason);
                return Ok(false);
            }
            PatronRow::Patron(patron) => patron,
        };
        budget.take()?;
        match self.keys.entry(tuple(&patron.external_id)) {
            // The earlier row keeps its own outcome; the key is its.
            Entry::Occupied(_) => {
                self.reasons.insert(row, PatronReason::DuplicateKey);
                return Ok(true);
            }
            Entry::Vacant(entry) => {
                entry.insert(row);
            }
        }
        let mut shared = None;
        budget.take()?;
        if let Some(&first) = self.cards.get(&tuple(&patron.fields.cardnumber)) {
            shared = Some((first, PatronReason::DuplicateCardnumber));
        } else {
            self.cards.insert(tuple(&patron.fields.cardnumber), row);
        }
        if let Some(cpf) = &patron.fields.cpf {
            budget.take()?;
            match self.cpfs.get(&tuple(cpf.digits())) {
                Some(&first) => {
                    shared.get_or_insert((first, PatronReason::DuplicateCpf));
                }
                None => {
                    self.cpfs.insert(tuple(cpf.digits()), row);
                }
            }
        }
        match shared {
            Some((first, reason)) => {
                // Both rows claim one identity, so neither is written.
                self.reasons.insert(row, reason);
                self.reasons.entry(first).or_insert(reason);
            }
            None => self.count.valid += 1,
        }
        Ok(true)
    }

    /// The counts, once every row is read.
    pub(super) fn finish(mut self) -> PatronCount {
        let mut by_reason: BTreeMap<PatronReason, u64> = BTreeMap::new();
        for (&row, &reason) in &self.reasons {
            *by_reason.entry(reason).or_default() += 1;
            self.count
                .first_refused
                .get_or_insert(FirstRefused { row, reason });
        }
        // Rows first counted valid and later refused for a shared identity.
        let refused = u64::try_from(self.reasons.len()).unwrap_or(u64::MAX);
        let refused_at_once = self
            .count
            .rows
            .saturating_sub(self.count.blank)
            .saturating_sub(self.count.valid);
        self.count.valid = self
            .count
            .valid
            .saturating_sub(refused.saturating_sub(refused_at_once));
        self.count.refused = by_reason
            .into_iter()
            .map(|(reason, rows)| ReasonCount { reason, rows })
            .collect();
        self.count
    }
}

/// A short digest of an identity value, so that values are not held.
fn tuple(value: &str) -> Tuple {
    let full = Sha256::digest(value.as_bytes());
    let mut tuple = [0; 16];
    tuple.copy_from_slice(full.get(..16).unwrap_or(&[0; 16]));
    tuple
}
