// SPDX-License-Identifier: GPL-3.0-or-later
//! How much the titles of a platform were used, by month, from the vendors' reports
//! (docs/specs/acquisitions/electronic-resources.md, section 9).

use elzevir_domain::acquisitions::counter::{
    Metric, Month, Release, Usage, UsageProblem, UsageRefusal, UsageReport, UsedTitle, read_usage,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::agreements::named;
use super::platforms::PlatformId;
use super::titles::PROBLEMS_KEPT;
use crate::authority_duplicates::folded;

/// How many titles a transaction takes (item 49).
pub const USAGE_SLICE: usize = 50;
/// How many numbers a transaction cleans (item 49).
pub const CLEAN_SLICE: usize = 2_000;
/// The most months a report may have: ten years.
pub const MAX_MONTHS: usize = 120;

/// A report being read, waiting, or in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UsageLoadId(pub i64);

/// A title of a platform, as its reports name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UsedTitleId(pub i64);

named! {
    /// Where the reading of a report is.
    LoadState {
        /// Its rows are entering.
        #[default]
        Reading = "reading",
        /// Somebody has to use it or discard it.
        Waiting = "waiting",
        /// It is in use, but for the months that another one replaced.
        Used = "used",
        /// Nobody used it, and what entered of it is to be cleaned.
        Discarded = "discarded",
    }
}

/// How much one title was used, ready to be kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedUsage {
    /// What finds the title again in another report.
    pub key: String,
    /// The title.
    pub title: UsedTitle,
    /// What is counted.
    pub metric: Metric,
    /// The months with any use.
    pub months: Vec<(Month, u64)>,
}

/// The key of a title: the vendor's number, the online ISSN, the ISBN, the printed ISSN, and
/// then its name.
fn key_of(title: &UsedTitle) -> String {
    let number = |text: &str| -> String {
        text.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect()
    };
    [
        ("v", title.vendor_id.trim().to_owned()),
        ("o", number(&title.online_issn)),
        ("i", number(&title.isbn)),
        ("p", number(&title.print_issn)),
    ]
    .into_iter()
    .find(|(_, number)| !number.is_empty())
    .map_or_else(
        || format!("t:{}", folded(&title.title)),
        |(start, number)| format!("{start}:{number}"),
    )
}

/// The usage with the keys of its titles, each title once for each kind of use.
#[must_use]
pub fn keyed_usage(usage: Vec<Usage>) -> Vec<KeyedUsage> {
    use std::collections::BTreeMap;
    use std::collections::btree_map::Entry;

    let mut kept: BTreeMap<(String, Metric), (UsedTitle, BTreeMap<Month, u64>)> = BTreeMap::new();
    for one in usage {
        match kept.entry((key_of(&one.title), one.metric)) {
            Entry::Vacant(place) => {
                place.insert((one.title, one.months));
            }
            Entry::Occupied(mut place) => {
                let (_, months) = place.get_mut();
                for (month, uses) in one.months {
                    let sum = months.entry(month).or_default();
                    *sum = sum.saturating_add(uses);
                }
            }
        }
    }
    kept.into_iter()
        .map(|((key, metric), (title, months))| KeyedUsage {
            key,
            title,
            metric,
            months: months.into_iter().collect(),
        })
        .collect()
}

/// Reads the bytes of a report (item 45).
///
/// # Errors
///
/// [`UsageRefusal`] when they are no report that can be read.
pub fn read_usage_file(bytes: &[u8]) -> Result<UsageReport, UsageRefusal> {
    let report = read_usage(&super::titles::decoded(bytes))?;
    if report.months.len() > MAX_MONTHS {
        return Err(UsageRefusal::TooLong);
    }
    Ok(report)
}

/// What comes with the last rows of a report: what was not read of it (item 46).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageEnd {
    /// The first ones.
    pub problems: Vec<UsageProblem>,
    /// How many there were.
    pub problem_count: u64,
}

impl UsageEnd {
    /// The first of `problems`, of the `count` there were.
    #[must_use]
    pub fn of(mut problems: Vec<UsageProblem>, count: usize) -> Self {
        problems.truncate(PROBLEMS_KEPT);
        Self {
            problems,
            problem_count: u64::try_from(count).unwrap_or(u64::MAX),
        }
    }
}

/// What a report is, before its rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageHead {
    /// The platform.
    pub platform: PlatformId,
    /// The name of the file.
    pub file: String,
    /// The report, as `TR_J1`.
    pub report: String,
    /// The version of the format.
    pub release: Release,
    /// Who it is of, as the vendor says it.
    pub institution: String,
    /// The months it covers.
    pub months: Vec<Month>,
    /// The day it was sent.
    pub on: Date,
}

/// A change of the usage (item 51).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageCommand {
    /// Begins to read a report, in the place of one of the platform nobody used.
    Begin(UsageHead),
    /// Takes up to [`USAGE_SLICE`] titles of the report.
    Read {
        /// The report.
        load: UsageLoadId,
        /// The titles.
        usage: Vec<KeyedUsage>,
        /// What was not read of the whole report; only with the last titles.
        end: Option<UsageEnd>,
    },
    /// Puts its months to use, in the place of those that were there (item 48).
    Use {
        /// The report.
        load: UsageLoadId,
    },
    /// Forgets a report nobody used.
    Discard {
        /// The report.
        load: UsageLoadId,
    },
    /// Cleans up to [`CLEAN_SLICE`] numbers that are not in use any more.
    Clean {
        /// The platform.
        platform: PlatformId,
    },
}

impl UsageCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Begin(_) => "online.begin_usage",
            Self::Read { .. } => "online.read_usage",
            Self::Use { .. } => "online.use_usage",
            Self::Discard { .. } => "online.discard_usage",
            Self::Clean { .. } => "online.clean_usage",
        }
    }

    /// How many titles it brings; `None` for one that brings none. The audit log keeps the
    /// number and not the rows (item 51).
    #[must_use]
    pub const fn rows(&self) -> Option<usize> {
        match self {
            Self::Read { usage, .. } => Some(usage.len()),
            _ => None,
        }
    }
}

/// What a command of the usage did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageDone {
    /// The platform.
    pub platform: PlatformId,
    /// The report, for the commands of one.
    pub load: Option<UsageLoadId>,
    /// Whether the work of these commands ended.
    pub is_finished: bool,
}

/// Why a command of the usage is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UsageCommandRefusal {
    /// There is no such platform.
    #[error("no such platform")]
    UnknownPlatform,
    /// There is no such report.
    #[error("no such report")]
    UnknownLoad,
    /// The report is not at the step of the command: another one took its place, or somebody
    /// used it already.
    #[error("the report is {0:?}")]
    NotNow(LoadState),
    /// Too many titles in a slice, or months in a report.
    #[error("a slice has at most {USAGE_SLICE} titles")]
    TooMany,
}

/// A report as its page shows it (item 47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageLoad {
    /// Its number.
    pub id: UsageLoadId,
    /// What it is.
    pub head: UsageHead,
    /// Where it is.
    pub state: LoadState,
    /// How many titles it has.
    pub titles: u64,
    /// Which of its months are there from another report of the same name.
    pub replaces: Vec<Month>,
    /// The first problems.
    pub problems: Vec<UsageProblem>,
    /// How many there were.
    pub problem_count: u64,
}

/// A year of a report in use, with its months.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageYear {
    /// The report.
    pub report: String,
    /// The year.
    pub year: i16,
    /// The months there are of it, in order.
    pub months: Vec<i8>,
    /// The kinds of use that it counts.
    pub metrics: Vec<Metric>,
}

/// What the page of the usage asks for (item 50).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageQuery {
    /// The report.
    pub report: String,
    /// The year.
    pub year: i16,
    /// What is counted.
    pub metric: Metric,
    /// Words of the name, or a number.
    pub words: String,
    /// How many to pass over.
    pub offset: usize,
}

/// A title and how much it was used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageLine {
    /// Its number.
    pub id: UsedTitleId,
    /// The title.
    pub title: UsedTitle,
    /// How much, in the year.
    pub uses: u64,
}

/// A page of the usage, the most used first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsagePage {
    /// How many titles there are.
    pub total: u64,
    /// How much they were used, all of them.
    pub uses: u64,
    /// Those of the page.
    pub lines: Vec<UsageLine>,
}

/// How much a title was used in one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedMonth {
    /// The report that says it.
    pub report: String,
    /// What is counted.
    pub metric: Metric,
    /// The month.
    pub month: Month,
    /// How much.
    pub uses: u64,
}

/// A title with all of its months in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedTitleSheet {
    /// Its number.
    pub id: UsedTitleId,
    /// The platform.
    pub platform: PlatformId,
    /// The title.
    pub title: UsedTitle,
    /// Its months, by report, kind of use, and month.
    pub months: Vec<UsedMonth>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(vendor_id: &str, title: &str, metric: Metric, uses: u64) -> Usage {
        let month = Month::new(2025, 1).unwrap();
        Usage {
            title: UsedTitle {
                title: title.to_owned(),
                vendor_id: vendor_id.to_owned(),
                online_issn: "1234-567x".to_owned(),
                ..UsedTitle::default()
            },
            metric,
            months: std::iter::once((month, uses)).collect(),
        }
    }

    #[test]
    fn a_title_written_in_two_ways_is_one() {
        let kept = keyed_usage(vec![
            usage("", "Revista A", Metric::UniqueItemRequests, 2),
            usage("", "REVISTA A.", Metric::UniqueItemRequests, 3),
            usage("", "Revista A", Metric::TotalItemRequests, 4),
            usage("v9", "Revista A", Metric::TotalItemRequests, 5),
        ]);
        let found: Vec<(&str, Metric, u64)> = kept
            .iter()
            .map(|one| (one.key.as_str(), one.metric, one.months[0].1))
            .collect();
        assert_eq!(
            found,
            [
                ("o:1234567X", Metric::UniqueItemRequests, 5),
                ("o:1234567X", Metric::TotalItemRequests, 4),
                ("v:v9", Metric::TotalItemRequests, 5),
            ]
        );
    }
}
