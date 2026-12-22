// SPDX-License-Identifier: GPL-3.0-or-later
//! The due date chosen at the desk (docs/specs/circulation/checkout.md, items 33 to 36):
//! what the checkout form posts, and what the record shows in the answer. A date kept for
//! the service lives beside its pointer in the session, and goes with it.

use axum::http::HeaderMap;
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::ChosenDueField;
use jiff::civil::Date;

use crate::AppState;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie};

/// The date in the "Return by" field, and whether it stays for the next readings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ChosenDue {
    pub(crate) day: Option<Date>,
    pub(crate) keep: bool,
}

impl ChosenDue {
    /// The field as posted; `None` when it holds something that is not a date, which must
    /// not lend with the loan period instead.
    pub(crate) fn posted(due: &str, keep: bool) -> Option<Self> {
        let day = match due.trim() {
            "" => None,
            typed => Some(typed.parse().ok()?),
        };
        Some(Self {
            day,
            keep: keep && day.is_some(),
        })
    }

    /// What stays in the field once a checkout went through. The date of a list of codes
    /// waits with the codes in `left`, which were not lent yet.
    pub(crate) fn after_checkout(self, left: &str) -> Self {
        if self.keep || !left.trim().is_empty() {
            self
        } else {
            Self::default()
        }
    }
}

/// The field the record of `id` shows, for who may choose the date: the one `answered`
/// leaves, or the one the service keeps. The answer also updates what the service keeps.
pub(crate) fn field(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    (id, answered): (PatronId, Option<ChosenDue>),
) -> Option<ChosenDueField> {
    if !session.identity.can(Permission::ChooseDueDate) {
        return None;
    }
    let shown = if let Some(chosen) = answered {
        if let Some(cookie) = cookie(headers, SESSION_COOKIE) {
            let kept = chosen.day.filter(|_| chosen.keep);
            state
                .inner
                .sessions
                .keep_due(&cookie, &session.identity, id, kept);
        }
        chosen
    } else {
        let kept = session.kept_due.filter(|_| session.serving == Some(id));
        ChosenDue {
            day: kept,
            keep: kept.is_some(),
        }
    };
    Some(ChosenDueField {
        day: shown.day.map(|day| day.to_string()).unwrap_or_default(),
        keep: shown.keep,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::ChosenDue;

    #[test]
    fn a_field_that_is_not_a_date_is_not_an_empty_one() {
        assert_eq!(ChosenDue::posted(" ", true), Some(ChosenDue::default()));
        assert_eq!(ChosenDue::posted("tomorrow", false), None);
        let day = Some(date(2027, 1, 15));
        let once = ChosenDue::posted("2027-01-15", false).unwrap();
        assert_eq!(once, ChosenDue { day, keep: false });
        assert_eq!(once.after_checkout(""), ChosenDue::default());
        assert_eq!(once.after_checkout("0002"), once);
        let kept = ChosenDue::posted("2027-01-15", true).unwrap();
        assert_eq!(kept.after_checkout(""), ChosenDue { day, keep: true });
    }
}
