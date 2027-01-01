// SPDX-License-Identifier: GPL-3.0-or-later
//! The Item messages: information (`17`), checkout (`11`), checkin (`09`), renewal (`29`)
//! and the renewal of all loans (`65`), on the circulation desk of the terminal's branch
//! (docs/specs/circulation/sip2.md, items 25 to 29).
//!
//! Koha: `C4::SIP::ILS::checkout`, `checkin`, `renew`, `C4::SIP::ILS::Item`,
//! `C4::SIP::ILS::Transaction::Checkout`, `Checkin` and `Renew`.

use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::holds::HoldAside;
use elzevir_app::loans::{
    CheckinRefusal, CheckinRequest, CheckoutRefusal, CheckoutRequest, RenewRefusal, RenewRequest,
    Renewed as RenewedLoan, ReturnDate,
};
use elzevir_app::self_check::SelfCheckItem;
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::checkin::{Destination, LoanOutcome, LostOutcome};
use elzevir_domain::checkout::{Confirm, HeldFor, Impossible};
use elzevir_domain::hold::HoldMatch;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::previous_loan::PreviousLoan;
use elzevir_domain::renewal::RenewalRefusal;
use jiff::civil::DateTime;
use jiff::{Span, Zoned};

use super::patron::{FoundPatron, find, hidden, shown};
use super::{Session, Unavailable};
use crate::request::{Checkin, Checkout, ItemInformation, ItemStatusUpdate, Renew, RenewAll};
use crate::response::{
    CheckedOut, CheckinItem, CheckinResponse, CheckoutRefused, CheckoutResponse, CirculationStatus,
    Fee, ItemInformationResponse, ItemStatusUpdateResponse, KnownItem, RenewAllResponse,
    RenewRefused, RenewResponse, Renewed, RenewedAll, Response,
};

/// A moment as Koha keeps a due date: cut to the minute, in the library's time zone.
fn minute(at: &Zoned) -> DateTime {
    let civil = at.datetime();
    civil
        .with()
        .second(0)
        .subsec_nanosecond(0)
        .build()
        .unwrap_or(civil)
}

pub(crate) fn item_by(
    session: &Session<'_>,
    barcode: Option<&str>,
) -> Result<Option<SelfCheckItem>, Unavailable> {
    let Some(barcode) = barcode.map(str::trim).filter(|barcode| !barcode.is_empty()) else {
        return Ok(None);
    };
    session
        .desk
        .self_check
        .item(barcode, (session.desk.clock)().date())
        .map_err(|_| Unavailable)
}

/// Where the Item belongs (`AQ`): its home branch, or its location in it where the library's
/// terminals ask for that, and nothing then for an Item without one.
///
/// Koha: `C4::SIP::ILS::Item::new` (`UseLocationAsAQInSIP`).
fn kept_at(session: &Session<'_>, item: &SelfCheckItem) -> Result<Option<String>, Unavailable> {
    Ok(if session.policy()?.terminal_tells_location().value {
        item.location.clone()
    } else {
        Some(item.home_branch.clone())
    })
}

/// The circulation status of an Item, ranked as Koha ranks it.
///
/// Koha: `C4::SIP::ILS::Item::sip_circulation_status`.
fn circulation_status(item: &SelfCheckItem) -> CirculationStatus {
    if item.in_transit {
        CirculationStatus::InTransit
    } else if item.lost {
        CirculationStatus::Lost
    } else if item.due.is_some() {
        CirculationStatus::Charged
    } else if item.set_aside {
        CirculationStatus::WaitingOnHoldShelf
    } else if item.damaged {
        CirculationStatus::Other
    } else if item.not_for_loan < 0 {
        CirculationStatus::OnOrder
    } else {
        CirculationStatus::Available
    }
}

/// `17`.
pub(crate) fn item_information(
    session: &Session<'_>,
    asked: &ItemInformation,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let item = item_by(session, asked.item.as_deref())?;
    let kept_at = item
        .as_ref()
        .map(|item| kept_at(session, item))
        .transpose()?
        .flatten();
    let item = item.map(|item| KnownItem {
        status: circulation_status(&item),
        security_marker: "02".to_owned(),
        fee_type: "01".to_owned(),
        id: item.barcode.clone(),
        title: item.title.clone(),
        media_type: None,
        permanent_location: kept_at,
        current_location: Some(item.holding_branch.clone()),
        properties: None,
        collection: item.collection.clone(),
        fee: None,
        owner: Some(item.home_branch.clone()),
        hold_queue_length: item.holds,
        due: item.due.as_ref().map(minute),
        hold_pickup_date: item.waiting_until,
        screen_message: None,
        print_line: None,
    });
    Ok(Response::ItemInformation(ItemInformationResponse {
        now: now.datetime(),
        item_id: asked.item.clone().unwrap_or_default(),
        item,
    }))
}

/// Why a checkout is refused, as the terminal's screen says it; `None` when it goes on.
fn patron_refusal(found: &FoundPatron) -> Option<String> {
    let standing = found.standing;
    if !standing.blocked() {
        return None;
    }
    Some(if standing.suspended {
        "Patron debarred".to_owned()
    } else if standing.expired {
        format!("Patron expired on {}", shown(found.expires()))
    } else {
        "Patron has fines".to_owned()
    })
}

/// `19`: the properties come back as they came, and nothing changes.
///
/// Koha: `C4::SIP::ILS::Item::status_update`.
pub(crate) fn item_status_update(
    session: &Session<'_>,
    asked: &ItemStatusUpdate,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let item = item_by(session, asked.item.as_deref())?;
    Ok(Response::ItemStatusUpdate(ItemStatusUpdateResponse {
        now: now.datetime(),
        item_id: asked.item.clone().unwrap_or_default(),
        title: item.map(|item| item.title),
        properties: asked.item_properties.clone(),
    }))
}

/// `11`.
pub(crate) fn checkout(
    session: &Session<'_>,
    asked: &Checkout,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let found = find(session, asked.patron.as_deref(), now)?;
    let item = match &found {
        Some(_) => item_by(session, asked.item.as_deref())?,
        None => None,
    };
    let (outcome, fee) = match (&found, &item) {
        (None, _) => (Err(refused(false, "", "Invalid Patron")), None),
        (Some(_), None) => (Err(refused(true, "", "Invalid Item")), None),
        (Some(found), Some(item)) => {
            let answer = FeeAnswer::of(asked.fee_acknowledged.as_deref());
            lend(session, found, (item, answer), now)?
        }
    };
    Ok(Response::Checkout(CheckoutResponse {
        now: now.datetime(),
        institution: session.terminal.institution.clone(),
        patron_id: asked.patron.clone().unwrap_or_default(),
        item_id: asked.item.clone().unwrap_or_default(),
        outcome,
        fee: fee.map(|fee| rental(session, fee)),
    }))
}

/// What the terminal says the patron answered to the fee (`BO`).
///
/// Koha: `C4::SIP::ILS::Transaction` (`fee_ack`, `N` when the terminal says nothing).
#[derive(Clone, Copy, PartialEq, Eq)]
enum FeeAnswer {
    /// `Y`.
    Accepted,
    /// `N`, or nothing said.
    Refused,
    /// Anything else, which Koha takes as an answer that is not `N`.
    Other,
}

impl FeeAnswer {
    fn of(sent: Option<&str>) -> Self {
        match sent {
            Some("Y") => Self::Accepted,
            None | Some("" | "0" | "N") => Self::Refused,
            Some(_) => Self::Other,
        }
    }
}

/// The fixed fee of lending the Item to the patron at the terminal, or of renewing it. The
/// fee by day or hour is charged without a word of it, as in Koha (sip2.md, item 26a).
///
/// Koha: `C4::Circulation::GetIssuingCharges`.
fn fixed_fee(
    session: &Session<'_>,
    patron: PatronId,
    barcode: &str,
    now: &Zoned,
) -> Result<Option<Money>, Unavailable> {
    let desk = session.terminal.unit;
    let preview = session
        .desk
        .loans
        .due_preview(patron, desk, Some(barcode), now)
        .map_err(|_| Unavailable)?;
    Ok(preview.and_then(|preview| preview.rental.fixed))
}

/// The fields of a fee, of the type `06`, rental.
fn rental(session: &Session<'_>, fee: Money) -> Fee {
    Fee {
        amount: format!("{}.{:02}", fee.0 / 100, fee.0 % 100),
        currency: session.desk.currency.clone(),
        fee_type: Some("06".to_owned()),
        transaction_id: None,
    }
}

fn refused(patron_known: bool, title: &str, message: &str) -> CheckoutRefused {
    CheckoutRefused {
        screen_message: Some(message.to_owned()),
        ..not_accepted(patron_known, title, None)
    }
}

/// A checkout that waits for the patron to accept its fee: Koha gives no reason of its own,
/// and the terminal reads it in the fee.
fn not_accepted(
    patron_known: bool,
    title: &str,
    screen_message: Option<String>,
) -> CheckoutRefused {
    CheckoutRefused {
        title: title.to_owned(),
        patron_known,
        screen_message,
        print_line: None,
    }
}

/// For how many seconds a checkout sent again is the same checkout: a terminal waits 10 seconds for an
/// answer and sends the message up to 5 more times, as the `98` tells it (sip2.md, item 19).
const SAME_CHECKOUT: i64 = 60;

/// The answer to a checkout this terminal's account made less than a minute ago, sent again
/// because the first answer got lost: the loan stands as it was made, with no renewal spent
/// (sip2.md, item 26b).
///
/// Koha renews the loan at each repetition (`C4::SIP::ILS::Transaction::Checkout`).
fn sent_again(
    session: &Session<'_>,
    found: &FoundPatron,
    (item, answer): (&SelfCheckItem, FeeAnswer),
    now: &Zoned,
) -> Result<Option<Lent>, Unavailable> {
    let Ok(since) = now.checked_sub(Span::new().seconds(SAME_CHECKOUT)) else {
        return Ok(None);
    };
    let due = session
        .desk
        .self_check
        .just_lent(
            (item.id, found.patron.id),
            (session.staff.id, session.terminal.unit),
            (&since, now),
        )
        .map_err(|_| Unavailable)?;
    let Some(due) = due else {
        return Ok(None);
    };
    let fee = fixed_fee(session, found.patron.id, &item.barcode, now)?;
    // The first one was accepted, so a message that refuses the fee is another one.
    if fee.is_some() && answer == FeeAnswer::Refused {
        return Ok(None);
    }
    let again = CheckedOut {
        renewal: false,
        magnetic_media: false,
        desensitize: true,
        title: item.title.clone(),
        due: Some(minute(&due)),
        screen_message: None,
        print_line: None,
        media_type: None,
        properties: None,
    };
    Ok(Some((Ok(again), fee)))
}

/// What a checkout answers, with its fee when Koha would say it.
type Lent = (Result<CheckedOut, CheckoutRefused>, Option<Money>);

fn lend(
    session: &Session<'_>,
    found: &FoundPatron,
    (item, answer): (&SelfCheckItem, FeeAnswer),
    now: &Zoned,
) -> Result<Lent, Unavailable> {
    let title = item.title.as_str();
    // Before what blocks the patron: the fee of this very loan may.
    if item.due.is_some()
        && let Some(again) = sent_again(session, found, (item, answer), now)?
    {
        return Ok(again);
    }
    if let Some(message) = patron_refusal(found) {
        return Ok((Err(refused(true, title, &message)), None));
    }
    let borrower = session
        .desk
        .loans
        .borrower(item.id)
        .map_err(|_| Unavailable)?;
    let policy = session.policy()?;
    let renews = borrower == Some(found.patron.id);
    let lent_to_other = borrower.is_some() && !renews;
    if lent_to_other && !policy.terminal_lends_lent_items().value {
        let message = "Item checked out to another patron";
        return Ok((Err(refused(true, title, message)), None));
    }
    let fee = fixed_fee(session, found.patron.id, &item.barcode, now)?;
    // The fee stops the loan only once nothing else does, so it is checked before.
    let stops = fee.is_some() && answer == FeeAnswer::Refused;
    let request = |confirmed| CheckoutRequest {
        patron: found.patron.id,
        barcode: item.barcode.clone(),
        desk: session.terminal.unit,
        on_site: false,
        confirmed,
        // A terminal never opens a desk exception (desk-exceptions.md, item 3).
        exception: None,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: None,
        automatic_renewal: false,
        at: now.clone(),
    };
    let ask = |confirmed| {
        let request = request(confirmed);
        if stops {
            let checked = session
                .desk
                .loans
                .would_lend(session.staff.id, &request)
                .map(|()| None);
            return answered(checked);
        }
        Ok(circulate(session, CirculationCommand::CheckoutAtTerminal(request))?.map(Some))
    };
    let mut screen_message = None;
    let mut done = ask(false)?;
    if let Err(CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirms))) = &done {
        match confirmation_refusal(confirms, answer, &policy) {
            // A renewal that could not be made is said before what waits for an answer, as
            // Koha says what is impossible before what needs a confirmation.
            Err(message) if renews => {
                let refused = renew_as_checkout(session, (item, true), title, message, now)?;
                return Ok((refused, fee));
            }
            Err(message) => return Ok((Err(not_accepted(true, title, message)), fee)),
            Ok(message) => {
                screen_message = message;
                if renews {
                    // Koha's AddIssue renews a loan the patron already has.
                    let renewed =
                        renew_as_checkout(session, (item, stops), title, screen_message, now)?;
                    return Ok((renewed, fee));
                }
                done = ask(true)?;
            }
        }
    }
    let outcome = match done {
        Ok(Some(CirculationOutput::CheckedOut(loan))) => Ok(CheckedOut {
            renewal: renews,
            magnetic_media: false,
            desensitize: true,
            title: title.to_owned(),
            due: Some(minute(&loan.due)),
            screen_message,
            print_line: None,
            media_type: None,
            properties: None,
        }),
        Ok(None) => Err(not_accepted(true, title, screen_message)),
        Ok(_) => Err(refused(true, title, "Checkout failed")),
        Err(refusal) => Err(refused(true, title, &checkout_message(&refusal, &policy))),
    };
    Ok((outcome, fee))
}

/// A checkout of an Item the patron already has: a renewal, answered as a checkout. With a
/// fee the patron did not accept (`stops`), it is only checked.
///
/// Koha: `C4::Circulation::AddIssue` (`AddRenewal` for the same borrower) and
/// `CanBookBeIssued` (`NO_MORE_RENEWALS`, `NO_RENEWAL_FOR_ONSITE_CHECKOUTS`).
fn renew_as_checkout(
    session: &Session<'_>,
    (item, stops): (&SelfCheckItem, bool),
    title: &str,
    screen_message: Option<String>,
    now: &Zoned,
) -> Result<Result<CheckedOut, CheckoutRefused>, Unavailable> {
    Ok(
        match renewal(session, (item.id, &item.barcode), stops, now)? {
            Ok(None) => Err(not_accepted(true, title, screen_message)),
            Ok(Some(renewed)) => Ok(CheckedOut {
                renewal: true,
                magnetic_media: false,
                desensitize: true,
                title: title.to_owned(),
                due: Some(minute(&renewed.due)),
                screen_message,
                print_line: None,
                media_type: None,
                properties: None,
            }),
            Err(CirculationRefusal::Renew(RenewRefusal::Refused(RenewalRefusal::OnSite))) => {
                Err(refused(
                    true,
                    title,
                    "Issue failed : NO_RENEWAL_FOR_ONSITE_CHECKOUTS",
                ))
            }
            Err(CirculationRefusal::Renew(RenewRefusal::Refused(RenewalRefusal::NoMoreTime {
                ..
            }))) => Err(refused(true, title, "Renewal gives no later due date")),
            Err(_) => Err(refused(true, title, "Issue failed : NO_MORE_RENEWALS")),
        },
    )
}

/// Renews the loan at the terminal's desk, or only checks that it would be renewed, which
/// answers `None`.
fn renewal(
    session: &Session<'_>,
    (item, barcode): (ItemId, &str),
    stops: bool,
    now: &Zoned,
) -> Result<Result<Option<RenewedLoan>, CirculationRefusal>, Unavailable> {
    if stops {
        return answered(
            session
                .desk
                .loans
                .would_renew(item, session.terminal.unit, now)
                .map(|()| None),
        );
    }
    let command = CirculationCommand::Renew(RenewRequest {
        barcode: barcode.to_owned(),
        override_limit: false,
        exception: None,
        desk: Some(session.terminal.unit),
        at: now.clone(),
        by_patron: None,
        as_shown: None,
        self_check: true,
        at_desk: false,
        through_api: false,
        chosen_due: None,
    });
    match circulate(session, command)? {
        Ok(CirculationOutput::Renewed(renewed)) => Ok(Ok(Some(renewed))),
        Ok(_) => Err(Unavailable),
        Err(refusal) => Ok(Err(refusal)),
    }
}

/// Runs `command` as the terminal's staff account; a refusal is an answer, a failure of
/// storage is not.
pub(crate) fn circulate(
    session: &Session<'_>,
    command: CirculationCommand,
) -> Result<Result<CirculationOutput, CirculationRefusal>, Unavailable> {
    answered(session.desk.loans.circulate(session.staff.id, command))
}

fn answered<T>(
    done: Result<T, CirculationDeskError>,
) -> Result<Result<T, CirculationRefusal>, Unavailable> {
    match done {
        Ok(output) => Ok(Ok(output)),
        Err(CirculationDeskError::Refused(refusal)) => Ok(Err(refusal)),
        Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)) => Err(Unavailable),
    }
}

/// What the confirmations of a checkout do at a terminal: the message of the one that
/// blocks it, or the message to show while it goes on. A fee the library wants confirmed
/// blocks it with no message of its own, unless the patron accepted it.
///
/// Koha: `C4::SIP::ILS::Transaction::Checkout::do_checkout`.
fn confirmation_refusal(
    confirms: &[Confirm],
    answer: FeeAnswer,
    policy: &CirculationPolicy,
) -> Result<Option<String>, Option<String>> {
    let mut message = None;
    let mut blocked = None;
    let mut unaccepted = false;
    for confirm in confirms {
        match confirm {
            Confirm::Renew => {
                message = Some("Item already checked out to you: renewing item.".to_owned());
            }
            Confirm::Held(held) if policy.terminal_lends_held_items().value.lends(*held) => {}
            Confirm::Held(held) => blocked = Some(held_message(*held).to_owned()),
            // The checkout returns the Item from the other patron, or from the partner library,
            // which is one of Koha's patrons, first.
            Confirm::IssuedToAnother | Confirm::WithPartner
                if policy.terminal_lends_lent_items().value => {}
            Confirm::IssuedToAnother | Confirm::WithPartner => {
                return Err(Some(
                    "Item already checked out to another patron.  Please return item for check-in."
                        .to_owned(),
                ));
            }
            Confirm::Debt(_) => return Err(Some("Outstanding Fines block issue".to_owned())),
            Confirm::RentalFee { .. } => unaccepted = answer != FeeAnswer::Accepted,
            // The resubmitted checkout takes the shorter due date (high-holds.md, item 14).
            Confirm::HighHolds { .. } => {
                message = Some("Loan period reduced for high-demand item".to_owned());
            }
            // Koha's terminal says it and lends, unless its account is set to block.
            Confirm::PreviousLoan { loan, .. } => {
                message = Some(
                    match loan {
                        PreviousLoan::OnLoan => "This item is currently checked out by you",
                        PreviousLoan::Returned => "This item was previously checked out by you",
                    }
                    .to_owned(),
                );
            }
            // Somebody has to look at the parts (check-in.md, item 34).
            Confirm::Parts { .. } => {
                return Err(Some(
                    "Item must be checked out at a circulation desk".to_owned(),
                ));
            }
            other => {
                return Err(Some(format!("Item cannot be issued: {}", other.koha_key())));
            }
        }
    }
    match (blocked, unaccepted) {
        (Some(blocked), _) => Err(Some(blocked)),
        (None, true) => Err(message),
        (None, false) => Ok(message),
    }
}

/// What a terminal says of an Item held for another patron that it does not lend.
const fn held_message(held: HeldFor) -> &'static str {
    match held {
        HeldFor::Reserved => "Item is reserved for another patron upon return.",
        HeldFor::Waiting | HeldFor::InTransit => "Item is on hold for another patron.",
    }
}

/// The screen message of a checkout the desk refused.
fn checkout_message(refusal: &CirculationRefusal, policy: &CirculationPolicy) -> String {
    match refusal {
        CirculationRefusal::Checkout(CheckoutRefusal::UnknownBarcode) => "Invalid Item".to_owned(),
        CirculationRefusal::Checkout(CheckoutRefusal::UnknownPatron) => "Invalid Patron".to_owned(),
        CirculationRefusal::Checkout(CheckoutRefusal::InKit(_)) => {
            "Item is part of a kit, which is lent whole".to_owned()
        }
        CirculationRefusal::Checkout(CheckoutRefusal::OnLoan) => {
            "Item checked out to another patron".to_owned()
        }
        CirculationRefusal::Checkout(CheckoutRefusal::Impossible(reasons)) => {
            match reasons.first() {
                Some(Impossible::Held { held, .. }) => held_message(*held).to_owned(),
                reason => format!(
                    "Issue failed : {}",
                    reason.map_or("UNKNOWN", impossible_key)
                ),
            }
        }
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirms)) => {
            confirmation_refusal(confirms, FeeAnswer::Accepted, policy)
                .err()
                .flatten()
                .unwrap_or_else(|| "Checkout failed".to_owned())
        }
        _ => "Checkout failed".to_owned(),
    }
}

/// The first name Koha gives a reason a checkout is impossible.
const fn impossible_key(reason: &Impossible) -> &'static str {
    match reason.koha_keys().first() {
        Some(key) => key,
        None => "UNKNOWN",
    }
}

/// The return date a terminal sent (`YYYYMMDDZZZZHHMMSS`), in the library's time zone
/// whatever zone it names, as Koha reads it; `None` when it sent none or no date.
///
/// Koha: `C4::SIP::ILS::Transaction::Checkin::do_checkin`, which fails on text that is no
/// date and leaves the Item on loan.
fn return_date(sent: &str, now: &Zoned) -> Option<Zoned> {
    let (day, time) = (sent.get(..8)?, sent.get(12..18)?);
    if sent.len() != 18 || !day.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    DateTime::strptime("%Y%m%d%H%M%S", format!("{day}{time}"))
        .ok()?
        .to_zoned(now.time_zone().clone())
        .ok()
}

/// `09`.
pub(crate) fn checkin(
    session: &Session<'_>,
    asked: &Checkin,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let mut response = CheckinResponse {
        now: now.datetime(),
        institution: asked.institution.clone().unwrap_or_default(),
        item_id: asked.item.clone().unwrap_or_default(),
        ok: false,
        resensitize: false,
        alert: true,
        item: None,
        sort_bin: None,
        patron_id: None,
        alert_type: Some("99".to_owned()),
        screen_message: Some("Invalid Item".to_owned()),
        print_line: None,
    };
    let Some(item) = item_by(session, asked.item.as_deref())? else {
        return Ok(Response::Checkin(response));
    };
    response.resensitize = true;
    let mut returned = CheckinItem {
        magnetic_media: false,
        permanent_location: kept_at(session, &item)?.unwrap_or_default(),
        title: Some(item.title.clone()),
        media_type: None,
        properties: None,
        call_number: item.call_number.clone(),
        hold_patron_id: None,
        destination: None,
        hold_patron_name: None,
        collection: item.collection.clone(),
    };
    response.alert_type = None;
    response.screen_message = None;
    let command = CirculationCommand::Checkin(CheckinRequest {
        barcode: item.barcode.clone(),
        desk: session.terminal.unit,
        at: now.clone(),
        returned: return_date(&asked.return_date, now).map(ReturnDate::Terminal),
        at_desk: false,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    });
    match circulate(session, command)? {
        Ok(CirculationOutput::CheckedIn(done)) => {
            take_back(session, &item, &done, &mut response, &mut returned, now)?;
        }
        Err(CirculationRefusal::Checkin(CheckinRefusal::Withdrawn)) => {
            response.alert_type = Some("99".to_owned());
            response.screen_message = Some("Item withdrawn, return not allowed".to_owned());
        }
        Err(CirculationRefusal::Checkin(CheckinRefusal::UnknownBarcode)) => {
            response.alert_type = Some("99".to_owned());
            response.screen_message = Some("Invalid Item".to_owned());
        }
        // Koha: `human_required`, before the return: the Item stays on loan.
        Err(CirculationRefusal::Checkin(CheckinRefusal::PartsToCheck(_))) => {
            response.alert_type = Some("99".to_owned());
            response.screen_message = Some("Checkin failed".to_owned());
        }
        // Koha: `Wrongbranch`, which says where the Item goes and that the checkin failed.
        Err(CirculationRefusal::Checkin(
            CheckinRefusal::ReturnElsewhere(to) | CheckinRefusal::TransferLimit(to),
        )) => {
            response.alert_type = Some("04".to_owned());
            response.screen_message = Some("Checkin failed".to_owned());
            returned.destination = Some(branch_name(session, to)?);
        }
        Ok(_) | Err(_) => response.screen_message = Some("Checkin failed".to_owned()),
    }
    response.alert = !response.ok || response.alert_type.is_some();
    // As in Koha, the bin comes whatever became of the return: the sorter has the Item.
    let terminal = &session.terminal;
    response.sort_bin = (session.desk.terminals)
        .sort_bin(terminal.id, terminal.unit, item.id)
        .map_err(|_| Unavailable)?;
    response.item = Some(returned);
    Ok(Response::Checkin(response))
}

fn take_back(
    session: &Session<'_>,
    item: &SelfCheckItem,
    done: &elzevir_app::loans::CheckedIn,
    response: &mut CheckinResponse,
    returned: &mut CheckinItem,
    now: &Zoned,
) -> Result<(), Unavailable> {
    let unit = session.terminal.unit;
    let destination = match done.destination {
        Destination::Sent { to, .. } | Destination::WrongBranch { to } => Some((to, false)),
        Destination::Needs { to, .. } => Some((to, true)),
        Destination::Stays | Destination::Arrived { .. } => None,
    };
    if let Some((to, needs)) = destination {
        let name = branch_name(session, to)?;
        response.alert_type = Some("04".to_owned());
        if needs {
            response.screen_message = Some(format!(
                "This item must still be transferred to {name} branch."
            ));
        }
        returned.destination = Some(name);
    }
    if let Some(hold) = &done.hold {
        response.alert_type = Some(if hold.pickup == unit { "01" } else { "02" }.to_owned());
        // Koha: `C4::Reserves::ModReserveAffect`, which leaves a hold picked up here in
        // processing for the staff; here it stays in the queue until they read the Item in.
        let waits = hold.pickup == unit
            && session
                .desk
                .policy
                .circulation_policy()
                .map_err(|_| Unavailable)?
                .terminal_holds_wait()
                .value;
        if let HoldMatch::Reserved(id) = hold.found
            && !waits
        {
            let aside = CirculationCommand::SetHoldAside(HoldAside {
                hold: id,
                barcode: item.barcode.clone(),
                desk: unit,
                branch_desk: None,
                at: now.clone(),
            });
            // A hold that cannot be set aside leaves the Item returned all the same.
            let _set_aside = circulate(session, aside)?.is_ok();
        }
        let holder = session
            .desk
            .self_check
            .hold_patron(hold.found.hold())
            .map_err(|_| Unavailable)?;
        // The hold is announced, never whose it is, when the account does not see them.
        if let Some(holder) = holder
            && !hidden(session, holder.id)?
        {
            let contact = match (holder.email.as_deref(), holder.phone.as_deref()) {
                (Some(email), Some(phone)) => format!(" ({email}, {phone})"),
                (Some(one), None) | (None, Some(one)) => format!(" ({one})"),
                (None, None) => String::new(),
            };
            let first = holder
                .first_name
                .map(|first| format!("{first} "))
                .unwrap_or_default();
            returned.hold_patron_name = Some(format!("{first}{}{contact}", holder.surname));
            returned.hold_patron_id = Some(holder.cardnumber);
        }
        returned.destination = Some(branch_name(session, hold.pickup)?);
    }
    // Koha: `C4::SIP::ILS::Transaction::Checkin::do_checkin`, for a withdrawn Item taken back.
    if done.withdrawn {
        response.alert_type = Some("99".to_owned());
    }
    match done.loan {
        LoanOutcome::Ended { .. } => {
            response.ok = true;
            if let Some(patron) = done.patron
                && !hidden(session, patron)?
            {
                response.patron_id = session
                    .desk
                    .patrons
                    .patron(patron)
                    .map_err(|_| Unavailable)?
                    .map(|patron| patron.fields.cardnumber);
            }
        }
        LoanOutcome::NotOnLoan => {
            response
                .screen_message
                .get_or_insert_with(|| "Item not checked out".to_owned());
        }
        LoanOutcome::KeptLost => {}
    }
    // Koha: `C4::SIP::ILS::checkin` says it before "Item not checked out".
    if done.lost == LostOutcome::StaysLost {
        response.alert_type = Some("99".to_owned());
        response.screen_message = Some("Item lost, return not allowed".to_owned());
    }
    Ok(())
}

fn branch_name(session: &Session<'_>, branch: BranchId) -> Result<String, Unavailable> {
    Ok(session
        .desk
        .self_check
        .branch_name(branch)
        .map_err(|_| Unavailable)?
        .unwrap_or_default())
}

/// `29`.
pub(crate) fn renew(
    session: &Session<'_>,
    asked: &Renew,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let asked_ids = || RenewRefused {
        patron_id: asked.patron.clone().unwrap_or_default(),
        item_id: asked.item.clone().unwrap_or_default(),
        title: asked.title.clone().unwrap_or_default(),
    };
    let answer = |outcome, message: Option<String>, fee: Option<Money>| {
        Response::Renew(RenewResponse {
            now: now.datetime(),
            institution: session.terminal.institution.clone(),
            outcome,
            fee: fee.map(|fee| rental(session, fee)),
            screen_message: message,
            print_line: None,
        })
    };
    let respond = |outcome, message| answer(outcome, message, None);
    let Some(found) = find(session, asked.patron.as_deref(), now)? else {
        return Ok(respond(
            Err(asked_ids()),
            Some("Invalid patron barcode.".to_owned()),
        ));
    };
    let card = found.patron.fields.cardnumber.clone();
    let with_patron = RenewRefused {
        patron_id: card.clone(),
        ..asked_ids()
    };
    if found.standing.blocked() {
        return Ok(respond(
            Err(with_patron),
            Some("Renewals not allowed.".to_owned()),
        ));
    }
    let barcode = asked.item.clone().unwrap_or_default();
    let Some(loan) = found.loans.iter().find(|loan| loan.barcode == barcode) else {
        let message = format!("Item not checked out to {}", found.name());
        return Ok(respond(Err(with_patron), Some(message)));
    };
    let refused_item = RenewRefused {
        patron_id: card.clone(),
        item_id: loan.barcode.clone(),
        title: loan.title.clone(),
    };
    let fee = fixed_fee(session, found.patron.id, &loan.barcode, now)?;
    let refuses = FeeAnswer::of(asked.fee_acknowledged.as_deref()) == FeeAnswer::Refused;
    let stops = fee.is_some() && refuses;
    Ok(
        match renewal(session, (loan.item, &loan.barcode), stops, now)? {
            Ok(Some(renewed)) => answer(
                Ok(Renewed {
                    patron_id: card,
                    item_id: loan.barcode.clone(),
                    title: loan.title.clone(),
                    due: Some(minute(&renewed.due)),
                    magnetic_media: false,
                    desensitize: false,
                    media_type: String::new(),
                    properties: None,
                }),
                None,
                fee,
            ),
            // It waits for the patron to accept the fee, which is all the terminal is told.
            Ok(None) => answer(Err(refused_item), None, fee),
            Err(refusal) => respond(Err(refused_item), Some(renewal_message(&refusal))),
        },
    )
}

/// Renews one loan of the patron, or only checks it when it has a fee and the patron
/// `refuses` fees.
fn renew_unless_fee(
    session: &Session<'_>,
    patron: PatronId,
    (item, barcode): (ItemId, &str),
    refuses: bool,
    now: &Zoned,
) -> Result<Result<Option<RenewedLoan>, CirculationRefusal>, Unavailable> {
    let stops = refuses && fixed_fee(session, patron, barcode, now)?.is_some();
    renewal(session, (item, barcode), stops, now)
}

/// `65`: each loan of the patron on its own, the latest lent first.
///
/// Koha: `C4::SIP::ILS::renew_all` and
/// `C4::SIP::ILS::Transaction::RenewAll::do_renew_all`, which do not check the patron's
/// password.
pub(crate) fn renew_all(
    session: &Session<'_>,
    asked: &RenewAll,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let respond = |outcome, message: Option<&str>| {
        Response::RenewAll(RenewAllResponse {
            now: now.datetime(),
            institution: session.terminal.institution.clone(),
            outcome,
            screen_message: message.map(str::to_owned),
            print_line: None,
        })
    };
    let Some(found) = find(session, asked.patron.as_deref(), now)? else {
        return Ok(respond(None, Some("Invalid patron barcode.")));
    };
    if found.standing.blocked() {
        return Ok(respond(None, Some("Renewals not allowed.")));
    }
    let refuses = FeeAnswer::of(asked.fee_acknowledged.as_deref()) == FeeAnswer::Refused;
    let mut all = RenewedAll::default();
    for loan in found.latest_first() {
        let item = (loan.item, loan.barcode.as_str());
        let renewed = match renew_unless_fee(session, found.patron.id, item, refuses, now) {
            Ok(answer) => matches!(answer, Ok(Some(_))),
            // `96` would make the terminal ask again and renew twice what is renewed.
            Err(Unavailable) if !all.renewed.is_empty() => false,
            Err(unavailable) => return Err(unavailable),
        };
        let list = if renewed {
            &mut all.renewed
        } else {
            &mut all.unrenewed
        };
        list.push(loan.barcode.clone());
    }
    Ok(respond(Some(all), None))
}

/// The screen message of a renewal the desk refused: Koha's code, translated where
/// Koha translates it.
///
/// Koha: `C4::SIP::ILS::Transaction::Renew::do_renew_for`.
fn renewal_message(refusal: &CirculationRefusal) -> String {
    let code = match refusal {
        CirculationRefusal::Renew(RenewRefusal::Refused(reason)) => match reason {
            RenewalRefusal::Recalled => "recalled",
            RenewalRefusal::Booked { .. } => "Item is booked for another borrower",
            RenewalRefusal::OnHold => "Item unavailable due to outstanding holds",
            RenewalRefusal::TooMany { .. } => "Item has reached maximum renewals",
            RenewalRefusal::TooSoon { .. } => "too_soon",
            RenewalRefusal::Restricted { .. } => "restriction",
            RenewalRefusal::Overdue { .. } => "overdue",
            RenewalRefusal::OnSite => "onsite_checkout",
            RenewalRefusal::LeftOut { .. } | RenewalRefusal::WantedBack { .. } => {
                "Item renewal is not allowed"
            }
            RenewalRefusal::NoMoreTime { .. } => "Renewal gives no later due date",
            RenewalRefusal::AutomaticExpired { .. } => "auto_account_expired",
            RenewalRefusal::AutomaticTooLate { .. } => "auto_too_late",
            RenewalRefusal::AutomaticDebt { .. } => "auto_too_much_owing",
            RenewalRefusal::TooMuchOwing { .. } => "too_much_owing",
        },
        CirculationRefusal::Renew(RenewRefusal::Restricted) => "restriction",
        CirculationRefusal::Renew(RenewRefusal::Expired { .. }) => "card_expired",
        CirculationRefusal::Renew(RenewRefusal::NotOnLoan) => "no_checkout",
        CirculationRefusal::Renew(RenewRefusal::UnknownBarcode) => "no_item",
        _ => "renewal failed",
    };
    code.to_owned()
}

#[cfg(test)]
mod tests {
    use elzevir_domain::checkout::{Owed, Passed};
    use elzevir_domain::policy::Source;

    use super::*;

    /// A terminal never confirms a debt, so it never reaches the exception a debt over the
    /// limit needs at the desk (docs/specs/circulation/desk-exceptions.md, item 3).
    #[test]
    fn a_terminal_refuses_any_debt_and_never_opens_an_exception() {
        for passed in [
            Passed::Library {
                limit: Money(500),
                origin: Source::KohaDefault,
            },
            Passed::AnyDebt(Source::KohaDefault),
        ] {
            let debt = Confirm::Debt(Owed {
                owed: Money(600),
                passed,
            });
            assert_eq!(
                confirmation_refusal(
                    &[debt],
                    FeeAnswer::Accepted,
                    &CirculationPolicy::koha_defaults()
                ),
                Err(Some("Outstanding Fines block issue".to_owned()))
            );
        }
    }

    /// Koha: `C4::SIP::ILS::Transaction::Checkout::do_checkout` (`PREVISSUE`,
    /// `CURRENTISSUE`, with `prevcheckout_block_checkout` off).
    #[test]
    fn a_terminal_says_the_title_was_had_before_and_lends() {
        let origin = Source::KohaDefault;
        let before = |loan| Confirm::PreviousLoan { loan, origin };
        for (loan, message) in [
            (
                PreviousLoan::Returned,
                "This item was previously checked out by you",
            ),
            (
                PreviousLoan::OnLoan,
                "This item is currently checked out by you",
            ),
        ] {
            assert_eq!(
                confirmation_refusal(
                    &[before(loan)],
                    FeeAnswer::Refused,
                    &CirculationPolicy::koha_defaults()
                ),
                Ok(Some(message.to_owned()))
            );
        }
        // What blocks the loan still does.
        assert!(
            confirmation_refusal(
                &[
                    before(PreviousLoan::Returned),
                    Confirm::Held(HeldFor::Waiting)
                ],
                FeeAnswer::Refused,
                &CirculationPolicy::koha_defaults()
            )
            .is_err()
        );
    }

    /// A terminal takes the shorter loan, as Koha's does, and says so with Koha's message,
    /// read from the oracle's recording (docs/specs/circulation/high-holds.md, item 14).
    #[test]
    fn a_terminal_takes_the_shorter_loan_with_kohas_message() {
        let recording =
            include_str!("../../../elzevir-store/tests/hold_rules/koha-high-holds-checkout.tsv");
        let koha = recording
            .lines()
            .find_map(|line| line.strip_prefix("SIP2 lends\t"))
            .and_then(|line| line.rsplit('\t').next())
            .unwrap();
        let shortened = Confirm::HighHolds {
            shortened: elzevir_domain::high_holds::HighHolds {
                holds: 3,
                duration: 3,
                due: "2026-11-23T23:59:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
            },
            origin: Source::KohaDefault,
        };
        assert_eq!(
            confirmation_refusal(
                &[shortened],
                FeeAnswer::Refused,
                &CirculationPolicy::koha_defaults()
            ),
            Ok(Some(koha.to_owned()))
        );
    }

    #[test]
    fn a_terminals_return_date_is_read_in_the_librarys_time_zone() {
        let now = "2026-12-21T19:16:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        let read = |sent: &str| return_date(sent, &now).map(|at| at.to_string());
        let noon = Some("2026-12-18T12:00:00-03:00[America/Sao_Paulo]".to_owned());
        assert_eq!(read("20261218    120000"), noon);
        // Koha takes the time as local in any zone.
        assert_eq!(read("20261218   Z120000"), noon);
        for none in [
            "",
            "20261218",
            "20261218    1200",
            "20261218    1200000",
            "not a date at all!",
            "20261332    120000",
            "+0261218    120000",
            "20261218   \u{e9}120000",
        ] {
            assert_eq!(read(none), None, "{none:?}");
        }
    }
}
