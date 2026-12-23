// SPDX-License-Identifier: GPL-3.0-or-later
//! The minimal record of the desk, and the list where it waits for a cataloger
//! (docs/specs/circulation/desk-record.md).

use askama::Template;

use crate::{ContentChoice, I18n};

/// One thing found that the person confirms or not (item 7).
pub struct DeskFinding {
    /// What was found.
    pub text: String,
    /// The stored record it names, in the catalog.
    pub href: Option<String>,
}

/// The form of a minimal record, as typed.
#[derive(Default)]
pub struct DeskRecordForm {
    /// The barcode.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The ISBN.
    pub isbn: String,
    /// The circulation policies.
    pub policies: Vec<ContentChoice>,
    /// Whether a policy is still to be chosen.
    pub no_policy: bool,
    /// The fields refused, by their form names, and why.
    pub errors: Vec<(&'static str, String)>,
    /// What waits for a confirmation.
    pub findings: Vec<DeskFinding>,
    /// What "Create anyway" confirms: the findings shown, by name.
    pub confirming: String,
    /// The form the fields are sent with, when they are drawn inside another one.
    pub owner: Option<&'static str>,
    /// Whether the focus stays elsewhere on the page.
    pub unfocused: bool,
}

/// The minimal record in the patron's record, when nothing has the code read (item 18).
pub struct DeskRecordOffer {
    /// The form, for who may create; none tells whom to ask.
    pub form: Option<DeskRecordForm>,
    /// Whether it was sent and came back, so it stays open with the focus in it.
    pub open: bool,
    /// Why it was refused, when no field is to blame.
    pub refused: Option<String>,
    /// The record the refusal names.
    pub refused_href: Option<String>,
}

impl DeskRecordForm {
    /// Why `field` was refused.
    pub(crate) fn error(&self, field: &str) -> Option<&str> {
        self.errors
            .iter()
            .find(|(refused, _)| *refused == field)
            .map(|(_, why)| why.as_str())
    }

    /// The field where the focus starts: the first one refused, the title when the barcode
    /// was read already, and the barcode otherwise. Beside a finding too, never the button
    /// that confirms it (docs/specs/catalog/barcode-scan.md, item 14).
    pub(crate) fn starts_at(&self, field: &str) -> bool {
        if self.unfocused {
            return false;
        }
        let order = ["barcode", "title", "author", "isbn", "policy"];
        let first = order.into_iter().find(|name| self.error(name).is_some());
        let first = first.unwrap_or(if self.barcode.is_empty() || !self.findings.is_empty() {
            "barcode"
        } else {
            "title"
        });
        first == field
    }
}

/// `GET /equipe/circulacao/registro-minimo`.
#[derive(Template)]
#[template(path = "staff_desk_record.html")]
pub struct DeskRecordPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The active branch; without one no Item can be created (item 9).
    pub branch: Option<String>,
    /// What was typed.
    pub form: DeskRecordForm,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused, when no field is to blame.
    pub refused: Option<String>,
    /// The record the refusal names.
    pub refused_href: Option<String>,
    /// The list of the records that wait, for who catalogs.
    pub list: Option<&'static str>,
}

/// One record of the list.
pub struct WaitingDeskRecordView {
    /// The record's number.
    pub instance: i64,
    /// Its title.
    pub title: String,
    /// Where the catalog opens it.
    pub href: Option<String>,
    /// The barcodes of its Items.
    pub barcodes: String,
    /// The day it was created.
    pub since: String,
    /// Who created it.
    pub created_by: String,
    /// The expected properties it misses, or nothing.
    pub missing: String,
    /// Whether the focus starts on its first button.
    pub focused: bool,
}

/// `GET /equipe/acervo/registros-minimos`.
#[derive(Template)]
#[template(path = "staff_desk_records.html")]
pub struct WaitingDeskRecordsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page shown, from 1.
    pub page: usize,
    /// How many records wait, in words.
    pub total: String,
    /// Whether a record of the page misses something the library expects.
    pub expects: bool,
    /// The page's records.
    pub rows: Vec<WaitingDeskRecordView>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}

impl WaitingDeskRecordsPage<'_> {
    /// A button's name for a screen reader, which says of which record.
    fn label(&self, key: &str, row: &WaitingDeskRecordView) -> String {
        self.t.get_with(key, "title", &row.title)
    }

    /// Whether the focus starts on the first title, with no button to go back to.
    fn opens(&self) -> bool {
        !self.rows.iter().any(|row| row.focused)
    }
}
