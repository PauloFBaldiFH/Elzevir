// SPDX-License-Identifier: GPL-3.0-or-later
//! Where each saved report of a Koha goes: a ready report of Elzevir, a report to assemble,
//! or no source (docs/specs/migration/koha-left-behind.md, "Where each saved report goes").
//! The text is read only for the tables and columns it names. It is never converted, run,
//! or kept.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Most bytes of a text that are read; Koha's own reports have hundreds or thousands.
const MAX_TEXT: usize = 65_536;

/// Where a saved report goes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Destination {
    /// A ready report answers the same question ([`crate::reports::ready`]), by its name.
    Ready(String),
    /// Someone assembles it, from these entities of the report model.
    Assemble {
        /// The entities, by name, in the order of the text.
        entities: Vec<String>,
        /// The tables it reads that no entity stands for.
        without: Vec<String>,
    },
    /// Elzevir has nothing to answer it with.
    NoSource(NoSource),
}

/// Why a saved report has no source.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NoSource {
    /// It reads the MARC record, which Elzevir does not keep.
    MarcRecord,
    /// It lists who signed in to the OPAC, which Elzevir gives only as a count.
    SignIns,
    /// It reads only these tables, and no entity stands for them.
    Tables(Vec<String>),
    /// No table could be read in its text.
    Unread,
}

/// What stands in Elzevir for a table of Koha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Entities of the report model.
    Entities(&'static [&'static str]),
    /// The movements, the sign-ins, and the payments of Koha's statistics.
    Statistics,
    /// The MARC record.
    Marc,
    /// A list that gives a code its name: in Elzevir the field has the name already.
    Names,
}

/// What stands for `table`; `None` when nothing does.
fn source(table: &str) -> Option<Source> {
    Some(match table {
        "biblio" => Source::Entities(&["work"]),
        "biblioitems" => Source::Entities(&["instance"]),
        "items" => Source::Entities(&["item"]),
        "auth_header" => Source::Entities(&["agent", "subject"]),
        "branches" => Source::Entities(&["branch"]),
        "categories" => Source::Entities(&["patron_category"]),
        "borrowers" => Source::Entities(&["patron"]),
        "borrower_attributes" | "borrower_attribute_types" => {
            Source::Entities(&["patron_field_value"])
        }
        "issues" | "old_issues" => Source::Entities(&["loan"]),
        "reserves" | "old_reserves" => Source::Entities(&["hold"]),
        "accountlines" | "account_offsets" => Source::Entities(&["account_line"]),
        "branchtransfers" => Source::Entities(&["transfer"]),
        "message_queue" => Source::Entities(&["notice"]),
        "subscription" | "subscriptionhistory" => Source::Entities(&["subscription"]),
        "serial" | "serialitems" => Source::Entities(&["serial_issue"]),
        "aqbooksellers" => Source::Entities(&["vendor"]),
        "aqbasket" | "aqbasketgroups" => Source::Entities(&["basket"]),
        "aqorders" | "aqorders_items" => Source::Entities(&["order_line"]),
        "aqinvoices" => Source::Entities(&["invoice"]),
        "aqbudgets" => Source::Entities(&["fund"]),
        "aqbudgetperiods" => Source::Entities(&["budget"]),
        "suggestions" => Source::Entities(&["suggestion"]),
        "statistics" => Source::Statistics,
        "biblio_metadata" => Source::Marc,
        "account_credit_types"
        | "account_debit_types"
        | "authorised_value_categories"
        | "authorised_values"
        | "class_sources"
        | "itemtypes"
        | "localization"
        | "subscription_frequencies"
        | "subscription_numberpatterns" => Source::Names,
        _ => return None,
    })
}

/// The kinds of a row of `statistics` that are a movement of an Item.
const MOVEMENTS: [&str; 5] = ["issue", "localuse", "onsite_checkout", "renew", "return"];
/// Those that are a line of a patron's account.
const PAYMENTS: [&str; 2] = ["payment", "writeoff"];

/// Where the report with this text goes.
pub(super) fn destination(sql: &str) -> Destination {
    let outline = Outline::read(sql);
    if let Some(ready) = outline.ready() {
        return Destination::Ready(ready.to_owned());
    }
    outline.sources()
}

/// A piece of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A word of the language or a name, in lower case.
    Word(String),
    /// A name between backticks, in lower case.
    Name(String),
    /// A text between quotes, in lower case.
    Text(String),
    /// Any other sign; `?` for a question of Koha (`<<...>>`), and for a number `0` when it
    /// is zero and `1` when it is not.
    Sign(char),
}

impl Token {
    /// The name a table or a column could have.
    fn name(&self) -> Option<&str> {
        match self {
            Self::Word(name) | Self::Name(name) => Some(name),
            Self::Text(_) | Self::Sign(_) => None,
        }
    }

    fn is(&self, word: &str) -> bool {
        matches!(self, Self::Word(found) if found == word)
    }
}

/// Splits a statement, leaving out comments and spaces.
fn tokens(sql: &str) -> Vec<Token> {
    let mut found = Vec::new();
    let mut rest = sql;
    while let Some(first) = rest.chars().next() {
        let after = rest.get(first.len_utf8()..).unwrap_or_default();
        if first.is_whitespace() {
            rest = after;
        } else if first == '#' || rest.starts_with("-- ") || rest.starts_with("--\n") {
            rest = past(rest, "\n");
        } else if rest.starts_with("/*") {
            rest = past(rest, "*/");
        } else if rest.starts_with("<<") {
            found.push(Token::Sign('?'));
            rest = past(rest, ">>");
        } else if matches!(first, '\'' | '"' | '`') {
            let (text, left) = quoted(after, first);
            found.push(if first == '`' {
                Token::Name(text)
            } else {
                Token::Text(text)
            });
            rest = left;
        } else if first.is_alphanumeric() || first == '_' {
            let end = rest
                .find(|letter: char| !letter.is_alphanumeric() && letter != '_')
                .unwrap_or(rest.len());
            let (word, left) = rest.split_at(end);
            found.push(if first.is_ascii_digit() {
                Token::Sign(if word == "0" { '0' } else { '1' })
            } else {
                Token::Word(word.to_lowercase())
            });
            rest = left;
        } else {
            found.push(Token::Sign(first));
            rest = after;
        }
    }
    found
}

/// What comes after the first `end`, or nothing.
fn past<'a>(text: &'a str, end: &str) -> &'a str {
    text.split_once(end).map_or("", |(_, rest)| rest)
}

/// The text up to the closing `quote`, in lower case, and what comes after it.
fn quoted(text: &str, quote: char) -> (String, &str) {
    let mut found = String::new();
    let mut letters = text.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        if letter == '\\' && quote != '`' {
            letters.next();
        } else if letter == quote {
            if letters.peek().is_some_and(|(_, next)| *next == quote) {
                letters.next();
                continue;
            }
            return (found, text.get(at + quote.len_utf8()..).unwrap_or_default());
        } else {
            found.extend(letter.to_lowercase());
        }
    }
    (found, "")
}

/// The parts of a statement the destination depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clause {
    Select,
    From,
    Where,
    Group,
    Having,
    /// Order, limit, and whatever a union adds.
    Rest,
}

/// Words of a condition that are not columns.
const LANGUAGE: [&str; 38] = [
    "and",
    "as",
    "asc",
    "between",
    "binary",
    "by",
    "case",
    "cast",
    "char",
    "collate",
    "current_date",
    "current_timestamp",
    "date",
    "day",
    "desc",
    "distinct",
    "div",
    "else",
    "end",
    "escape",
    "false",
    "hour",
    "in",
    "interval",
    "is",
    "like",
    "minute",
    "month",
    "not",
    "null",
    "or",
    "regexp",
    "rlike",
    "then",
    "true",
    "week",
    "when",
    "year",
];
/// What gives the present day.
const TODAY: [&str; 6] = [
    "curdate",
    "current_date",
    "current_timestamp",
    "now",
    "sysdate",
    "unix_timestamp",
];

/// The tables of the ready reports, by what they are about.
const CATALOG: [&str; 2] = ["biblio", "biblioitems"];
const ITEMS: [&str; 5] = ["biblio", "biblioitems", "branches", "issues", "items"];
const LOANS: [&str; 10] = [
    "biblio",
    "biblioitems",
    "borrower_attribute_types",
    "borrower_attributes",
    "borrowers",
    "branches",
    "categories",
    "issues",
    "items",
    "old_issues",
];
const PATRONS: [&str; 3] = ["borrowers", "branches", "categories"];
const DEBTS: [&str; 4] = ["accountlines", "borrowers", "branches", "categories"];
const HOLDS: [&str; 7] = [
    "action_logs",
    "biblio",
    "biblioitems",
    "borrowers",
    "branches",
    "items",
    "reserves",
];
const MOVED: [&str; 6] = [
    "biblio",
    "biblioitems",
    "borrowers",
    "branches",
    "items",
    "statistics",
];

/// What the signs of a condition say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Hint {
    /// It depends on the present day.
    Today,
    /// It asks for what comes before something (`<`).
    Before,
    /// It asks for what comes after something (`>`).
    After,
    /// It asks for what is different from something (`!=`).
    Other,
    /// It asks for a missing value (`is null`).
    Missing,
    /// It leaves out the missing values (`is not null`).
    Present,
    /// It compares with zero, by an equal sign.
    Zero,
    /// The statement was too long to be read whole.
    Cut,
}

/// What a statement reads and asks, as far as its words tell.
#[derive(Debug, Default)]
struct Outline {
    /// The tables, in the order they are named.
    tables: Vec<String>,
    /// The first table of the statement itself, which its rows are of.
    subject: Option<String>,
    /// The columns shown.
    shown: BTreeSet<String>,
    /// The columns of the conditions, those of its joins left out.
    asked: BTreeSet<String>,
    /// The first column its rows are grouped by.
    grouped: Option<String>,
    /// The texts it compares with.
    texts: BTreeSet<String>,
    /// What else it says.
    says: BTreeSet<Hint>,
}

impl Outline {
    fn read(sql: &str) -> Self {
        let mut end = sql.len().min(MAX_TEXT);
        while !sql.is_char_boundary(end) {
            end -= 1;
        }
        let tokens = tokens(sql.get(..end).unwrap_or_default());
        let mut outline = Self::default();
        outline.note(Hint::Cut, end < sql.len());
        // Each open parenthesis, and whether a query is inside it.
        let mut open: Vec<bool> = Vec::new();
        let mut clause = Clause::Rest;
        for (at, token) in tokens.iter().enumerate() {
            let next = tokens.get(at + 1);
            match token {
                Token::Sign('(') => open.push(next.is_some_and(|next| next.is("select"))),
                Token::Sign(')') => {
                    open.pop();
                }
                _ => {}
            }
            let before = at.checked_sub(1).and_then(|at| tokens.get(at));
            let query = open.last().copied().unwrap_or(true);
            if token.is("join") || (token.is("from") && query) {
                let named = tables(tokens.get(at + 1..).unwrap_or_default());
                if open.is_empty() && outline.subject.is_none() && token.is("from") {
                    outline.subject = Some(named.first().cloned().unwrap_or_default());
                }
                outline.tables.extend(named);
            }
            if open.is_empty()
                && let Some(next) = clause_of(token, outline.subject.is_none())
            {
                clause = next;
                continue;
            }
            outline.take(token, (before, next), clause);
        }
        let mut seen = BTreeSet::new();
        outline.tables.retain(|table| seen.insert(table.clone()));
        outline
    }

    /// Notes what a token says in the clause it is in.
    fn take(
        &mut self,
        token: &Token,
        (before, next): (Option<&Token>, Option<&Token>),
        clause: Clause,
    ) {
        if let Token::Text(text) = token {
            self.texts.insert(text.clone());
        }
        let asking = clause == Clause::Where;
        if asking {
            let null = token.is("null");
            let not = before.is_some_and(|before| before.is("not"));
            let equal = before == Some(&Token::Sign('='));
            self.note(Hint::Before, *token == Token::Sign('<'));
            self.note(Hint::After, *token == Token::Sign('>'));
            self.note(Hint::Other, *token == Token::Sign('!'));
            self.note(Hint::Present, null && not);
            self.note(Hint::Missing, null && !not);
            self.note(Hint::Zero, equal && *token == Token::Sign('0'));
        }
        let Some(name) = token.name() else { return };
        let word = matches!(token, Token::Word(_));
        self.note(Hint::Today, asking && word && TODAY.contains(&name));
        let called = matches!(next, Some(Token::Sign('(' | '.')));
        if called || (word && LANGUAGE.contains(&name)) {
            return;
        }
        match clause {
            Clause::Select => {
                self.shown.insert(name.to_owned());
            }
            Clause::Where => {
                self.asked.insert(name.to_owned());
            }
            Clause::Group if self.grouped.is_none() => self.grouped = Some(name.to_owned()),
            Clause::From | Clause::Group | Clause::Having | Clause::Rest => {}
        }
    }

    fn note(&mut self, hint: Hint, found: bool) {
        if found {
            self.says.insert(hint);
        }
    }

    fn says(&self, hint: Hint) -> bool {
        self.says.contains(&hint)
    }

    fn reads(&self, table: &str) -> bool {
        self.tables.iter().any(|read| read == table)
    }

    /// Whether the conditions are on these columns and no other.
    fn asks(&self, columns: &[&str]) -> bool {
        self.asked.len() == columns.len()
            && columns.iter().all(|column| self.asked.contains(*column))
    }

    /// Whether it reads these tables and no other, besides those that name a code and the
    /// MARC record Koha takes a part of the description from.
    fn within(&self, tables: &[&str]) -> bool {
        self.tables.iter().all(|table| {
            tables.contains(&table.as_str())
                || matches!(source(table), Some(Source::Names | Source::Marc))
        })
    }

    /// The ready report that answers the same question. Any condition beyond those of the
    /// ready report, and any table it does not stand for, makes it a report to assemble.
    fn ready(&self) -> Option<&'static str> {
        if self.says(Hint::Cut) {
            return None;
        }
        let grouped = self.grouped.as_deref();
        match self.subject.as_deref()? {
            "biblio" | "biblioitems" if self.within(&CATALOG) => self.catalog(grouped),
            "biblio" | "biblioitems" if self.within(&ITEMS) => {
                (grouped.is_none() && self.on_the_shelf()).then_some("items-on-the-shelf")
            }
            "items" if self.within(&ITEMS) => self.items(grouped),
            "issues" | "old_issues" if self.within(&LOANS) => self.loans(grouped),
            "borrowers" if self.within(&PATRONS) => {
                (grouped.is_none() && self.asked.is_empty()).then_some("patrons-by-enrolment")
            }
            "biblio" | "biblioitems" | "borrowers" if self.within(&LOANS) => self.ranked(grouped),
            "borrowers" | "accountlines" if self.within(&DEBTS) => self.debts(grouped),
            "reserves" => {
                let from_opac = self.reads("action_logs") && self.texts.contains("opac");
                (grouped.is_none() && from_opac && self.within(&HOLDS))
                    .then_some("holds-from-patrons")
            }
            "statistics" => {
                let renewals = self.kinds() == ["renew"] && self.asks(&["type"]);
                (grouped.is_none() && renewals && self.within(&MOVED)).then_some("latest-renewals")
            }
            _ => None,
        }
    }

    /// Works and Instances.
    fn catalog(&self, grouped: Option<&str>) -> Option<&'static str> {
        match grouped {
            Some("author") if self.nothing_but("author") => Some("authors"),
            Some("publishercode") if self.nothing_but("publishercode") => Some("publishers"),
            None if self.asks(&["biblionumber"]) => Some("works-by-number"),
            None if self.asks(&["copyrightdate"]) || self.asks(&["publicationyear"]) => {
                Some("publication-years")
            }
            _ => None,
        }
    }

    /// Whether the conditions, if any, only leave out the rows without `column`.
    fn nothing_but(&self, column: &str) -> bool {
        self.asked.is_empty() || (self.asks(&[column]) && !self.says(Hint::Missing))
    }

    fn on_the_shelf(&self) -> bool {
        self.asks(&["itemcallnumber"]) && !self.says(Hint::Missing) && !self.says(Hint::Present)
    }

    /// Items, one line each.
    fn items(&self, grouped: Option<&str>) -> Option<&'static str> {
        const IN_FULL: [&str; 3] = ["itemnotes_nonpublic", "renewals", "replacementprice"];
        if grouped.is_some() {
            return None;
        }
        if self.asked.is_empty() {
            let full = IN_FULL.iter().any(|column| self.shown.contains(*column));
            return Some(if full { "items-in-full" } else { "items" });
        }
        if self.asks(&["withdrawn"]) && (self.says(Hint::Other) || !self.says(Hint::Zero)) {
            return Some("withdrawn-items");
        }
        if self.asks(&["barcode"]) && self.says(Hint::Missing) && !self.says(Hint::Present) {
            return Some("items-without-barcode");
        }
        if self.asks(&["datelastseen"]) && self.says(Hint::Before) {
            return Some("items-not-seen");
        }
        self.on_the_shelf().then_some("items-on-the-shelf")
    }

    /// Loans, open and returned.
    fn loans(&self, grouped: Option<&str>) -> Option<&'static str> {
        let (open, closed) = (self.reads("issues"), self.reads("old_issues"));
        if open && closed {
            return (grouped.is_none() && self.asked.is_empty()).then_some("loan-history");
        }
        if grouped.is_some() {
            return self.ranked(grouped);
        }
        if closed {
            return self.asked.is_empty().then_some("returned-loans");
        }
        if self.asked.is_empty() {
            return Some(if self.reads("borrower_attributes") {
                "open-loans-with-field"
            } else {
                "open-loans"
            });
        }
        if !self.says(Hint::Today) {
            return None;
        }
        let due = self.asks(&["date_due"]) || self.asks(&["date_due", "returndate"]);
        match (self.says(Hint::Before), self.says(Hint::After)) {
            (true, false) if due => Some("overdue-loans"),
            (false, false) if due => Some("due-today"),
            (false, false) if self.asks(&["issuedate"]) => Some("lent-today"),
            (false, false) if self.asks(&["issuedate", "itype"]) => Some("lent-today-by-material"),
            _ => None,
        }
    }

    /// Loans counted by what they are of.
    fn ranked(&self, grouped: Option<&str>) -> Option<&'static str> {
        let closed = self.reads("old_issues");
        if closed && self.reads("issues") {
            return None;
        }
        match grouped? {
            "issuedate" if closed && self.asks(&["issuedate"]) => Some("checkouts-by-day"),
            _ if !self.asked.is_empty() => None,
            "borrowernumber" if closed => Some("patrons-by-loans"),
            "biblionumber" | "title" if closed => Some("titles-by-loans"),
            "biblionumber" | "title" if self.shown.contains("author") => {
                Some("titles-on-loan-with-author")
            }
            "biblionumber" | "title" => Some("titles-on-loan"),
            _ => None,
        }
    }

    fn debts(&self, grouped: Option<&str>) -> Option<&'static str> {
        let owed = self.asked.is_empty() || self.asks(&["amountoutstanding"]);
        (grouped == Some("borrowernumber") && owed).then_some("patrons-who-owe")
    }

    /// The kinds of statistics it names, in alphabetical order.
    fn kinds(&self) -> Vec<&str> {
        let known =
            |text: &&str| *text == "login" || MOVEMENTS.contains(text) || PAYMENTS.contains(text);
        self.texts
            .iter()
            .map(String::as_str)
            .filter(known)
            .collect()
    }

    /// The entities it would be assembled from, or why there is none.
    fn sources(&self) -> Destination {
        let mut entities: Vec<String> = Vec::new();
        let mut without: Vec<String> = Vec::new();
        let (mut marc, mut sign_ins) = (false, false);
        let mut take = |names: &[&str]| {
            for name in names {
                if !entities.iter().any(|entity| entity == name) {
                    entities.push((*name).to_owned());
                }
            }
        };
        let kinds = self.kinds();
        for table in &self.tables {
            match source(table) {
                Some(Source::Entities(names)) => take(names),
                Some(Source::Statistics) if kinds == ["login"] => sign_ins = true,
                Some(Source::Statistics) => {
                    let pays = kinds.iter().any(|kind| PAYMENTS.contains(kind));
                    let moves = kinds.iter().any(|kind| MOVEMENTS.contains(kind));
                    if moves || !pays {
                        take(&["movement"]);
                    }
                    if pays {
                        take(&["account_line"]);
                    }
                }
                Some(Source::Marc) => marc = true,
                Some(Source::Names) => {}
                None => without.push(table.clone()),
            }
        }
        // A list of sign-ins has nothing to show without them, whatever it joins.
        if sign_ins {
            return Destination::NoSource(NoSource::SignIns);
        }
        if !entities.is_empty() {
            if marc {
                without.push("biblio_metadata".to_owned());
            }
            return Destination::Assemble { entities, without };
        }
        Destination::NoSource(if marc {
            NoSource::MarcRecord
        } else if without.is_empty() {
            NoSource::Unread
        } else {
            NoSource::Tables(without)
        })
    }
}

/// The clause a word opens. Before the first table, `from` opens the tables of the
/// statement; a second `select` is the other half of a union.
fn clause_of(token: &Token, first: bool) -> Option<Clause> {
    let Token::Word(word) = token else {
        return None;
    };
    Some(match word.as_str() {
        "select" if first => Clause::Select,
        "from" => Clause::From,
        "where" => Clause::Where,
        "group" => Clause::Group,
        "having" => Clause::Having,
        "select" | "order" | "limit" | "union" => Clause::Rest,
        _ => return None,
    })
}

/// The tables named after `from` or `join`: one, or several with commas.
fn tables(after: &[Token]) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = after.iter().peekable();
    loop {
        while rest.next_if(|token| **token == Token::Sign('(')).is_some() {}
        let Some(mut name) = rest
            .next_if(|token| !token.is("select"))
            .and_then(Token::name)
        else {
            return found;
        };
        // The database's name comes before the table's.
        if rest.next_if(|token| **token == Token::Sign('.')).is_some() {
            match rest.next().and_then(Token::name) {
                Some(table) => name = table,
                None => return found,
            }
        }
        found.push(name.to_owned());
        rest.next_if(|token| token.is("as"));
        rest.next_if(|token| token.name().is_some());
        if rest.next_if(|token| **token == Token::Sign(',')).is_none() {
            return found;
        }
    }
}

#[cfg(test)]
#[path = "saved_sql_tests.rs"]
mod tests;
