// SPDX-License-Identifier: GPL-3.0-or-later
//! Cleaning steps an operator can declare on a source column (ADR 0036,
//! step 5b; spec `import-recipe.md`, "Column diagnosis and declared
//! cleaning").
//!
//! The list is closed. A step rewrites a value it can read whole and leaves
//! every other value as it was, so the destination decides about it and
//! nothing is guessed.
use std::borrow::Cow;
use std::str::FromStr;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::{ColumnProblem, IGNORE, LINK, PENDING, PRESERVE, RecipeError, Source};
use crate::import::identifiers::Scheme;

/// One declared cleaning step.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Clean {
    /// Removes the separators of an identifier made of digits.
    Identifier,
    /// Writes a full date read in this order as `YYYY-MM-DD`.
    Date(DateOrder),
    /// Takes away the angle brackets that mark part of a text in CDS/ISIS.
    Brackets,
}

/// The order of a date's parts.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DateOrder {
    /// Day, month, year.
    Dmy,
    /// Month, day, year.
    Mdy,
    /// Year, month, day.
    Ymd,
}

/// How one value is written, before or after a step.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// Digits only, with an optional final `X`.
    Plain,
    /// Digits that [`Clean::Identifier`] would join.
    Separated,
    /// `YYYY-MM-DD`.
    Iso,
    /// A date only as day, month, year.
    DayFirst,
    /// A date only as month, day, year.
    MonthFirst,
    /// A date read both as day first and as month first.
    DayOrMonthFirst,
    /// A date as year, month, day in another spelling than [`Self::Iso`].
    YearFirst,
    /// None of the forms above.
    Other,
}

/// Destinations [`Clean::Identifier`] fits. An LCCN is not one: its hyphen
/// stands for zeros.
const JOINED: [&str; 9] = [
    "Instance.catalog.isbn",
    "Instance.catalog.issn",
    "Instance.catalog.ismn",
    "Instance.catalog.ean",
    "Instance.catalog.oclc",
    "Item.catalog.barcode",
    "Item.catalog.inventory_number",
    "cardnumber",
    "cpf",
];

/// Patron destinations that take a date.
const DATES: [&str; 2] = ["date_of_birth", "expires"];

impl Clean {
    /// Every step, in the order they are offered.
    pub const ALL: [Self; 5] = [
        Self::Identifier,
        Self::Date(DateOrder::Dmy),
        Self::Date(DateOrder::Mdy),
        Self::Date(DateOrder::Ymd),
        Self::Brackets,
    ];

    /// The value as the step writes it; unchanged when the step cannot read
    /// it whole.
    #[must_use]
    pub fn apply(self, value: &str) -> Cow<'_, str> {
        let written = match self {
            Self::Identifier => joined(value),
            Self::Date(order) => date(order, value).map(|date| date.to_string()),
            Self::Brackets => unbracketed(value),
        };
        match written {
            Some(written) if written != value => Cow::Owned(written),
            _ => Cow::Borrowed(value),
        }
    }

    /// Whether the step may be declared on a column that goes to `target`.
    #[must_use]
    pub fn fits(self, target: &str) -> bool {
        if matches!(
            target,
            PRESERVE | IGNORE | PENDING | LINK | super::patrons::BRANCH | super::patrons::CATEGORY
        ) {
            return true;
        }
        match self {
            Self::Identifier => JOINED.contains(&target),
            Self::Date(_) => DATES.contains(&target) || literal(target),
            Self::Brackets => literal(target),
        }
    }
}

/// Whether `target` is a property of the Work or the Instance kept as text.
fn literal(target: &str) -> bool {
    (target.starts_with("Work.") || target.starts_with("Instance."))
        && Scheme::named(target).is_none()
}

/// Whether values of `target` are told apart as identifiers.
pub(super) fn takes_identifier(target: &str) -> bool {
    JOINED.contains(&target) || Scheme::named(target).is_some()
}

/// Whether values of `target` are told apart as dates.
pub(super) fn takes_date(target: &str) -> bool {
    DATES.contains(&target)
}

/// The text without its angle brackets, or `None` when it has none or one of
/// them does not mark a text. Of `<100=CEM>`, the text shown and the one it is
/// ordered by, the first is kept. A value cut at each `>` keeps only the
/// bracket it begins with.
fn unbracketed(value: &str) -> Option<String> {
    let shown = |inside: &'_ str| {
        let text = inside.trim();
        let marks = !text.is_empty()
            && !text.contains(['<', '>', '"'])
            && !text.starts_with(['/', '!', '?'])
            && !text.ends_with('/');
        match text.split_once('=') {
            None => marks.then(|| inside.to_owned()),
            // An attribute of markup has a space before its name.
            Some((shown, order)) => (marks
                && !shown.is_empty()
                && !shown.contains(char::is_whitespace)
                && !order.trim().is_empty())
            .then(|| shown.to_owned()),
        }
    };
    if let Some(cut) = value.trim_start().strip_prefix('<')
        && !cut.contains('>')
    {
        return shown(cut);
    }
    let (mut text, rest) = value.split_once('<')?;
    let mut written = String::with_capacity(value.len());
    let mut rest = Some(rest);
    while let Some(marked) = rest {
        let (inside, after) = marked.split_once('>')?;
        if text.contains('>') {
            return None;
        }
        written.push_str(text);
        written.push_str(&shown(inside)?);
        (text, rest) = match after.split_once('<') {
            Some((before, next)) => (before, Some(next)),
            None => (after, None),
        };
    }
    if text.contains('>') {
        return None;
    }
    written.push_str(text);
    Some(written)
}

/// How many characters of the title `value` is read as come before the word it
/// is ordered by, when its one bracket opens it and holds one word: `<O> MITO`
/// gives 2. At most nine, as an indicator of MARC21 counts them.
pub(super) fn marked_start(value: &str) -> Option<u8> {
    let (inside, after) = value.strip_prefix('<')?.split_once('>')?;
    let title = after.trim_start();
    let word = !inside.contains(|c: char| c == '=' || c.is_whitespace());
    if !word || title.is_empty() || after.contains('<') || unbracketed(value).is_none() {
        return None;
    }
    let spaces = after.strip_suffix(title)?;
    u8::try_from(inside.chars().chain(spaces.chars()).count())
        .ok()
        .filter(|count| *count <= 9)
}

/// The digits of a value without its separators, or `None` when the value is
/// not digits, separators and an optional final `X`.
fn joined(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if !trimmed.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let joined: String = trimmed.chars().filter(|&c| !separator(c)).collect();
    let digits = joined.strip_suffix(['X', 'x']).unwrap_or(&joined);
    (digits.bytes().all(|b| b.is_ascii_digit())
        && trimmed.ends_with(|c: char| c.is_ascii_digit() || matches!(c, 'X' | 'x')))
    .then_some(joined)
}

const fn separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '-' | '.' | '\u{a0}' | '\u{202f}' | '\u{2010}'..='\u{2015}' | '\u{2212}'
    )
}

/// The full date `value` holds in `order`, or as `YYYY-MM-DD`.
fn date(order: DateOrder, value: &str) -> Option<Date> {
    let text = without_midnight(value.trim());
    iso(text).or_else(|| ordered(order, text))
}

/// The date without a midnight time written after it.
fn without_midnight(text: &str) -> &str {
    let Some((date, time)) = text.split_once([' ', 'T']) else {
        return text;
    };
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let midnight = matches!(clock, "00:00" | "00:00:00")
        && !fraction.is_empty()
        && fraction.bytes().all(|b| b == b'0');
    if midnight { date } else { text }
}

fn iso(text: &str) -> Option<Date> {
    let [year, month, day] = parts(text, '-')?;
    (year.len() == 4 && month.len() == 2 && day.len() == 2)
        .then(|| build(year, month, day))
        .flatten()
}

fn ordered(order: DateOrder, text: &str) -> Option<Date> {
    if order == DateOrder::Ymd && text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()) {
        return build(text.get(..4)?, text.get(4..6)?, text.get(6..)?);
    }
    let [first, second, third] = ['/', '-', '.']
        .into_iter()
        .find_map(|separator| parts(text, separator))?;
    match order {
        DateOrder::Dmy => build(third, second, first),
        DateOrder::Mdy => build(third, first, second),
        DateOrder::Ymd => build(first, second, third),
    }
}

/// Exactly three parts of digits between two of the same separator.
fn parts(text: &str, separator: char) -> Option<[&str; 3]> {
    let mut split = text.split(separator);
    let parts = [split.next()?, split.next()?, split.next()?];
    let digits = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (split.next().is_none() && parts.iter().all(digits)).then_some(parts)
}

fn build(year: &str, month: &str, day: &str) -> Option<Date> {
    if year.len() != 4 || month.len() > 2 || day.len() > 2 {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
}

/// How a value of an identifier column is written.
pub(super) fn identifier_form(value: &str) -> Form {
    match joined(value) {
        Some(joined) if joined == value.trim() => Form::Plain,
        Some(_) => Form::Separated,
        None => Form::Other,
    }
}

/// How a value of a date column is written.
pub(super) fn date_form(value: &str) -> Form {
    let text = value.trim();
    if iso(text).is_some() {
        return Form::Iso;
    }
    let reads = |order| date(order, text).is_some();
    if reads(DateOrder::Ymd) {
        return Form::YearFirst;
    }
    match (reads(DateOrder::Dmy), reads(DateOrder::Mdy)) {
        (true, true) => Form::DayOrMonthFirst,
        (true, false) => Form::DayFirst,
        (false, true) => Form::MonthFirst,
        (false, false) => Form::Other,
    }
}

/// A step as the CLI and Staff name it, `none` and `trim` included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// No step: takes `trim` and `clean` away.
    None,
    /// The column's `trim`.
    Trim,
    /// The column's `clean`.
    Clean(Clean),
}

impl Step {
    /// Every step, in the order they are offered.
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Trim,
        Self::Clean(Clean::Identifier),
        Self::Clean(Clean::Date(DateOrder::Dmy)),
        Self::Clean(Clean::Date(DateOrder::Mdy)),
        Self::Clean(Clean::Date(DateOrder::Ymd)),
        Self::Clean(Clean::Brackets),
    ];

    /// The step's name on the command line and in the Staff form.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Trim => "trim",
            Self::Clean(Clean::Identifier) => "identifier",
            Self::Clean(Clean::Date(DateOrder::Dmy)) => "date-dmy",
            Self::Clean(Clean::Date(DateOrder::Mdy)) => "date-mdy",
            Self::Clean(Clean::Date(DateOrder::Ymd)) => "date-ymd",
            Self::Clean(Clean::Brackets) => "brackets",
        }
    }

    /// The step a column declares.
    #[must_use]
    pub const fn of(column: &super::Column) -> Self {
        match column.clean {
            Some(clean) => Self::Clean(clean),
            None if column.trim => Self::Trim,
            None => Self::None,
        }
    }
}

impl FromStr for Step {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|step| step.name() == text)
            .ok_or_else(|| {
                let names: Vec<_> = Self::ALL.iter().map(|step| step.name()).collect();
                format!("a step is one of {}", names.join(", "))
            })
    }
}

/// The operator's choice of a step for one source column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    /// 1-based member.
    pub member: usize,
    /// 1-based column of that member.
    pub position: usize,
    /// What the column declares from now on.
    pub step: Step,
}

impl FromStr for Edit {
    type Err = String;

    /// Reads `member:column=step`.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let shape = || "a cleaning is MEMBER:COLUMN=STEP".to_owned();
        let (place, step) = text.split_once('=').ok_or_else(shape)?;
        let (member, position) = place.split_once(':').ok_or_else(shape)?;
        Ok(Self {
            member: member.parse().map_err(|_| shape())?,
            position: position.parse().map_err(|_| shape())?,
            step: step.parse()?,
        })
    }
}

impl Source {
    /// Declares a step on one column. The caller validates the recipe, which
    /// knows the column's destination.
    /// # Errors
    /// Refuses a column the source does not list.
    pub fn declare(&mut self, edit: Edit) -> Result<(), RecipeError> {
        let column = self.column_mut(edit.member, edit.position)?;
        match edit.step {
            Step::None => {
                column.trim = false;
                column.clean = None;
            }
            Step::Trim => {
                column.trim = true;
                column.clean = None;
            }
            Step::Clean(clean) => column.clean = Some(clean),
        }
        Ok(())
    }

    /// Says what separates the values in a cell of one column; `None` for a
    /// cell with one value. The caller validates the recipe.
    /// # Errors
    /// Refuses a column the source does not list.
    pub fn separate(
        &mut self,
        member: usize,
        position: usize,
        separator: Option<char>,
    ) -> Result<(), RecipeError> {
        self.column_mut(member, position)?.separator = separator;
        Ok(())
    }

    fn column_mut(
        &mut self,
        member: usize,
        position: usize,
    ) -> Result<&mut super::Column, RecipeError> {
        member
            .checked_sub(1)
            .and_then(|index| self.members.get_mut(index))
            .and_then(|member| {
                member
                    .columns
                    .iter_mut()
                    .find(|column| column.position == position)
            })
            .ok_or(RecipeError::Column {
                member,
                position,
                problem: ColumnProblem::Unknown,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identifier_loses_only_its_separators() {
        for (value, expected) in [
            ("978-85-359-0277-5", "9788535902775"),
            ("978.85.359.0277.5", "9788535902775"),
            ("978\u{2013}85 359\u{a0}0277 5", "9788535902775"),
            (" 1234-567X ", "1234567X"),
            ("123.456.789-09", "12345678909"),
            ("0012", "0012"),
        ] {
            assert_eq!(Clean::Identifier.apply(value), expected, "{value:?}");
        }
        for value in [
            "10.1234/abc",
            "(OCoLC)12345",
            "M-2306-7118-7",
            "12X-4",
            "-5",
            "5-",
            "",
            "s/n",
            "978-85 (broch.)",
        ] {
            assert_eq!(Clean::Identifier.apply(value), value, "{value:?}");
        }
    }

    #[test]
    fn a_date_is_read_whole_in_the_declared_order_or_left() {
        let read = |order, value| Clean::Date(order).apply(value).into_owned();
        for (order, value, expected) in [
            (DateOrder::Dmy, "3/4/1990", "1990-04-03"),
            (DateOrder::Mdy, "3/4/1990", "1990-03-04"),
            (DateOrder::Ymd, "1990.4.3", "1990-04-03"),
            (DateOrder::Ymd, "19900403", "1990-04-03"),
            (DateOrder::Dmy, "1990-04-03", "1990-04-03"),
            (DateOrder::Mdy, " 1990-04-03 00:00:00.000 ", "1990-04-03"),
            (DateOrder::Dmy, "31-12-1999T00:00", "1999-12-31"),
        ] {
            assert_eq!(read(order, value), expected, "{value:?}");
        }
        for (order, value) in [
            (DateOrder::Dmy, "31/02/1990"),
            (DateOrder::Dmy, "3/4/90"),
            (DateOrder::Dmy, "3/4-1990"),
            (DateOrder::Dmy, "3/4/1990 10:20"),
            (DateOrder::Dmy, "1990-04-03 00:00:00Z"),
            (DateOrder::Dmy, "03041990"),
            (DateOrder::Mdy, "31/12/1999"),
            (DateOrder::Ymd, "1990"),
            (DateOrder::Dmy, "1990-04-03 00:00:00."),
        ] {
            assert_eq!(read(order, value), value, "{value:?}");
        }
    }

    #[test]
    fn brackets_go_and_every_word_stays() {
        for (value, expected) in [
            ("<O> MITO DA CAVERNA", "O MITO DA CAVERNA"),
            ("Anais do <CENSO> de <1970>", "Anais do CENSO de 1970"),
            ("<100=CEM> ANOS", "100 ANOS"),
            ("<O> ANO DE <1984=MIL E TAL>?", "O ANO DE 1984?"),
            // The parts a column with `>` as its separator gives.
            ("<CENSO", "CENSO"),
            (" <HISTORIA DO BRASIL", "HISTORIA DO BRASIL"),
        ] {
            assert_eq!(Clean::Brackets.apply(value), expected, "{value:?}");
        }
        for value in [
            "MITO",
            "",
            "<",
            "<>",
            "< > MITO",
            "a < b",
            "a > b",
            "<A<B>> C",
            "<A> B>",
            "<A> <B",
            "<A=> C",
            "<=B> C",
            "<font size=3> C",
            "<br /> aviso",
            "<b>Aviso</b>: erro",
            "<record xmlns=\"x\">",
            "<?xml",
            "<!-- a -->",
        ] {
            assert_eq!(Clean::Brackets.apply(value), value, "{value:?}");
        }
    }

    #[test]
    fn a_bracket_that_opens_a_title_says_where_it_is_ordered() {
        for (value, count) in [
            ("<O> MITO", Some(2)),
            ("<UMA>  VIDA", Some(5)),
            ("<L'>HOMME", Some(2)),
            ("<As minas> de prata", None),
            ("<O>", None),
            ("O MITO", None),
            ("<O> MITO DA <CAVERNA>", None),
            ("Sobre <O> MITO", None),
            ("<100=CEM> ANOS", None),
        ] {
            assert_eq!(marked_start(value), count, "{value:?}");
        }
    }

    #[test]
    fn a_step_applied_twice_changes_nothing_more() {
        for clean in Clean::ALL {
            for value in ["3/4/1990", "19900403", "978-85-359-0277-5", "x", "<O> x"] {
                let once = clean.apply(value).into_owned();
                assert_eq!(clean.apply(&once), once, "{clean:?} {value:?}");
            }
        }
    }

    #[test]
    fn forms_say_what_a_step_could_read() {
        for (value, form) in [
            ("1990-04-03", Form::Iso),
            ("3/4/1990", Form::DayOrMonthFirst),
            ("31/12/1999", Form::DayFirst),
            ("12/31/1999", Form::MonthFirst),
            ("1990/12/31", Form::YearFirst),
            ("1990-04-03 00:00:00", Form::YearFirst),
            ("1990", Form::Other),
        ] {
            assert_eq!(date_form(value), form, "{value:?}");
        }
        assert_eq!(identifier_form(" 0012 "), Form::Plain);
        assert_eq!(identifier_form("00-12"), Form::Separated);
        assert_eq!(identifier_form("s/n"), Form::Other);
    }

    #[test]
    fn names_and_edits_read_back() {
        for step in Step::ALL {
            assert_eq!(step.name().parse(), Ok(step));
        }
        assert_eq!(
            "2:5=date-dmy".parse(),
            Ok(Edit {
                member: 2,
                position: 5,
                step: Step::Clean(Clean::Date(DateOrder::Dmy)),
            })
        );
        for bad in [
            "2:5",
            "2=trim",
            "a:1=trim",
            "2:5=upper",
            "2:5=",
            "-1:1=trim",
        ] {
            assert!(bad.parse::<Edit>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_step_fits_only_destinations_it_can_serve() {
        assert!(Clean::Identifier.fits("Instance.catalog.isbn"));
        assert!(!Clean::Identifier.fits("Instance.catalog.lccn"));
        assert!(!Clean::Identifier.fits("Item.catalog.price"));
        assert!(!Clean::Identifier.fits("Work.title"));
        let date = Clean::Date(DateOrder::Dmy);
        assert!(date.fits("expires") && date.fits("Instance.copyrightDate"));
        assert!(!date.fits("Instance.catalog.isbn") && !date.fits("surname"));
        assert!(Clean::Brackets.fits("Work.title"));
        assert!(!Clean::Brackets.fits("Instance.catalog.isbn"));
        assert!(!Clean::Brackets.fits("surname"));
        for free in ["preserve", "ignore", "pending", "link", "branch"] {
            assert!(Clean::ALL.into_iter().all(|clean| clean.fits(free)));
        }
    }
}
