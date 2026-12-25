// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing everything a review went through, in small parts (ADR 0048, items
//! 5 to 11; spec `import-recipe.md`, "Confirming everything at once"). The
//! library goes on working meanwhile, so each row is judged again when its
//! turn comes, against what the person was shown.
use serde::{Deserialize, Serialize};

use super::item_write::ItemOutcome;
use super::project::ProjectedRow;
use super::write::Outcome;

/// Most rows one part writes. Measured beside the desk
/// (`docs/evidence/import-v4/scale/README.md`).
pub const PART_ROWS: usize = 64;

/// What the review said of a title or of a copy that can be written.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Said {
    /// It creates a record, or an Item.
    New,
    /// It is in the catalog with the same values.
    Imported,
    /// It is in the catalog with other values.
    Differs,
    /// It is tied to a stored record or Item, or to that of an earlier row.
    Matched,
}

impl Said {
    /// Every one, with its name in the catalog and its letter beside the
    /// batch.
    const ALL: [(Self, &'static str, char); 4] = [
        (Self::New, "new", 'n'),
        (Self::Imported, "imported", 'i'),
        (Self::Differs, "differs", 'd'),
        (Self::Matched, "matched", 'm'),
    ];

    /// Its name, as the catalog keeps it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Imported => "imported",
            Self::Differs => "differs",
            Self::Matched => "matched",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find_map(|(said, name, _)| (name == code).then_some(said))
    }

    fn letter(self) -> char {
        Self::ALL
            .into_iter()
            .find_map(|(said, _, letter)| (said == self).then_some(letter))
            .unwrap_or(REFUSED)
    }

    fn from_letter(letter: char) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find_map(|(said, _, one)| (one == letter).then_some(said))
    }

    /// What `outcome` is; `None` for a title that cannot be written.
    #[must_use]
    pub const fn of(outcome: &Outcome) -> Option<Self> {
        match outcome {
            Outcome::New => Some(Self::New),
            Outcome::Imported { .. } => Some(Self::Imported),
            Outcome::Differs { .. } => Some(Self::Differs),
            Outcome::Matched { .. } | Outcome::Repeats { .. } => Some(Self::Matched),
            Outcome::Refused { .. } => None,
        }
    }

    /// The same of a copy.
    #[must_use]
    pub const fn of_item(outcome: &ItemOutcome) -> Option<Self> {
        match outcome {
            ItemOutcome::New { .. } => Some(Self::New),
            ItemOutcome::Imported { .. } => Some(Self::Imported),
            ItemOutcome::Differs { .. } => Some(Self::Differs),
            ItemOutcome::Matched { .. } => Some(Self::Matched),
            ItemOutcome::Refused(_) => None,
        }
    }
}

/// The letter of what cannot be written. An import that has one is never
/// confirmed, so nothing reads it back.
const REFUSED: char = '!';

/// What the review said of one title and of its copies, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaidRow {
    /// The title.
    pub title: Said,
    /// Its copies.
    pub items: Vec<Said>,
}

impl SaidRow {
    /// The line a reviewed title takes beside the batch: a letter for it and
    /// one for each copy.
    #[must_use]
    pub fn line(title: &Outcome, items: &[ItemOutcome]) -> String {
        std::iter::once(Said::of(title))
            .chain(items.iter().map(Said::of_item))
            .map(|said| said.map_or(REFUSED, Said::letter))
            .chain(std::iter::once('\n'))
            .collect()
    }

    /// Reads the line back; `None` for one that no confirmable review wrote.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let mut letters = line.chars().map(Said::from_letter);
        Some(Self {
            title: letters.next()??,
            items: letters.collect::<Option<_>>()?,
        })
    }
}

/// A title or a copy that was no longer what the review said when its turn
/// came. It followed the rule of what it was, and created nothing.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangedRow {
    /// Logical row of the title, counting the header as 1.
    pub row: u64,
    /// Logical row of the copy, when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_row: Option<u64>,
    /// What the review said.
    pub said: Said,
    /// What it was at its turn.
    pub was: Said,
}

/// Why a row stopped the import before its part.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RowStop {
    /// The review found its record in the catalog, and someone deleted it
    /// since: writing the row would create one that nobody was shown.
    Deleted,
    /// It can no longer be written.
    Refused,
}

/// The row that stopped an import.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoppedRow {
    /// Logical row of the title, counting the header as 1.
    pub row: u64,
    /// Logical row of the copy, when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_row: Option<u64>,
    /// Why.
    pub why: RowStop,
}

/// Judges the rows of a part again: what the review `said` of each one
/// against its outcome now (ADR 0048, item 7). Gives back the rows that
/// changed and may still be written.
///
/// # Errors
/// The first row that stops the import, so that it never does more than the
/// person saw.
pub fn judge(
    rows: &[ProjectedRow],
    said: &[SaidRow],
    outcomes: &[Outcome],
    items: &[Vec<ItemOutcome>],
) -> Result<Vec<ChangedRow>, StoppedRow> {
    let mut changed = Vec::new();
    let mut said = said.iter();
    for ((row, outcome), copies) in rows.iter().zip(outcomes).zip(items) {
        let mut one = |item_row: Option<u64>, said: Option<Said>, was: Option<Said>| {
            let stop = |why| StoppedRow {
                row: row.row,
                item_row,
                why,
            };
            // A row without a word of the review was not shown either.
            let (Some(said), Some(was)) = (said, was) else {
                return Err(stop(RowStop::Refused));
            };
            if was == Said::New && said != Said::New {
                return Err(stop(RowStop::Deleted));
            }
            if was != said {
                changed.push(ChangedRow {
                    row: row.row,
                    item_row,
                    said,
                    was,
                });
            }
            Ok(())
        };
        let said = said.next();
        one(None, said.map(|said| said.title), Said::of(outcome))?;
        let mut said = said.into_iter().flat_map(|said| &said.items).copied();
        for (copy, outcome) in row.items.iter().zip(copies) {
            one(Some(copy.row), said.next(), Said::of_item(outcome))?;
        }
    }
    Ok(changed)
}

/// The confirmation a part belongs to, with what the review said of its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    /// Its number.
    pub confirmation: i64,
    /// What the review said, a row each.
    pub said: Vec<SaidRow>,
}

/// What a person confirms.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Confirming {
    /// The staged set.
    pub staged: String,
    /// The recipe and the matching, as the cursor names them.
    pub selection: String,
    /// The stamp of the review.
    pub stamp: String,
    /// Data rows written before the first one reviewed.
    pub first: usize,
    /// Data rows of the source.
    pub total: usize,
}

/// What a person does with a confirmation. The audit log keeps it as it is:
/// numbers and digests.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmationCommand {
    /// Confirms everything that was reviewed.
    Confirm(Box<Confirming>),
    /// Stops before the next part.
    Stop(i64),
    /// Goes on with one that stopped.
    GoOn(i64),
}

/// How a confirmed import stands.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", tag = "state")]
pub enum Standing {
    /// It is being written, or the process that wrote it ended midway.
    Writing,
    /// The person stopped it.
    Asked,
    /// A row stopped it, and the rest has to be reviewed again.
    Row(StoppedRow),
    /// Every row was gone through.
    Done,
}

/// A confirmation as the catalog keeps it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    /// Its number.
    pub id: i64,
    /// Who confirmed.
    pub actor: i64,
    /// The stamp confirmed.
    pub stamp: String,
    /// When, in seconds since 1970.
    pub confirmed_at: i64,
    /// Data rows written before it.
    pub first: usize,
    /// Data rows written now.
    pub committed: usize,
    /// Data rows of the source.
    pub total: usize,
    /// How it stands.
    pub standing: Standing,
    /// Titles and copies that were not what the review said at their turn.
    pub changed: u64,
    /// The number of the import, by which it is undone; `None` while it
    /// wrote nothing.
    pub import: Option<i64>,
}

/// What a confirmed import did, once it ended or stopped.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedReport {
    /// How it stands.
    pub confirmation: Confirmation,
    /// The first titles and copies that were not what the review said at
    /// their turn.
    pub changes: Vec<ChangedRow>,
}
