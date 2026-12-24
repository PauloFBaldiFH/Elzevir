// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records at once (docs/specs/catalog/record-batches.md,
//! items 26 to 33).

use askama::Template;

use crate::{ColumnKind, DetailValue, FormField, FormInput, I18n};

/// One option of a choice of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchChoice {
    /// What is sent.
    pub value: String,
    /// What is read.
    pub label: String,
    /// Whether it is the one in force.
    pub chosen: bool,
}

/// The fields of the value, as the action needs them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordBatchValues {
    /// The action needs none.
    None,
    /// The record form's fields for the property.
    One(Vec<FormField>),
    /// The value that goes, and the one that takes its place.
    Two {
        /// The first.
        from: Vec<FormField>,
        /// The second.
        to: Vec<FormField>,
    },
    /// A text and the one that replaces it.
    Text,
}

/// The page that asks what to change in the records it was opened with.
#[derive(Template)]
#[template(path = "staff_record_batch.html")]
pub struct RecordBatchPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Which records, as the address said it.
    pub which: String,
    /// Whether it names none.
    pub empty: bool,
    /// "12 Works".
    pub works: String,
    /// "15 Instances".
    pub instances: String,
    /// The refusal of more records than a batch takes.
    pub too_many: Option<String>,
    /// The properties of a Work.
    pub of_work: Vec<RecordBatchChoice>,
    /// The properties of an Instance.
    pub of_instance: Vec<RecordBatchChoice>,
    /// The actions the property chosen takes; none before one is.
    pub actions: Vec<RecordBatchChoice>,
    /// The property chosen; empty before.
    pub what: String,
    /// The action chosen; empty before.
    pub how: &'static str,
    /// The fields of its value; `None` before a property is chosen.
    pub values: Option<RecordBatchValues>,
}

/// One record that would change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchRow {
    /// Its place in the catalog.
    pub href: String,
    /// Its title.
    pub title: String,
    /// What the property says.
    pub before: String,
    /// What it would say.
    pub after: String,
}

/// What a batch would do, placed under the form.
#[derive(Template)]
#[template(path = "record_batch_preview.html")]
pub struct RecordBatchPreview<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Why there is no preview, or why this one is new.
    pub problem: Option<String>,
    /// The change, in one sentence.
    pub said: Option<String>,
    /// How many records change; `None` when none does.
    pub changing: Option<String>,
    /// How many are already right.
    pub right: Option<String>,
    /// How many are left out, a line for each reason.
    pub left: Vec<String>,
    /// The button's text; `None` when there is nothing to change (item 32).
    pub button: Option<String>,
    /// The records with their versions, which the button sends back.
    pub seen: String,
    /// The first records that change.
    pub rows: Vec<RecordBatchRow>,
    /// "The first 50 of 480", when they are not all shown.
    pub shown: Option<String>,
}

impl<'a> RecordBatchPreview<'a> {
    /// One that says nothing yet.
    #[must_use]
    pub const fn empty(t: &'a I18n) -> Self {
        Self {
            t,
            problem: None,
            said: None,
            changing: None,
            right: None,
            left: Vec::new(),
            button: None,
            seen: String::new(),
            rows: Vec::new(),
            shown: None,
        }
    }
}

/// One record a batch left as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchLeft {
    /// Its place in the catalog; `None` when it is no longer there.
    pub href: Option<String>,
    /// Its title, or its number.
    pub title: String,
    /// Why it was left.
    pub why: String,
}

/// What a batch did.
#[derive(Template)]
#[template(path = "staff_record_batch_result.html")]
pub struct RecordBatchResult<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// "Batch 12".
    pub title: String,
    /// Who asked and when.
    pub who: String,
    /// The change, in one sentence.
    pub said: String,
    /// How many records it was asked for.
    pub asked: String,
    /// How many it changed.
    pub changed: String,
    /// How many already were right.
    pub right: Option<String>,
    /// That it stopped midway, with how many records it did not reach.
    pub stopped: Option<String>,
    /// The records it left.
    pub left: Vec<RecordBatchLeft>,
}
