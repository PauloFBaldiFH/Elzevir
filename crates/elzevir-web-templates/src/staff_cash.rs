// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash registers: the day at one, the count, and the list the library keeps
//! (docs/specs/circulation/cash-register.md, items 35 to 39).

use askama::Template;

use crate::{BarBranch, I18n, Notice};

/// The registers offered beside a payment, a void, or a refund (item 35).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CashChoice {
    /// The registers of the desk; none while the module is off or the branch has none.
    pub registers: Vec<CashOption>,
    /// Whether none of them is chosen, so the person has to choose.
    pub unchosen: bool,
}

/// One register to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashOption {
    /// Its id.
    pub id: i64,
    /// Its name, and whether it is open.
    pub name: String,
    /// Whether it is the one offered first.
    pub selected: bool,
}

/// A register in the list of the desk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// Whether it is the default of the branch.
    pub is_default: bool,
    /// Open since when and by whom, or shut.
    pub state: String,
    /// How many counts wait for a reason, and the page of the first one.
    pub waiting: Option<(String, String)>,
}

/// The registers of a branch.
#[derive(Template)]
#[template(path = "staff_cash.html")]
pub struct CashPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// How many registers there are.
    pub total: String,
    /// The registers in use.
    pub rows: Vec<CashRow>,
    /// Whether the account may add one.
    pub keeps: bool,
}

/// Something said of a register or of a session: its name and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashFact {
    /// What it is.
    pub label: String,
    /// What it says.
    pub value: String,
}

/// Money put in or taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashMovementRow {
    /// When.
    pub when: String,
    /// In or out.
    pub way: String,
    /// How much.
    pub amount: String,
    /// Why.
    pub reason: String,
    /// Who.
    pub who: String,
}

/// What was typed in a form that came back refused, or what it starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CashTyped {
    /// The change in the drawer, when opening.
    pub float: String,
    /// The amount of a movement.
    pub amount: String,
    /// Whether the movement takes money out.
    pub out: bool,
    /// Why, of a movement or of a difference.
    pub reason: String,
    /// The money counted.
    pub counted: String,
}

/// The day at one register.
#[derive(Template)]
#[template(path = "staff_cash_register.html")]
pub struct CashRegisterPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The name of this sending of a movement.
    pub send: String,
    /// The address of the page.
    pub url: String,
    /// The register's name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The page of a count that waits for a reason.
    pub waiting_url: Option<String>,
    /// Whether it may be opened: an archived one may not.
    pub opens: bool,
    /// The session that takes money: its number. `None` while the register is shut.
    pub session: Option<i64>,
    /// What is said of the session.
    pub facts: Vec<CashFact>,
    /// The money put in and taken out.
    pub movements: Vec<CashMovementRow>,
    /// What the fields start with.
    pub typed: CashTyped,
    /// Whether a form came back refused, so leaving it asks first.
    pub warns: bool,
}

/// What came in and went out by one method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashTakingsRow {
    /// The method.
    pub method: String,
    /// Whether it went into the drawer.
    pub in_drawer: String,
    /// What was received.
    pub received: String,
    /// What was given back.
    pub given_back: String,
}

/// What came in and went out for one kind of charge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashKindRow {
    /// What was charged.
    pub what: String,
    /// What was received.
    pub received: String,
    /// What was given back.
    pub given_back: String,
}

/// One count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashCountRow {
    /// When.
    pub when: String,
    /// How much.
    pub counted: String,
    /// Who.
    pub who: String,
}

/// One use of a register, from its opening to its closing.
#[derive(Template)]
#[template(path = "staff_cash_session.html")]
pub struct CashSessionPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The number and the register, in words.
    pub title: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// What is said of it.
    pub facts: Vec<CashFact>,
    /// What came in and went out; `None` while it takes money, so nobody copies it into the
    /// count (item 9).
    pub takings: Option<Vec<CashTakingsRow>>,
    /// The money put in and taken out.
    pub movements: Vec<CashMovementRow>,
    /// What came in and went out for each kind of charge.
    pub kinds: Vec<CashKindRow>,
    /// The counts.
    pub counts: Vec<CashCountRow>,
    /// How many counts this page shows, for the forms; `None` when nothing is asked.
    pub asks: Option<usize>,
    /// What the fields start with.
    pub typed: CashTyped,
    /// Whether a form came back refused, so leaving it asks first.
    pub warns: bool,
    /// The page of the register.
    pub register_url: String,
}

/// A register in the list the library keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashKeptRow {
    /// The list of its uses, for who works at the registers.
    pub uses: Option<String>,
    /// Its id.
    pub id: i64,
    /// The version read.
    pub row_version: i64,
    /// Its name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// The change it usually starts with.
    pub float: String,
    /// Whether it is the default of the branch.
    pub is_default: bool,
    /// Whether it is archived.
    pub archived: bool,
    /// What was typed over it and not saved: name, description and change.
    pub typed: Option<(String, String, String)>,
}

/// The list the library keeps, a branch at a time.
#[derive(Template)]
#[template(path = "staff_cash_registers.html")]
pub struct CashRegistersPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// The branch shown.
    pub branch: i64,
    /// How many registers there are.
    pub total: String,
    /// The registers, with the archived ones.
    pub rows: Vec<CashKeptRow>,
    /// What the form of a new one starts with: name, description and change.
    pub typed: (String, String, String),
    /// Whether that form came back refused.
    pub warns: bool,
}

/// The summary of a use of a register, to print (item 40).
#[derive(Template)]
#[template(path = "staff_cash_summary.html")]
pub struct CashSummaryPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page of the use.
    pub back: String,
    /// The number and the register, in words.
    pub title: String,
    /// The branch of the register.
    pub branch: String,
    /// What is said of it.
    pub facts: Vec<CashFact>,
    /// What came in and went out by each method.
    pub takings: Vec<CashTakingsRow>,
    /// What came in and went out for each kind of charge.
    pub kinds: Vec<CashKindRow>,
    /// The money put in and taken out.
    pub movements: Vec<CashMovementRow>,
    /// The counts.
    pub counts: Vec<CashCountRow>,
}

/// One use in the list of a register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashUseRow {
    /// Its page.
    pub href: String,
    /// Its number.
    pub number: i64,
    /// When it was opened, and by whom.
    pub opened: String,
    /// Where it is.
    pub state: String,
    /// The last count.
    pub counted: Option<String>,
    /// The last count less what was expected.
    pub difference: Option<String>,
}

/// The uses of a register, the latest first (item 41).
#[derive(Template)]
#[template(path = "staff_cash_uses.html")]
pub struct CashUsesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The register's name.
    pub register: String,
    /// Its page.
    pub register_url: String,
    /// How many uses there are.
    pub total: String,
    /// Those of this page.
    pub rows: Vec<CashUseRow>,
    /// The page of later uses.
    pub previous: Option<String>,
    /// The page of earlier uses.
    pub next: Option<String>,
}
