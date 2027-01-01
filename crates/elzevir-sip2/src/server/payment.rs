// SPDX-License-Identifier: GPL-3.0-or-later
//! The payment made at the terminal (`37`) (docs/specs/circulation/sip2.md, item 32).
//!
//! Koha: `C4::SIP::Sip::MsgType::handle_fee_paid`, `C4::SIP::ILS::pay_fee`,
//! `C4::SIP::ILS::Transaction::FeePayment`.

use elzevir_app::accounts::{AccountLineId, AtTerminal, PaidRenewal, PayRefusal};
use elzevir_app::accounts::{PaymentRequest, SendId};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::loans::RenewRefusal;
use elzevir_app::staff::Permission;
use elzevir_domain::account::{PaymentKind, PaymentRefusal};
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use elzevir_domain::renewal::RenewalRefusal;
use jiff::Zoned;

use super::circulation::circulate;
use super::patron::find;
use super::{Session, Unavailable};
use crate::request::FeePaid;
use crate::response::{FeePaidResponse, Response};

/// What Koha says of an amount it does not take.
const NOT_AN_AMOUNT: &str = "Amount should be a positive decimal";

/// `37`.
pub(crate) fn fee_paid(
    session: &Session<'_>,
    asked: &FeePaid,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let outcome = match find(session, asked.patron.as_deref(), now)? {
        None => Err(Some("Invalid patron barcode.".to_owned())),
        Some(found) => pay(session, asked, found.patron.id, now)?,
    };
    let (accepted, screen_message) = match outcome {
        Ok(message) => (true, message),
        Err(message) => (false, message),
    };
    Ok(Response::FeePaid(FeePaidResponse {
        accepted,
        now: now.datetime(),
        institution: asked.institution.clone().unwrap_or_default(),
        patron_id: asked.patron.clone().unwrap_or_default(),
        transaction: asked.transaction.clone(),
        screen_message,
    }))
}

/// Whether the money is on the account, with what the screen says either way.
type Outcome = Result<Option<String>, Option<String>>;

fn pay(
    session: &Session<'_>,
    asked: &FeePaid,
    patron: PatronId,
    now: &Zoned,
) -> Result<Outcome, Unavailable> {
    let refused = |message: &str| Ok(Err(Some(message.to_owned())));
    let Some(sent) = asked.amount.as_deref().filter(|sent| !sent.is_empty()) else {
        return refused("A required parameter is missing");
    };
    let Some(amount) = amount(sent) else {
        return refused(NOT_AN_AMOUNT);
    };
    let lines = match asked.fee.as_deref().filter(|fee| !fee.is_empty()) {
        None => Vec::new(),
        Some(fee) => match fee.trim().parse() {
            Ok(id) => vec![AccountLineId(id)],
            // Koha says nothing of a charge it does not find.
            Err(_) => return Ok(Err(None)),
        },
    };
    let forgives =
        session.terminal.ways.writeoff_type.as_deref() == Some(asked.payment_type.as_str());
    let needed = if forgives {
        Permission::WriteOff
    } else {
        Permission::ReceivePayments
    };
    if !session.staff.can(needed) {
        return refused("Payment not allowed at this terminal");
    }
    let command = CirculationCommand::Pay(PaymentRequest {
        patron,
        kind: if forgives {
            PaymentKind::Writeoff
        } else {
            PaymentKind::Payment
        },
        amount,
        lines,
        desk: session.terminal.unit,
        at: now.clone(),
        method: None,
        // A terminal has no register yet: while the library has cash registers, money in cash
        // is refused here and by card belongs to no session (cash-register.md, item 46).
        register: None,
        send: send_id(session, asked, patron, amount),
        terminal: Some(AtTerminal {
            paid_by: (asked.payment_type.chars())
                .filter(char::is_ascii_alphanumeric)
                .collect(),
            keeps_excess: session.terminal.ways.keeps_excess,
        }),
    });
    Ok(match circulate(session, command)? {
        Ok(CirculationOutput::Paid(paid)) => Ok(renewals_message(&paid.renewals)),
        // The answer to the first sending was lost: the money is on the account.
        Err(CirculationRefusal::Pay(PayRefusal::AlreadyRecorded(_))) => Ok(None),
        Err(CirculationRefusal::Pay(PayRefusal::Amount(PaymentRefusal::NotPositive))) => {
            Err(Some(NOT_AN_AMOUNT.to_owned()))
        }
        Err(CirculationRefusal::Pay(PayRefusal::UnknownMethod)) => {
            Err(Some("Invalid payment type".to_owned()))
        }
        Ok(_) | Err(_) => Err(None),
    })
}

/// The name of the payment when the terminal numbers it (`BK`): the same terminal, number,
/// day, patron, amount and charge are the same payment. A terminal whose numbers start again
/// the next day is not taken for a repetition.
fn send_id(
    session: &Session<'_>,
    asked: &FeePaid,
    patron: PatronId,
    amount: Money,
) -> Option<SendId> {
    let number = asked.transaction.as_deref()?.trim();
    if number.is_empty() {
        return None;
    }
    let day: String = asked.date.chars().take(8).collect();
    Some(SendId::of_terminal(&[
        "sip2",
        &session.terminal.login,
        number,
        &day,
        &patron.0.to_string(),
        &amount.0.to_string(),
        asked.fee.as_deref().unwrap_or_default().trim(),
        &asked.payment_type,
    ]))
}

/// An amount as terminals write it: units and, after a point or a comma, the cents; what is
/// past the cents is dropped. `None` when it is anything else or not more than zero.
fn amount(sent: &str) -> Option<Money> {
    let sent = sent.trim();
    let (units, rest) = sent.split_once(['.', ',']).unwrap_or((sent, ""));
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(units) || !digits(rest) || (units.is_empty() && rest.is_empty()) {
        return None;
    }
    let units: i64 = if units.is_empty() {
        0
    } else {
        units.parse().ok()?
    };
    let cents: String = rest.chars().chain("00".chars()).take(2).collect();
    let total = units
        .checked_mul(100)?
        .checked_add(cents.parse::<i64>().ok()?)?;
    (total > 0).then_some(Money(total))
}

/// What the screen says of the late loans the payment renewed or tried to (renewal.md,
/// item 6d).
fn renewals_message(renewals: &[PaidRenewal]) -> Option<String> {
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    for renewal in renewals {
        match &renewal.outcome {
            Ok(_) => done.push(format!("\"{}\"", renewal.title)),
            Err(refusal) => failed.push(format!("\"{}\" : {}", renewal.title, why(refusal))),
        }
    }
    let mut message = String::new();
    if !done.is_empty() {
        message = format!(" The following items were renewed: {}. ", done.join(", "));
    }
    if !failed.is_empty() {
        if message.is_empty() {
            message.push(' ');
        }
        message.push_str("The following items were not renewed: ");
        message.push_str(&failed.join(", "));
        message.push('.');
    }
    (!message.is_empty()).then_some(message)
}

/// Why a loan was not renewed, in the words of `handle_fee_paid`, which has none for the last.
const fn why(refusal: &RenewRefusal) -> &'static str {
    match refusal {
        RenewRefusal::UnknownBarcode => "No matching item could be found",
        RenewRefusal::NotOnLoan => "Item is not checked out",
        RenewRefusal::Restricted => "Patron is currently restricted",
        RenewRefusal::Refused(reason) => match reason {
            RenewalRefusal::Recalled => "Item has been recalled",
            RenewalRefusal::OnHold => "On hold for another patron",
            RenewalRefusal::TooMany { .. } => "Renewed the maximum number of times",
            RenewalRefusal::TooSoon { .. } => "Cannot yet be renewed",
            RenewalRefusal::Restricted { .. } => "Patron is currently restricted",
            RenewalRefusal::OnSite => "Item is an onsite checkout",
            RenewalRefusal::LeftOut { .. } | RenewalRefusal::WantedBack { .. } => {
                "Item is not allowed renewal"
            }
            RenewalRefusal::NoMoreTime { .. } => "Renewal gives no later due date",
            RenewalRefusal::AutomaticExpired { .. } => {
                "Scheduled for automatic renewal and cannot be renewed because the patron's account has expired"
            }
            RenewalRefusal::AutomaticTooLate { .. } => {
                "Scheduled for automatic renewal and cannot yet be any more"
            }
            RenewalRefusal::AutomaticDebt { .. } => "Scheduled for automatic renewal",
            RenewalRefusal::Booked { .. }
            | RenewalRefusal::Overdue { .. }
            | RenewalRefusal::TooMuchOwing { .. } => "Renewal not allowed",
        },
        _ => "Renewal not allowed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_units_and_cents_after_a_point_or_a_comma() {
        for (sent, cents) in [
            ("2", 200),
            ("2.5", 250),
            ("2.50", 250),
            ("1,50", 150),
            (" 0.01 ", 1),
            (".75", 75),
            ("1.255", 125),
        ] {
            assert_eq!(amount(sent), Some(Money(cents)), "{sent:?}");
        }
        for none in [
            "",
            ".",
            "0",
            "0.00",
            "0.001",
            "-1.00",
            "+1",
            "abc",
            "2.00abc",
            "R$ 2,00",
            "1.234,50",
            "1e3",
            "99999999999999999999",
            "92233720368547758.08",
            "\u{662}",
        ] {
            assert_eq!(amount(none), None, "{none:?}");
        }
    }
}
