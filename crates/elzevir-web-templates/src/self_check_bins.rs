// SPDX-License-Identifier: GPL-3.0-or-later
//! The bins of the sorters, under Administration (docs/specs/circulation/sip2.md, item 51).

use askama::Template;

use crate::I18n;

/// A rule as the list shows it.
pub struct BinRow {
    /// The address of its page.
    pub url: String,
    /// Its place among the rules of the same terminals, from 1.
    pub place: usize,
    /// The bin.
    pub bin: String,
    /// The Items that fall in it, one text for each thing asked.
    pub tests: Vec<String>,
    /// Its version.
    pub row_version: i64,
    /// What the button that raises it says; `None` for the first.
    pub raise: Option<String>,
}

/// The rules of the same terminals.
pub struct BinGroup {
    /// Whose they are.
    pub heading: String,
    /// They are of one terminal, which follows no other.
    pub own: bool,
    /// The rules, in their order.
    pub rows: Vec<BinRow>,
}

/// `GET /equipe/admin/autoatendimento/separacao`.
#[derive(Template)]
#[template(path = "staff_terminal_bins.html")]
pub struct TerminalBinsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// How many rules there are, in words.
    pub total: String,
    /// The rules, by the terminals they are for.
    pub groups: Vec<BinGroup>,
    /// What the last command did, and whether it was refused.
    pub notice: Option<(String, bool)>,
}

/// A value of a list of the form.
pub struct BinChoice {
    /// What the form sends.
    pub value: String,
    /// What the person reads.
    pub label: String,
    /// Whether it is the one of the rule.
    pub chosen: bool,
}

/// One thing asked of the Item, as the form has it.
pub struct BinTest {
    /// The field of the form; the one that says "is" or "is not" ends in `-e`.
    pub field: &'static str,
    /// Its name, in words.
    pub label: String,
    /// What the list of "is" and "is not" says to who does not see the line.
    pub how_label: String,
    /// Whether the Item must have the value, or another one.
    pub is: bool,
    /// The values.
    pub values: Vec<BinChoice>,
}

/// An end of the range of class numbers, as the form has it.
#[derive(Debug, Clone, Default)]
pub struct BinEnd {
    /// What was typed.
    pub number: String,
    /// Whether the number itself is in the range.
    pub included: bool,
}

/// A field of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinField {
    /// The terminals.
    Scope,
    /// The bin.
    Bin,
    /// The lowest class number.
    From,
    /// The highest class number.
    To,
}

/// `GET /equipe/admin/autoatendimento/separacao/nova` and
/// `GET /equipe/admin/autoatendimento/separacao/{id}`.
#[derive(Template)]
#[template(path = "staff_terminal_bin.html")]
pub struct TerminalBinPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The title.
    pub heading: String,
    /// Where the form is sent.
    pub action: String,
    /// The version the form edits; `None` for a new rule.
    pub row_version: Option<i64>,
    /// The terminals it may be for.
    pub scopes: Vec<BinChoice>,
    /// The bin typed.
    pub bin: String,
    /// What is asked of the Item.
    pub tests: Vec<BinTest>,
    /// The lowest class number.
    pub from: BinEnd,
    /// The highest class number.
    pub to: BinEnd,
    /// Whether the form holds what was not saved.
    pub unsaved: bool,
    /// Why it was refused, and the field to correct.
    pub refused: Option<(String, Option<BinField>)>,
    /// Whether another person changed the rule meanwhile.
    pub conflict: bool,
}

impl TerminalBinPage<'_> {
    fn wrong(&self, field: BinField) -> bool {
        matches!(&self.refused, Some((_, Some(wrong))) if *wrong == field)
    }

    fn wrong_scope(&self) -> bool {
        self.wrong(BinField::Scope)
    }

    fn wrong_bin(&self) -> bool {
        self.wrong(BinField::Bin)
    }

    fn wrong_from(&self) -> bool {
        self.wrong(BinField::From)
    }

    fn wrong_to(&self) -> bool {
        self.wrong(BinField::To)
    }

    /// Whether the refusal takes the focus itself, for want of a field to correct.
    fn refusal_focused(&self) -> bool {
        matches!(self.refused, Some((_, None)))
    }

    /// Whether the terminals take the focus: they are wrong, or the rule is new.
    fn starts_at_scope(&self) -> bool {
        self.wrong_scope() || self.row_version.is_none() && self.refused.is_none()
    }
}
