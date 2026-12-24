// SPDX-License-Identifier: GPL-3.0-or-later
//! A block report as its author wrote it, format version 2
//! (docs/specs/operations/reports.md, "Report definition"; ADR 0027, decision 3).
//!
//! [`open`] reads a definition of either format. It and [`Definition::read`] are the only ways
//! to a [`Checked`] definition, whose names are all declarations of the report model. The
//! compiler takes nothing else, so a name the author typed cannot reach a statement.

mod check;
mod offers;
#[cfg(test)]
mod tests;
mod version_1;

use std::num::NonZeroU32;

use elzevir_domain::catalog::Money;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

pub use check::{Answer, Asked, Checked, Choice, Flaw, MAX_QUESTIONS, Part, ReadError};
pub(super) use check::{is_question_name, is_title};
pub use version_1::{Named, OpenError, Unconverted, Words, convert, open, open_in};

use super::model::{DayPart, EntityId, Field, Kind, Many, Relation};

/// Characters of a definition, the size of one revision in the library.
pub const MAX_TEXT: usize = 8192;

/// The number of the format, which says nothing about what the report reads.
///
/// A definition with no `entity` is of version 1, whatever its number: there, the number
/// chose the source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Version2;

impl TryFrom<u8> for Version2 {
    type Error = &'static str;

    fn try_from(number: u8) -> Result<Self, Self::Error> {
        if number == 2 {
            Ok(Self)
        } else {
            Err("not a definition of format version 2")
        }
    }
}

impl From<Version2> for u8 {
    fn from(_: Version2) -> Self {
        2
    }
}

/// A report: what it shows of the rows of an entity that pass its filter.
///
/// `F` is how a field is named: a [`Path`] as written, or a [`Reach`] once checked. `M` is
/// the same for the links to many rows, found as a [`ReachMany`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// Without the bound, `default` would ask `F` and `M` to have a default of their own.
#[serde(
    deny_unknown_fields,
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub struct Definition<F = Path, M = Path> {
    /// The format.
    pub version: Version2,
    /// What one row is.
    pub entity: EntityId,
    /// What is asked each time the report runs, in the order it is asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// The rows themselves, or what they add up to.
    pub show: Show<F, M>,
    /// Which rows count. Absent for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter<F, M>>,
    /// The first lines of the result only. Absent for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<NonZeroU32>,
}

/// What one line of the result is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all = "snake_case",
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub enum Show<F = Path, M = Path> {
    /// One row of the entity.
    Rows(Rows<F, M>),
    /// The rows that are alike in the groups.
    Summary(Summary<F>),
}

/// The columns of each row, and how rows are sorted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub struct Rows<F = Path, M = Path> {
    /// What is shown, in order.
    pub columns: Vec<Shown<F, M>>,
    /// What rows are sorted by. Rows that tie, or all of them, follow the entity's key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<Order<F>>,
    /// The places, from 1, of the columns whose values are added up under the last line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub totals: Vec<usize>,
}

/// One column of the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    untagged,
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub enum Shown<F = Path, M = Path> {
    /// A field of the row, or of one it leads to.
    Field(Column<F>),
    /// What a list of the row comes to.
    List(ListColumn<F, M>),
}

/// A column over the rows a link leads to. It never multiplies the rows of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub struct ListColumn<F = Path, M = Path> {
    /// Which rows count.
    pub list: Related<F, M>,
    /// What is read of them. Its field is named from the entity the link leads to.
    pub read: Read<F>,
    /// Its heading, in the author's words. Absent for the names of the list and the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// What a column reads of the rows of a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Read<F = Path> {
    /// A measure of them.
    Measure(Measurement<F>),
    /// The values of a field in one text, in the order of the list, each once.
    Joined(F),
}

/// The groups rows fall into, and what is measured in each. Rows with no value in a group are
/// a group of their own, before the others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "F: Deserialize<'de>"))]
pub struct Summary<F = Path> {
    /// What the rows of a line have in common, shown first. Absent for one line with all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Column<F>>,
    /// A field whose every value is a column of its own, with the measures of the rows of the
    /// line that have it. The measures of the whole line stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<F>,
    /// What is measured, in order.
    pub measures: Vec<Measure<F>>,
    /// What lines are sorted by. Lines that tie, or all of them, follow the groups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<Rank<F>>,
    /// Which lines stay, by what they measure, shown or not. Absent for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<Keep<F>>,
    /// Whether a last line has what the measures come to over the lines shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub totals: bool,
    /// What is drawn of the lines, besides listing them. Absent for no chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<Chart>,
}

/// The chart of a summary, with one point for each of its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    /// How the lines are drawn.
    pub draw: Drawing,
    /// The place of the measure drawn among those of the summary, from 1.
    pub measure: usize,
    /// What tells one series from another. Absent for a single one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<Series>,
}

/// Where the series of a chart come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Series {
    /// The last group of the summary: one for each of its values.
    Group,
    /// The field across: one for each of its columns.
    Across,
}

/// How a chart draws the lines of a summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Drawing {
    /// A bar for each line, from zero.
    Bars,
    /// A point for each line, each joined to the next.
    Lines,
    /// The part of the whole each line is, of a measure shown as a percentage.
    Shares,
}

impl Drawing {
    /// Lines of the report it draws at most, few enough to be told apart.
    #[must_use]
    pub const fn most(self) -> u64 {
        match self {
            Self::Bars | Self::Shares => 40,
            Self::Lines => 200,
        }
    }
}

/// A filter of the lines of a summary: its tests are of measurements.
pub type Keep<F = Path> = Filter<Measurement<F>, NoList>;

/// The link to many rows of a line of a summary, which has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoList {}

/// One level of sorting of a summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rank<F = Path> {
    /// What lines are sorted by, one of those the summary shows.
    pub by: Ranked<F>,
    /// Largest or latest first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// What sorts the lines of a summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ranked<F = Path> {
    /// The value of a group.
    Group(F),
    /// A measure.
    Measure(Measurement<F>),
}

/// One measure of a summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measure<F = Path> {
    /// What it measures.
    pub of: Measurement<F>,
    /// Shown as a percentage of what it is over every row the report counts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share: bool,
    /// Its heading, in the author's words. Absent for the name of the measurement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A measurement over the rows of a line that have a value in one field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measurement<F = Path> {
    /// How many rows have a value.
    Count(F),
    /// How many different values there are.
    Distinct(F),
    /// The values added up. Absent when no row has one, as every measurement below.
    Sum(F),
    /// Their mean.
    Average(F),
    /// The smallest or earliest.
    Least(F),
    /// The largest or latest.
    Greatest(F),
}

/// A field as a definition names it: the relations that lead to it from the entity of the
/// report, then its name, with a dot between them (`instance.work.title`), and after a day the
/// name of a [`DayPart`] when that is what is read (`acquired_on.year`). A field to read
/// when this one has no value follows a bar (`call_number|instance.work.classification`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Path(pub String);

/// A field found in the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    /// The relations to follow, from the entity of the report.
    pub steps: Vec<&'static Relation>,
    /// The field of the entity they lead to.
    pub field: &'static Field,
    /// What is read of a day. Absent for the day itself, and for any other field.
    pub part: Option<DayPart>,
    /// What is read when this has no value: a field of the same type.
    pub fallback: Option<Box<Self>>,
}

impl Reach {
    /// The type of what is read here.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.part.map_or(self.field.kind, DayPart::kind)
    }

    /// Whether a row of the report can have no value here, nor in what is read instead.
    #[must_use]
    pub fn optional(&self) -> bool {
        (self.field.optional || self.steps.iter().any(|step| step.optional))
            && self.fallback.as_ref().is_none_or(|next| next.optional())
    }

    /// This field and each one read instead, in order.
    pub fn each(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |field| field.fallback.as_deref())
    }
}

/// A link to many rows found in the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachMany {
    /// The relations to follow first, from the entity of the filter.
    pub steps: Vec<&'static Relation>,
    /// The link to follow from there.
    pub many: &'static Many,
}

/// Something asked when the report runs. What kind of answer it takes comes from the fields
/// it is compared with, never from the author.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    /// How the filter refers to it.
    pub name: String,
    /// What the person who runs the report reads. Absent for the name of the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// One column of the result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column<F = Path> {
    /// What it shows.
    pub field: F,
    /// Its heading, in the author's words. Absent for the name of the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Which rows a report shows. Each part is either true or false for a row, never unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter<F = Path, M = Path> {
    /// Every part is true.
    All(Vec<Self>),
    /// At least one part is true.
    Any(Vec<Self>),
    /// The part is false.
    Not(Box<Self>),
    /// A test of one field.
    Where(Condition<F>),
    /// Of the rows a link leads to, at least one passes.
    Some(Related<F, M>),
    /// A test of what the rows a link leads to come to.
    Measured(Box<Measured<F, M>>),
}

/// A measure of the rows of a list, and what it must be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub struct Measured<F = Path, M = Path> {
    /// Which rows count.
    pub list: Related<F, M>,
    /// What is measured in them. Its field is named from the entity the link leads to.
    pub measure: Measurement<F>,
    /// What it must be.
    pub is: Test,
}

/// Rows of another entity, such as the contributions of a Work, and which of them count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "F: Deserialize<'de>, M: Deserialize<'de>")
)]
pub struct Related<F = Path, M = Path> {
    /// The link that leads to them, after any relations that lead to it.
    pub of: M,
    /// What one of those rows must be, all in the same row. Absent when any row will do.
    /// Its fields are named from the entity the link leads to.
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<Box<Filter<F, M>>>,
}

/// A field and what it must be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition<F = Path> {
    /// The field tested.
    pub field: F,
    /// What it must be.
    pub is: Test,
}

/// What a field must be. A row with no value fails every test but [`Test::Missing`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Test {
    /// This value.
    Equal(Operand),
    /// Another value.
    NotEqual(Operand),
    /// A smaller or earlier value.
    Less(Operand),
    /// This value, or a smaller or earlier one.
    AtMost(Operand),
    /// A larger or later value.
    More(Operand),
    /// This value, or a larger or later one.
    AtLeast(Operand),
    /// A text that begins with this one, whatever the accents and the case.
    StartsWith(Operand),
    /// A text with this one anywhere, read the same way.
    Contains(Operand),
    /// One of these.
    OneOf(Vec<Operand>),
    /// One of the answers to a question that takes several.
    OneOfAnswers(String),
    /// No value.
    Missing,
    /// Some value.
    Present,
    /// Yes, for a yes or no field.
    Yes,
    /// No, for a yes or no field.
    No,
}

/// What a field is compared with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operand {
    /// The one answer to the question of this name.
    Question(String),
    /// Text.
    Text(String),
    /// A whole number, or the number of a coded value.
    Number(i64),
    /// A calendar day.
    Day(Date),
    /// An amount in cents.
    Amount(Money),
    /// The day of the run, or so many days after it, or before it when negative.
    Today(i32),
    /// The first day of the month of the run, or of so many months after or before it.
    Month(i32),
    /// The first day of the year of the run, or of so many years after or before it.
    Year(i32),
}

/// One level of sorting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order<F = Path> {
    /// What rows are sorted by.
    pub by: By<F>,
    /// Largest or latest first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// What sorts the rows of a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum By<F = Path> {
    /// A field, shown as a column or not.
    Field(F),
    /// A column over a list, which has no name of its own.
    Column {
        /// Its place among the columns, from 1.
        column: usize,
    },
}
