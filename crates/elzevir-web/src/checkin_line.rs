// SPDX-License-Identifier: GPL-3.0-or-later
//! What a check-in found, said in one line that ends with what to do with the Item
//! (docs/specs/circulation/check-in.md, items 28 to 32). The check-in desk and the header's
//! result strip show the same line, and neither names the patron.

use std::sync::Arc;

use elzevir_app::item_status::StatusKind;
use elzevir_app::loans::{CheckedIn, CheckinRefusal, PatronHas};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::checkin::{Destination, LoanOutcome, LostOutcome};
use elzevir_domain::hold::{Found, HoldMatch};
use elzevir_web_templates::{DeskOption, I18n, Notice};
use jiff::tz::TimeZone;

use crate::AppState;
use crate::circulation::{fined, found_notices, money, ok, refused};
use crate::item_status::generic_key;
use crate::patrons::{clock, shown};

/// What the line says about the Item itself, read after the check-in.
#[derive(Default)]
pub(crate) struct ItemRead {
    /// The Instance's title.
    pub(crate) title: Option<String>,
    /// The page that counts its pieces, when it is a kit.
    pub(crate) count: Option<String>,
    /// The status that asks for a look before the Item goes back on the shelf.
    pub(crate) marked: Option<StatusKind>,
}

impl ItemRead {
    /// Reads the Item with this barcode. The check-in is already done, so a reading that
    /// fails leaves the line without a title instead of turning the answer into an error.
    pub(crate) async fn of(state: &AppState, barcode: &str) -> Self {
        let Some(statuses) = state.item_statuses.clone() else {
            return Self::default();
        };
        let (statuses, barcode) = (Arc::clone(&statuses), barcode.to_owned());
        let read = tokio::task::spawn_blocking(move || {
            let item = statuses.item_at_the_desk(&barcode).ok().flatten()?;
            let kit = statuses.item_pieces(item.item).ok().flatten();
            Some((item, kit.is_some_and(|kit| kit.is_kit())))
        })
        .await;
        let Ok(Some((item, is_kit))) = read else {
            return Self::default();
        };
        let marked = |kind: StatusKind| {
            item.statuses
                .iter()
                .any(|status| status.kind == kind && status.number != 0)
        };
        Self {
            marked: [StatusKind::Withdrawn, StatusKind::Damaged]
                .into_iter()
                .find(|kind| marked(*kind)),
            count: is_kit.then(|| crate::kit_pieces::address(&item.barcode)),
            title: Some(item.title),
        }
    }
}

/// The step that ends the line.
pub(crate) struct NextStep {
    /// What to do with the Item.
    pub(crate) text: String,
    /// Whether the Item does something other than go back on this branch's shelf.
    pub(crate) attention: bool,
}

fn branch_name(branches: &[DeskOption], id: BranchId) -> String {
    branches
        .iter()
        .find(|branch| branch.id == id.0)
        .map(|branch| branch.name.clone())
        .unwrap_or_default()
}

/// What the patron wrote about the loan that ended, told while the Item is in hand
/// (docs/specs/circulation/loan-notes.md, item 7).
fn patron_note(t: &I18n, done: &CheckedIn, zone: &TimeZone) -> Option<Notice> {
    let note = done.note.as_ref()?;
    let day = crate::loan_notes::day(t, note.at, zone);
    Some(refused(t.get_texts(
        "checkin-patron-note",
        &[("date", &day), ("note", &note.text)],
    )))
}

/// What the library wants told of who had the Item, without their name (check-in.md, items 31
/// and 33).
fn patron_has(t: &I18n, has: PatronHas) -> impl Iterator<Item = Notice> {
    let owes = (has.owes.0 > 0)
        .then(|| refused(t.get_with("checkin-patron-owes", "amount", &money(t, has.owes))));
    let waiting = (has.waiting > 0).then(|| {
        refused(t.get_numbers(
            "checkin-patron-holds-waiting",
            &[("holds", u64::from(has.waiting))],
        ))
    });
    owes.into_iter().chain(waiting)
}

/// Everything the check-in found, the return first.
pub(crate) fn facts(
    t: &I18n,
    barcode: &str,
    done: &CheckedIn,
    branches: &[DeskOption],
    zone: &TimeZone,
) -> Vec<Notice> {
    let mut notices = vec![match (done.loan, done.repeats) {
        (LoanOutcome::NotOnLoan, Some(at)) => ok(t.get_texts(
            "checkin-already-done",
            &[("barcode", barcode), ("time", &clock(t, at.time()))],
        )),
        (LoanOutcome::NotOnLoan, None) if done.from_partner.is_some() => {
            ok(t.get_with("checkin-done", "barcode", barcode))
        }
        (LoanOutcome::NotOnLoan, None) => ok(t.get_with("checkin-not-on-loan", "barcode", barcode)),
        (LoanOutcome::Ended { .. }, _) => ok(t.get_with("checkin-done", "barcode", barcode)),
        (LoanOutcome::KeptLost, _) => {
            refused(t.get_with("checkin-not-returned", "barcode", barcode))
        }
    }];
    notices
        .extend((done.from_partner.as_deref()).map(|book| crate::interlibrary::came_back(t, book)));
    if done.withdrawn {
        notices.push(refused(t.get("checkin-withdrawn")));
    }
    if done.local_use {
        notices.push(ok(t.get("checkin-local-use")));
    }
    if done.loan == (LoanOutcome::Ended { overdue: true }) {
        notices.push(refused(t.get("checkin-overdue")));
    }
    if let Some(parts) = &done.parts {
        notices.push(ok(t.get_with("checkin-parts", "parts", &parts.parts)));
        let missing = parts.missing.as_deref();
        notices
            .extend(missing.map(|pieces| refused(t.get_with("checkin-missing", "pieces", pieces))));
    }
    notices.extend(
        (done.in_kit.as_deref()).map(|kit| refused(t.get_with("checkin-in-kit", "kit", &kit.name))),
    );
    notices.extend(patron_note(t, done, zone));
    notices.extend(fined(t, (done.fine, done.fine_owed, done.overpaid)));
    match done.suspended_until() {
        Ok(Some(until)) => notices.push(refused(t.get_with(
            "checkin-suspended",
            "date",
            &shown(t, until),
        ))),
        Err(gap) => notices.push(refused(t.get_texts(
            "checkin-suspension-no-open-day",
            &[
                ("branch", &branch_name(branches, gap.branch)),
                ("date", &shown(t, gap.from)),
            ],
        ))),
        Ok(None) => {}
    }
    notices.extend(patron_has(t, done.patron_has));
    match done.lost {
        LostOutcome::Found => notices.push(ok(t.get("checkin-found"))),
        LostOutcome::StaysLost => notices.push(refused(t.get("checkin-kept-lost"))),
        LostOutcome::NotLost => {}
    }
    notices.extend(found_notices(t, &done.found));
    if done.cancelled_on_request.is_some() {
        notices.push(ok(t.get("checkin-hold-cancelled-on-request")));
    }
    if let Destination::Arrived { from } = done.destination {
        notices.push(ok(t.get_with(
            "checkin-arrived",
            "branch",
            &branch_name(branches, from),
        )));
    }
    if let Some(hold) = &done.hold {
        let pickup = branch_name(branches, hold.pickup);
        notices.push(refused(match hold.found {
            HoldMatch::Reserved(_) => t.get_with("checkin-hold-reserved", "branch", &pickup),
            HoldMatch::InTransit(_) => t.get_with("checkin-hold-in-transit", "branch", &pickup),
            HoldMatch::Waiting(_) => t.get("checkin-hold-waiting"),
        }));
        if let Some(note) = &hold.note {
            notices.push(refused(t.get_with("checkin-hold-note", "note", note)));
        }
    }
    notices.extend((done.course.as_deref()).map(|course| crate::courses::at_the_desk(t, course)));
    notices.extend((done.taken.as_deref()).map(|taken| crate::taken_items::at_the_desk(t, taken)));
    notices.extend(
        (done.partner_book.as_deref()).map(|book| crate::interlibrary::at_the_desk(t, book)),
    );
    if let Some((from, pickup)) = done.booked {
        let texts = [
            ("date", &*crate::bookings::when::begins(t, from)),
            ("branch", &branch_name(branches, pickup)),
        ];
        notices.push(refused(t.get_texts("checkin-booked", &texts)));
    }
    if let Some(aside) = done.set_aside {
        notices.push(ok(t.get("hold-set-aside-done")));
        notices.extend(crate::patron_holds::told_otherwise(t, aside.told));
    }
    notices
}

/// Whether the Item goes to the hold shelf of this branch, or was on it already.
pub(crate) fn waits_here(done: &CheckedIn) -> bool {
    done.set_aside.map_or_else(
        || {
            matches!(
                done.hold.as_ref().map(|hold| hold.found),
                Some(HoldMatch::Waiting(_))
            )
        },
        |aside| aside.found == Found::Waiting,
    )
}

/// What to do with the Item at `desk`: one step, the one that comes first. An Item that
/// stays lost goes nowhere, one that answers a hold is kept for it, unless it is on its way
/// to where that hold is picked up, one on its way to another branch goes on, and only then
/// it goes back on the shelf.
pub(crate) fn next_step(
    t: &I18n,
    done: &CheckedIn,
    branches: &[DeskOption],
    (desk, sets_aside, marked): (BranchId, bool, Option<StatusKind>),
) -> NextStep {
    let to = |key: &str, id: BranchId| t.get_with(key, "branch", &branch_name(branches, id));
    let attention = |text: String| NextStep {
        text,
        attention: true,
    };
    if done.lost == LostOutcome::StaysLost {
        return attention(t.get("checkin-next-stays-lost"));
    }
    if let Some(aside) = done.set_aside {
        return attention(match aside.expires_on {
            Some(until) if aside.found == Found::Waiting => {
                t.get_with("hold-set-aside-waiting", "date", &shown(t, until))
            }
            _ => to("hold-set-aside-transit", aside.pickup),
        });
    }
    // On its way to the pickup branch of its hold, the Item goes on (check-in.md, item 29).
    let travels_for_it = |branch: BranchId| {
        (done.hold.as_ref()).is_some_and(|hold| {
            matches!(hold.found, HoldMatch::InTransit(_)) && hold.pickup == branch
        })
    };
    match (done.destination, done.hold.as_ref().map(|hold| hold.found)) {
        (Destination::WrongBranch { to: branch }, _) if travels_for_it(branch) => {
            attention(to("checkin-wrong-branch", branch))
        }
        (_, Some(HoldMatch::Waiting(_))) => attention(t.get("checkin-next-hold-shelf")),
        (_, Some(_)) => attention(t.get(if sets_aside {
            "checkin-next-set-aside"
        } else {
            "checkin-next-keep-for-hold"
        })),
        (Destination::WrongBranch { to: branch }, None) => {
            attention(to("checkin-wrong-branch", branch))
        }
        (Destination::Sent { to: branch, .. }, None) => attention(to("checkin-send", branch)),
        (Destination::Needs { to: branch, .. }, None) => attention(to("checkin-needs", branch)),
        (Destination::Stays | Destination::Arrived { .. }, None) if done.partner_book.is_some() => {
            attention(t.get("checkin-next-partner-book"))
        }
        (Destination::Stays | Destination::Arrived { .. }, None) if done.booked.is_some() => {
            attention(t.get("checkin-next-booked"))
        }
        (Destination::Stays | Destination::Arrived { .. }, None) => match marked {
            Some(kind) => {
                attention(t.get_with("checkin-next-look", "status", &t.get(generic_key(kind))))
            }
            None => NextStep {
                text: to("checkin-next-shelve", desk),
                attention: false,
            },
        },
    }
}

/// What to do after a refusal, when its own sentence does not say it.
pub(crate) fn refused_next_step(
    t: &I18n,
    refusal: &CheckinRefusal,
    branches: &[DeskOption],
) -> Option<String> {
    match refusal {
        CheckinRefusal::UnknownBarcode => Some(t.get("checkin-next-unknown-barcode")),
        CheckinRefusal::Withdrawn => Some(t.get("checkin-next-withdrawn")),
        CheckinRefusal::ReturnElsewhere(branch) | CheckinRefusal::TransferLimit(branch) => {
            Some(t.get_with(
                "checkin-next-return-at",
                "branch",
                &branch_name(branches, *branch),
            ))
        }
        CheckinRefusal::PartsToCheck(_) => Some(t.get("checkin-next-parts-to-check")),
        CheckinRefusal::ReturnedInFuture(_) | CheckinRefusal::ReturnedBeforeCheckout(_) => None,
    }
}

/// The notices of a check-in on the patron's record: the same facts and, when the Item does
/// not simply go back on the shelf, the step.
pub(crate) fn card_notices(
    state: &AppState,
    barcode: &str,
    done: &CheckedIn,
    branches: &[DeskOption],
) -> Vec<Notice> {
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    let mut notices = facts(t, barcode, done, branches, zone);
    let desk = BranchId(0);
    let step = next_step(t, done, branches, (desk, false, None));
    if step.attention {
        notices.push(refused(step.text));
    }
    notices
}
