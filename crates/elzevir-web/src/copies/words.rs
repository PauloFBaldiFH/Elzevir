// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages call the parts of a copy from our own shelves
//! (docs/specs/circulation/article-copies.md).

use elzevir_app::interlibrary::copies::{
    CopyCommand, CopyRefusal, CopyRow, CopyShow, CopyStep, MAX_FILES,
};
use elzevir_app::interlibrary::requests::{RequestField, RequestRefusal};
use elzevir_domain::article_copies::CopyFormat;
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::{Direction, RequestState, Step};
use elzevir_domain::interlibrary_limits::AskBar;
use elzevir_web_templates::I18n;

use crate::circulation::money;
use crate::interlibrary::words as shared;
use crate::patrons::shown;

/// Where a copy is, and the class of its chip on the OPAC.
pub(super) const fn state(state: RequestState) -> (&'static str, &'static str) {
    match state {
        RequestState::Asked => ("copies-state-asked", "status-scheduled"),
        RequestState::Approved => ("copies-state-approved", "status-scheduled"),
        // The others that are open are never of a copy from our shelves.
        RequestState::Sent
        | RequestState::Promised
        | RequestState::Received
        | RequestState::AtPartner
        | RequestState::CameBack
        | RequestState::SentBack => ("copies-state-making", "status-scheduled"),
        RequestState::Delivered => ("copies-state-ready", "status-published"),
        RequestState::Refused => ("copies-state-refused", "status-expired"),
        RequestState::Cancelled => ("copies-state-cancelled", "status-expired"),
    }
}

/// The name of a part of the queue, and what the address calls it.
pub(super) const fn tab(show: CopyShow) -> (&'static str, &'static str) {
    match show {
        CopyShow::Asked => ("pedidas", "copies-tab-asked"),
        CopyShow::ToMake => ("a-fazer", "copies-tab-to-make"),
        CopyShow::BeingMade => ("fazendo", "copies-tab-making"),
        CopyShow::Ended => ("encerradas", "copies-tab-ended"),
    }
}

/// What the form of a step sends, and the text of its button; `None` for a step a copy from
/// our shelves never takes.
pub(super) const fn step(step: Step) -> Option<(&'static str, &'static str)> {
    Some(match step {
        Step::Approve => ("aprovar", "copies-do-approve"),
        Step::Make => ("fazer", "copies-do-make"),
        Step::Deliver => ("entregar", "copies-do-deliver"),
        Step::Refuse => ("recusar", "copies-do-refuse"),
        Step::Cancel => ("cancelar", "copies-do-cancel"),
        Step::Ask
        | Step::PartnerAccepts
        | Step::PartnerRefuses
        | Step::Receive
        | Step::SendBack
        | Step::Send
        | Step::Lose
        | Step::Reopen => return None,
    })
}

pub(crate) const fn format(format: CopyFormat) -> &'static str {
    match format {
        CopyFormat::Paper => "copies-paper",
        CopyFormat::File => "copies-file",
    }
}

/// The number of a copy, and how it is made.
pub(super) fn about(t: &I18n, row: &CopyRow) -> String {
    t.get_texts(
        "copies-about",
        &[
            ("number", &row.id.0.to_string()),
            ("format", &t.get(format(row.kept.format))),
        ],
    )
}

/// What one costs, said before it is asked for (item 6).
pub(super) fn fee(t: &I18n, fee: Option<Money>) -> String {
    match fee {
        Some(amount) => t.get_with("copies-fee", "amount", &money(t, amount)),
        None => t.get("copies-no-fee"),
    }
}

/// The label of a field, as the form of a copy calls it.
pub(super) const fn field(field: RequestField) -> &'static str {
    match field {
        RequestField::Title => "copies-title-of",
        RequestField::Year => "copies-date",
        RequestField::Chapters => "copies-chapters",
        other => shared::field(other),
    }
}

/// Why nothing was written, and what to do about it.
pub(crate) fn refusal(t: &I18n, refusal: &RequestRefusal) -> String {
    match refusal {
        RequestRefusal::Copy(why) => of_copy(t, why),
        RequestRefusal::NotNow {
            step: tried,
            state: at,
        } => {
            let tried = step(*tried).map_or_else(String::new, |(_, label)| t.get(label));
            let at = t.get(state(*at).0);
            t.get_texts("ill-refused-now", &[("step", &tried), ("state", &at)])
        }
        RequestRefusal::Ended(at) => {
            t.get_with("copies-refused-ended", "state", &t.get(state(*at).0))
        }
        RequestRefusal::MayNotAsk(AskBar::Expired(day)) => {
            t.get_with("copies-refused-expired", "day", &shown(t, *day))
        }
        other => shared::refusal(t, Direction::Shelf, other),
    }
}

fn of_copy(t: &I18n, why: &CopyRefusal) -> String {
    match why {
        CopyRefusal::UnknownTitle => t.get("copies-refused-title"),
        CopyRefusal::NotOfThis => t.get("copies-refused-not-of-this"),
        CopyRefusal::ChooseItem => t.get("copies-refused-choose-item"),
        CopyRefusal::TitleAlone => t.get("copies-refused-title-alone"),
        CopyRefusal::NotThisItem => t.get("copies-refused-not-this-item"),
        CopyRefusal::OverLimit(limit) => {
            t.get_numbers("copies-refused-limit", &[("limit", u64::from(*limit))])
        }
        CopyRefusal::FeeNow(now) => t.get_with("copies-refused-fee", "fee", &fee(t, *now)),
        CopyRefusal::NotThisWay(tried) => {
            t.get_with("copies-refused-way", "format", &t.get(format(*tried)))
        }
        CopyRefusal::Wanted(missing) => {
            t.get_with("copies-refused-wanted", "field", &t.get(field(*missing)))
        }
        CopyRefusal::BadFile => t.get_with("copies-refused-file", "most", &MAX_FILES.to_string()),
    }
}

/// What a command did, for the History, which names no patron (item 23).
pub(crate) fn logged(t: &I18n, command: &CopyCommand) -> String {
    match command {
        CopyCommand::Ask { asked, desk, .. } => {
            let key = if desk.is_some() {
                "trail-copies-asked"
            } else {
                "trail-copies-own-asked"
            };
            t.get_with(key, "title", asked.details.work.title.trim())
        }
        CopyCommand::Take { step: taken, .. } => match taken {
            CopyStep::Approve => t.get("trail-copies-approved"),
            CopyStep::Make => t.get("trail-copies-made"),
            CopyStep::Deliver { .. } => t.get("trail-copies-delivered"),
            CopyStep::Refuse { reason } => t.get_with("trail-copies-refused", "reason", reason),
            CopyStep::Cancel { reason } => t.get_with("trail-copies-cancelled", "reason", reason),
        },
        CopyCommand::Change { .. } => t.get("trail-copies-changed"),
        CopyCommand::Comment { .. } => t.get("trail-copies-commented"),
        CopyCommand::GiveUp { .. } => t.get("trail-copies-gave-up"),
    }
}
