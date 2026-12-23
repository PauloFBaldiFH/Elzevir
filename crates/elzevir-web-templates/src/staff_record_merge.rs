// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog that merges two blocks of one level (docs/specs/catalog/record-merge.md,
//! section 8).

use askama::Template;

use crate::{EmptiedQuestion, FieldValue, I18n, MoveChoice};

/// The two blocks side by side, what the person decides and what moves.
#[derive(Template)]
#[template(path = "staff_record_merge.html")]
pub struct RecordMergeDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the merge is sent, and the dialog read again.
    pub endpoint: String,
    /// The dialog's title, by kind of block.
    pub heading: String,
    /// The label of the field that finds the other block, by kind of block.
    pub find_label: String,
    /// The block that goes.
    pub absorbed: MergedSide,
    /// The one that stays, when it is chosen.
    pub kept: Option<MergedSide>,
    /// The dialog with the two in the other's place: its address, and what names this one.
    pub swap: Option<(String, String)>,
    /// What was typed to find the other block.
    pub query: String,
    /// Why nothing was merged, or nothing was found.
    pub notice: Option<String>,
    /// What the search found.
    pub choices: Vec<MoveChoice>,
    /// Every property either has a value for.
    pub rows: Vec<ComparedRow>,
    /// The answers already given: the part, and whether the value of the one that goes
    /// stays.
    pub answers: Vec<(String, bool)>,
    /// What moves, one line each.
    pub moves: Vec<String>,
    /// The order of the hold queue after the merge.
    pub queue: Option<String>,
    /// What stands in the way.
    pub hindrances: Vec<String>,
    /// The question about the blocks left empty above.
    pub question: Option<EmptiedQuestion>,
}

impl RecordMergeDialog<'_> {
    /// Whether the merge is offered: the other block is chosen and nothing stands in the
    /// way.
    #[must_use]
    pub const fn offered(&self) -> bool {
        self.kept.is_some() && self.hindrances.is_empty() && !self.rows.is_empty()
    }

    /// The properties the person has to choose for.
    pub fn choices_owed(&self) -> impl Iterator<Item = (&'static str, &ComparedRow)> {
        self.rows
            .iter()
            .filter_map(|row| row.choice.map(|part| (part, row)))
    }

    /// Whether an answer is owed: the merge waits for it.
    #[must_use]
    pub fn owes(&self) -> bool {
        self.question.is_some() || self.choices_owed().next().is_some()
    }

    /// Whether the answer for `part` was this side.
    #[must_use]
    pub fn answered(&self, part: &str, absorbed: bool) -> bool {
        self.answers
            .iter()
            .any(|(answered, theirs)| answered == part && *theirs == absorbed)
    }

    /// The properties the one that stays gains something in.
    pub fn gains(&self) -> impl Iterator<Item = &ComparedRow> {
        self.rows.iter().filter(|row| row.gains())
    }
}

/// One of the two blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedSide {
    /// Its number.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// Its number, as the canvas writes it.
    pub number: String,
    /// The version read, sent back with the command.
    pub version: i64,
}

/// One property of the two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparedRow {
    /// The part's name in the command, when the two differ and only one value can stay.
    pub choice: Option<&'static str>,
    /// Its name.
    pub label: String,
    /// What the one that stays says.
    pub kept: Vec<FieldValue>,
    /// What the one that goes says.
    pub absorbed: Vec<ComparedValue>,
}

impl ComparedRow {
    /// Whether the one that stays gains a value.
    #[must_use]
    pub fn gains(&self) -> bool {
        self.absorbed.iter().any(|said| said.added)
    }
}

/// A value of the block that goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparedValue {
    /// The value.
    pub value: FieldValue,
    /// Whether the one that stays gains it.
    pub added: bool,
}
