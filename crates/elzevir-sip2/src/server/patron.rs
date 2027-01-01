// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron messages: status (`23`) and information (`63`)
//! (docs/specs/circulation/sip2.md, items 20 to 23).
//!
//! Koha: `C4::SIP::ILS::Patron::new`, `C4::SIP::Sip::MsgType::handle_patron_status` and
//! `handle_patron_info`.

use std::time::Instant;

use elzevir_app::card_tries::Place;
use elzevir_app::holds::PatronHold;
use elzevir_app::loans::PatronLoan;
use elzevir_app::patron_account;
use elzevir_app::patron_messages::{Audience, PatronMessage};
use elzevir_app::patrons::Patron;
use elzevir_app::restrictions::{HeldRestriction, RestrictionCause};
use elzevir_app::self_check::{OpenCharge, OverLimit, Standing, perl_number, two_decimals};
use elzevir_domain::account::{DebitType, DebtSettings};
use elzevir_domain::catalog::Money;
use elzevir_domain::hold::Found;
use elzevir_domain::patron::{PatronId, terminal_tells_enrolment_end};
use elzevir_domain::patron_activity::Activity;
use jiff::Zoned;
use jiff::civil::Date;

use super::{Session, Unavailable};
use crate::request::{BlockPatron, PatronEnable, PatronInformation, PatronStatus, SummaryKind};
use crate::response::{
    KnownPatron, PatronCounts, PatronDetails, PatronEnableResponse, PatronFlag, PatronFlags,
    PatronInformationResponse, PatronStatusResponse, Response, Summary,
};

/// The debt limit Koha takes when none is set (`noissuescharge || 5`).
const DEFAULT_LIMIT: Money = Money(500);

/// A patron found by the card, with what the terminal is told about them.
pub(crate) struct FoundPatron {
    pub(crate) patron: Patron,
    pub(crate) password_hash: Option<String>,
    pub(crate) loans: Vec<PatronLoan>,
    pub(crate) holds: Vec<PatronHold>,
    pub(crate) owed: Money,
    pub(crate) balance: Money,
    /// What is still to pay, oldest first.
    pub(crate) charges: Vec<OpenCharge>,
    pub(crate) standing: Standing,
    /// What the staff wrote for the patron with each restriction that holds today.
    pub(crate) restriction_texts: Vec<String>,
    /// The open messages of the library, the first written first, where the terminal shows
    /// them.
    pub(crate) messages: Vec<String>,
    /// The debt settings the standing was decided with.
    pub(crate) debt: DebtSettings,
    /// Whether the terminal says that the enrolment is about to end.
    pub(crate) ends_soon: bool,
}

impl FoundPatron {
    /// `<first name> <surname>`.
    pub(crate) fn name(&self) -> String {
        let fields = &self.patron.fields;
        format!(
            "{} {}",
            fields.first_name.as_deref().unwrap_or_default(),
            fields.surname
        )
    }

    /// The loans, the latest lent first.
    ///
    /// Koha: `Koha::Patron::pending_checkouts`.
    pub(crate) fn latest_first(&self) -> Vec<&PatronLoan> {
        let mut loans: Vec<&PatronLoan> = self.loans.iter().collect();
        loans.sort_by_key(|loan| std::cmp::Reverse(loan.issued.timestamp()));
        loans
    }

    /// Whether `password` is the patron's OPAC password, also when it is still Koha's
    /// hash from the migration.
    fn password_matches(&self, password: &str) -> bool {
        self.password_hash
            .as_deref()
            .is_some_and(|hash| patron_account::password_matches(password, hash))
    }

    /// The last day of the enrolment.
    pub(crate) fn expires(&self) -> Date {
        let fields = &self.patron.fields;
        fields.expires.unwrap_or(fields.enrolled)
    }
}

/// Whether the terminal's account does not see `patron`.
pub(crate) fn hidden(session: &Session<'_>, patron: PatronId) -> Result<bool, Unavailable> {
    (session.desk.patrons)
        .out_of_sight(session.staff.id, patron)
        .map(|branch| branch.is_some())
        .map_err(|_| Unavailable)
}

/// The patron with `card`, read at `now`.
pub(crate) fn find(
    session: &Session<'_>,
    card: Option<&str>,
    now: &Zoned,
) -> Result<Option<FoundPatron>, Unavailable> {
    let desk = session.desk;
    let Some(card) = card.map(str::trim).filter(|card| !card.is_empty()) else {
        return Ok(None);
    };
    let credentials = desk.accounts.credentials(card).map_err(|_| Unavailable)?;
    let Some(credentials) = credentials else {
        return Ok(None);
    };
    let Some(patron) = desk
        .patrons
        .patron(credentials.id)
        .map_err(|_| Unavailable)?
    else {
        return Ok(None);
    };
    let id = credentials.id;
    // A patron the terminal's account does not see is unknown to it, as Koha answers with
    // the independent branches (docs/specs/operations/staff-profiles.md, item 42c).
    if hidden(session, id)? {
        return Ok(None);
    }
    let today = now.date();
    let restrictions = desk
        .loans
        .restrictions(id, today)
        .map_err(|_| Unavailable)?;
    // Koha tells the terminal only what counts to the limit (`non_issues_charges`).
    let owed = desk.loans.owed_for_loans(id).map_err(|_| Unavailable)?;
    let balance = desk
        .loans
        .account(id)
        .map_err(|_| Unavailable)?
        .iter()
        .fold(Money(0), |sum, line| Money(sum.0 + line.outstanding.0));
    let charges = desk.self_check.open_charges(id).map_err(|_| Unavailable)?;
    let loans = desk.loans.loans(id, None, today).map_err(|_| Unavailable)?;
    let holds = desk.loans.holds(id, today).map_err(|_| Unavailable)?;
    let expires = patron.fields.expires.unwrap_or(patron.fields.enrolled);
    let family = desk.loans.family_debt(id).map_err(|_| Unavailable)?;
    let policy = desk
        .policy
        .circulation_policy_for(id, session.terminal.unit)
        .map_err(|_| Unavailable)?;
    let debt = policy.debt();
    let messages = if policy.terminal_tells_messages().value {
        messages_for(session, id, now)?
    } else {
        Vec::new()
    };
    let ends_soon =
        terminal_tells_enrolment_end(expires, today, policy.notify_borrower_departure().value);
    let standing = Standing::of(
        !restrictions.is_empty(),
        (expires, today),
        (owed, family),
        &debt,
    );
    Ok(Some(FoundPatron {
        patron,
        password_hash: credentials.password_hash,
        loans,
        holds,
        owed,
        balance,
        charges,
        standing,
        restriction_texts: texts_for_patron(restrictions),
        messages,
        debt,
        ends_soon,
    }))
}

/// The open messages for `patron` in the order they were written, each with its day and on
/// one line. A message shown here stays open: a screen says nothing of who read it.
///
/// Koha: `C4::SIP::ILS::Patron::new` (`SIP2AddOpacMessagesToScreenMessage`) and
/// `Koha::Patron::Message::message_without_newlines`.
fn messages_for(
    session: &Session<'_>,
    patron: PatronId,
    now: &Zoned,
) -> Result<Vec<String>, Unavailable> {
    let mut open = (session.desk.messages)
        .open_messages(patron)
        .map_err(|_| Unavailable)?;
    open.retain(|message| message.audience == Audience::Patron);
    open.reverse();
    let told = |message: PatronMessage| {
        let day = message.written_at.to_zoned(now.time_zone().clone()).date();
        format!("{}: {}", shown(day), message.text.replace('\n', " "))
    };
    Ok(open.into_iter().map(told).collect())
}

/// What the staff wrote for the patron with each of `restrictions`, never the staff's own
/// reason (docs/specs/circulation/suspension.md, item 17).
///
/// Koha: `borrowers.debarredcomment`, which `UpdateBorrowerDebarmentFlags` joins.
fn texts_for_patron(restrictions: Vec<HeldRestriction>) -> Vec<String> {
    restrictions
        .into_iter()
        .filter_map(|held| match held.cause {
            RestrictionCause::Staff(placed) => placed.patron_text,
            RestrictionCause::Rule(_) | RestrictionCause::Closing(_) => None,
        })
        .collect()
}

/// A date as the screen messages write it.
pub(crate) fn shown(date: Date) -> String {
    date.strftime("%d/%m/%Y").to_string()
}

/// The flags of a debt over the limit: Koha's `excessive_fees` compares the patron's own debt
/// with their own limit only.
fn over_limit(found: &FoundPatron) -> PatronFlags {
    if found.standing.over_limit == Some(OverLimit::Own) {
        PatronFlags::default()
            .with(PatronFlag::ExcessiveFines)
            .with(PatronFlag::ExcessiveFees)
    } else {
        PatronFlags::default()
    }
}

/// Whether `password` is the password of the patron `found`. A wrong one counts as a refused
/// sign-in of that card on the OPAC, from the address of the terminal; while the card waits
/// there, or everywhere, the password is not looked at and is told wrong, for SIP2 has no
/// other word (spec, item 21b). An empty one is no guess, and some terminals always send it.
///
/// Koha: `C4::SIP::ILS::Patron::check_password`, by `C4::Auth::checkpw`, which counts in
/// `borrowers.login_attempts`.
fn proves(session: &Session<'_>, found: &FoundPatron, password: &str) -> bool {
    if password.is_empty() {
        return found.password_matches(password);
    }
    let attempts = &session.desk.attempts;
    let (card, place) = (
        &found.patron.fields.cardnumber,
        Place::Network(session.address),
    );
    if !attempts.begin_from(card, place, Instant::now()) {
        return false;
    }
    let right = found.password_matches(password);
    if right {
        attempts.succeeded_from(card, place);
    }
    right
}

/// What the `24` and the `64` say of a patron found, with `password_ok` as the message
/// checks it.
fn known(session: &Session<'_>, found: &FoundPatron, password_ok: Option<bool>) -> KnownPatron {
    let standing = found.standing;
    let mut flags = over_limit(found);
    if standing.blocked() {
        flags = DENIED.into_iter().fold(flags, PatronFlags::with);
    }
    let mut message = "Greetings from Elzevir. ".to_owned();
    if standing.expired {
        message.push_str("Your account has expired as of ");
        message.push_str(&shown(found.expires()));
    } else if found.ends_soon {
        message.push_str("Your card will expire on ");
        message.push_str(&shown(found.expires()));
    }
    match standing.over_limit {
        Some(OverLimit::Own) => message.push_str(" -- Patron blocked by fines"),
        Some(OverLimit::Related(owed)) => {
            message.push_str(" -- Patron blocked by fines (");
            message.push_str(&perl_number(owed));
            message.push_str(") on related accounts");
        }
        Some(OverLimit::Guaranteed(owed)) => {
            message.push_str(" -- Patron blocked by fines (");
            message.push_str(&perl_number(owed));
            message.push_str(") on guaranteed accounts");
        }
        None => {}
    }
    if !found.restriction_texts.is_empty() {
        message.push_str(" -- ");
        message.push_str(&found.restriction_texts.join("\n"));
    }
    if found.owed.0 > 0 {
        message.push_str(" -- Patron owes ");
        message.push_str(&two_decimals(found.owed));
    } else if found.balance.0 < 0 {
        message.push_str(" -- Patron has credit of ");
        message.push_str(&two_decimals(Money(-found.balance.0)));
    }
    if !found.messages.is_empty() {
        message.push_str(" Messages for you: ");
        message.push_str(&found.messages.join(" / "));
    }
    KnownPatron {
        flags,
        language: "000".to_owned(),
        id: found.patron.fields.cardnumber.clone(),
        name: found.name(),
        password_ok,
        currency: session.desk.currency.clone(),
        fee_amount: Some(perl_number(found.owed)),
        screen_message: Some(message),
        print_line: None,
    }
}

/// Notes that the card was read at the terminal, for the last day the patron was active
/// (docs/specs/circulation/lgpd.md, item 61).
fn connected(session: &Session<'_>, found: Option<&FoundPatron>, now: &Zoned) {
    if let Some(found) = found {
        // A day that cannot be written is given up: the terminal still answers.
        let _unnoted =
            session
                .desk
                .accounts
                .note_activity(found.patron.id, Activity::Connection, now.date());
    }
}

/// `23`.
pub(crate) fn status(
    session: &Session<'_>,
    asked: &PatronStatus,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let found = find(session, asked.patron.as_deref(), now)?;
    connected(session, found.as_ref(), now);
    // Koha checks the password only when one that Perl reads as true was sent.
    let password = asked
        .patron_password
        .as_deref()
        .filter(|password| !password.is_empty() && *password != "0");
    let patron = found.as_ref().map(|found| {
        let ok = password.map(|password| proves(session, found, password));
        known(session, found, ok)
    });
    Ok(Response::PatronStatus(PatronStatusResponse {
        language: asked.language.clone(),
        now: now.datetime(),
        institution: asked.institution.clone().unwrap_or_default(),
        patron_id: asked.patron.clone().unwrap_or_default(),
        patron,
    }))
}

/// The flags that deny a loan, a renewal, a recall and a hold.
const DENIED: [PatronFlag; 4] = [
    PatronFlag::ChargeDenied,
    PatronFlag::RenewalDenied,
    PatronFlag::RecallDenied,
    PatronFlag::HoldDenied,
];

/// `01`: the card is told blocked in the answer, and nothing changes. Koha ends the
/// connection when nobody has the card; here the answer says so.
///
/// Koha: `C4::SIP::Sip::MsgType::handle_block_patron`, `C4::SIP::ILS::Patron::block`.
pub(crate) fn block(
    session: &Session<'_>,
    asked: &BlockPatron,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let patron = find(session, asked.patron.as_deref(), now)?.map(|found| {
        let mut patron = known(session, &found, None);
        patron.flags = DENIED.into_iter().fold(patron.flags, PatronFlags::with);
        patron.screen_message = Some("Block feature not implemented".to_owned());
        patron
    });
    Ok(Response::PatronStatus(PatronStatusResponse {
        language: "000".to_owned(),
        now: now.datetime(),
        institution: asked.institution.clone().unwrap_or_default(),
        patron_id: asked.patron.clone().unwrap_or_default(),
        patron,
    }))
}

/// `25`: with no password or the right one the answer denies nothing, and nothing changes.
///
/// Koha: `C4::SIP::ILS::Patron::enable`.
pub(crate) fn enable(
    session: &Session<'_>,
    asked: &PatronEnable,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let patron = find(session, asked.patron.as_deref(), now)?.map(|found| {
        let ok =
            (asked.patron_password.as_deref()).map(|password| proves(session, &found, password));
        let mut patron = known(session, &found, ok);
        if ok != Some(false) {
            patron.flags = over_limit(&found);
            patron.screen_message = Some("Enable feature not implemented.".to_owned());
        }
        patron
    });
    Ok(Response::PatronEnable(PatronEnableResponse {
        now: now.datetime(),
        institution: session.terminal.institution.clone(),
        patron_id: asked.patron.clone().unwrap_or_default(),
        patron,
    }))
}

/// `63`.
pub(crate) fn information(
    session: &Session<'_>,
    asked: &PatronInformation,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let found = find(session, asked.patron.as_deref(), now)?;
    connected(session, found.as_ref(), now);
    let patron = found.as_ref().map(|found| {
        let ok = asked
            .patron_password
            .as_deref()
            .map(|password| proves(session, found, password));
        (known(session, found, ok), details(found, asked, now))
    });
    Ok(Response::PatronInformation(PatronInformationResponse {
        language: asked.language.clone(),
        now: now.datetime(),
        institution: session.terminal.institution.clone(),
        patron_id: asked.patron.clone().unwrap_or_default(),
        patron,
    }))
}

/// A charge as the summary lists it: what it is for and what is left to pay.
///
/// Koha: `C4::SIP::ILS::Patron::fine_items`, with the description of the account line.
fn charge(charge: &OpenCharge) -> String {
    let name = (charge.reason.as_deref())
        .or(charge.title.as_deref())
        .unwrap_or_else(|| charge_name(charge.kind));
    format!("{name} {}", two_decimals(charge.outstanding))
}

/// What a charge with neither a reason nor an Item is called.
const fn charge_name(kind: DebitType) -> &'static str {
    match kind {
        DebitType::Account => "Account creation fee",
        DebitType::AccountRenew => "Account renewal fee",
        DebitType::ArticleRequest => "Article request fee",
        DebitType::Lost => "Lost item",
        DebitType::Manual => "Manual fee",
        DebitType::NewCard => "New card fee",
        DebitType::Overdue => "Overdue fine",
        DebitType::Payout => "Payout",
        DebitType::Processing => "Lost item processing fee",
        DebitType::Rent => "Rental fee",
        DebitType::RentDaily => "Daily rental fee",
        DebitType::RentDailyRenew => "Renewal of daily rental item",
        DebitType::RentRenew => "Renewal of rental item",
        DebitType::Reserve => "Hold fee",
        DebitType::ReserveExpired => "Hold waiting too long",
        DebitType::Void => "Voided credit",
        DebitType::Sale => "Sale",
    }
}

fn details(found: &FoundPatron, asked: &PatronInformation, now: &Zoned) -> PatronDetails {
    let overdue: Vec<String> = found
        .loans
        .iter()
        .filter(|loan| loan.due.timestamp() < now.timestamp())
        .map(|loan| loan.barcode.clone())
        .collect();
    let charged: Vec<String> = found
        .latest_first()
        .into_iter()
        .map(|loan| loan.barcode.clone())
        .collect();
    let hold_barcode = |hold: &PatronHold| hold.barcode.clone().unwrap_or_default();
    let holds: Vec<String> = found.holds.iter().map(hold_barcode).collect();
    let unavailable: Vec<String> = found
        .holds
        .iter()
        .filter(|hold| hold.found != Some(Found::Waiting))
        .map(hold_barcode)
        .collect();
    let counts = PatronCounts {
        holds: holds.len(),
        overdue: overdue.len(),
        charged: charged.len(),
        fines: found.charges.len(),
        recalls: 0,
        unavailable_holds: unavailable.len(),
    };
    let summary = asked.summary_kind().map(|kind| {
        let list = match kind {
            SummaryKind::Holds => holds,
            SummaryKind::Overdue => overdue,
            SummaryKind::Charged => charged,
            SummaryKind::UnavailableHolds => unavailable,
            SummaryKind::Fines => found.charges.iter().map(charge).collect(),
            SummaryKind::Recalls => Vec::new(),
        };
        Summary {
            kind,
            barcodes: slice(list, asked.start_item.as_deref(), asked.end_item.as_deref()),
        }
    });
    let fields = &found.patron.fields;
    // Koha's `limit || 5`: no limit reports 5; a limit of zero (`0.00`) reports zero.
    let limit = found.debt.limit.value.unwrap_or(DEFAULT_LIMIT);
    PatronDetails {
        counts,
        fee_limit: perl_number(limit),
        summary,
        address: fields.address.clone(),
        email: fields.email.clone(),
        phone: fields.phone.clone(),
        birthdate: fields
            .date_of_birth
            .map(|date| date.strftime("%Y%m%d").to_string()),
        category: Some(found.patron.category_name.clone()),
        internet_profile: Some(if found.standing.blocked() { "N" } else { "Y" }.to_owned()),
    }
}

/// The items from `start` to `end`, counted from 1, as Koha's `x_items` cuts a list.
fn slice(list: Vec<String>, start: Option<&str>, end: Option<&str>) -> Vec<String> {
    let number = |text: Option<&str>| text.and_then(|text| text.trim().parse::<usize>().ok());
    let skipped = number(start)
        .filter(|&start| start > 1)
        .map_or(0, |start| start - 1);
    let taken = number(end)
        .filter(|&end| end > 0 && end < list.len())
        .map_or(list.len(), |end| end);
    list.into_iter().take(taken).skip(skipped).collect()
}

#[cfg(test)]
mod tests {
    use super::slice;

    #[test]
    fn a_summary_is_cut_from_the_first_to_the_last_item_asked() {
        let list = || (1..=5).map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(slice(list(), None, None).len(), 5);
        assert_eq!(slice(list(), Some("2"), Some("3")), ["2", "3"]);
        assert_eq!(slice(list(), Some("0"), Some("9")).len(), 5);
        assert_eq!(slice(list(), Some("4"), None), ["4", "5"]);
    }
}
