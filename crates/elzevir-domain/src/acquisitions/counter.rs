// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of use that vendors send in the COUNTER format, releases 5 and 5.1, as a table
//! in text (docs/specs/acquisitions/electronic-resources.md, section 9). Pure: it reads text
//! and tells what it could not read. No reader is in these files, only titles and numbers.
//!
//! Koha: `Koha::ERM::EUsage::CounterFile`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The most rows of a file.
pub const MAX_USAGE_ROWS: usize = 500_000;
/// The most characters of a field that is kept.
pub const MAX_USAGE_FIELD: usize = 1_000;
/// Most lines before the one that names the columns.
const MAX_HEADER_LINES: usize = 40;
/// The most problems told; the others are counted.
const MAX_PROBLEMS: usize = 200;

/// A month of a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Month {
    /// The year.
    pub year: i16,
    /// The month, from 1 to 12.
    pub month: i8,
}

impl Month {
    /// The month, when there is one.
    #[must_use]
    pub const fn new(year: i16, month: i8) -> Option<Self> {
        if year >= 1990 && year <= 2200 && month >= 1 && month <= 12 {
            Some(Self { year, month })
        } else {
            None
        }
    }

    /// Reads the heading of a column of the report: `Jan-2025`, as the format asks, `Jan 2025`,
    /// `2025-01`, and `jan/25`, which spreadsheets write in its place, also in Portuguese.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let (first, second) = text.trim().split_once(['-', ' ', '/', '.'])?;
        let number = |text: &str| {
            text.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| text.parse::<i16>().ok())
                .flatten()
        };
        if first.len() == 4 {
            let month = i8::try_from(number(second)?).ok()?;
            return Self::new(number(first)?, month);
        }
        let year = match second.len() {
            4 => number(second)?,
            2 => 2000 + number(second)?,
            _ => return None,
        };
        Self::new(year, month_named(first)?)
    }

    /// The month after it.
    #[must_use]
    pub const fn next(self) -> Self {
        if self.month >= 12 {
            Self {
                year: self.year + 1,
                month: 1,
            }
        } else {
            Self {
                year: self.year,
                month: self.month + 1,
            }
        }
    }
}

fn month_named(text: &str) -> Option<i8> {
    const ENGLISH: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    const PORTUGUESE: [&str; 12] = [
        "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
    ];
    let name = text.to_lowercase();
    let at = |names: &[&str; 12]| names.iter().position(|one| *one == name);
    let found = at(&ENGLISH).or_else(|| at(&PORTUGUESE))?;
    i8::try_from(found + 1).ok()
}

/// What a kind of use counts (COUNTER's metric types).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Metric {
    /// Texts opened, each once in a session: what the format advises for journals.
    UniqueItemRequests,
    /// Books opened, each once in a session, however many chapters.
    UniqueTitleRequests,
    /// Every opening of a text.
    TotalItemRequests,
    /// Texts of which anything was seen, each once in a session.
    UniqueItemInvestigations,
    /// Books of which anything was seen, each once in a session.
    UniqueTitleInvestigations,
    /// Every time anything of a text was seen.
    TotalItemInvestigations,
    /// Searches in a database.
    Searches,
    /// Tries refused since the library has no right to the title.
    NoLicense,
    /// Tries refused since as many as could were reading.
    LimitExceeded,
}

impl Metric {
    /// Every kind, in the order the reports show them.
    pub const ALL: [Self; 9] = [
        Self::UniqueItemRequests,
        Self::UniqueTitleRequests,
        Self::TotalItemRequests,
        Self::UniqueItemInvestigations,
        Self::UniqueTitleInvestigations,
        Self::TotalItemInvestigations,
        Self::Searches,
        Self::NoLicense,
        Self::LimitExceeded,
    ];

    /// Its name in the store and in the pages' texts.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::UniqueItemRequests => "unique_item_requests",
            Self::UniqueTitleRequests => "unique_title_requests",
            Self::TotalItemRequests => "total_item_requests",
            Self::UniqueItemInvestigations => "unique_item_investigations",
            Self::UniqueTitleInvestigations => "unique_title_investigations",
            Self::TotalItemInvestigations => "total_item_investigations",
            Self::Searches => "searches",
            Self::NoLicense => "no_license",
            Self::LimitExceeded => "limit_exceeded",
        }
    }

    /// The one called `name`, as the store or a report writes it.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        // The searches of a platform or of several databases at once are not of one title.
        if name == "searches_regular" {
            return Some(Self::Searches);
        }
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// The version of the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Release {
    /// 5, in use until 2024.
    Five,
    /// 5.1, from January 2025.
    FiveOne,
}

/// What was used.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UsedTitle {
    /// The title, or the name of the database.
    pub title: String,
    /// The ISSN of the paper.
    pub print_issn: String,
    /// The ISSN of the online version.
    pub online_issn: String,
    /// The ISBN.
    pub isbn: String,
    /// The vendor's own number.
    pub vendor_id: String,
}

/// How much a title was used, month by month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// The title.
    pub title: UsedTitle,
    /// What is counted.
    pub metric: Metric,
    /// The months with any use, in order.
    pub months: BTreeMap<Month, u64>,
}

/// A row that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageProblem {
    /// Its number in the file, from 1.
    pub row: usize,
    /// What is wrong.
    pub kind: UsageProblemKind,
}

/// What is wrong with a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageProblemKind {
    /// It names no title.
    NoTitle,
    /// The kind of use is not one of the format.
    Metric(String),
    /// What stands under a month is no number.
    Number(Month, String),
}

/// A report, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageReport {
    /// Its name in the format, as `TR_J1`.
    pub id: String,
    /// The version of the format.
    pub release: Release,
    /// Who the report is of, as the vendor calls the library.
    pub institution: String,
    /// The months it covers, in order, with or without use.
    pub months: Vec<Month>,
    /// The use, by title and by what is counted. What the file parts further, as by the year
    /// of publication or by open access, is one sum here.
    pub usage: Vec<Usage>,
    /// How many rows it has.
    pub rows: usize,
    /// The first rows that could not be read.
    pub problems: Vec<UsageProblem>,
    /// How many could not.
    pub problem_count: usize,
}

/// Why a file is no report that can be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UsageRefusal {
    /// It does not have the lines a report begins with.
    #[error("the file is no COUNTER report")]
    NotAReport,
    /// It is of release 4 or another one.
    #[error("release {0} is not read")]
    Release(String),
    /// It is by platform or by article, and not by title or database.
    #[error("the report {0} is not by title")]
    NotByTitle(String),
    /// No column is a month.
    #[error("the report has no month")]
    NoMonths,
    /// It has too many rows.
    #[error("the report has more than {MAX_USAGE_ROWS} rows")]
    TooLong,
    /// A quoted field has no end.
    #[error("the file is cut")]
    Cut,
}

/// Reads a report.
///
/// # Errors
/// [`UsageRefusal`] when it is none that can be read.
pub fn read_usage(text: &str) -> Result<UsageReport, UsageRefusal> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().next().unwrap_or_default();
    let mark = ['\t', ';', ',']
        .into_iter()
        .find(|mark| first.contains(*mark))
        .ok_or(UsageRefusal::NotAReport)?;
    let mut lines = Lines { rest: text, mark };
    let mut said: BTreeMap<String, String> = BTreeMap::new();
    let mut number = 0;
    let heading = loop {
        number += 1;
        let line = lines.next().ok_or(UsageRefusal::NotAReport)??;
        if line.iter().any(|field| field.trim() == "Metric_Type") {
            break line;
        }
        if number > MAX_HEADER_LINES {
            return Err(UsageRefusal::NotAReport);
        }
        let mut fields = line.into_iter();
        if let (Some(key), Some(value)) = (fields.next(), fields.next()) {
            said.insert(key.trim().to_ascii_lowercase(), cut(&value));
        }
    };
    let (id, release) = kind(&said)?;
    let columns = Columns::of(&heading, &id)?;
    let mut sums: BTreeMap<(UsedTitle, Metric), BTreeMap<Month, u64>> = BTreeMap::new();
    let (mut rows, mut problems, mut problem_count) = (0, Vec::new(), 0);
    for line in lines {
        number += 1;
        let line = line?;
        if line.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        rows += 1;
        if rows > MAX_USAGE_ROWS {
            return Err(UsageRefusal::TooLong);
        }
        match columns.row(&line) {
            Ok((title, metric, months)) => {
                let sum = sums.entry((title, metric)).or_default();
                for (month, uses) in months {
                    let sum = sum.entry(month).or_default();
                    *sum = sum.saturating_add(uses);
                }
            }
            Err(kind) => {
                problem_count += 1;
                if problems.len() < MAX_PROBLEMS {
                    problems.push(UsageProblem { row: number, kind });
                }
            }
        }
    }
    let mut months: Vec<Month> = columns.months.iter().map(|(_, month)| *month).collect();
    months.sort_unstable();
    months.dedup();
    Ok(UsageReport {
        id,
        release,
        institution: said.remove("institution_name").unwrap_or_default(),
        months,
        usage: sums
            .into_iter()
            .map(|((title, metric), months)| Usage {
                title,
                metric,
                months,
            })
            .collect(),
        rows,
        problems,
        problem_count,
    })
}

/// The report's name and version, when both are read here.
fn kind(said: &BTreeMap<String, String>) -> Result<(String, Release), UsageRefusal> {
    let of = |key: &str| said.get(key).map(String::as_str).unwrap_or_default();
    let id = of("report_id").to_ascii_uppercase();
    if id.is_empty() {
        return Err(UsageRefusal::NotAReport);
    }
    let release = match of("release") {
        "5" | "5.0" => Release::Five,
        "5.1" => Release::FiveOne,
        other => return Err(UsageRefusal::Release(other.to_owned())),
    };
    let family = id.split('_').next().unwrap_or_default();
    if matches!(family, "TR" | "DR") {
        Ok((id, release))
    } else {
        Err(UsageRefusal::NotByTitle(id))
    }
}

/// What a row says: what was used, what is counted, and the months with any use.
type Row = (UsedTitle, Metric, Vec<(Month, u64)>);

/// Where each thing stands in a row.
struct Columns {
    title: usize,
    metric: usize,
    print_issn: Option<usize>,
    online_issn: Option<usize>,
    isbn: Option<usize>,
    vendor_id: Option<usize>,
    months: Vec<(usize, Month)>,
}

impl Columns {
    fn of(heading: &[String], id: &str) -> Result<Self, UsageRefusal> {
        let at = |name: &str| heading.iter().position(|field| field.trim() == name);
        let name = if id.starts_with("DR") {
            "Database"
        } else {
            "Title"
        };
        let months: Vec<(usize, Month)> = heading
            .iter()
            .enumerate()
            .filter_map(|(at, field)| Month::read(field).map(|month| (at, month)))
            .collect();
        if months.is_empty() {
            return Err(UsageRefusal::NoMonths);
        }
        Ok(Self {
            title: at(name).ok_or(UsageRefusal::NotAReport)?,
            metric: at("Metric_Type").ok_or(UsageRefusal::NotAReport)?,
            print_issn: at("Print_ISSN"),
            online_issn: at("Online_ISSN"),
            isbn: at("ISBN"),
            vendor_id: at("Proprietary_ID"),
            months,
        })
    }

    fn row(&self, line: &[String]) -> Result<Row, UsageProblemKind> {
        let field = |at: usize| line.get(at).map(|field| field.trim()).unwrap_or_default();
        let kept = |at: Option<usize>| at.map_or_else(String::new, |at| cut(field(at)));
        let title = UsedTitle {
            title: cut(field(self.title)),
            print_issn: kept(self.print_issn),
            online_issn: kept(self.online_issn),
            isbn: kept(self.isbn),
            vendor_id: kept(self.vendor_id),
        };
        if title.title.is_empty() {
            return Err(UsageProblemKind::NoTitle);
        }
        let metric = field(self.metric);
        let metric = Metric::named(metric).ok_or_else(|| UsageProblemKind::Metric(cut(metric)))?;
        let mut months = Vec::new();
        for (at, month) in &self.months {
            let typed = field(*at);
            if typed.is_empty() {
                continue;
            }
            let uses = uses(typed).ok_or_else(|| UsageProblemKind::Number(*month, cut(typed)))?;
            if uses > 0 {
                months.push((*month, uses));
            }
        }
        Ok((title, metric, months))
    }
}

/// `1234`, or `1,234` and `1.234`, as spreadsheets write thousands.
fn uses(text: &str) -> Option<u64> {
    let mut groups = text.split([',', '.']);
    let first = groups.next()?;
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !is_number(first) {
        return None;
    }
    let mut digits = first.to_owned();
    for group in groups {
        if group.len() != 3 || first.len() > 3 || !is_number(group) {
            return None;
        }
        digits.push_str(group);
    }
    digits.parse().ok()
}

fn cut(text: &str) -> String {
    text.trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_USAGE_FIELD)
        .collect()
}

/// The lines of a table in text, whose fields may stand between quotes and hold line ends.
struct Lines<'a> {
    rest: &'a str,
    mark: char,
}

impl Iterator for Lines<'_> {
    type Item = Result<Vec<String>, UsageRefusal>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let mut fields = Vec::new();
        loop {
            let (field, ended) = match self.field() {
                Ok(read) => read,
                Err(refusal) => {
                    self.rest = "";
                    return Some(Err(refusal));
                }
            };
            fields.push(field);
            if ended {
                return Some(Ok(fields));
            }
        }
    }
}

impl Lines<'_> {
    /// The next field, and whether the line ends with it.
    fn field(&mut self) -> Result<(String, bool), UsageRefusal> {
        let mut field = String::new();
        if let Some(mut quoted) = self.rest.strip_prefix('"') {
            loop {
                let end = quoted.find('"').ok_or(UsageRefusal::Cut)?;
                let (inside, after) = quoted.split_at(end);
                field.push_str(inside);
                let after = after.strip_prefix('"').unwrap_or(after);
                let Some(more) = after.strip_prefix('"') else {
                    self.rest = after;
                    break;
                };
                field.push('"');
                quoted = more;
            }
        }
        let mark = self.mark;
        let end = self.rest.find([mark, '\n']).unwrap_or(self.rest.len());
        let (plain, after) = self.rest.split_at(end);
        field.push_str(plain.strip_suffix('\r').unwrap_or(plain));
        let mut after = after.chars();
        let ended = after.next() != Some(mark);
        self.rest = after.as_str();
        Ok((field, ended))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "Report_Name\tJournal Requests\nReport_ID\tTR_J1\nRelease\t5\n\
        Institution_Name\tFictional Library\nReporting_Period\tBegin_Date=2025-01-01; End_Date=2025-02-28\n\n\
        Title\tPublisher\tProprietary_ID\tPrint_ISSN\tOnline_ISSN\tYOP\tMetric_Type\tReporting_Period_Total\tJan-2025\tFeb-2025\n";

    fn month(year: i16, month: i8) -> Month {
        Month::new(year, month).unwrap()
    }

    #[test]
    fn a_report_is_read_by_title_and_month() {
        let text = format!(
            "\u{feff}{HEAD}Revista A\tE\tv:1\t1234-5678\t\t2024\tUnique_Item_Requests\t9\t4\t5\r\n\
             Revista A\tE\tv:1\t1234-5678\t\t2023\tUnique_Item_Requests\t1\t1\t0\r\n\
             Revista A\tE\tv:1\t1234-5678\t\t2024\tTotal_Item_Requests\t1,200\t1,200\t\r\n\
             \t\t\t\t\t\tTotal_Item_Requests\t1\t1\t0\n\
             Revista B\t\t\t\t\t\tClicks\t1\t1\t0\n\
             Revista B\t\t\t\t\t\tNo_License\t1\t-1\t0\n"
        );
        let report = read_usage(&text).unwrap();
        assert_eq!(
            (report.id.as_str(), report.release),
            ("TR_J1", Release::Five)
        );
        assert_eq!(report.institution, "Fictional Library");
        assert_eq!(report.months, [month(2025, 1), month(2025, 2)]);
        assert_eq!(report.rows, 6);
        let found: Vec<_> = report
            .usage
            .iter()
            .map(|usage| {
                let months: Vec<u64> = usage.months.values().copied().collect();
                (usage.title.title.as_str(), usage.metric, months)
            })
            .collect();
        assert_eq!(
            found,
            [
                ("Revista A", Metric::UniqueItemRequests, vec![5, 5]),
                ("Revista A", Metric::TotalItemRequests, vec![1200]),
            ]
        );
        let problems: Vec<_> = report
            .problems
            .into_iter()
            .map(|problem| (problem.row, problem.kind))
            .collect();
        assert_eq!(
            problems,
            [
                (11, UsageProblemKind::NoTitle),
                (12, UsageProblemKind::Metric("Clicks".to_owned())),
                (
                    13,
                    UsageProblemKind::Number(month(2025, 1), "-1".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn commas_quotes_and_databases_are_read() {
        let text = "\"Report_Name\",\"Database Search\"\n\"Report_ID\",\"DR_D1\"\n\"Release\",\"5.1\"\n\n\
            \"Database\",\"Metric_Type\",\"jan/25\"\n\"Base \"\"A\"\", de\nensaio\",\"Searches_Regular\",\"3\"";
        let report = read_usage(text).unwrap();
        assert_eq!(report.release, Release::FiveOne);
        let usage = &report.usage[0];
        assert_eq!(usage.title.title, "Base \"A\", de ensaio");
        assert_eq!(usage.metric, Metric::Searches);
        assert_eq!(usage.months[&month(2025, 1)], 3);
    }

    #[test]
    fn what_is_no_report_by_title_says_why() {
        let of = |id: &str, release: &str| {
            HEAD.replace("TR_J1", id)
                .replace("Release\t5", &format!("Release\t{release}"))
        };
        assert_eq!(read_usage(""), Err(UsageRefusal::NotAReport));
        assert_eq!(read_usage("a\tb\nc\td"), Err(UsageRefusal::NotAReport));
        assert_eq!(
            read_usage(&of("PR_P1", "5")),
            Err(UsageRefusal::NotByTitle("PR_P1".to_owned()))
        );
        assert_eq!(
            read_usage(&of("TR", "4")),
            Err(UsageRefusal::Release("4".to_owned()))
        );
        let without = HEAD.replace("\tJan-2025\tFeb-2025", "");
        assert_eq!(read_usage(&without), Err(UsageRefusal::NoMonths));
        assert_eq!(
            read_usage(&format!("{HEAD}\"Revista")),
            Err(UsageRefusal::Cut)
        );
    }

    #[test]
    fn months_are_read_in_the_ways_they_are_written() {
        for text in ["Jan-2025", "jan 2025", "2025-01", "jan/25", "Jan-25"] {
            assert_eq!(Month::read(text), Some(month(2025, 1)), "{text}");
        }
        assert_eq!(Month::read("fev/25"), Some(month(2025, 2)));
        for text in ["2025-13", "Jan", "Reporting_Period", "Total 2025", "1-2025"] {
            assert_eq!(Month::read(text), None, "{text}");
        }
        assert_eq!(month(2024, 12).next(), month(2025, 1));
    }
}
