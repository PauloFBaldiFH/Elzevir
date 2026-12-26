// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading list of a period of a course (docs/specs/circulation/course-reserves.md,
//! section 3): what the staff put in it, and what readers see of it.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::course_rule::OfferingId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::CatalogReader;
use crate::courses::{Course, CourseDetails, CourseError, CourseRefusal, MAX_NOTE_CHARS, Offering};
use crate::opac::{OpacError, ResultRow, with_availability};
use crate::opac_rules::OpacSight;
use crate::search::{SearchError, SearchHit, SearchIndex, SearchScope};

/// Most titles of a list (item 25).
pub const MAX_ENTRIES: usize = 500;
/// Most characters of a title written by hand.
pub const MAX_TEXT_CHARS: usize = 1_000;
/// Titles on one page of a list.
pub const ENTRIES_PAGE_SIZE: usize = 50;
/// Lists on one page of the portal (item 26a).
pub const LISTS_PAGE_SIZE: usize = 20;
/// Editions of one title a page of the portal shows (item 26a).
pub const EDITIONS_SHOWN: usize = 5;

/// A title of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntryId(pub i64);

/// Whether the course needs the title or only recommends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    /// Basic reading.
    #[default]
    Basic,
    /// Complementary reading.
    Complementary,
}

impl EntryKind {
    /// Both, in the order a list shows them.
    pub const ALL: [Self; 2] = [Self::Basic, Self::Complementary];

    /// Its code, in the database, the forms and the API.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Basic => "basic",
            Self::Complementary => "complementary",
        }
    }

    /// The kind of `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// What a title of a list is in the catalog (item 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    /// This edition.
    Edition(InstanceId),
    /// Any edition of the Work.
    AnyEdition(WorkId),
    /// Nothing in the catalog yet, or not any more.
    Text {
        /// Whether its record was deleted (item 25c).
        was_there: bool,
    },
}

/// The title a person asks to put in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wanted {
    /// The record found by a barcode, an ISBN, or its number (item 25a).
    Typed {
        /// What was typed.
        typed: String,
        /// Any edition, instead of that one.
        any_edition: bool,
    },
    /// The record of a page of the catalog.
    Record {
        /// Which one.
        instance: InstanceId,
        /// Any edition, instead of that one.
        any_edition: bool,
    },
    /// A title the catalog does not have.
    Text(String),
}

/// What an entry says besides its title.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryDetails {
    /// Basic or complementary.
    pub kind: EntryKind,
    /// A note for the staff.
    pub staff_note: String,
    /// A note for the public.
    pub public_note: String,
}

/// A change of a reading list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListChange {
    /// A title more, the last of its kind.
    Add {
        /// Which title.
        wanted: Wanted,
        /// What it says.
        details: EntryDetails,
    },
    /// Another title, kind or note (item 25e).
    Change {
        /// Which entry.
        entry: EntryId,
        /// Another title; without one it stays.
        wanted: Option<Wanted>,
        /// What it says from now on.
        details: EntryDetails,
    },
    /// Whether an entry with a record asks for any edition of it.
    AnyEdition {
        /// Which entry.
        entry: EntryId,
        /// Any edition; `false` for the one edition its Work has.
        any: bool,
    },
    /// One place up or down among those of its kind.
    Move {
        /// Which entry.
        entry: EntryId,
        /// Up, towards the first.
        up: bool,
    },
    /// Takes an entry out of the list.
    Remove {
        /// Which entry.
        entry: EntryId,
    },
}

impl ListChange {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "courses.list_add",
            Self::Change { .. } | Self::AnyEdition { .. } => "courses.list_change",
            Self::Move { .. } => "courses.list_move",
            Self::Remove { .. } => "courses.list_remove",
        }
    }

    /// The change as stored: its texts trimmed and checked.
    ///
    /// # Errors
    ///
    /// Why it is not taken.
    pub fn checked(&self) -> Result<Self, CourseRefusal> {
        let mut checked = self.clone();
        match &mut checked {
            Self::Add { wanted, details } => {
                *wanted = title(wanted)?;
                notes(details)?;
            }
            Self::Change {
                wanted, details, ..
            } => {
                *wanted = wanted.as_ref().map(title).transpose()?;
                notes(details)?;
            }
            Self::AnyEdition { .. } | Self::Move { .. } | Self::Remove { .. } => {}
        }
        Ok(checked)
    }
}

fn title(wanted: &Wanted) -> Result<Wanted, CourseRefusal> {
    let within = |text: &str| {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let fits = !text.is_empty() && text.chars().count() <= MAX_TEXT_CHARS;
        fits.then_some(text).ok_or(CourseRefusal::BadTitle)
    };
    Ok(match wanted {
        Wanted::Typed { typed, any_edition } => Wanted::Typed {
            typed: within(typed)?,
            any_edition: *any_edition,
        },
        Wanted::Record { .. } => wanted.clone(),
        Wanted::Text(text) => Wanted::Text(within(text)?),
    })
}

fn notes(details: &mut EntryDetails) -> Result<(), CourseRefusal> {
    for note in [&mut details.staff_note, &mut details.public_note] {
        *note = note.trim().to_owned();
        if note.chars().count() > MAX_NOTE_CHARS {
            return Err(CourseRefusal::LongNote);
        }
    }
    Ok(())
}

/// A title of a list, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Which one.
    pub id: EntryId,
    /// What it is in the catalog.
    pub asks: Asks,
    /// The title when it was added or, without a record, as it was written.
    pub title: String,
    /// What else it says.
    pub details: EntryDetails,
    /// Whether another entry of the list asks for the same (item 25d).
    pub repeated: bool,
    /// The records that serve: the edition, or every one of the Work, the latest first.
    pub editions: Vec<InstanceId>,
    /// Copies of those records.
    pub items: u64,
}

/// The copies of a title, counted against the places of its course (item 26g).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Copies {
    /// Those that may be lent.
    pub lendable: u64,
    /// Those that may not: lost, withdrawn, damaged, or not for loan.
    pub apart: u64,
    /// Those that may be lent and are aside for the offering.
    pub aside: u64,
}

/// Port: the reading lists. The store implements it; they are changed by
/// [`crate::courses::CourseCommand::List`].
pub trait ReadingLists: Send + Sync {
    /// The titles of the list of an offering: the basic ones, then the complementary, each
    /// kind in its order.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn entries(&self, offering: OfferingId) -> Result<Vec<Entry>, CourseError>;

    /// The copies of each title of the list of an offering (item 26g).
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn copies(&self, offering: OfferingId) -> Result<BTreeMap<EntryId, Copies>, CourseError>;

    /// The courses, each with only its offerings that are on, did not end by `today`, and
    /// have a list (item 26a).
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn open_courses(&self, today: Date) -> Result<Vec<Course>, CourseError>;

    /// The offerings of [`ReadingLists::open_courses`] whose list asks for `instance`, or for
    /// any edition of its Work (item 26b).
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn asked_in(&self, instance: InstanceId, today: Date) -> Result<Vec<OfferingId>, CourseError>;
}

/// Why a list could not be shown.
#[derive(Debug, thiserror::Error)]
pub enum ReadingListError {
    /// The lists could not be read.
    #[error(transparent)]
    Courses(#[from] CourseError),
    /// The index failed.
    #[error(transparent)]
    Search(#[from] SearchError),
    /// The catalog failed.
    #[error(transparent)]
    Catalog(#[from] OpacError),
}

/// An open list, as the portal names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenList {
    /// Its course.
    pub course: CourseDetails,
    /// Its period.
    pub offering: Offering,
}

/// A page of the open lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenLists {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page.
    pub lists: Vec<OpenList>,
}

/// Every open list, by the name of its course and then the latest period, without who
/// teaches when the library does not show it (item 26c).
///
/// # Errors
///
/// When the lists cannot be read.
fn every_open<L: ReadingLists + ?Sized>(
    lists: &L,
    today: Date,
    shows_instructors: bool,
) -> Result<Vec<OpenList>, CourseError> {
    let mut courses = lists.open_courses(today)?;
    courses.sort_by_cached_key(|course| {
        (
            crate::authority_duplicates::folded(&course.details.name),
            course.id,
        )
    });
    Ok(courses
        .into_iter()
        .flat_map(|course| {
            let details = course.details;
            course.offerings.into_iter().map(move |mut offering| {
                if !shows_instructors {
                    offering.details.instructors.clear();
                }
                OpenList {
                    course: details.clone(),
                    offering,
                }
            })
        })
        .collect())
}

/// Page `page`, from 1, of the open lists whose course, department, number, term, class or
/// instructor has every word of `asked` (item 26a).
///
/// # Errors
///
/// When the lists cannot be read.
pub fn open_lists<L: ReadingLists + ?Sized>(
    lists: &L,
    (today, shows_instructors): (Date, bool),
    asked: &str,
    page: usize,
) -> Result<OpenLists, CourseError> {
    let mut all = every_open(lists, today, shows_instructors)?;
    all.retain(|list| list.matches(asked));
    Ok(OpenLists {
        total: all.len(),
        lists: all
            .into_iter()
            .skip(page.saturating_sub(1).saturating_mul(LISTS_PAGE_SIZE))
            .take(LISTS_PAGE_SIZE)
            .collect(),
    })
}

/// The open lists that ask for `instance` (item 26b).
///
/// # Errors
///
/// When the lists cannot be read.
pub fn lists_asking<L: ReadingLists + ?Sized>(
    lists: &L,
    instance: InstanceId,
    today: Date,
) -> Result<Vec<OpenList>, CourseError> {
    let asking = lists.asked_in(instance, today)?;
    if asking.is_empty() {
        return Ok(Vec::new());
    }
    let mut all = every_open(lists, today, false)?;
    all.retain(|list| asking.contains(&list.offering.id));
    Ok(all)
}

impl OpenList {
    fn matches(&self, asked: &str) -> bool {
        let folded = crate::authority_duplicates::folded;
        let said = [
            &self.course.name,
            &self.course.number,
            &self.course.department,
            &self.offering.details.term,
            &self.offering.details.class,
        ]
        .into_iter()
        .chain(&self.offering.details.instructors)
        .map(|text| folded(text))
        .collect::<Vec<_>>()
        .join(" ");
        folded(asked)
            .split_whitespace()
            .all(|word| said.contains(word))
    }
}

/// A title of an open list, as a reader sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenEntry {
    /// The title, for one with nothing the reader sees in the catalog.
    pub title: String,
    /// Basic or complementary.
    pub kind: EntryKind,
    /// The note for the public.
    pub note: String,
    /// Whether any edition serves.
    pub any_edition: bool,
    /// The editions the reader sees, at most [`EDITIONS_SHOWN`].
    pub rows: Vec<ResultRow>,
    /// Editions the reader sees besides those.
    pub more: usize,
}

/// A page of an open list.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenListPage {
    /// The list.
    pub list: OpenList,
    /// How many titles it has.
    pub total: usize,
    /// Those of the page.
    pub entries: Vec<OpenEntry>,
}

/// Page `page`, from 1, of the list of `offering`; `None` when it is not open. Nothing tells
/// a title hidden from the public from one the library does not have (item 26a).
///
/// # Errors
///
/// When the lists, the index or the catalog cannot be read.
pub fn open_list<L, C>(
    (lists, index, catalog): (&L, &dyn SearchIndex, &C),
    offering: OfferingId,
    (today, shows_instructors): (Date, bool),
    page: usize,
) -> Result<Option<OpenListPage>, ReadingListError>
where
    L: ReadingLists + ?Sized,
    C: CatalogReader + ?Sized,
{
    let Some(list) = every_open(lists, today, shows_instructors)?
        .into_iter()
        .find(|list| list.offering.id == offering)
    else {
        return Ok(None);
    };
    let all = lists.entries(offering)?;
    let total = all.len();
    let shown: Vec<Entry> = all
        .into_iter()
        .skip(page.saturating_sub(1).saturating_mul(ENTRIES_PAGE_SIZE))
        .take(ENTRIES_PAGE_SIZE)
        .collect();
    let asked: BTreeSet<InstanceId> = shown
        .iter()
        .flat_map(|entry| entry.editions.iter().copied())
        .collect();
    let asked: Vec<InstanceId> = asked.into_iter().collect();
    let seen: BTreeMap<InstanceId, SearchHit> = index
        .among(&asked, SearchScope::Public, None, 0, asked.len())?
        .hits
        .into_iter()
        .map(|hit| (hit.instance, hit))
        .collect();
    let mut entries = Vec::with_capacity(shown.len());
    let mut hits: BTreeMap<InstanceId, SearchHit> = BTreeMap::new();
    let mut picked = Vec::with_capacity(shown.len());
    for entry in shown {
        let editions: Vec<InstanceId> = entry
            .editions
            .iter()
            .copied()
            .filter(|id| seen.contains_key(id))
            .collect();
        let first: Vec<InstanceId> = editions.iter().copied().take(EDITIONS_SHOWN).collect();
        for id in &first {
            if let Some(hit) = seen.get(id) {
                hits.entry(*id).or_insert_with(|| hit.clone());
            }
        }
        entries.push(OpenEntry {
            title: entry.title,
            kind: entry.details.kind,
            note: entry.details.public_note,
            any_edition: matches!(entry.asks, Asks::AnyEdition(_)),
            rows: Vec::new(),
            more: editions.len().saturating_sub(first.len()),
        });
        picked.push(first);
    }
    let rows: BTreeMap<InstanceId, ResultRow> =
        with_availability(catalog, hits.into_values().collect(), OpacSight::Public)?
            .into_iter()
            .map(|row| (row.hit.instance, row))
            .collect();
    for (entry, first) in entries.iter_mut().zip(picked) {
        entry.rows = first
            .iter()
            .filter_map(|id| rows.get(id).cloned())
            .collect();
    }
    Ok(Some(OpenListPage {
        list,
        total,
        entries,
    }))
}

#[cfg(test)]
#[path = "reading_lists_tests.rs"]
mod tests;
