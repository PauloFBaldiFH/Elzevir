// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the courses, of their periods, and of what was refused.

use elzevir_app::catalog::CodeLists;
use elzevir_app::courses::{
    CourseCommand, CourseRefusal, CourseReturn, MAX_INSTRUCTORS, MAX_LABEL_CHARS, MAX_NAME_CHARS,
    MAX_NOTE_CHARS, MAX_PLACES, Offering, OfferingDetails, WhichItem,
};
use elzevir_app::items::{GridItem, ItemCourse};
use elzevir_app::reading_lists::{ListChange, MAX_ENTRIES, Wanted};
use elzevir_domain::course_rule::{ChangedValue, CourseChange, CourseDays};
use elzevir_web_templates::{I18n, Notice};
use jiff::civil::Date;

use crate::circulation::{ok, refused};
use crate::patrons::shown;

/// The days from `first` to `last`, or with no end.
pub(crate) fn days(t: &I18n, first: Date, last: Option<Date>) -> String {
    match last {
        Some(last) => t.get_texts(
            "courses-days-until",
            &[("first", &shown(t, first)), ("last", &shown(t, last))],
        ),
        None => t.get_with("courses-days-open", "first", &shown(t, first)),
    }
}

/// How a period is called: its term and its class, or else its days.
pub(super) fn period(t: &I18n, details: &OfferingDetails) -> String {
    let named = [&details.term, &details.class];
    let named: Vec<&str> = named
        .into_iter()
        .map(String::as_str)
        .filter(|text| !text.is_empty())
        .collect();
    if named.is_empty() {
        days(t, details.first, details.last)
    } else {
        named.join(" · ")
    }
}

/// Whether the period is in force on `today`, and what comes next.
pub(super) fn state(t: &I18n, offering: &Offering, today: Date) -> String {
    let details = &offering.details;
    if !details.is_on {
        return t.get("courses-state-off");
    }
    if today < details.first {
        return t.get_with("courses-state-next", "date", &shown(t, details.first));
    }
    match details.last {
        Some(last) if last < today => t.get_with("courses-state-ended", "date", &shown(t, last)),
        Some(last) => t.get_with("courses-state-until", "date", &shown(t, last)),
        None => t.get("courses-state-on"),
    }
}

/// The name of one of the values a course changes.
pub(super) fn value(t: &I18n, value: ChangedValue) -> String {
    t.get(match value {
        ChangedValue::Policy => "courses-policy",
        ChangedValue::Location => "courses-location",
        ChangedValue::Collection => "courses-collection",
    })
}

/// Why a command was refused: the fact, the value, its source, and the next step.
pub(super) fn said(t: &I18n, refusal: &CourseRefusal) -> Notice {
    let most = |key: &str, most: usize| counted(t, key, most);
    refused(match refusal {
        CourseRefusal::UnknownCourse => t.get("courses-refused-unknown-course"),
        CourseRefusal::UnknownOffering => t.get("courses-refused-unknown-period"),
        CourseRefusal::BadName => most("courses-refused-name", MAX_NAME_CHARS),
        CourseRefusal::LongLabel => most("courses-refused-label", MAX_LABEL_CHARS),
        CourseRefusal::LongNote => most("courses-refused-note", MAX_NOTE_CHARS),
        CourseRefusal::Instructors => most("courses-refused-teachers", MAX_INSTRUCTORS),
        CourseRefusal::Places => t.get_numbers(
            "courses-refused-places",
            &[("count", u64::from(MAX_PLACES))],
        ),
        CourseRefusal::EndsBeforeItBegins => t.get("courses-refused-days"),
        CourseRefusal::Stale => t.get("courses-refused-stale"),
        CourseRefusal::HasOfferings(kept) => {
            t.get_numbers("courses-refused-has-periods", &[("count", *kept)])
        }
        CourseRefusal::UnknownBarcode(barcode) => {
            t.get_with("courses-refused-barcode", "barcode", barcode)
        }
        CourseRefusal::NowhereToGo(item) => t.get_with("courses-refused-nowhere", "item", item),
        CourseRefusal::NotAside => t.get("courses-refused-not-aside"),
        CourseRefusal::ChangesNothing => t.get("courses-refused-changes-nothing"),
        CourseRefusal::AlreadyAside(item) => t.get_with("courses-refused-already", "item", item),
        CourseRefusal::UnknownValue(which) => {
            t.get_with("courses-refused-unknown-value", "value", &value(t, *which))
        }
        CourseRefusal::OfAnotherBranch {
            item,
            value: which,
            home,
        } => t.get_texts(
            "courses-refused-other-branch",
            &[("item", item), ("value", &value(t, *which)), ("home", home)],
        ),
        CourseRefusal::KeptApart(item) => t.get_with("courses-refused-kept-apart", "item", item),
        CourseRefusal::BadTitle => t.get("reading-list-refused-title"),
        CourseRefusal::NotInCatalog(typed) => {
            t.get_with("reading-list-refused-not-found", "typed", typed)
        }
        CourseRefusal::SeveralRecords(typed) => {
            t.get_with("reading-list-refused-several", "typed", typed)
        }
        CourseRefusal::AlreadyInList(title) => {
            t.get_with("reading-list-refused-already", "title", title)
        }
        CourseRefusal::FullList => most("reading-list-refused-full", MAX_ENTRIES),
        CourseRefusal::UnknownEntry => t.get("reading-list-refused-unknown"),
        CourseRefusal::WhichEdition => t.get("reading-list-refused-which"),
        CourseRefusal::Disagrees(conflict) => t.get_texts(
            "courses-refused-disagrees",
            &[
                ("item", &conflict.item),
                ("course", &conflict.course),
                ("days", &held(t, conflict.days)),
                ("value", &value(t, conflict.value)),
                ("says", &conflict.says),
            ],
        ),
    })
}

/// The days in words.
pub(crate) fn held(t: &I18n, held: CourseDays) -> String {
    days(t, held.first(), held.last())
}

fn counted(t: &I18n, key: &str, count: usize) -> String {
    super::counted(t, key, count)
}

/// What each course the Item is aside for changes about it, and in which days (item 23).
pub(crate) fn of_item(t: &I18n, item: &GridItem, codes: &CodeLists) -> Vec<String> {
    let named = item.fields.barcode.clone();
    let named = named.unwrap_or_else(|| item.id.0.to_string());
    let line = |one: &ItemCourse| {
        let change = one.rule.change;
        let changes: Vec<String> = [
            (
                ChangedValue::Policy,
                change.policy.map(|id| codes.policy(id)),
            ),
            (
                ChangedValue::Location,
                change.location.map(|id| codes.location(id)),
            ),
            (
                ChangedValue::Collection,
                change.collection.map(|id| codes.collection(id)),
            ),
        ]
        .into_iter()
        .filter_map(|(which, to)| {
            let what = value(t, which);
            to.map(|to| t.get_texts("items-course-change", &[("what", &what), ("value", to)]))
        })
        .collect();
        t.get_texts(
            "items-course-line",
            &[
                ("item", &named),
                ("course", &one.course),
                ("days", &held(t, one.rule.days)),
                ("changes", &changes.join("; ")),
            ],
        )
    };
    item.courses.iter().map(line).collect()
}

/// Where the course of an Item just returned says it goes (item 26d).
pub(crate) fn at_the_desk(t: &I18n, said: &CourseReturn) -> Notice {
    let named: Vec<&str> = [&said.location, &said.collection]
        .into_iter()
        .filter_map(|name| name.as_deref())
        .collect();
    let place = if named.is_empty() {
        t.get("courses-back-general")
    } else {
        named.join(" · ")
    };
    let last = said.last.map(|last| shown(t, last));
    let texts = [("course", said.course.as_str()), ("place", place.as_str())];
    ok(match (said.went_back, last) {
        (true, _) => t.get_texts("checkin-course-ended", &texts),
        (false, None) => t.get_texts("checkin-course", &texts),
        (false, Some(last)) => {
            let [course, place] = texts;
            t.get_texts("checkin-course-until", &[course, place, ("date", &last)])
        }
    })
}

/// What a command did, for the History (item 22); `course` names the period of an Item.
pub(crate) fn logged(t: &I18n, command: &CourseCommand, course: Option<&str>) -> String {
    let named = |key: &str, name: &str| t.get_with(key, "name", name.trim());
    let of = |key: &str, details: &OfferingDetails| {
        let lasts = days(t, details.first, details.last);
        t.get_texts(key, &[("name", details.term.trim()), ("days", &lasts)])
    };
    let gone = || t.get("trail-courses-unknown");
    let course = course.map_or_else(gone, str::to_owned);
    match command {
        CourseCommand::AddCourse(details) => named("trail-courses-added", &details.title()),
        CourseCommand::ChangeCourse { details, .. } => {
            named("trail-courses-changed", &details.title())
        }
        CourseCommand::DeleteCourse { .. } => t.get("trail-courses-deleted"),
        CourseCommand::AddOffering { details, .. } => of("trail-courses-period-added", details),
        CourseCommand::ChangeOffering { details, .. } if !details.is_on => {
            of("trail-courses-period-off", details)
        }
        CourseCommand::ChangeOffering { details, .. } => {
            of("trail-courses-period-changed", details)
        }
        CourseCommand::DeleteOffering { .. } => t.get("trail-courses-period-deleted"),
        CourseCommand::CopyOffering { details, .. } => of("trail-courses-copied", details),
        CourseCommand::PutBack { which, .. } => {
            let item = match which {
                WhichItem::Barcode(barcode) => barcode.trim().to_owned(),
                WhichItem::Item(item) => {
                    t.get_with("trail-courses-item-number", "number", &item.0.to_string())
                }
            };
            t.get_with("trail-courses-put-back", "item", &item)
        }
        CourseCommand::SetAside {
            barcode, change, ..
        } => t.get_texts(
            "trail-courses-aside",
            &[
                ("barcode", barcode.trim()),
                ("course", &course),
                ("values", &values(t, *change)),
            ],
        ),
        CourseCommand::ChangeRule { item, change, .. } => t.get_texts(
            "trail-courses-rule",
            &[
                ("item", &item.0.to_string()),
                ("course", &course),
                ("values", &values(t, *change)),
            ],
        ),
        CourseCommand::TakeOut { item, .. } => t.get_texts(
            "trail-courses-taken-out",
            &[("item", &item.0.to_string()), ("course", &course)],
        ),
        CourseCommand::List { change, .. } => listed(t, change, &course),
    }
}

/// What was done to a reading list, for the History.
fn listed(t: &I18n, change: &ListChange, course: &str) -> String {
    let of = |key: &str, entry: i64| {
        t.get_texts(key, &[("entry", &entry.to_string()), ("course", course)])
    };
    match change {
        ListChange::Add { wanted, .. } => {
            let title = match wanted {
                Wanted::Typed { typed: title, .. } | Wanted::Text(title) => title.trim().to_owned(),
                Wanted::Record { instance, .. } => t.get_with(
                    "trail-courses-list-record",
                    "number",
                    &instance.0.to_string(),
                ),
            };
            let said = [("course", course), ("title", title.as_str())];
            t.get_texts("trail-courses-list-added", &said)
        }
        ListChange::Change { entry, .. } | ListChange::AnyEdition { entry, .. } => {
            of("trail-courses-list-changed", entry.0)
        }
        ListChange::Move { entry, .. } => of("trail-courses-list-moved", entry.0),
        ListChange::Remove { entry } => of("trail-courses-list-removed", entry.0),
    }
}

/// Which values a rule changes.
fn values(t: &I18n, change: CourseChange) -> String {
    [
        (change.policy.is_some(), ChangedValue::Policy),
        (change.location.is_some(), ChangedValue::Location),
        (change.collection.is_some(), ChangedValue::Collection),
    ]
    .into_iter()
    .filter(|(changes, _)| *changes)
    .map(|(_, which)| value(t, which))
    .collect::<Vec<_>>()
    .join(", ")
}
