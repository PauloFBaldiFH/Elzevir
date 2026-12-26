// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check terminals, under Administration (docs/specs/circulation/sip2.md,
//! items 40 and 41).

use askama::Template;

use crate::I18n;

/// A terminal as the list shows it.
pub struct TerminalRow {
    /// The address of its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// The login of its account.
    pub login: String,
    /// The branch of its desk.
    pub branch: String,
    /// Whether it is connected, or why it cannot be.
    pub now: String,
    /// Whether its account keeps it out, which somebody has to correct.
    pub hindered: bool,
    /// The last message it sent, in words.
    pub last: Option<String>,
}

/// `GET /equipe/admin/autoatendimento`.
#[derive(Template)]
#[template(path = "staff_terminals.html")]
pub struct TerminalsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the machines connect, when the server listens to them.
    pub address: Option<String>,
    /// Whether the connections are secure, in words, and whether that needs attention.
    pub security: (String, bool),
    /// How many terminals there are, in words.
    pub total: String,
    /// The terminals, by name.
    pub rows: Vec<TerminalRow>,
    /// What the last command did, and whether it was refused.
    pub notice: Option<(String, bool)>,
}

/// An account or a branch of the form.
pub struct TerminalChoice {
    /// Its number.
    pub value: i64,
    /// Its name.
    pub label: String,
    /// Whether it is the one of this terminal.
    pub chosen: bool,
}

/// A field of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalField {
    /// The name.
    Name,
    /// The staff account.
    Account,
    /// The branch.
    Branch,
    /// The way of paying that forgives.
    WriteoffType,
}

/// `GET /equipe/admin/autoatendimento/novo` and `GET /equipe/admin/autoatendimento/{id}`.
#[derive(Template)]
#[template(path = "staff_terminal.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of the form, each drawn on its own"
)]
pub struct TerminalPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The title.
    pub heading: String,
    /// Where the form is sent.
    pub action: String,
    /// The version the form edits; `None` for a new terminal.
    pub row_version: Option<i64>,
    /// The name typed.
    pub name: String,
    /// The accounts it may sign in with.
    pub accounts: Vec<TerminalChoice>,
    /// The branches.
    pub branches: Vec<TerminalChoice>,
    /// Whether it may sign in.
    pub active: bool,
    /// How its responses end, by its stable name.
    pub ending: &'static str,
    /// How their text becomes bytes, by its stable name.
    pub encoding: &'static str,
    /// Whether what is paid in excess stays as credit.
    pub keeps_excess: bool,
    /// The way of paying that forgives, or nothing.
    pub writeoff_type: String,
    /// Whether the form holds what was not saved.
    pub unsaved: bool,
    /// Why it was refused, and the field to correct.
    pub refused: Option<(String, Option<TerminalField>)>,
    /// Whether another person changed the terminal meanwhile.
    pub conflict: bool,
}

impl TerminalPage<'_> {
    fn wrong(&self, field: TerminalField) -> bool {
        matches!(&self.refused, Some((_, Some(wrong))) if *wrong == field)
    }

    fn wrong_name(&self) -> bool {
        self.wrong(TerminalField::Name)
    }

    fn wrong_account(&self) -> bool {
        self.wrong(TerminalField::Account)
    }

    fn wrong_branch(&self) -> bool {
        self.wrong(TerminalField::Branch)
    }

    fn wrong_writeoff(&self) -> bool {
        self.wrong(TerminalField::WriteoffType)
    }

    /// Whether the refusal takes the focus itself, for want of a field to correct.
    fn refusal_focused(&self) -> bool {
        matches!(self.refused, Some((_, None)))
    }

    /// Whether the name takes the focus: it is wrong, or the terminal is new.
    fn starts_at_name(&self) -> bool {
        self.wrong_name() || self.row_version.is_none() && self.refused.is_none()
    }
}

/// A terminal of the pasted file that may be added.
pub struct BroughtTerminal {
    /// Its place in the file.
    pub place: usize,
    /// What its box says to who does not see the table.
    pub label: String,
    /// What its list of branches says to who does not see the table.
    pub branch_label: String,
    /// The login of its account.
    pub login: String,
    /// The branch the file names, by Koha's code.
    pub institution: String,
    /// How its responses end.
    pub ending: &'static str,
    /// How their text becomes bytes.
    pub encoding: &'static str,
    /// Whether what is paid in excess stays as credit.
    pub keeps_excess: bool,
    /// The way of paying that forgives, or nothing.
    pub writeoff_type: String,
    /// The branches to choose from.
    pub branches: Vec<TerminalChoice>,
    /// Why it could not connect yet.
    pub warning: Option<String>,
    /// The names of what else the file asks for, which Elzevir does not have.
    pub unused: String,
    /// Whether it is to be added.
    pub ticked: bool,
}

/// A terminal of the pasted file that cannot be added.
pub struct TerminalLeftOut {
    /// The login of its account.
    pub login: String,
    /// Why, and what to do.
    pub why: String,
}

/// What was read of the pasted file.
pub struct TerminalPreview {
    /// How many terminals it has, in words.
    pub summary: String,
    /// Those that may be added.
    pub new: Vec<BroughtTerminal>,
    /// The others.
    pub out: Vec<TerminalLeftOut>,
}

/// `GET` and `POST /equipe/admin/autoatendimento/importar`.
#[derive(Template)]
#[template(path = "staff_terminals_import.html")]
pub struct TerminalImportPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why nothing was read or added.
    pub refused: Option<String>,
    /// What was read.
    pub preview: Option<TerminalPreview>,
}
