// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the books taken home, and of what was refused.

use elzevir_app::home_delivery::{
    HomeDeliveryCommand, HomeDeliveryRefusal, MAX_TEXT, MAX_VISITS, Person, VisitDetails,
};
use elzevir_domain::home_delivery::{DayPart, MAX_WEEKS};
use elzevir_web_templates::I18n;
use jiff::civil::{Date, Weekday};

use crate::patrons::shown;

/// The name of a day of the week.
pub(super) fn weekday(t: &I18n, day: Weekday) -> String {
    t.get(&format!("calendar-weekday-{}", day.to_sunday_zero_offset()))
}

/// A part of a day.
pub(super) fn part(t: &I18n, part: DayPart) -> String {
    t.get(match part {
        DayPart::Morning => "at-home-part-morning",
        DayPart::Afternoon => "at-home-part-afternoon",
        DayPart::Evening => "at-home-part-evening",
    })
}

/// When a visit is: the day of the week, the day and the part of it.
pub(super) fn when(t: &I18n, day: Date, of_day: DayPart) -> String {
    t.get_texts(
        "at-home-visit-when",
        &[
            ("weekday", &weekday(t, day.weekday())),
            ("day", &shown(t, day)),
            ("part", &part(t, of_day)),
        ],
    )
}

/// Who helps in something, or that nobody does yet.
pub(super) fn person(t: &I18n, person: Option<&Person>) -> String {
    person.map_or_else(|| t.get("at-home-nobody-yet"), |person| person.name.clone())
}

/// Why something was refused: the fact, the value, and the next step.
pub(super) fn said(t: &I18n, refusal: HomeDeliveryRefusal) -> String {
    let most = |key: &str, most: usize| t.get_with(key, "most", &most.to_string());
    match refusal {
        HomeDeliveryRefusal::NotAgreed => t.get("at-home-refused-not-agreed"),
        HomeDeliveryRefusal::BadDay => t.get("at-home-refused-bad-day"),
        HomeDeliveryRefusal::BadWeeks => most("at-home-refused-bad-weeks", usize::from(MAX_WEEKS)),
        HomeDeliveryRefusal::BadDate => t.get("at-home-refused-bad-date"),
        HomeDeliveryRefusal::BadPart => t.get("at-home-refused-bad-part"),
        HomeDeliveryRefusal::TextTooLong => most("at-home-refused-text-too-long", MAX_TEXT),
        HomeDeliveryRefusal::UnknownPatron => t.get("at-home-refused-unknown-patron"),
        HomeDeliveryRefusal::AlreadyIn => t.get("at-home-refused-already-in"),
        HomeDeliveryRefusal::NotIn => t.get("at-home-refused-not-in"),
        HomeDeliveryRefusal::Stale => t.get("at-home-refused-stale"),
        HomeDeliveryRefusal::HelpsInNothing => t.get("at-home-refused-helps-in-nothing"),
        HomeDeliveryRefusal::NotAHelper => t.get("at-home-refused-not-a-helper"),
        HomeDeliveryRefusal::AskFirst => t.get("at-home-refused-ask-first"),
        HomeDeliveryRefusal::TooOld { days } => {
            t.get_numbers("at-home-refused-too-old", &[("days", u64::from(days))])
        }
        HomeDeliveryRefusal::AfterTheEnd { until } => {
            t.get_with("at-home-refused-after-the-end", "day", &shown(t, until))
        }
        HomeDeliveryRefusal::Taken => t.get("at-home-refused-taken"),
        HomeDeliveryRefusal::TooManyVisits => most("at-home-refused-too-many-visits", MAX_VISITS),
        HomeDeliveryRefusal::UnknownVisit => t.get("at-home-refused-unknown-visit"),
    }
}

/// What a command did, for the History (item 16).
pub(crate) fn logged(t: &I18n, command: &HomeDeliveryCommand) -> String {
    let visit = |key: &str, visit: &VisitDetails| {
        let when = visit
            .day_part()
            .map_or_else(|_| shown(t, visit.day), |part| when(t, visit.day, part));
        t.get_with(key, "when", &when)
    };
    match command {
        HomeDeliveryCommand::Join { .. } => t.get("trail-home-joined"),
        HomeDeliveryCommand::Change { .. } => t.get("trail-home-changed"),
        HomeDeliveryCommand::Agree { .. } => t.get("trail-home-agreed"),
        HomeDeliveryCommand::End { .. } => t.get("trail-home-ended"),
        HomeDeliveryCommand::Help {
            chooses, delivers, ..
        } => t.get(match (chooses, delivers) {
            (true, true) => "trail-home-helps-in-both",
            (true, false) => "trail-home-chooses",
            (false, _) => "trail-home-delivers",
        }),
        HomeDeliveryCommand::StopHelping { .. } => t.get("trail-home-stopped-helping"),
        HomeDeliveryCommand::AddVisit { visit: added, .. } => visit("trail-home-visit", added),
        HomeDeliveryCommand::ChangeVisit { visit: changed, .. } => {
            visit("trail-home-visit-changed", changed)
        }
        HomeDeliveryCommand::RemoveVisit { .. } => t.get("trail-home-visit-removed"),
    }
}
