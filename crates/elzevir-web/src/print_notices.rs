// SPDX-License-Identifier: GPL-3.0-or-later
//! The text of a notice, and the screen of printed notices: the ones pending, ready to
//! print, and marked as sent once printed (docs/specs/circulation/notices.md, items 31 to 33).

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::loans::ScheduledRenewal;
use elzevir_app::notices::{
    NoticeAbout, NoticeId, NoticeItem, NoticeOutcome, OverdueReport, PassedOnReport, PendingNotice,
    RequestAbout, SuggestionHold,
};
use elzevir_domain::account::PaymentKind;
use elzevir_domain::auto_renewal::{AutoRenewal, AutoRenewalRefusal};
use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::notice::NoticeLevel;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind, fill};
use elzevir_domain::suggestion::SuggestionDecision;
use elzevir_domain::work_notices::WorkNotice;
use elzevir_web_templates::{I18n, PrintedNotice, StaffPrintNotices};
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::account_messages::payment_lines;
use crate::circulation::{money, now, open};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::{AppState, render};

const PATH: &str = "/equipe/circulacao/avisos";

/// Most notices one page shows and one press marks.
const PAGE: usize = 200;

/// The line of an Item set aside, with the desk where it waits when its branch has several.
fn held_item_line(t: &I18n, item: &NoticeItem) -> String {
    let title = ("title", item.title.as_str());
    let barcode = ("barcode", item.barcode.as_str());
    item.desk.as_deref().map_or_else(
        || t.get_texts("notice-hold-item", &[title, barcode]),
        |desk| t.get_texts("notice-hold-item-desk", &[title, barcode, ("desk", desk)]),
    )
}

/// The subject and the text of a notice, in the language of `t`.
#[must_use]
pub fn notice_text(t: &I18n, notice: &PendingNotice, time_zone: &TimeZone) -> (String, String) {
    // An overdue Item "was due"; one due soon or today "is due".
    let due_key = match notice.about {
        NoticeAbout::Advance
        | NoticeAbout::Due
        | NoticeAbout::AutoRenewal
        | NoticeAbout::Renewed
        | NoticeAbout::AskedBack
        | NoticeAbout::Checkout => "notice-due-item",
        NoticeAbout::Overdue(_)
        | NoticeAbout::HoldWaiting(_)
        | NoticeAbout::Checkin
        | NoticeAbout::Suggestion(_)
        | NoticeAbout::SerialIssue(_)
        | NoticeAbout::HoldReminder(_)
        | NoticeAbout::EnrolmentEnding(_)
        | NoticeAbout::EnrolmentRenewed(_)
        | NoticeAbout::HoldCancelled(_)
        | NoticeAbout::HoldPlaced(_)
        | NoticeAbout::LoanNote(_)
        | NoticeAbout::Request(_)
        | NoticeAbout::Booking(_)
        | NoticeAbout::Work(_)
        | NoticeAbout::Welcome(_)
        | NoticeAbout::PasswordChange
        | NoticeAbout::Payment(_) => "notice-overdue-item",
    };
    let item_line = |item: &NoticeItem| {
        let Some(due) = &item.due else {
            return held_item_line(t, item);
        };
        let date = shown(t, due.with_time_zone(time_zone.clone()).date());
        let (key, reason) = item.renewal.map_or((due_key, None), renewal_line);
        let reason = reason.map(|reason| t.get(reason)).unwrap_or_default();
        t.get_texts(
            key,
            &[
                ("title", &item.title),
                ("barcode", &item.barcode),
                ("date", &date),
                ("reason", &reason),
            ],
        )
    };
    let mut lines = notice.items.iter().map(item_line).collect::<Vec<_>>();
    if notice.left_out > 0 {
        lines.push(t.get_numbers("notice-items-left-out", &[("count", notice.left_out)]));
    }
    let items = lines.join("\n");
    let text = notice
        .text
        .clone()
        .unwrap_or_else(|| built_in_text(t, notice_kind(&notice.about)));
    let filled = values_of(t, notice, &items);
    let values = filled
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect::<Vec<_>>();
    (fill(&text.subject, &values), fill(&text.body, &values))
}

/// The subject and the text of what a branch is told about its overdue notices that wait on
/// paper for want of an e-mail address (notices.md, item 33d).
#[must_use]
pub fn overdue_report_text(t: &I18n, report: &OverdueReport) -> (String, String) {
    let said = |key| {
        t.get_count_and_texts(
            key,
            ("count", report.notices),
            &[("library", &report.library)],
        )
    };
    (
        said("notice-overdue-report-subject"),
        said("notice-overdue-report-body"),
    )
}

/// The subject and the text of what a branch is told about the Items of its hold shelf that
/// passed to the next hold (holds.md, item 18b.6).
#[must_use]
pub fn passed_on_report_text(t: &I18n, report: &PassedOnReport) -> (String, String) {
    let said = |key| {
        t.get_count_and_texts(
            key,
            ("count", report.items),
            &[("library", &report.library)],
        )
    };
    (
        said("notice-passed-on-report-subject"),
        said("notice-passed-on-report-body"),
    )
}

/// The kind of text a notice takes.
#[must_use]
pub(crate) const fn notice_kind(about: &NoticeAbout) -> NoticeTextKind {
    match about {
        NoticeAbout::Overdue(level) => NoticeTextKind::Overdue(*level),
        NoticeAbout::HoldWaiting(_) => NoticeTextKind::Hold,
        NoticeAbout::Advance => NoticeTextKind::Advance,
        NoticeAbout::Due => NoticeTextKind::Due,
        NoticeAbout::AutoRenewal => NoticeTextKind::AutoRenewal,
        NoticeAbout::Checkout => NoticeTextKind::Checkout,
        NoticeAbout::Checkin => NoticeTextKind::Checkin,
        NoticeAbout::Suggestion(about) => NoticeTextKind::Suggestion(about.decision),
        NoticeAbout::SerialIssue(_) => NoticeTextKind::SerialAlert,
        NoticeAbout::EnrolmentEnding(_) => NoticeTextKind::EnrolmentEnding,
        NoticeAbout::EnrolmentRenewed(_) => NoticeTextKind::EnrolmentRenewed,
        NoticeAbout::HoldCancelled(_) => NoticeTextKind::HoldCancelled,
        NoticeAbout::HoldReminder(_) => NoticeTextKind::HoldReminder,
        NoticeAbout::Renewed => NoticeTextKind::Renewed,
        NoticeAbout::AskedBack => NoticeTextKind::AskedBack,
        NoticeAbout::LoanNote(_) => NoticeTextKind::LoanNote,
        NoticeAbout::Request(about) => NoticeTextKind::Request(about.notice),
        NoticeAbout::Booking(about) => NoticeTextKind::Booking(about.notice),
        NoticeAbout::Work(about) => NoticeTextKind::Work(about.notice),
        NoticeAbout::HoldPlaced(about) => {
            if about.to_library {
                NoticeTextKind::HoldPlacedToLibrary
            } else {
                NoticeTextKind::HoldPlaced
            }
        }
        NoticeAbout::Welcome(_) => NoticeTextKind::Welcome,
        NoticeAbout::PasswordChange => NoticeTextKind::PasswordChange,
        NoticeAbout::Payment(about) => match about.kind {
            PaymentKind::Writeoff => NoticeTextKind::Writeoff,
            PaymentKind::Payment | PaymentKind::Replacement | PaymentKind::Compensation => {
                NoticeTextKind::Payment
            }
        },
    }
}

/// The value of each placeholder of a notice, with `items` already written: how people reach
/// the branch, empty for what it does not have; the last day of
/// a hold or of an enrolment, a suggestion's title, author and reason, the last two said as not given when
/// empty (docs/specs/acquisitions/suggestions.md, item 24), and a serial issue's title,
/// number, published date, said as not given when unknown, and branch
/// (docs/specs/serials/history-and-alerts.md, item 27); the card number of a welcome, and
/// the amount and the debits of a payment (docs/specs/circulation/account-messages.md).
pub(crate) fn values_of(
    t: &I18n,
    notice: &PendingNotice,
    items: &str,
) -> Vec<(&'static str, String)> {
    let mut values = vec![
        ("name", notice.name.clone()),
        ("library", notice.library.clone()),
        ("items", items.to_owned()),
    ];
    let contact = &notice.contact;
    for (name, value) in [
        ("address", &contact.address),
        ("phone", &contact.phone),
        ("email", &contact.email),
        ("site", &contact.url),
    ] {
        values.push((name, value.clone().unwrap_or_default()));
    }
    match &notice.about {
        NoticeAbout::HoldWaiting(day)
        | NoticeAbout::HoldReminder(day)
        | NoticeAbout::EnrolmentEnding(day)
        | NoticeAbout::EnrolmentRenewed(day) => {
            values.push(("date", shown(t, *day)));
        }
        NoticeAbout::Suggestion(about) => {
            let given = |value: &Option<String>, missing: &str| {
                value.clone().unwrap_or_else(|| t.get(missing))
            };
            values.push(("title", about.title.clone()));
            values.push((
                "author",
                given(&about.author, "notice-suggestion-no-author"),
            ));
            values.push((
                "reason",
                given(&about.reason, "notice-suggestion-no-reason"),
            ));
            values.push((
                "hold",
                about.hold.map_or_else(String::new, |hold| {
                    t.get(match hold {
                        SuggestionHold::Offered => "notice-suggestion-hold-offered",
                        SuggestionHold::Placed => "notice-suggestion-hold-placed",
                    })
                }),
            ));
        }
        NoticeAbout::SerialIssue(about) => {
            let published = about
                .published
                .map_or_else(|| t.get("notice-serial-alert-no-date"), |day| shown(t, day));
            values.push(("title", about.title.clone()));
            values.push(("issue", about.issue.clone()));
            values.push(("published", published));
            values.push(("branch", about.branch.clone()));
        }
        NoticeAbout::HoldCancelled(about) => {
            values.push(("title", about.title.clone()));
            values.push(("reason", about.reason.clone()));
        }
        NoticeAbout::HoldPlaced(about) => {
            values.push(("title", about.title.clone()));
            values.push(("pickup", about.pickup.clone()));
            values.push(("card", about.card.clone()));
        }
        NoticeAbout::LoanNote(about) => {
            values.push(("title", about.title.clone()));
            values.push(("barcode", about.barcode.clone()));
            values.push(("note", about.note.clone()));
        }
        NoticeAbout::Request(about) => values.extend(request_values(t, about)),
        NoticeAbout::Booking(about) => {
            values.push(("title", about.title.clone()));
            let (first, last) = crate::bookings::when::ends(t, &about.period);
            values.push(("first", first));
            values.push(("last", last));
            let reason = about.reason.clone();
            values.push((
                "reason",
                reason.unwrap_or_else(|| t.get("notice-suggestion-no-reason")),
            ));
        }
        NoticeAbout::Work(about) => {
            values.push(("title", about.title.clone()));
            let said = match &*about.said {
                "" => t.get("notice-work-no-message"),
                said => said.to_owned(),
            };
            values.push(("message", said));
            let opens = about.opens.map(|day| shown(t, day));
            values.push((
                "date",
                opens.unwrap_or_else(|| t.get("notice-work-open-now")),
            ));
        }
        NoticeAbout::Welcome(card) => values.push(("card", card.clone())),
        NoticeAbout::Payment(about) => {
            values.push(("amount", money(t, about.amount)));
            values.push(("lines", payment_lines(t, about)));
        }
        _ => values.push(("date", String::new())),
    }
    values
}

/// The values of a message about a request to another library; the author and the note are
/// said as not given when empty (docs/specs/circulation/interlibrary-loan.md, item 58).
fn request_values(t: &I18n, about: &RequestAbout) -> Vec<(&'static str, String)> {
    let given = |value: &str, missing: &str| {
        if value.is_empty() {
            t.get(missing)
        } else {
            value.to_owned()
        }
    };
    let mut values = vec![
        ("number", about.number.to_string()),
        ("title", about.title.clone()),
        (
            "author",
            given(&about.author, "notice-suggestion-no-author"),
        ),
        ("card", about.card.clone()),
    ];
    if let Some(name) = about.notice.said() {
        values.push((name, given(&about.said, "notice-request-no-note")));
    }
    values
}

/// The line of an Item in a result notice, and the message of a refusal's reason
/// (docs/specs/circulation/automatic-renewal.md, item 14).
const fn renewal_line(result: AutoRenewal) -> (&'static str, Option<&'static str>) {
    match result {
        AutoRenewal::Renewed { last: false } => ("notice-renewal-renewed", None),
        AutoRenewal::Renewed { last: true } => ("notice-renewal-last", None),
        AutoRenewal::Refused(why) => ("notice-renewal-refused", Some(reason_key(why))),
    }
}

/// The message of why the run did not renew a loan.
const fn reason_key(why: AutoRenewalRefusal) -> &'static str {
    use AutoRenewalRefusal as Why;
    match why {
        Why::OnSite => "notice-renewal-on-site",
        Why::LeftOut => "notice-renewal-left-out",
        Why::WantedBack => "notice-renewal-wanted-back",
        Why::NoMoreTime => "notice-renewal-no-more-time",
        Why::Expired => "notice-renewal-expired",
        Why::TooLate => "notice-renewal-too-late",
        Why::TooSoon => "notice-renewal-too-soon",
        Why::TooMany => "notice-renewal-too-many",
        Why::Restricted => "notice-renewal-restricted",
        Why::Overdue => "notice-renewal-overdue",
        Why::TooMuchOwing | Why::DebtFirst => "notice-renewal-owing",
        Why::Recalled => "notice-renewal-recalled",
        Why::OnHold => "notice-renewal-on-hold",
        Why::Booked => "notice-renewal-booked",
    }
}

/// A loan's automatic renewal as the lists show it: the mark, with the reason of a refusal
/// other than too soon (docs/specs/circulation/automatic-renewal.md, item 17).
#[must_use]
pub(crate) fn scheduled_text(t: &I18n, scheduled: ScheduledRenewal) -> String {
    match scheduled.last {
        Some(AutoRenewal::Refused(why)) if why != AutoRenewalRefusal::TooSoon => t.get_with(
            "loans-auto-renew-refused",
            "reason",
            &t.get(reason_key(why)),
        ),
        _ => t.get("loans-auto-renew"),
    }
}

/// The built-in text of a notice in the language of `t`, with its placeholders, which a
/// library starts from when it writes its own (spec, item 35).
#[must_use]
pub(crate) fn built_in_text(t: &I18n, kind: NoticeTextKind) -> NoticeText {
    let (subject_key, body_key) = match kind {
        NoticeTextKind::Overdue(NoticeLevel::First) => {
            ("notice-overdue-subject-1", "notice-overdue-body")
        }
        NoticeTextKind::Overdue(NoticeLevel::Second) => {
            ("notice-overdue-subject-2", "notice-overdue-body")
        }
        NoticeTextKind::Overdue(NoticeLevel::Third) => {
            ("notice-overdue-subject-3", "notice-overdue-body")
        }
        NoticeTextKind::Hold => ("notice-hold-subject", "notice-hold-body"),
        NoticeTextKind::EnrolmentEnding => ("notice-expiry-subject", "notice-expiry-body"),
        NoticeTextKind::EnrolmentRenewed => (
            "notice-enrolment-renewed-subject",
            "notice-enrolment-renewed-body",
        ),
        NoticeTextKind::HoldReminder => {
            ("notice-hold-reminder-subject", "notice-hold-reminder-body")
        }
        NoticeTextKind::Renewed => ("notice-renewed-subject", "notice-renewed-body"),
        NoticeTextKind::AskedBack => ("notice-asked-back-subject", "notice-asked-back-body"),
        NoticeTextKind::HoldPlaced => ("notice-hold-placed-subject", "notice-hold-placed-body"),
        NoticeTextKind::HoldPlacedToLibrary => (
            "notice-hold-to-library-subject",
            "notice-hold-to-library-body",
        ),
        NoticeTextKind::LoanNote => ("notice-loan-note-subject", "notice-loan-note-body"),
        NoticeTextKind::Request(notice) => request_keys(notice),
        NoticeTextKind::Booking(notice) => match notice {
            BookingNotice::Made => ("notice-booking-made-subject", "notice-booking-made-body"),
            BookingNotice::Changed => (
                "notice-booking-changed-subject",
                "notice-booking-changed-body",
            ),
            BookingNotice::Cancelled => (
                "notice-booking-cancelled-subject",
                "notice-booking-cancelled-body",
            ),
        },
        NoticeTextKind::Work(notice) => work_keys(notice),
        NoticeTextKind::PartnerRequest => {
            return crate::interlibrary::partner_mail::built_in_text(t);
        }
        NoticeTextKind::Welcome => ("notice-welcome-subject", "notice-welcome-body"),
        NoticeTextKind::PasswordChange => ("notice-password-subject", "notice-password-body"),
        NoticeTextKind::Payment => ("notice-payment-subject", "notice-payment-body"),
        NoticeTextKind::Writeoff => ("notice-writeoff-subject", "notice-writeoff-body"),
        NoticeTextKind::Advance => ("notice-advance-subject", "notice-advance-body"),
        NoticeTextKind::Due => ("notice-due-subject", "notice-due-body"),
        NoticeTextKind::AutoRenewal => ("notice-renewal-subject", "notice-renewal-body"),
        NoticeTextKind::Checkout => ("notice-checkout-subject", "notice-checkout-body"),
        NoticeTextKind::Checkin => ("notice-checkin-subject", "notice-checkin-body"),
        NoticeTextKind::Suggestion(decision) => {
            return built_in_suggestion_text(t, decision);
        }
        NoticeTextKind::Claim => return built_in_claim_text(t),
        NoticeTextKind::Order => return built_in_order_text(t),
        NoticeTextKind::OrderClaim => return built_in_order_claim_text(t),
        NoticeTextKind::SerialAlert => return built_in_serial_alert_text(t),
        NoticeTextKind::HoldCancelled => return built_in_hold_cancelled_text(t),
    };
    let placeholders = [
        "name", "library", "items", "date", "card", "amount", "lines", "title", "pickup",
        "barcode", "note", "number", "reason", "message", "first", "last", "files",
    ]
    .map(|name| (name, format!("{{{name}}}")));
    let values: Vec<(&str, &str)> = placeholders
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    NoticeText {
        subject: t.get_texts(subject_key, &values),
        body: t.get_texts(body_key, &values),
    }
}

/// The subject and the body of a message about a request to another library, or for a copy
/// from our shelves.
const fn request_keys(notice: RequestNotice) -> (&'static str, &'static str) {
    match notice {
        RequestNotice::Arrived => (
            "notice-request-arrived-subject",
            "notice-request-arrived-body",
        ),
        RequestNotice::Unavailable => (
            "notice-request-unavailable-subject",
            "notice-request-unavailable-body",
        ),
        RequestNotice::News => ("notice-request-news-subject", "notice-request-news-body"),
        RequestNotice::GivenUp => (
            "notice-request-given-up-subject",
            "notice-request-given-up-body",
        ),
        RequestNotice::NoteChanged => ("notice-request-note-subject", "notice-request-note-body"),
        RequestNotice::CopyAsked => ("notice-copy-asked-subject", "notice-copy-asked-body"),
        RequestNotice::CopyApproved => {
            ("notice-copy-approved-subject", "notice-copy-approved-body")
        }
        RequestNotice::CopyBeingMade => (
            "notice-copy-being-made-subject",
            "notice-copy-being-made-body",
        ),
        RequestNotice::CopyReady => ("notice-copy-ready-subject", "notice-copy-ready-body"),
        RequestNotice::CopyNotMade => ("notice-copy-not-made-subject", "notice-copy-not-made-body"),
    }
}

/// The subject and the body of a message to who sent a work to the repository.
const fn work_keys(notice: WorkNotice) -> (&'static str, &'static str) {
    match notice {
        WorkNotice::Received => ("notice-work-received-subject", "notice-work-received-body"),
        WorkNotice::ToCorrect => ("notice-work-correct-subject", "notice-work-correct-body"),
        WorkNotice::Approved => ("notice-work-approved-subject", "notice-work-approved-body"),
        WorkNotice::Refused => ("notice-work-refused-subject", "notice-work-refused-body"),
        WorkNotice::Opened => ("notice-work-opened-subject", "notice-work-opened-body"),
    }
}

/// The built-in text of a claim of serial issues, which Koha does not ship
/// (docs/specs/serials/late-issues.md, item 19).
fn built_in_claim_text(t: &I18n) -> NoticeText {
    let values = [
        ("vendor", "{vendor}"),
        ("contact", "{contact}"),
        ("issues", "{issues}"),
    ];
    NoticeText {
        subject: t.get_texts("notice-claim-subject", &values),
        body: t.get_texts("notice-claim-body", &values),
    }
}

/// The built-in text of a basket's order to its vendor, written after Koha's `ACQORDER`
/// letter (docs/specs/acquisitions/orders.md, item 8).
fn built_in_order_text(t: &I18n) -> NoticeText {
    let placeholders: Vec<(&str, String)> = NoticeTextKind::Order
        .placeholders()
        .iter()
        .map(|name| (*name, format!("{{{name}}}")))
        .collect();
    let values: Vec<(&str, &str)> = placeholders
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    NoticeText {
        subject: t.get_texts("notice-order-subject", &values),
        body: t.get_texts("notice-order-body", &values),
    }
}

/// The built-in text of a claim of late order lines, written after Koha's `ACQCLAIM`
/// letter (docs/specs/acquisitions/late-orders.md, item 12).
fn built_in_order_claim_text(t: &I18n) -> NoticeText {
    let values = [
        ("vendor", "{vendor}"),
        ("contact", "{contact}"),
        ("lines", "{lines}"),
    ];
    NoticeText {
        subject: t.get_texts("notice-order-claim-subject", &values),
        body: t.get_texts("notice-order-claim-body", &values),
    }
}

/// The built-in text of the alert of a new serial issue, written after Koha's
/// `SERIAL_ALERT` letter (docs/specs/serials/history-and-alerts.md, item 27).
fn built_in_serial_alert_text(t: &I18n) -> NoticeText {
    let placeholders: Vec<(&str, String)> = NoticeTextKind::SerialAlert
        .placeholders()
        .iter()
        .map(|name| (*name, format!("{{{name}}}")))
        .collect();
    let values: Vec<(&str, &str)> = placeholders
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    NoticeText {
        subject: t.get_texts("notice-serial-alert-subject", &values),
        body: t.get_texts("notice-serial-alert-body", &values),
    }
}

/// The text offered for the notice of a cancelled hold, which Koha does not ship; it goes
/// only once the library saves one (docs/specs/circulation/holds.md, item 24b).
fn built_in_hold_cancelled_text(t: &I18n) -> NoticeText {
    let values = [
        ("name", "{name}"),
        ("library", "{library}"),
        ("title", "{title}"),
        ("reason", "{reason}"),
    ];
    NoticeText {
        subject: t.get_texts("notice-hold-cancelled-subject", &values),
        body: t.get_texts("notice-hold-cancelled-body", &values),
    }
}

/// The built-in text of a decision on a purchase suggestion: the decision's subject and
/// paragraph between the greeting, the suggestion and the signature (suggestions.md,
/// item 24).
fn built_in_suggestion_text(t: &I18n, decision: SuggestionDecision) -> NoticeText {
    let placeholders = ["name", "library", "title", "author", "reason", "hold"]
        .map(|name| (name, format!("{{{name}}}")));
    let values: Vec<(&str, &str)> = placeholders
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let decided = t.get_texts(
        &format!("notice-suggestion-{}-body", decision.as_str()),
        &values,
    );
    NoticeText {
        subject: t.get_texts(
            &format!("notice-suggestion-{}-subject", decision.as_str()),
            &values,
        ),
        body: t.get_texts(
            "notice-suggestion-body",
            &[
                ("name", "{name}"),
                ("library", "{library}"),
                ("title", "{title}"),
                ("author", "{author}"),
                ("decision", &decided),
            ],
        ),
    }
}

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct PrintParams {
    marked: Option<usize>,
}

/// `GET /equipe/circulacao/avisos`: the printed notices pending, oldest first.
pub(crate) async fn print_notices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PrintParams>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok((session, ..)) => session,
        Err(response) => return *response,
    };
    let Some(queue) = state.notices.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || queue.pending_prints(actor, PAGE + 1)).await;
    let Ok(Ok(mut pending)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let more = pending.len() > PAGE;
    pending.truncate(PAGE);
    let shown = u64::try_from(pending.len()).unwrap_or(u64::MAX);
    let t = &state.inner.i18n;
    let time_zone = &state.inner.config.time_zone;
    render(&StaffPrintNotices {
        t,
        csrf: &session.csrf,
        count: t.get_numbers("print-notices-count", &[("count", shown)]),
        more,
        notices: pending
            .into_iter()
            .map(|mut notice| {
                let own = state.library_language();
                let language = notice.choose_language(own);
                let (subject, text) = notice_text(state.texts_in(language), &notice, time_zone);
                PrintedNotice {
                    lang: (language != own).then(|| language.tag()),
                    id: notice.id.0,
                    name: notice.name,
                    address: notice.address,
                    subject,
                    text,
                }
            })
            .collect(),
        marked: params.marked.map(|count| {
            t.get_numbers(
                "print-notices-marked",
                &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
            )
        }),
    })
}

/// `POST /equipe/circulacao/avisos`: each notice shown (`n`) becomes sent (spec, item 33).
pub(crate) async fn mark_printed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, _, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(notices) = fields
        .iter()
        .filter(|(name, _)| name == "n")
        .map(|(_, value)| value.parse().ok().map(NoticeId))
        .collect::<Option<Vec<_>>>()
        .filter(|notices| notices.len() <= PAGE)
    else {
        return (StatusCode::BAD_REQUEST, "bad notice").into_response();
    };
    let count = notices.len();
    let actor = session.identity.id;
    let at = now(&state);
    let marked = tokio::task::spawn_blocking(move || {
        notices.into_iter().try_for_each(|notice| {
            let command = CirculationCommand::MarkNotice {
                notice,
                outcome: NoticeOutcome::Sent,
                at: at.clone(),
            };
            loans.circulate(actor, command).map(|_| ())
        })
    })
    .await;
    match marked {
        Ok(Ok(())) => Redirect::to(&format!("{PATH}?marked={count}")).into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loan_shows_the_mark_and_the_reason_of_a_refusal() {
        let t = I18n::english().unwrap();
        let shown = |last| scheduled_text(&t, ScheduledRenewal { last });
        assert_eq!(shown(None), "Automatic renewal");
        assert_eq!(
            shown(Some(AutoRenewal::Refused(AutoRenewalRefusal::TooSoon))),
            "Automatic renewal"
        );
        assert_eq!(
            shown(Some(AutoRenewal::Refused(AutoRenewalRefusal::OnHold))),
            "Automatic renewal: not renewed, another patron has a hold on it."
        );
    }
}
