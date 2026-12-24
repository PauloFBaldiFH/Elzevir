// SPDX-License-Identifier: GPL-3.0-or-later
//! The call numbers of a list of Items beside the ones the profiles give them
//! (docs/specs/catalog/call-number.md, section 41).

use askama::Template;

use crate::I18n;

/// The page of the comparison.
#[derive(Template)]
#[template(path = "staff_call_audit.html")]
pub struct StaffCallAudit<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Whether the list holds Item numbers rather than barcodes.
    pub numbers: bool,
    /// The list, sent again with each choice.
    pub list: String,
    /// The profile chosen, or empty for the one each Item takes.
    pub profile: String,
    /// The result shown, or empty for every Item.
    pub show: String,
    /// Why the list was refused, in words.
    pub refused: Option<String>,
    /// What became of the numbers just marked, in words.
    pub said: Option<String>,
    /// The profiles of the library.
    pub names: Vec<String>,
    /// How many Items have each result.
    pub counts: Vec<CallAuditCount>,
    /// The Items of the result shown, in the list's order.
    pub rows: Vec<CallAuditRow>,
    /// The lines no Item answers, as typed.
    pub missing: Vec<String>,
    /// The mark of the profiles and author tables read.
    pub pin: String,
}

/// The page of the comparison of a whole search, read in parts (section 42).
#[derive(Template)]
#[template(path = "staff_call_audit_whole.html")]
pub struct StaffCallAuditWhole<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The fields of the search, kept by the form.
    pub kept: Vec<(String, String)>,
    /// The list the Items come from.
    pub list_url: String,
    /// Every Item of the result shown, as a file.
    pub file_url: String,
    /// The next part.
    pub next: Option<String>,
    /// The first part with one result, whose code comes last.
    pub show_url: String,
    /// The profile chosen, or empty for the one each Item takes.
    pub profile: String,
    /// The classification schemes that choose the records.
    pub schemes: Vec<CallAuditScheme>,
    /// How many Items this part read.
    pub read: u64,
    /// How many are left after it.
    pub left: u64,
    /// Whether this part is not the first.
    pub later: bool,
    /// How many Items of this part have each result.
    pub counts: Vec<CallAuditCount>,
    /// The Items of the result shown.
    pub rows: Vec<CallAuditRow>,
    /// The profiles of the library.
    pub names: Vec<String>,
    /// The mark of the profiles and author tables read.
    pub pin: String,
}

impl StaffCallAuditWhole<'_> {
    /// How far the reading went, in the words the script fills in too.
    fn status(&self) -> String {
        self.t
            .get("call-audit-read")
            .replace("{read}", &self.read.to_string())
            .replace("{left}", &self.left.to_string())
    }
}

/// A classification scheme as a choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallAuditScheme {
    /// Its code.
    pub code: &'static str,
    /// Its words.
    pub label: String,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// One result and its Items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallAuditCount {
    /// Its code, sent to show only its Items.
    pub code: &'static str,
    /// Its words.
    pub label: String,
    /// How many Items have it.
    pub count: u64,
    /// Whether its Items are the ones shown.
    pub chosen: bool,
}

/// One Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallAuditRow {
    /// The number of the Item, a space, and the call number it has.
    pub pick: String,
    /// Its barcode, or its number after `#`.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// Its home branch.
    pub branch: String,
    /// The profile it was compared with.
    pub profile: String,
    /// The number it has.
    pub saved: String,
    /// The number the profile gives.
    pub proposed: String,
    /// The code of the result.
    pub code: &'static str,
    /// The result, in words.
    pub result: String,
    /// Why the profile gives no number.
    pub reason: String,
    /// The other books with the number it has.
    pub shared: String,
}
