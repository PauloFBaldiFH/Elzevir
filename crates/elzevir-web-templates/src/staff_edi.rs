// SPDX-License-Identifier: GPL-3.0-or-later
//! The connections with vendors and the messages that came from them
//! (docs/specs/acquisitions/edifact.md, items 25 to 48).

use askama::Template;

use crate::{BarBranch, FundGroup, I18n, Notice};

/// A link to the messages that stand in one way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiTab {
    /// Its address.
    pub href: String,
    /// How they stand.
    pub name: String,
    /// It is the one shown.
    pub here: bool,
}

/// A message on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiMessageRow {
    /// Its page.
    pub href: String,
    /// What it is, with the number of the document.
    pub name: String,
    /// What calls for attention in it.
    pub marks: Vec<String>,
    /// The vendor.
    pub vendor: String,
    /// How many lines it has.
    pub lines: u64,
    /// The day it came.
    pub received: String,
}

/// The messages of vendors (items 29 to 32).
#[derive(Template)]
#[template(path = "staff_edi_messages.html")]
pub struct EdiMessagesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// The messages of a file that were left out, each with its reason.
    pub left: Vec<String>,
    /// Whether the account receives files.
    pub receives: bool,
    /// The connections a MARC file may be of; empty when none brings quotes.
    pub senders: Vec<BarBranch>,
    /// Whether it keeps the connections.
    pub connects: bool,
    /// The ways a message stands.
    pub tabs: Vec<EdiTab>,
    /// How many stand so.
    pub total: String,
    /// The messages of the page.
    pub rows: Vec<EdiMessageRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// A line of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiLineRow {
    /// Its number.
    pub number: String,
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The numbers of the product.
    pub products: Vec<String>,
    /// The order line it is about.
    pub order_line: Option<String>,
    /// How many, each with what the number is.
    pub copies: Vec<String>,
    /// The price of one.
    pub price: String,
    /// What the vendor says of it.
    pub said: Vec<String>,
    /// What applying the message does with it.
    pub fates: Vec<String>,
    /// The way to what it is about.
    pub link: Option<EdiLink>,
    /// The box that picks it; none when there is nothing to pick.
    pub pick: Option<EdiPick>,
}

/// A way to another page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiLink {
    /// The page.
    pub href: String,
    /// What it is.
    pub name: String,
}

/// The box that picks a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdiPick {
    /// The place of the line in the message, from 0.
    pub at: usize,
    /// Whether it is picked.
    pub on: bool,
}

/// The form that applies a message (items 50, 58 and 69).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdiApply {
    /// What it asks the server for.
    pub act: &'static str,
    /// Its button.
    pub button: String,
    /// The funds to choose from, for the copies that have none; empty when none is asked.
    pub funds: Vec<FundGroup>,
    /// The branches, likewise.
    pub branches: Vec<BarBranch>,
    /// The circulation policies, likewise.
    pub policies: Vec<BarBranch>,
    /// The day the copies came, for an invoice.
    pub day: Option<String>,
    /// Today, the last day that can be said.
    pub today: String,
}

impl EdiApply {
    /// Whether something is asked for the copies that do not say it.
    const fn asks(&self) -> bool {
        !self.funds.is_empty() || !self.branches.is_empty() || !self.policies.is_empty()
    }
}

/// A message (items 33 to 36).
#[derive(Template)]
#[template(path = "staff_edi_message.html")]
pub struct EdiMessagePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What it is.
    pub heading: String,
    /// Its address.
    pub action: String,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// What does not add up.
    pub troubles: Vec<String>,
    /// What it says of itself.
    pub facts: Vec<(String, String)>,
    /// Its version.
    pub row_version: i64,
    /// Whether the account says what was done with it.
    pub acts: bool,
    /// What can be done with it, or was.
    pub hint: String,
    /// The form that applies it; none when it cannot be.
    pub apply: Option<EdiApply>,
    /// The way to what applying it made.
    pub made: Option<EdiLink>,
    /// Whether nobody did yet.
    pub waits: bool,
    /// The reason typed and refused.
    pub reason: String,
    /// What was typed comes back.
    pub warns: bool,
    /// How many lines it has.
    pub total: String,
    /// Its lines.
    pub lines: Vec<EdiLineRow>,
}

impl EdiMessagePage<'_> {
    /// Whether its lines have boxes.
    fn picks(&self) -> bool {
        self.lines.iter().any(|line| line.pick.is_some())
    }
}

/// A connection on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiConnectionRow {
    /// Its page.
    pub href: String,
    /// What the staff call it.
    pub description: String,
    /// The vendor.
    pub vendor: String,
    /// The vendor's code.
    pub code: String,
    /// What comes from it.
    pub comes: String,
    /// Whether it is on.
    pub on: bool,
}

/// The connections (item 25).
#[derive(Template)]
#[template(path = "staff_edi_connections.html")]
pub struct EdiConnectionsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was done.
    pub notice: Option<Notice>,
    /// Whether the account opens the messages.
    pub messages: bool,
    /// How many there are.
    pub total: String,
    /// The connections.
    pub rows: Vec<EdiConnectionRow>,
}

/// Something to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiChoice {
    /// As the form sends it.
    pub value: &'static str,
    /// As it is shown.
    pub name: String,
    /// It is chosen.
    pub selected: bool,
}

/// What only a connection that is kept has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiKept {
    /// Its version.
    pub row_version: i64,
    /// How many messages came from it, in words.
    pub messages: String,
    /// It has none, so it can be removed.
    pub removable: bool,
}

/// What a connection does with nobody at the page (items 78 to 89).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdiAlone {
    /// The name of its folder, as typed.
    pub folder: String,
    /// The page of the server of the vendor; none for a connection not kept yet.
    pub server: Option<String>,
    /// The files go by that server.
    pub by_server: bool,
    /// The page of the rules for its MARC files; none for a connection not kept yet.
    pub rules: Option<String>,
    /// The server has nowhere for folders.
    pub nowhere: bool,
    /// The kinds of message it applies.
    pub applies: Vec<EdiChoice>,
    /// The order of the basket of a quote is made too.
    pub orders: bool,
    /// In whose name; empty when it applies none.
    pub in_name_of: String,
    /// What could not be done at the last round.
    pub faults: Vec<String>,
}

/// A connection, or the form that adds one (items 25 to 27).
#[derive(Template)]
#[template(path = "staff_edi_connection.html")]
pub struct EdiConnectionPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// Its description, or what the page adds.
    pub heading: String,
    /// Its address.
    pub action: String,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// What only one that is kept has.
    pub kept: Option<EdiKept>,
    /// The description, as typed.
    pub description: String,
    /// The vendors.
    pub vendors: Vec<BarBranch>,
    /// The code, as typed.
    pub code: String,
    /// Who gives codes.
    pub given_by: Vec<EdiChoice>,
    /// The kinds of message.
    pub kinds: Vec<EdiChoice>,
    /// Whether it is on.
    pub on: bool,
    /// Whether the library's orders go by it.
    pub orders: Vec<EdiChoice>,
    /// What the number of an order is.
    pub numbers: Vec<EdiChoice>,
    /// What goes as the sequence of a copy.
    pub sequences: Vec<EdiChoice>,
    /// What goes as its sublocation.
    pub sublocations: Vec<EdiChoice>,
    /// Whether an order that answers a quote says so.
    pub marks_answers: bool,
    /// The funds that may pay the delivery of its invoices.
    pub funds: Vec<FundGroup>,
    /// What it does with nobody at the page.
    pub alone: EdiAlone,
    /// What was typed comes back.
    pub warns: bool,
}

/// An order made of a basket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiOrderRow {
    /// Where its file is.
    pub href: String,
    /// Its number, and when it was made.
    pub name: String,
    /// It is a test.
    pub test: bool,
    /// Whether it waits to go or when it went; empty when it goes by hand.
    pub goes: String,
}

/// The orders by EDIFACT on the page of a basket (items 39 to 47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiOrdersPart {
    /// Where one is made; none when it cannot be now.
    pub action: Option<String>,
    /// The orders made would go as a test.
    pub test: bool,
    /// The basket is open.
    pub open: bool,
    /// The basket, or the connection, changed since the last one.
    pub changed: bool,
    /// The ones made, the newest first.
    pub made: Vec<EdiOrderRow>,
}

impl EdiOrdersPart {
    /// Whether the last one is for somebody to download and send.
    pub(crate) fn by_hand(&self) -> bool {
        (self.made.first()).is_some_and(|order| order.goes.is_empty())
    }
}

/// The orders of a closed group of baskets (item 99).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiGroupOrders {
    /// Where they are made.
    pub action: String,
    /// They would go as a test.
    pub test: bool,
    /// A basket, or the connection, changed since its last one.
    pub changed: bool,
}

/// The server of a vendor (items 91 to 95).
#[derive(Template)]
#[template(path = "staff_edi_server.html")]
pub struct EdiServerPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// The page of its connection.
    pub connection: String,
    /// What the staff call the connection.
    pub description: String,
    /// Its address.
    pub action: String,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// The version of the connection.
    pub row_version: i64,
    /// The connection has one.
    pub kept: bool,
    /// How it is spoken to.
    pub kinds: Vec<EdiChoice>,
    /// The address, as typed.
    pub host: String,
    /// The port, as typed.
    pub port: String,
    /// The user, as typed.
    pub user: String,
    /// How the library says who it is.
    pub by: Vec<EdiChoice>,
    /// The password or the key is kept.
    pub has_secret: bool,
    /// The directory files are taken from.
    pub takes_from: String,
    /// The directory orders are put in.
    pub puts_in: String,
    /// The key a person confirmed; empty for none.
    pub host_key: String,
    /// The key that answered and nobody confirmed.
    pub new_key: Option<String>,
    /// What was typed comes back.
    pub warns: bool,
}

/// A rule for MARC files of orders, on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiRuleRow {
    /// The page with it in the form.
    pub href: String,
    /// It is the one in the form.
    pub here: bool,
    /// What the staff call it.
    pub description: String,
    /// The files it takes.
    pub takes: String,
    /// Its fund.
    pub fund: String,
    /// Where the name of the basket is.
    pub name: String,
    /// How titles are found.
    pub finds: String,
}

/// The rules for the MARC files of a connection (order-files.md, items 7 to 9).
#[derive(Template)]
#[template(path = "staff_edi_rules.html")]
pub struct EdiRulesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// The page of the connection.
    pub connection: String,
    /// What the staff call it.
    pub description: String,
    /// Its address.
    pub action: String,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// The connection brings no quotes, and so no such file.
    pub no_quotes: bool,
    /// The version of the connection.
    pub row_version: i64,
    /// How many there are.
    pub total: String,
    /// The rules, in the order they take a file.
    pub rows: Vec<EdiRuleRow>,
    /// The one in the form; none to add one.
    pub rule: Option<i64>,
    /// Its description, as typed.
    pub name: String,
    /// The field it looks at, as typed.
    pub field: String,
    /// The value, as typed.
    pub value: String,
    /// The funds to choose from.
    pub funds: Vec<FundGroup>,
    /// Where the name of the basket is, as typed.
    pub name_field: String,
    /// How titles are found.
    pub finds: Vec<EdiChoice>,
    /// What was typed comes back.
    pub warns: bool,
}

/// The code of a branch, or of the whole library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiCodeRow {
    /// The branch; empty for the whole library.
    pub id: String,
    /// Its name.
    pub branch: String,
    /// The code, as typed; empty for none.
    pub code: String,
    /// Who gives codes.
    pub given_by: Vec<EdiChoice>,
}

/// The codes of the library (item 28).
#[derive(Template)]
#[template(path = "staff_edi_codes.html")]
pub struct EdiCodesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// What the form had read.
    pub read: String,
    /// How many lines there are, in words.
    pub total: String,
    /// The whole library first, then each branch.
    pub rows: Vec<EdiCodeRow>,
    /// What was typed comes back.
    pub warns: bool,
}
