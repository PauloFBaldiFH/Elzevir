// SPDX-License-Identifier: GPL-3.0-or-later
//! The warning that an enrolment is about to end, on the patron's record and in their
//! account (docs/specs/circulation/expiry-notices.md, items 11 to 13).

use elzevir_domain::patron::{enrolment_ends_soon, is_expired};
use elzevir_web_templates::I18n;
use jiff::civil::Date;

use crate::AppState;

/// An enrolment within the days the library chose.
pub(crate) struct Ending {
    ends: Date,
    /// Whether no loan is due after that day.
    limits_loans: bool,
}

impl Ending {
    /// `key` with the last day, then what it does to new loans.
    pub(crate) fn text(&self, t: &I18n, key: &str) -> String {
        let told = t.get_with(key, "date", &crate::patrons::shown(t, self.ends));
        if self.limits_loans {
            format!("{told} {}", t.get("enrolment-ending-loans"))
        } else {
            told
        }
    }
}

/// The warning of an enrolment that lasts until `expires`; none while the choices cannot
/// be read, as the record is still worth showing.
///
/// Koha: `Koha::Patron::is_going_to_expire`, of `members/moremember.pl`,
/// `circ/circulation.pl` and `opac/opac-user.pl`.
pub(crate) async fn warning(state: &AppState, expires: Date, today: Date) -> Option<Ending> {
    if is_expired(expires, today) {
        return None;
    }
    let settings = state.circulation_settings.clone()?;
    let policy = tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()?
        .ok()?;
    enrolment_ends_soon(expires, today, policy.notify_borrower_departure().value).then(|| Ending {
        ends: expires,
        limits_loans: policy.return_before_expiry().value,
    })
}
