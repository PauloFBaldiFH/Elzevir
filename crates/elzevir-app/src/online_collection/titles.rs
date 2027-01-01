// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of titles of a package, and the file it comes from
//! (docs/specs/acquisitions/electronic-resources.md, section 7).

use std::collections::HashMap;

use elzevir_domain::acquisitions::kbart::{
    ListRefusal, ListedTitle, PartialDay, RowProblem, TitleList, read_list,
};
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::agreements::named;
use super::packages::PackageId;
use crate::authority_duplicates::folded;
use crate::matching::{MatchKey, identifier_key};

/// How many titles a transaction takes (item 28).
pub const SLICE: usize = 50;
/// The largest file, in bytes (item 23).
pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
/// How many of each kind the page of a file shows (item 26).
pub const SHOWN: usize = 30;
/// The most problems that are kept to be shown; all of them are counted.
pub const PROBLEMS_KEPT: usize = 200;

/// A file being read, or that was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ListId(pub i64);

/// A title of a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TitleId(pub i64);

named! {
    /// Where the reading of a file is.
    ListState {
        /// Its rows are entering.
        #[default]
        Reading = "reading",
        /// Somebody has to use it or discard it.
        Waiting = "waiting",
        /// The titles that left are being marked.
        Leaving = "leaving",
        /// The titles that are new or changed are entering.
        Entering = "entering",
        /// It ended.
        Done = "done",
    }
}

impl ListState {
    /// Whether it began to change the titles and has not ended.
    #[must_use]
    pub const fn is_midway(self) -> bool {
        matches!(self, Self::Leaving | Self::Entering)
    }
}

named! {
    /// How a title is tied to the catalog (items 30 and 31).
    Tie {
        /// Nothing in the catalog has its numbers.
        #[default]
        Missing = "missing",
        /// Its numbers are those of one Instance.
        Found = "found",
        /// More than one Instance has its numbers, and somebody has to choose.
        Doubt = "doubt",
        /// Somebody chose the Instance.
        Chosen = "chosen",
        /// Somebody said it has none.
        NoRecord = "no_record",
    }
}

named! {
    /// What a row of the file does to the list.
    Fate {
        /// The title was not there.
        #[default]
        New = "new",
        /// It was, and something of it changed, or it comes back.
        Changed = "changed",
        /// It is as it was.
        Same = "same",
    }
}

/// A row ready to be compared: its title, and what finds it again next month (item 25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedTitle {
    /// The key, inside the package.
    pub key: String,
    /// Which of the rows with this key it is, from 0.
    pub place: u32,
    /// What the row says.
    pub title: ListedTitle,
}

/// The key of a title: the number of the vendor, then the online one, then the printed one,
/// then its name.
fn key_of(title: &ListedTitle) -> String {
    [
        ("v", &title.vendor_id),
        ("o", &title.online_number),
        ("p", &title.print_number),
    ]
    .into_iter()
    .find(|(_, number)| !number.is_empty())
    .map_or_else(
        || format!("t:{}", folded(&title.title)),
        |(start, number)| format!("{start}:{number}"),
    )
}

/// The rows with their keys, those of one key in the order of their first day.
#[must_use]
pub fn keyed(titles: Vec<ListedTitle>) -> Vec<KeyedTitle> {
    let mut keyed: Vec<KeyedTitle> = titles
        .into_iter()
        .map(|title| KeyedTitle {
            key: key_of(&title),
            place: 0,
            title,
        })
        .collect();
    let start = |one: &KeyedTitle| one.title.first.day.and_then(PartialDay::first);
    keyed.sort_by(|one, other| (&one.key, start(one)).cmp(&(&other.key, start(other))));
    let mut seen: HashMap<String, u32> = HashMap::new();
    for one in &mut keyed {
        let places = seen.entry(one.key.clone()).or_default();
        one.place = *places;
        *places = places.saturating_add(1);
    }
    keyed
}

/// The keys by which the catalog knows a number of a list: as an ISSN when it has the
/// length of one, else as an ISBN.
#[must_use]
pub fn number_key(number: &str) -> Option<MatchKey> {
    use elzevir_domain::catalog::IdentifierKind;
    let kind = if number.len() == 8 {
        IdentifierKind::Issn
    } else {
        IdentifierKind::Isbn
    };
    identifier_key(kind, number)
}

/// Reads the bytes of a file (item 23).
///
/// # Errors
///
/// [`ListRefusal`] when they are no list of titles.
pub fn read_file(bytes: &[u8]) -> Result<TitleList, ListRefusal> {
    read_list(&decoded(bytes))
}

/// What comes with the last rows of a file: what was not read of it (item 24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEnd {
    /// The first ones.
    pub problems: Vec<RowProblem>,
    /// How many there were.
    pub problem_count: u64,
}

impl FileEnd {
    /// The first of `problems`, and how many they are.
    #[must_use]
    pub fn of(mut problems: Vec<RowProblem>) -> Self {
        let problem_count = u64::try_from(problems.len()).unwrap_or(u64::MAX);
        problems.truncate(PROBLEMS_KEPT);
        Self {
            problems,
            problem_count,
        }
    }
}

/// The command of a list of titles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TitleCommand {
    /// Begins to read a file, in the place of one nobody used.
    Begin {
        /// The package.
        package: PackageId,
        /// The name of the file.
        file: String,
        /// How many titles it has.
        total: u64,
        /// The day.
        on: Date,
    },
    /// Takes up to [`SLICE`] rows of the file, and compares them.
    Read {
        /// The file.
        list: ListId,
        /// The rows.
        rows: Vec<KeyedTitle>,
        /// What was not read of the whole file; only with the last rows.
        end: Option<FileEnd>,
    },
    /// Puts up to [`SLICE`] of the changes in the list of the package.
    Apply {
        /// The file.
        list: ListId,
        /// The day a title that is not in the file left.
        on: Date,
        /// Whether somebody confirmed that so many leave (item 27).
        many_leave: bool,
    },
    /// Forgets a file nobody used.
    Discard {
        /// The file.
        list: ListId,
    },
    /// Ties a title by hand, or says that it has no record.
    Tie {
        /// The title.
        title: TitleId,
        /// The Instance, or none.
        instance: Option<InstanceId>,
    },
    /// Looks in the catalog for up to [`SLICE`] titles without a tie, after the one given.
    LookAgain {
        /// The package.
        package: PackageId,
        /// The last title looked at.
        after: Option<TitleId>,
    },
}

impl TitleCommand {
    /// How many rows of a file it brings; `None` for one that brings none. The audit log
    /// keeps the number and not the rows (item 33).
    #[must_use]
    pub const fn rows(&self) -> Option<usize> {
        match self {
            Self::Read { rows, .. } => Some(rows.len()),
            _ => None,
        }
    }

    /// Its name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Begin { .. } => "online.begin_titles",
            Self::Read { .. } => "online.read_titles",
            Self::Apply { .. } => "online.apply_titles",
            Self::Discard { .. } => "online.discard_titles",
            Self::Tie { .. } => "online.tie_title",
            Self::LookAgain { .. } => "online.look_again",
        }
    }
}

/// What a command of a list did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitlesDone {
    /// The package.
    pub package: PackageId,
    /// The file, for the commands of one.
    pub list: Option<ListId>,
    /// The title from which to go on; `None` when there is nothing left to do.
    pub next: Option<TitleId>,
    /// Whether the work of these commands ended.
    pub is_finished: bool,
}

/// Why a command of a list is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TitlesRefusal {
    /// There is no such package.
    #[error("no such package")]
    UnknownPackage,
    /// There is no such file, or it was discarded.
    #[error("no such file")]
    UnknownList,
    /// There is no such title.
    #[error("no such title")]
    UnknownTitle,
    /// There is no such Instance.
    #[error("no such Instance")]
    UnknownInstance,
    /// Another file of the package began to be used and has not ended.
    #[error("another file is being used")]
    AnotherMidway(ListId),
    /// The file is not at the step of the command.
    #[error("the file is {0:?}")]
    NotNow(ListState),
    /// Too many rows in a slice.
    #[error("a slice has at most {SLICE} rows")]
    TooManyRows,
    /// More than a tenth of the titles leave, and nobody confirmed it.
    #[error("{gone} of {of} titles would leave")]
    ManyLeave {
        /// How many leave.
        gone: u64,
        /// How many there are.
        of: u64,
    },
}

/// Whether so many leaving asks for one more confirmation: more than a tenth (item 27).
#[must_use]
pub const fn asks_again(gone: u64, of: u64) -> bool {
    gone.saturating_mul(10) > of
}

/// The text of the file: UTF-8, UTF-16 with its mark, or else Windows-1252.
pub(super) fn decoded(bytes: &[u8]) -> String {
    let units = |from: fn([u8; 2]) -> u16, bytes: &[u8]| {
        let (pairs, _) = bytes.as_chunks::<2>();
        String::from_utf16_lossy(&pairs.iter().copied().map(from).collect::<Vec<u16>>())
    };
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return units(u16::from_le_bytes, rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return units(u16::from_be_bytes, rest);
    }
    std::str::from_utf8(bytes).map_or_else(
        |_| {
            crate::import::biblioteca_facil::windows_1252(bytes)
                .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
        },
        str::to_owned,
    )
}

/// A file as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedList {
    /// Its number.
    pub id: ListId,
    /// The package.
    pub package: PackageId,
    /// The name of the file.
    pub file: String,
    /// Where it is.
    pub state: ListState,
    /// How many titles the file has.
    pub total: u64,
    /// How many are new.
    pub new: u64,
    /// How many changed or came back.
    pub changed: u64,
    /// How many are as they were.
    pub same: u64,
    /// How many are not in the file any more.
    pub gone: u64,
    /// The first problems.
    pub problems: Vec<RowProblem>,
    /// How many there were.
    pub problem_count: u64,
    /// The day it was sent.
    pub on: Date,
}

/// The first titles of each kind of a file that waits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListSample {
    /// New ones.
    pub new: Vec<ListedTitle>,
    /// Changed ones: as it was, and as it comes.
    pub changed: Vec<(ListedTitle, ListedTitle)>,
    /// Those that leave.
    pub gone: Vec<ListedTitle>,
}

/// A title of the list of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageTitle {
    /// Its number.
    pub id: TitleId,
    /// The package.
    pub package: PackageId,
    /// What the vendor says of it.
    pub title: ListedTitle,
    /// How it is tied to the catalog.
    pub tie: Tie,
    /// The Instance and its title.
    pub instance: Option<(InstanceId, String)>,
    /// The day it left.
    pub left_on: Option<Date>,
}

/// What the page of the list asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TitleQuery {
    /// Words of the name, or a number.
    pub words: String,
    /// Which of them.
    pub show: TitleFilter,
    /// How many to pass over.
    pub offset: usize,
}

named! {
    /// Which titles the page shows.
    TitleFilter {
        /// Those there now.
        #[default]
        There = "there",
        /// Those tied to the catalog.
        Tied = "tied",
        /// Those with nothing in the catalog.
        Untied = "untied",
        /// Those that wait for a choice.
        Doubts = "doubts",
        /// Those that left.
        Left = "left",
    }
}

/// A page of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TitlePage {
    /// How many there are.
    pub total: u64,
    /// Those of the page, by the name.
    pub titles: Vec<PackageTitle>,
}

/// How many titles a package has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TitleCounts {
    /// There now.
    pub there: u64,
    /// Tied to the catalog.
    pub tied: u64,
    /// Waiting for a choice.
    pub doubts: u64,
    /// That left.
    pub left: u64,
}
