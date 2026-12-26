// SPDX-License-Identifier: GPL-3.0-or-later
//! The courses, the periods they are given in, and the Items set aside for each
//! (docs/specs/circulation/course-reserves.md, section 2).

use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, ItemId, SublocationId};
use elzevir_domain::course_rule::{ChangedValue, CourseChange, CourseDays, ItemValues, OfferingId};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::authority_duplicates::folded;
use crate::reading_lists::{EntryId, ListChange, MAX_ENTRIES, MAX_TEXT_CHARS};
use crate::staff::{Permission, StaffId};

/// Most characters of a course's name, and of an instructor's.
pub const MAX_NAME_CHARS: usize = 200;
/// Most characters of a department, a number, a term, or a class.
pub const MAX_LABEL_CHARS: usize = 100;
/// Most characters of a note.
pub const MAX_NOTE_CHARS: usize = 1_000;
/// Most instructors of an offering.
pub const MAX_INSTRUCTORS: usize = 20;
/// Most places of an offering.
pub const MAX_PLACES: u32 = 100_000;
/// Courses on one page of their list.
pub const COURSES_PAGE_SIZE: usize = 50;
/// Items on one page of an offering.
pub const ITEMS_PAGE_SIZE: usize = 50;

/// A course.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CourseId(pub i64);

/// What the library says of a course (item 11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseDetails {
    /// The department; empty when it is not said.
    pub department: String,
    /// The number, "MAT 101"; empty when it is not said.
    pub number: String,
    /// The name.
    pub name: String,
}

impl CourseDetails {
    /// The details as stored: the texts trimmed.
    ///
    /// # Errors
    ///
    /// Why they are not taken.
    pub fn checked(&self) -> Result<Self, CourseRefusal> {
        Ok(Self {
            department: label(&self.department)?,
            number: label(&self.number)?,
            name: name(&self.name).ok_or(CourseRefusal::BadName)?,
        })
    }

    /// The course in one line: its number, when it has one, and its name.
    #[must_use]
    pub fn title(&self) -> String {
        if self.number.is_empty() {
            self.name.clone()
        } else {
            format!("{} {}", self.number, self.name)
        }
    }
}

/// What the library says of an offering (items 12 to 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferingDetails {
    /// The term, "2026/1"; empty when it is not said.
    pub term: String,
    /// The class; empty when it is not said.
    pub class: String,
    /// The first day.
    pub first: Date,
    /// The last day; without one it goes on.
    pub last: Option<Date>,
    /// How many places it has, when that is known.
    pub places: Option<u32>,
    /// Who teaches, by name, in order.
    pub instructors: Vec<String>,
    /// A note for the staff.
    pub staff_note: String,
    /// A note for the public.
    pub public_note: String,
    /// Whether its rules hold on its days; `false` when somebody switched it off by hand.
    pub is_on: bool,
}

impl OfferingDetails {
    /// The details as stored: the texts trimmed, and the instructors without repetition.
    ///
    /// # Errors
    ///
    /// Why they are not taken.
    pub fn checked(&self) -> Result<Self, CourseRefusal> {
        if CourseDays::new(self.first, self.last).is_none() {
            return Err(CourseRefusal::EndsBeforeItBegins);
        }
        if self
            .places
            .is_some_and(|places| places == 0 || places > MAX_PLACES)
        {
            return Err(CourseRefusal::Places);
        }
        let mut instructors: Vec<String> = Vec::new();
        for one in &self.instructors {
            if one.trim().is_empty() {
                continue;
            }
            let one = name(one).ok_or(CourseRefusal::Instructors)?;
            if !instructors.contains(&one) {
                instructors.push(one);
            }
        }
        if instructors.is_empty() || instructors.len() > MAX_INSTRUCTORS {
            return Err(CourseRefusal::Instructors);
        }
        Ok(Self {
            term: label(&self.term)?,
            class: label(&self.class)?,
            instructors,
            staff_note: note(&self.staff_note)?,
            public_note: note(&self.public_note)?,
            ..self.clone()
        })
    }
}

fn within(text: &str, most: usize) -> Option<String> {
    let text = text.trim();
    (text.chars().count() <= most).then(|| text.to_owned())
}

fn name(text: &str) -> Option<String> {
    within(text, MAX_NAME_CHARS).filter(|text| !text.is_empty())
}

fn label(text: &str) -> Result<String, CourseRefusal> {
    within(text, MAX_LABEL_CHARS).ok_or(CourseRefusal::LongLabel)
}

fn note(text: &str) -> Result<String, CourseRefusal> {
    within(text, MAX_NOTE_CHARS).ok_or(CourseRefusal::LongNote)
}

/// A change of the courses, of their offerings, or of what is set aside for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CourseCommand {
    /// A new course.
    AddCourse(CourseDetails),
    /// Another department, number or name.
    ChangeCourse {
        /// Which course.
        course: CourseId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: CourseDetails,
    },
    /// Deletes a course without offerings (item 18).
    DeleteCourse {
        /// Which course.
        course: CourseId,
        /// The version the person read.
        row_version: i64,
    },
    /// A new offering of a course.
    AddOffering {
        /// Of which course.
        course: CourseId,
        /// What it says.
        details: OfferingDetails,
    },
    /// Another period, or anything else of an offering (item 17).
    ChangeOffering {
        /// Which offering.
        offering: OfferingId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: OfferingDetails,
    },
    /// Deletes an offering, which takes its Items out of it (item 18).
    DeleteOffering {
        /// Which offering.
        offering: OfferingId,
        /// The version the person read.
        row_version: i64,
    },
    /// Sets an Item aside for an offering, by its barcode (item 15).
    SetAside {
        /// For which offering.
        offering: OfferingId,
        /// The barcode as read.
        barcode: String,
        /// What changes about the Item.
        change: CourseChange,
    },
    /// Changes what an offering says about an Item (item 16).
    ChangeRule {
        /// Which offering.
        offering: OfferingId,
        /// Which Item.
        item: ItemId,
        /// What changes about it from now on.
        change: CourseChange,
    },
    /// Takes an Item out of an offering (item 16).
    TakeOut {
        /// Out of which offering.
        offering: OfferingId,
        /// Which Item.
        item: ItemId,
    },
    /// Changes the reading list of an offering (item 25).
    List {
        /// Of which offering.
        offering: OfferingId,
        /// The change.
        change: ListChange,
    },
    /// A new offering that takes along what another one has (item 26e).
    CopyOffering {
        /// The offering copied.
        from: OfferingId,
        /// What the new one says.
        details: OfferingDetails,
        /// Whether the reading list goes along.
        list: bool,
        /// Whether the Items aside go along.
        items: bool,
    },
    /// Says that an Item left the place where an ended course had put it (item 26c).
    PutBack {
        /// Which Item.
        which: WhichItem,
        /// The day it was put back.
        today: Date,
    },
}

/// An Item, as a person says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichItem {
    /// By the barcode read.
    Barcode(String),
    /// By the line of a list.
    Item(ItemId),
}

impl CourseCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AddCourse(_) => "courses.add",
            Self::ChangeCourse { .. } => "courses.change",
            Self::DeleteCourse { .. } => "courses.delete",
            Self::AddOffering { .. } => "courses.add_offering",
            Self::ChangeOffering { .. } => "courses.change_offering",
            Self::DeleteOffering { .. } => "courses.delete_offering",
            Self::SetAside { .. } => "courses.set_aside",
            Self::ChangeRule { .. } => "courses.change_rule",
            Self::TakeOut { .. } => "courses.take_out",
            Self::List { change, .. } => change.kind(),
            Self::CopyOffering { .. } => "courses.copy_offering",
            Self::PutBack { .. } => "courses.put_back",
        }
    }

    /// The offering whose Items or whose list it changes.
    #[must_use]
    pub const fn offering(&self) -> Option<OfferingId> {
        match self {
            Self::SetAside { offering, .. }
            | Self::ChangeRule { offering, .. }
            | Self::TakeOut { offering, .. }
            | Self::List { offering, .. } => Some(*offering),
            _ => None,
        }
    }

    /// The permission it needs (item 20). Copying the Items aside needs
    /// [`Permission::CourseItemsAdd`] too, as [`CourseCommand::needs`] says.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::SetAside { .. } | Self::ChangeRule { .. } => Permission::CourseItemsAdd,
            Self::TakeOut { .. } | Self::PutBack { .. } => Permission::CourseItemsRemove,
            _ => Permission::CourseReserves,
        }
    }

    /// Another permission it needs besides [`CourseCommand::permission`].
    #[must_use]
    pub const fn needs(&self) -> Option<Permission> {
        match self {
            Self::CopyOffering { items: true, .. } => Some(Permission::CourseItemsAdd),
            _ => None,
        }
    }

    /// The command as stored: its texts trimmed and checked.
    ///
    /// # Errors
    ///
    /// Why it is not taken.
    pub fn checked(&self) -> Result<Self, CourseRefusal> {
        let mut checked = self.clone();
        match &mut checked {
            Self::AddCourse(details) | Self::ChangeCourse { details, .. } => {
                *details = details.checked()?;
            }
            Self::AddOffering { details, .. }
            | Self::ChangeOffering { details, .. }
            | Self::CopyOffering { details, .. } => {
                *details = details.checked()?;
            }
            Self::SetAside {
                barcode, change, ..
            } => {
                *barcode = barcode.trim().to_owned();
                changes_something(*change)?;
            }
            Self::ChangeRule { change, .. } => changes_something(*change)?,
            Self::List { change, .. } => *change = change.checked()?,
            Self::PutBack {
                which: WhichItem::Barcode(barcode),
                ..
            } => *barcode = barcode.trim().to_owned(),
            Self::DeleteCourse { .. }
            | Self::DeleteOffering { .. }
            | Self::TakeOut { .. }
            | Self::PutBack { .. } => {}
        }
        Ok(checked)
    }
}

fn changes_something(change: CourseChange) -> Result<(), CourseRefusal> {
    if change.is_empty() {
        Err(CourseRefusal::ChangesNothing)
    } else {
        Ok(())
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CourseOutput {
    /// A course was added, changed or deleted.
    Course(CourseId),
    /// An offering of a course was added, changed or deleted.
    Offering(CourseId, OfferingId),
    /// An Item was set aside, had its rule changed, or was taken out.
    Item(CourseId, OfferingId, ItemId),
    /// A title of a reading list was added, changed, moved, or taken out.
    Entry(CourseId, OfferingId, EntryId),
    /// An offering was copied to a new one.
    Copied(CourseId, OfferingId, Copied),
    /// An Item goes back, to this location and collection.
    PutBack(ItemId, Stand),
}

/// Where an Item just read at the desk goes, as its course says (item 26d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseReturn {
    /// The course and its term, in one line.
    pub course: String,
    /// Its last day.
    pub last: Option<Date>,
    /// The name of the location.
    pub location: Option<String>,
    /// The name of the collection.
    pub collection: Option<String>,
    /// Whether the course ended, so the Item goes back to its own place.
    pub went_back: bool,
}

/// A location and a collection.
pub type Stand = (Option<SublocationId>, Option<CollectionId>);

/// What a new offering took from another (item 26e).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copied {
    /// Titles of the reading list.
    pub titles: u64,
    /// Items aside.
    pub items: u64,
    /// The Items that did not go along, by barcode or number.
    pub left: Vec<String>,
}

/// The course that says something else about an Item (item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseConflict {
    /// The barcode of the Item, or its number when it has none.
    pub item: String,
    /// The offering that has it.
    pub with: OfferingId,
    /// Its course and term, in one line.
    pub course: String,
    /// Its days.
    pub days: CourseDays,
    /// The value they do not agree about.
    pub value: ChangedValue,
    /// What the other offering says it is, by name.
    pub says: String,
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CourseRefusal {
    /// No course has this number.
    #[error("no such course")]
    UnknownCourse,
    /// No offering has this number.
    #[error("no such offering")]
    UnknownOffering,
    /// The name of the course is missing or too long.
    #[error("a course needs a name of 1 to {MAX_NAME_CHARS} characters")]
    BadName,
    /// A department, a number, a term or a class is too long.
    #[error("a department, number, term or class has more than {MAX_LABEL_CHARS} characters")]
    LongLabel,
    /// A note is too long.
    #[error("a note has more than {MAX_NOTE_CHARS} characters")]
    LongNote,
    /// No instructor, too many, or one with a name too long.
    #[error("an offering has 1 to {MAX_INSTRUCTORS} instructors of at most {MAX_NAME_CHARS}")]
    Instructors,
    /// The places are zero or too many.
    #[error("an offering has 1 to {MAX_PLACES} places")]
    Places,
    /// The last day comes before the first.
    #[error("the last day comes before the first")]
    EndsBeforeItBegins,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// The course still has offerings.
    #[error("the course still has {0} offerings")]
    HasOfferings(u64),
    /// No Item has the barcode.
    #[error("no Item has the barcode {0:?}")]
    UnknownBarcode(String),
    /// The Item is not aside for the offering.
    #[error("the Item is not aside for this offering")]
    NotAside,
    /// No course that ended left the Item in another place than its own of today.
    #[error("the Item {0:?} has nowhere to go back to")]
    NowhereToGo(String),
    /// It says nothing to change.
    #[error("nothing changes about the Item")]
    ChangesNothing,
    /// The Item is aside for the offering already.
    #[error("the Item {0:?} is aside for this offering already")]
    AlreadyAside(String),
    /// The policy, the location or the collection does not exist.
    #[error("no such {0:?}")]
    UnknownValue(ChangedValue),
    /// The location or the collection is not of the home branch of the Item.
    #[error("the {value:?} is not of the home branch of {item:?}")]
    OfAnotherBranch {
        /// The barcode of the Item, or its number.
        item: String,
        /// Which value.
        value: ChangedValue,
        /// The home branch of the Item, by name.
        home: String,
    },
    /// The library keeps the Items of each branch apart, and this one is of a branch where the
    /// account does not work.
    #[error("the Item {0:?} is of a branch where the account does not work")]
    KeptApart(String),
    /// A title of the list is empty or too long.
    #[error("a title has from 1 to {MAX_TEXT_CHARS} characters")]
    BadTitle,
    /// No copy, ISBN or record is what was typed.
    #[error("nothing in the catalog is {0:?}")]
    NotInCatalog(String),
    /// Several records have the ISBN.
    #[error("several records have the ISBN {0:?}")]
    SeveralRecords(String),
    /// The list has the title already.
    #[error("the list already asks for {0:?}")]
    AlreadyInList(String),
    /// The list has as many titles as it may.
    #[error("a list has at most {MAX_ENTRIES} titles")]
    FullList,
    /// The entry is not in the list.
    #[error("no such title in the list")]
    UnknownEntry,
    /// The Work has several editions, or the entry has no record: nothing says which.
    #[error("which edition is not said")]
    WhichEdition,
    /// Another course says something else on a day of both.
    #[error("offering {} asks for another {:?} on the same days", .0.with.0, .0.value)]
    Disagrees(Box<CourseConflict>),
}

/// An offering as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offering {
    /// Which offering.
    pub id: OfferingId,
    /// Its course.
    pub course: CourseId,
    /// What the library says of it.
    pub details: OfferingDetails,
    /// The version, for a change.
    pub row_version: i64,
    /// Items aside for it.
    pub items: u64,
    /// Titles of its reading list.
    pub titles: u64,
}

impl Offering {
    /// Whether its rules hold on `day`.
    #[must_use]
    pub fn holds_on(&self, day: Date) -> bool {
        self.details.is_on
            && CourseDays::new(self.details.first, self.details.last)
                .is_some_and(|days| days.hold_on(day))
    }
}

/// A course as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Course {
    /// Which course.
    pub id: CourseId,
    /// What the library says of it.
    pub details: CourseDetails,
    /// The version, for a change.
    pub row_version: i64,
    /// Its offerings, the latest first.
    pub offerings: Vec<Offering>,
}

impl Course {
    /// Whether every word of `asked` is in the name, the number, the department, or the name
    /// of an instructor, whatever the case and the accents (item 21).
    #[must_use]
    pub fn matches(&self, asked: &str) -> bool {
        let instructors = self
            .offerings
            .iter()
            .flat_map(|offering| &offering.details.instructors);
        let of_course = [
            &self.details.name,
            &self.details.number,
            &self.details.department,
        ];
        let said = of_course
            .into_iter()
            .chain(instructors)
            .map(|text| folded(text))
            .collect::<Vec<_>>()
            .join(" ");
        folded(asked)
            .split_whitespace()
            .all(|word| said.contains(word))
    }
}

/// A page of the list of courses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoursePage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page.
    pub courses: Vec<Course>,
}

/// The page at `offset` of the courses that match `asked`: those with an offering that holds
/// on `today` first, then by name (item 21).
#[must_use]
pub fn page_of(mut courses: Vec<Course>, asked: &str, today: Date, offset: usize) -> CoursePage {
    courses.retain(|course| course.matches(asked));
    courses.sort_by_cached_key(|course| {
        let holds = course.offerings.iter().any(|one| one.holds_on(today));
        (
            !holds,
            folded(&course.details.name),
            folded(&course.details.number),
            course.id,
        )
    });
    CoursePage {
        total: courses.len(),
        courses: courses
            .into_iter()
            .skip(offset)
            .take(COURSES_PAGE_SIZE)
            .collect(),
    }
}

/// An Item aside for an offering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemAside {
    /// Which Item.
    pub item: ItemId,
    /// Its barcode, if it has one.
    pub barcode: Option<String>,
    /// Its record.
    pub instance: InstanceId,
    /// The title of the record.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// Its home branch.
    pub home: BranchId,
    /// Its own values.
    pub own: ItemValues,
    /// What the course changes.
    pub change: CourseChange,
}

/// A page of the Items aside for an offering.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AsidePage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page, by title and barcode.
    pub items: Vec<ItemAside>,
}

/// An Item that stands where a course that ended put it (item 26b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemToPutBack {
    /// Which Item.
    pub item: ItemId,
    /// Its barcode, if it has one.
    pub barcode: Option<String>,
    /// The title of its record.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// Its home branch.
    pub home: BranchId,
    /// Where the course put it.
    pub stands: Stand,
    /// Where it belongs today.
    pub goes: Stand,
    /// The offering that ended.
    pub offering: OfferingId,
    /// Its course and term, in one line.
    pub course: String,
    /// Its last day; `None` when it was switched off by hand before that.
    pub ended: Option<Date>,
    /// The next course that has the Item, and from when.
    pub next: Option<(String, Date)>,
    /// Whether it is on loan.
    pub on_loan: bool,
}

/// A page of the Items to put back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackPage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page, by where they stand.
    pub items: Vec<ItemToPutBack>,
}

/// The offerings that are on and end within `days` of `today`, the first to end first, each
/// with the name of its course (item 26a). None with zero days.
#[must_use]
pub fn ending_soon(courses: &[Course], today: Date, days: u32) -> Vec<(String, Offering)> {
    let mut ending: Vec<(Date, String, Offering)> = courses
        .iter()
        .flat_map(|course| course.offerings.iter().map(move |one| (course, one)))
        .filter(|(_, one)| one.holds_on(today))
        .filter_map(|(course, one)| {
            let last = one.details.last?;
            let left = today.until(last).ok()?.get_days();
            (days > 0 && u32::try_from(left).is_ok_and(|left| left <= days))
                .then(|| (last, course.details.title(), one.clone()))
        })
        .collect();
    ending.sort_by(|a, b| (a.0, &a.1, a.2.id).cmp(&(b.0, &b.1, b.2.id)));
    ending
        .into_iter()
        .map(|(_, course, one)| (course, one))
        .collect()
}

/// Texts in use, that the forms propose (items 11 and 12).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CourseWords {
    /// Departments.
    pub departments: Vec<String>,
    /// Terms.
    pub terms: Vec<String>,
}

/// The courses could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CourseError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CourseRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("courses unavailable: {0}")]
    Unavailable(String),
}

/// Port: the courses and what is aside for them. The store implements it.
pub trait CourseDesk: Send + Sync {
    /// The courses that match `asked`, from `offset`, those in force on `today` first.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn courses(&self, asked: &str, today: Date, offset: usize) -> Result<CoursePage, CourseError>;

    /// A course with its offerings; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn course(&self, course: CourseId) -> Result<Option<Course>, CourseError>;

    /// An offering; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn offering(&self, offering: OfferingId) -> Result<Option<Offering>, CourseError>;

    /// The Items aside for an offering, from `offset`.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn aside(&self, offering: OfferingId, offset: usize) -> Result<AsidePage, CourseError>;

    /// The courses with an offering that did not end by `today`, each with those only, by
    /// name.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn current_offerings(&self, today: Date) -> Result<Vec<Course>, CourseError>;

    /// The offerings said to be ending on `today`, by [`ending_soon`], within the days the
    /// library chose (item 26a).
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn ending(&self, today: Date) -> Result<Vec<(String, Offering)>, CourseError>;

    /// The Items to put back on `today`, of `branch` or of all, from `offset` (item 26b).
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn to_put_back(
        &self,
        today: Date,
        branch: Option<BranchId>,
        offset: usize,
    ) -> Result<BackPage, CourseError>;

    /// The departments and the terms in use.
    ///
    /// # Errors
    ///
    /// [`CourseError::Unavailable`] when storage fails.
    fn course_words(&self) -> Result<CourseWords, CourseError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn change_course(
        &self,
        actor: StaffId,
        command: CourseCommand,
    ) -> Result<CourseOutput, CourseError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn offering() -> OfferingDetails {
        OfferingDetails {
            term: " 2026/1 ".to_owned(),
            class: String::new(),
            first: date(2026, 3, 1),
            last: Some(date(2026, 7, 12)),
            places: Some(40),
            instructors: vec![
                " Ana Lima ".to_owned(),
                String::new(),
                "Ana Lima".to_owned(),
            ],
            staff_note: String::new(),
            public_note: String::new(),
            is_on: true,
        }
    }

    #[test]
    fn an_offering_is_stored_trimmed_and_with_each_instructor_once() {
        let kept = offering().checked().unwrap();
        assert_eq!(kept.term, "2026/1");
        assert_eq!(kept.instructors, ["Ana Lima"]);
    }

    #[test]
    fn what_an_offering_cannot_say_is_refused() {
        let refused = |change: fn(&mut OfferingDetails)| {
            let mut details = offering();
            change(&mut details);
            details.checked().unwrap_err()
        };
        assert_eq!(
            refused(|details| details.last = Some(date(2026, 2, 28))),
            CourseRefusal::EndsBeforeItBegins
        );
        assert_eq!(
            refused(|details| details.places = Some(0)),
            CourseRefusal::Places
        );
        assert_eq!(
            refused(|details| details.instructors.clear()),
            CourseRefusal::Instructors
        );
        assert_eq!(
            refused(|details| {
                details.instructors = (0..=MAX_INSTRUCTORS).map(|n| n.to_string()).collect();
            }),
            CourseRefusal::Instructors
        );
        assert_eq!(
            refused(|details| details.staff_note = "x".repeat(MAX_NOTE_CHARS + 1)),
            CourseRefusal::LongNote
        );
        assert_eq!(
            refused(|details| details.class = "x".repeat(MAX_LABEL_CHARS + 1)),
            CourseRefusal::LongLabel
        );
    }

    #[test]
    fn a_rule_that_changes_nothing_is_refused_before_the_barcode_is_looked_for() {
        let command = CourseCommand::SetAside {
            offering: OfferingId(1),
            barcode: "0001".to_owned(),
            change: CourseChange::default(),
        };
        assert_eq!(command.checked(), Err(CourseRefusal::ChangesNothing));
    }

    fn course(id: i64, name: &str, details: Option<OfferingDetails>) -> Course {
        Course {
            id: CourseId(id),
            details: CourseDetails {
                department: "Matemática".to_owned(),
                number: format!("MAT {id}"),
                name: name.to_owned(),
            },
            row_version: 1,
            offerings: details
                .into_iter()
                .map(|details| Offering {
                    id: OfferingId(id),
                    course: CourseId(id),
                    details,
                    row_version: 1,
                    items: 0,
                    titles: 0,
                })
                .collect(),
        }
    }

    #[test]
    fn courses_in_force_come_first_and_a_search_ignores_accents_and_reads_instructors() {
        let all = || {
            vec![
                course(1, "Álgebra", None),
                course(2, "Topologia", Some(offering())),
                course(3, "Cálculo", None),
            ]
        };
        let ids = |page: CoursePage| page.courses.iter().map(|one| one.id.0).collect::<Vec<_>>();
        let today = date(2026, 4, 1);
        assert_eq!(ids(page_of(all(), "", today, 0)), [2, 1, 3]);
        assert_eq!(ids(page_of(all(), "", date(2026, 8, 1), 0)), [1, 3, 2]);
        assert_eq!(ids(page_of(all(), "calculo matematica", today, 0)), [3]);
        assert_eq!(ids(page_of(all(), "ana lima", today, 0)), [2]);
        assert_eq!(page_of(all(), "", today, 50).total, 3);
    }

    #[test]
    fn a_period_is_said_to_end_within_the_days_the_library_chose() {
        let courses = [
            course(1, "Álgebra", Some(offering())),
            course(2, "Topologia", None),
        ];
        let ending = |today, days| ending_soon(&courses, today, days).len();
        assert_eq!(ending(date(2026, 6, 27), 14), 0);
        assert_eq!(ending(date(2026, 6, 28), 14), 1);
        assert_eq!(ending(date(2026, 7, 12), 14), 1);
        assert_eq!(ending(date(2026, 7, 13), 14), 0);
        assert_eq!(ending(date(2026, 7, 12), 0), 0);
    }

    #[test]
    fn an_offering_switched_off_by_hand_holds_on_no_day() {
        let mut one = course(1, "Álgebra", Some(offering())).offerings.remove(0);
        assert!(one.holds_on(date(2026, 7, 12)));
        assert!(!one.holds_on(date(2026, 7, 13)));
        one.details.is_on = false;
        assert!(!one.holds_on(date(2026, 7, 12)));
    }
}
