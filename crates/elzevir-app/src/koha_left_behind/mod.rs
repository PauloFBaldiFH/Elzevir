// SPDX-License-Identifier: GPL-3.0-or-later
//! What a Koha database holds that the switch does not bring, group by group, so that the
//! library knows before it leaves Koha (docs/specs/migration/koha-left-behind.md; task
//! W3-01). Only counts and the names of settings leave the dump: never a value of a
//! patron, a message, the SQL of a report or a password.

mod columns;
mod reader;
mod required;
mod saved_sql;
mod tables;

use std::io::BufRead;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::import::koha_sql::{self, DumpError};

pub use required::RequiredFields;
pub use saved_sql::{Destination, NoSource};
pub use tables::{Group, Topic};

/// What Elzevir has in the place of a Koha notice text (item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NoticeCounterpart {
    /// A notice whose text the library writes under Administration > Notices.
    Editable,
    /// A text Elzevir writes by itself.
    Written,
    /// No notice of this code.
    None,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LeftLine {
    /// A subject and how many the library has.
    Counted {
        /// The subject.
        topic: Topic,
        /// How many.
        count: u64,
    },
    /// A saved SQL report (`saved_sql`), without its SQL.
    Report {
        /// `report_name`.
        name: String,
        /// The day of `last_run`, when it ran at least once.
        last_run: Option<Date>,
        /// `id`, the number Koha shows; zero in a list recorded before it was read.
        #[serde(default)]
        number: u64,
        /// Where it goes; nothing in a list recorded before this was read.
        #[serde(default)]
        destination: Option<Destination>,
    },
    /// The texts of one notice (`letter`).
    Notice {
        /// `module`.
        module: String,
        /// `code`.
        code: String,
        /// How many texts it has, by branch, transport and language.
        texts: u64,
        /// What Elzevir has in its place.
        counterpart: NoticeCounterpart,
    },
    /// A list of authorised values.
    ValueList {
        /// `category`.
        category: String,
        /// How many values.
        values: u64,
    },
    /// An additional field.
    AdditionalField {
        /// `tablename`, the kind of record the field belongs to.
        table: String,
        /// `name`.
        name: String,
        /// How many records fill it.
        values: u64,
    },
    /// A cataloguing framework.
    Framework {
        /// `frameworkcode`, empty for the default one.
        code: String,
        /// `frameworktext`, empty for the default one.
        name: String,
        /// The fields and subfields it requires, as `245` and `245$a`.
        required: Vec<String>,
    },
    /// A plugin, by its class.
    Plugin {
        /// `plugin_class`.
        class: String,
    },
    /// Koha hid "claims returned", and Elzevir always offers it (return-claims.md, item 3).
    ReturnClaimsOn,
    /// A table Koha 26.05 does not create, with rows.
    OtherTable {
        /// The table's name.
        table: String,
        /// How many rows.
        rows: u64,
    },
    /// A column that stays in Koha of a table that comes (item 5b).
    Column {
        /// The table's name.
        table: String,
        /// The column's name.
        column: String,
        /// How many rows say something in it.
        rows: u64,
    },
}

impl LeftLine {
    /// The group the line is in.
    #[must_use]
    pub const fn group(&self) -> Group {
        match self {
            Self::Counted { topic, .. } => topic.group(),
            Self::Report { .. } => Group::SqlReports,
            Self::Notice { .. } => Group::Notices,
            Self::ValueList { .. } => Group::ValueLists,
            Self::AdditionalField { .. } => Group::AdditionalFields,
            Self::Framework { .. } => Group::Cataloguing,
            Self::Plugin { .. } => Group::Plugins,
            Self::ReturnClaimsOn => Group::WorksDifferently,
            Self::OtherTable { .. } => Group::OtherTables,
            Self::Column { .. } => Group::Columns,
        }
    }
}

/// Everything the switch leaves in Koha.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftBehind {
    /// The lines, by group and, inside each group, in a stable order.
    pub lines: Vec<LeftLine>,
}

impl LeftBehind {
    /// The lines of one group.
    pub fn group(&self, group: Group) -> impl Iterator<Item = &LeftLine> {
        self.lines.iter().filter(move |line| line.group() == group)
    }
}

/// Reads what the switch leaves behind from a whole Koha database dump. A table or a
/// column an older Koha lacks counts as empty (item 8).
///
/// # Errors
/// A located, value-free grammar or budget failure.
pub fn read_left_behind(input: impl BufRead) -> Result<LeftBehind, DumpError> {
    Ok(koha_sql::read(input, reader::LeftTables::default())?.into_report())
}

/// A saved report with its text, for the terminal of whoever has the dump. Never recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedReport {
    /// Its line in the list.
    pub line: LeftLine,
    /// `savedsql`, as Koha kept it.
    pub sql: String,
}

/// Reads the saved reports of a dump with their texts, in the order of the list.
///
/// # Errors
/// A located, value-free grammar or budget failure.
pub fn read_saved_reports(input: impl BufRead) -> Result<Vec<SavedReport>, DumpError> {
    Ok(koha_sql::read(input, reader::SavedTexts::default())?.into_reports())
}

#[cfg(test)]
mod tests;
