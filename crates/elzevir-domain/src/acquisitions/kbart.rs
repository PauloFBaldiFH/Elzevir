// SPDX-License-Identifier: GPL-3.0-or-later
//! The lists of titles that vendors send in the KBART format (NISO RP-9): text with one
//! title in each line and the columns apart by tabs
//! (docs/specs/acquisitions/electronic-resources.md, section 7). Pure: it reads text and
//! tells what it could not read.

use std::borrow::Cow;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// The most rows of a file.
pub const MAX_ROWS: usize = 200_000;
/// The most characters of a field.
pub const MAX_FIELD_CHARS: usize = 2_000;

/// A day, a month, or a year, as files say when a title begins and ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PartialDay {
    /// Only the year.
    Year(i16),
    /// The month.
    Month(i16, i8),
    /// The day.
    Day(Date),
}

impl PartialDay {
    /// Reads `2020`, `2020-03`, or `2020-03-09`.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let year = digits(parts.next()?, 4)?;
        let Some(month) = parts.next() else {
            return (year > 0).then_some(Self::Year(year));
        };
        let month = i8::try_from(digits(month, 2)?).ok()?;
        let first = Date::new(year, month, 1).ok()?;
        let Some(day) = parts.next() else {
            return Some(Self::Month(first.year(), first.month()));
        };
        let day = i8::try_from(digits(day, 2)?).ok()?;
        if parts.next().is_some() {
            return None;
        }
        Date::new(year, month, day).ok().map(Self::Day)
    }

    /// The first day it covers.
    #[must_use]
    pub fn first(self) -> Option<Date> {
        match self {
            Self::Year(year) => Date::new(year, 1, 1).ok(),
            Self::Month(year, month) => Date::new(year, month, 1).ok(),
            Self::Day(day) => Some(day),
        }
    }

    /// The last day it covers.
    #[must_use]
    pub fn last(self) -> Option<Date> {
        match self {
            Self::Year(year) => Date::new(year, 12, 31).ok(),
            Self::Month(..) => self.first().map(Date::last_of_month),
            Self::Day(day) => Some(day),
        }
    }
}

impl std::fmt::Display for PartialDay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Year(year) => write!(f, "{year:04}"),
            Self::Month(year, month) => write!(f, "{year:04}-{month:02}"),
            Self::Day(day) => write!(f, "{day}"),
        }
    }
}

/// The number, when the text is exactly that many digits.
fn digits(text: &str, count: usize) -> Option<i16> {
    let whole = text.len() == count && text.bytes().all(|byte| byte.is_ascii_digit());
    whole.then(|| text.parse().ok()).flatten()
}

/// The unit of an embargo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EmbargoUnit {
    /// Days.
    Days,
    /// Months.
    Months,
    /// Years.
    Years,
}

/// Which side of the moving wall is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EmbargoSide {
    /// `R`: only what came out within the last so long.
    Newest,
    /// `P`: only what came out before the last so long.
    Oldest,
}

/// One statement of an embargo, as `P1Y`: all but the last year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Embargo {
    /// Which side is open.
    pub side: EmbargoSide,
    /// How many units back the wall stands.
    pub length: u16,
    /// The unit.
    pub unit: EmbargoUnit,
}

impl Embargo {
    /// Reads every statement of the column, apart by `;`.
    #[must_use]
    pub fn read(text: &str) -> Option<Vec<Self>> {
        text.split(';')
            .map(str::trim)
            .filter(|one| !one.is_empty())
            .map(Self::one)
            .collect()
    }

    fn one(text: &str) -> Option<Self> {
        let text = text.to_ascii_uppercase();
        let (side, rest) = match text.strip_prefix('R') {
            Some(rest) => (EmbargoSide::Newest, rest),
            None => (EmbargoSide::Oldest, text.strip_prefix('P')?),
        };
        let units = [
            ('D', EmbargoUnit::Days),
            ('M', EmbargoUnit::Months),
            ('Y', EmbargoUnit::Years),
        ];
        let (number, unit) = units
            .into_iter()
            .find_map(|(letter, unit)| Some((rest.strip_suffix(letter)?, unit)))?;
        let digits = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
        let length = digits.then(|| number.parse().ok()).flatten()?;
        (length > 0).then_some(Self { side, length, unit })
    }
}

/// How much of a title is there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Depth {
    /// The file does not say.
    #[default]
    Unsaid,
    /// The whole text.
    FullText,
    /// Some of the articles.
    Selected,
    /// Only the abstracts.
    Abstracts,
}

/// What a row of the file says about a title.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedTitle {
    /// The title.
    pub title: String,
    /// The ISSN or ISBN of the printed one, without hyphens.
    pub print_number: String,
    /// The ISSN or ISBN of the online one, without hyphens.
    pub online_number: String,
    /// The first issue there: its day, volume, and number.
    pub first: Issue,
    /// The last issue there; empty when it goes on to this day.
    pub last: Issue,
    /// Where it is read.
    pub address: String,
    /// The first author of a book.
    pub author: String,
    /// The number the vendor gives it.
    pub vendor_id: String,
    /// The moving walls.
    pub embargo: Vec<Embargo>,
    /// How much of it is there.
    pub depth: Depth,
    /// What the vendor writes about its coverage.
    pub notes: String,
    /// Who publishes it.
    pub publisher: String,
    /// Whether it is a book.
    pub is_book: bool,
    /// The edition of a book.
    pub edition: String,
    /// Whether it is free to everybody.
    pub is_free: bool,
}

/// An end of the coverage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// When it came out.
    pub day: Option<PartialDay>,
    /// Its volume.
    pub volume: String,
    /// Its number.
    pub number: String,
}

/// Something of a row that was not read. The rest of the row enters, but for one without a
/// title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowProblem {
    /// The line of the file, from 1, the names of the columns being the first.
    pub line: usize,
    /// What is wrong.
    pub kind: ProblemKind,
    /// What was there.
    pub said: String,
}

/// What is wrong with a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProblemKind {
    /// It has no title, so it does not enter.
    NoTitle,
    /// The first day is not a day, a month, or a year.
    FirstDay,
    /// The last day is not one.
    LastDay,
    /// The last day is before the first; both are left out.
    DaysInverted,
    /// The moving wall is not in the form of the recommendation.
    Embargo,
    /// The address is not one of the web.
    Address,
    /// A field is longer than what is kept, and was cut.
    TooLong,
}

/// What a file says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TitleList {
    /// The titles, in the order of the file.
    pub titles: Vec<ListedTitle>,
    /// What was not read.
    pub problems: Vec<RowProblem>,
}

/// Why a file is not a list of titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ListRefusal {
    /// The first line does not name the column of the title.
    #[error("the first line has no column called publication_title")]
    NoTitleColumn,
    /// There is no title under the names of the columns.
    #[error("the file has no title")]
    NoTitles,
    /// It has too many rows.
    #[error("the file has more than {MAX_ROWS} rows")]
    TooManyRows,
}

/// The columns by the names of the recommendation, in any order; one that is not there is
/// empty. Phase I called the notes `coverage_notes`.
struct Columns<'a> {
    names: Vec<&'a str>,
}

impl Columns<'_> {
    fn field<'r>(&self, row: &'r [Cow<'r, str>], names: &[&str]) -> &'r str {
        names
            .iter()
            .find_map(|name| {
                self.names
                    .iter()
                    .position(|one| one.eq_ignore_ascii_case(name))
            })
            .and_then(|at| row.get(at))
            .map_or("", |field| field.trim())
    }
}

/// Reads the text of a file.
///
/// # Errors
///
/// [`ListRefusal`] when it is no list of titles.
pub fn read_list(text: &str) -> Result<TitleList, ListRefusal> {
    let mut lines = (1..).zip(text.trim_start_matches('\u{feff}').lines());
    let columns = Columns {
        names: lines
            .next()
            .map(|(_, line)| {
                line.split('\t')
                    .map(|name| name.trim().trim_matches('"'))
                    .collect()
            })
            .unwrap_or_default(),
    };
    if !columns
        .names
        .iter()
        .any(|name| name.eq_ignore_ascii_case("publication_title"))
    {
        return Err(ListRefusal::NoTitleColumn);
    }
    let mut list = TitleList::default();
    for (line, text) in lines.filter(|(_, text)| !text.trim().is_empty()) {
        if list.titles.len() >= MAX_ROWS {
            return Err(ListRefusal::TooManyRows);
        }
        let row: Vec<Cow<'_, str>> = text.split('\t').map(unquoted).collect();
        let mut reader = Row {
            columns: &columns,
            fields: &row,
            line,
            problems: &mut list.problems,
        };
        if let Some(title) = reader.title() {
            list.titles.push(title);
        }
    }
    if list.titles.is_empty() {
        return Err(ListRefusal::NoTitles);
    }
    Ok(list)
}

/// The field without the quotation marks a spreadsheet puts around it.
fn unquoted(field: &str) -> Cow<'_, str> {
    match field
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        Some(inside) => Cow::Owned(inside.replace("\"\"", "\"")),
        None => Cow::Borrowed(field),
    }
}

/// A row being read.
struct Row<'a> {
    columns: &'a Columns<'a>,
    fields: &'a [Cow<'a, str>],
    line: usize,
    problems: &'a mut Vec<RowProblem>,
}

impl Row<'_> {
    fn problem(&mut self, kind: ProblemKind, said: &str) {
        self.problems.push(RowProblem {
            line: self.line,
            kind,
            said: said.chars().take(100).collect(),
        });
    }

    /// The field, cut at what is kept, with no control character.
    fn text(&mut self, names: &[&str]) -> String {
        let field = self.columns.field(self.fields, names);
        let kept: String = field
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_FIELD_CHARS)
            .collect();
        if field.chars().count() > MAX_FIELD_CHARS {
            self.problem(ProblemKind::TooLong, &kept);
        }
        kept
    }

    fn day(&mut self, names: &[&str], kind: ProblemKind) -> Option<PartialDay> {
        let field = self.columns.field(self.fields, names).to_owned();
        let day = PartialDay::read(&field);
        if day.is_none() && !field.is_empty() {
            self.problem(kind, &field);
        }
        day
    }

    fn title(&mut self) -> Option<ListedTitle> {
        let title = self.text(&["publication_title"]);
        if title.is_empty() {
            self.problem(ProblemKind::NoTitle, "");
            return None;
        }
        let mut first = self.day(&["date_first_issue_online"], ProblemKind::FirstDay);
        let mut last = self.day(&["date_last_issue_online"], ProblemKind::LastDay);
        if let (Some(start), Some(end)) = (
            first.and_then(PartialDay::first),
            last.and_then(PartialDay::last),
        ) && end < start
        {
            self.problem(ProblemKind::DaysInverted, &format!("{start} / {end}"));
            (first, last) = (None, None);
        }
        let walls = self.text(&["embargo_info"]);
        let embargo = Embargo::read(&walls).unwrap_or_else(|| {
            self.problem(ProblemKind::Embargo, &walls);
            Vec::new()
        });
        let mut address = self.text(&["title_url"]);
        let on_the_web = ["http://", "https://"].iter().any(|start| {
            address
                .get(..start.len())
                .is_some_and(|said| said.eq_ignore_ascii_case(start))
        });
        if !address.is_empty() && !on_the_web {
            self.problem(ProblemKind::Address, &address);
            address.clear();
        }
        let depth = match self.text(&["coverage_depth"]).to_ascii_lowercase().as_str() {
            "fulltext" | "ebook" => Depth::FullText,
            "selected" | "selected articles" => Depth::Selected,
            "abstracts" | "abstract" => Depth::Abstracts,
            _ => Depth::Unsaid,
        };
        Some(ListedTitle {
            title,
            print_number: number(&self.text(&["print_identifier"])),
            online_number: number(&self.text(&["online_identifier"])),
            first: Issue {
                day: first,
                volume: self.text(&["num_first_vol_online"]),
                number: self.text(&["num_first_issue_online"]),
            },
            last: Issue {
                day: last,
                volume: self.text(&["num_last_vol_online"]),
                number: self.text(&["num_last_issue_online"]),
            },
            address,
            author: self.text(&["first_author"]),
            vendor_id: self.text(&["title_id"]),
            embargo,
            depth,
            notes: self.text(&["notes", "coverage_notes"]),
            publisher: self.text(&["publisher_name"]),
            is_book: self
                .text(&["publication_type"])
                .eq_ignore_ascii_case("monograph"),
            edition: self.text(&["monograph_edition"]),
            is_free: self.text(&["access_type"]).eq_ignore_ascii_case("F"),
        })
    }
}

/// An ISSN or ISBN with nothing but its digits and `X`.
fn number(text: &str) -> String {
    let kept = text
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\u{2010}'..='\u{2013}'));
    kept.map(|c| c.to_ascii_uppercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "publication_title\tprint_identifier\tonline_identifier\tdate_first_issue_online\tdate_last_issue_online\ttitle_url\ttitle_id\tembargo_info\tcoverage_depth\taccess_type";

    fn read(rows: &str) -> TitleList {
        read_list(&format!("{HEAD}\r\n{rows}")).unwrap()
    }

    #[test]
    fn a_row_is_read_by_the_names_of_the_columns() {
        let list = read(
            "Revista Fictícia\t1234-567x\t2345-6789\t1998\t2020-06\thttps://editora.example/rf\tRF\tP1Y\tfulltext\tP\r\n",
        );
        assert!(list.problems.is_empty());
        let [title] = list.titles.as_slice() else {
            panic!("expected one title, got {list:?}")
        };
        assert_eq!(title.title, "Revista Fictícia");
        assert_eq!(title.print_number, "1234567X");
        assert_eq!(title.first.day, Some(PartialDay::Year(1998)));
        assert_eq!(title.last.day, Some(PartialDay::Month(2020, 6)));
        assert_eq!(title.depth, Depth::FullText);
        assert_eq!(title.embargo.len(), 1);
        assert!(!title.is_free);
        // Another order, quotation marks, a mark of the encoding, and columns nobody knows.
        let other = read_list("\u{feff}\"title_id\"\tnova\t\"Publication_Title\"\nX\t?\t\"Uma \"\"nova\"\" revista\"\n").unwrap();
        assert_eq!(other.titles[0].title, "Uma \"nova\" revista");
        assert_eq!(other.titles[0].vendor_id, "X");
    }

    #[test]
    fn what_is_wrong_is_told_by_line_and_the_rest_enters() {
        let list = read(concat!(
            "\t\t\t\t\t\t\t\t\t\n",
            "A\t\t\t31/12/1998\t\tftp://a.example\t\tP1A\t\t\n",
            "\n",
            "B\t\t\t2020\t1999\t\t\t\t\t\n",
            "\t1234-5679\t\t\t\t\t\t\t\t\n",
        ));
        let told: Vec<(usize, ProblemKind)> = list
            .problems
            .iter()
            .map(|one| (one.line, one.kind))
            .collect();
        assert_eq!(
            told,
            [
                (3, ProblemKind::FirstDay),
                (3, ProblemKind::Embargo),
                (3, ProblemKind::Address),
                (5, ProblemKind::DaysInverted),
                (6, ProblemKind::NoTitle),
            ]
        );
        let names: Vec<&str> = list.titles.iter().map(|one| one.title.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(list.titles[0].address, "");
    }

    #[test]
    fn a_file_that_is_no_list_is_refused() {
        assert_eq!(read_list(""), Err(ListRefusal::NoTitleColumn));
        assert_eq!(
            read_list("titulo;issn\nA;1\n"),
            Err(ListRefusal::NoTitleColumn)
        );
        assert_eq!(read_list(HEAD), Err(ListRefusal::NoTitles));
    }

    #[test]
    fn days_and_walls_are_read_or_refused_whole() {
        for bad in [
            "",
            "98",
            "2020-13",
            "2020-02-30",
            "2020-1-1",
            "2020-01-01-01",
            "0000",
        ] {
            assert_eq!(PartialDay::read(bad), None, "{bad}");
        }
        let february = PartialDay::read("2024-02").unwrap();
        assert_eq!(february.last().unwrap().to_string(), "2024-02-29");
        let both = Embargo::read("R10Y;P30D").unwrap();
        assert_eq!(both.len(), 2);
        assert_eq!((both[1].length, both[1].unit), (30, EmbargoUnit::Days));
        for bad in ["P", "PY", "P0Y", "1Y", "P1Y;X", "P-1Y", "P70000D"] {
            assert_eq!(Embargo::read(bad), None, "{bad}");
        }
    }
}
