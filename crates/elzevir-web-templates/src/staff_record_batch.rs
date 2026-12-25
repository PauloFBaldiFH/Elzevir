// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records at once (docs/specs/catalog/record-batches.md,
//! items 26 to 50).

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
    /// Whether it goes in a form that is posted, being too long for an address.
    pub posts: bool,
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
    /// The templates, by name (item 44).
    pub templates: Vec<RecordBatchChoice>,
    /// The template chosen: its number and what it does.
    pub using: Option<(i64, String)>,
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
    /// Whether the change may be saved as a template from here (item 43).
    pub keeps: bool,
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
            keeps: false,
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
    /// Who undid it and when.
    pub undone: Option<String>,
    /// How many records went back, when any undoing began.
    pub back: Option<String>,
    /// Where it is undone; `None` when there is nothing to undo.
    pub undo_url: Option<String>,
    /// That what was kept for the undoing is gone, or for how long it is kept.
    pub kept: Option<String>,
    /// The records that stayed as they were at the undoing.
    pub stayed: Vec<RecordBatchLeft>,
    /// The ones that went back without something no longer there.
    pub partly: Vec<RecordBatchLeft>,
}

/// What undoing a batch would do (item 38).
#[derive(Template)]
#[template(path = "staff_record_batch_undo.html")]
pub struct RecordBatchUndo<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// "Undo batch 12".
    pub title: String,
    /// The change, in one sentence.
    pub said: String,
    /// Who asked for the batch and when.
    pub who: String,
    /// That the undoing stopped midway.
    pub problem: Option<String>,
    /// How many records go back; `None` when none can.
    pub back: Option<String>,
    /// The button's text.
    pub button: Option<String>,
    /// Where the button goes.
    pub endpoint: String,
    /// The page of the batch.
    pub batch_url: String,
    /// The records that stay as they are.
    pub left: Vec<RecordBatchLeft>,
}

/// A batch in the list of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchListed {
    /// Its page.
    pub href: String,
    /// Its number.
    pub number: i64,
    /// The change, in one sentence.
    pub said: String,
    /// Who asked and when.
    pub who: String,
    /// How many records it changed, and whether it stopped or was undone.
    pub state: String,
}

/// The list of the batches (item 41).
#[derive(Template)]
#[template(path = "staff_record_batches.html")]
pub struct RecordBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are.
    pub summary: String,
    /// The ones of this page.
    pub rows: Vec<RecordBatchListed>,
    /// The page before.
    pub previous_url: Option<String>,
    /// The page after.
    pub next_url: Option<String>,
}

/// What became of saving a template, placed under the preview (item 43).
#[derive(Template)]
#[template(path = "record_template_saved.html")]
pub struct RecordTemplateSaved<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What happened, or why nothing did.
    pub text: String,
    /// Whether it was saved.
    pub saved: bool,
    /// The template that has the name, with its version: the button replaces it.
    pub replaces: Option<(i64, i64)>,
}

/// A template in the list of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordTemplateRow {
    /// Where its form posts.
    pub endpoint: String,
    /// Its number.
    pub id: i64,
    /// The version read.
    pub version: i64,
    /// Its name.
    pub name: String,
    /// What it does.
    pub said: String,
    /// Who saved it last and when.
    pub who: String,
}

/// `GET /equipe/acervo/registros/modelos` (item 46).
#[derive(Template)]
#[template(path = "staff_record_templates.html")]
pub struct RecordTemplates<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why the last write was refused.
    pub problem: Option<String>,
    /// How many there are.
    pub summary: String,
    /// The templates, by name.
    pub rows: Vec<RecordTemplateRow>,
}
