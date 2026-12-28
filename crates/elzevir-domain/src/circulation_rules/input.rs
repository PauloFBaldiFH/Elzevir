// SPDX-License-Identifier: GPL-3.0-or-later
//! Formats for staff entries. The switch keeps Koha's less restrictive text values.

use elzevir_data::RuleKind;
use jiff::civil::Date;

use super::{RuleScopeKey, RuleValueError, checked_value, is_plain_decimal};
use crate::account::rule_money;

/// Both extra fees are charged in cents even though Koha does not mark them as money.
pub(super) const fn is_amount(kind: RuleKind) -> bool {
    kind.info().is_monetary
        || matches!(
            kind,
            RuleKind::ExpireReservesCharge | RuleKind::LostItemProcessingFee
        )
}

/// Whether the leading amount fits in cents, including the rounding of the third
/// fractional digit. Follow the same prefix convention as [`crate::account::rule_money`]
/// so the switch can still preserve old values with trailing text.
#[must_use]
pub fn rule_amount_fits(value: &str) -> bool {
    let value = value.trim_start();
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let end = unsigned
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(unsigned.len());
    let (whole, rest) = unsigned.split_at(end);
    if whole.is_empty() {
        return true;
    }
    // Round just the fractional part with the reader used at checkout. Converting
    // the whole amount first would already have lost the overflow.
    let cents = if rest.starts_with('.') {
        rule_money(rest).map_or(0, |money| money.0)
    } else {
        0
    };
    whole
        .parse::<i64>()
        .ok()
        .and_then(|units| units.checked_mul(100))
        .and_then(|amount| amount.checked_add(cents))
        .is_some()
}

/// The value of a new staff entry, with a decimal dot for storage. Deletion and
/// deliberately blank values follow the same rules as [`checked_value`].
///
/// # Errors
///
/// A [`RuleValueError`] if the scope, length or format does not fit the rule.
pub fn checked_staff_value(
    kind: RuleKind,
    scope: &RuleScopeKey,
    value: Option<&str>,
) -> Result<Option<String>, RuleValueError> {
    let normalized = value
        .filter(|s| is_amount(kind) && s.contains(','))
        .map(|s| s.replace(',', "."));
    let stored = checked_value(kind, scope, normalized.as_deref().or(value))?;
    if let Some(text) = stored.as_deref().filter(|s| !s.is_empty()) {
        check_format(kind, text)?;
    }
    Ok(stored)
}

fn check_date(value: &str) -> Result<(), RuleValueError> {
    (value.len() == 10
        && value
            .parse::<Date>()
            .is_ok_and(|day| day.to_string() == value))
    .then_some(())
    .ok_or(RuleValueError::Date)
}

fn check_format(kind: RuleKind, value: &str) -> Result<(), RuleValueError> {
    use RuleKind as K;
    let choices = |options: &'static [&'static str]| {
        options
            .contains(&value)
            .then_some(())
            .ok_or(RuleValueError::Choice(options))
    };
    match kind {
        K::AutoRenew
        | K::CapFineToReplacementPrice
        | K::ChargeperiodChargeAt
        | K::FillOtherBiblioHoldsPolicy
        | K::InterlibraryRequests
        | K::WaitingHoldCancellation => choices(&["0", "1"]),
        K::Daysmode => choices(&["Calendar", "Datedue", "Days", "Dayweek"]),
        K::Lengthunit => choices(&["days", "hours"]),
        K::Hardduedatecompare => choices(&["-1", "0", "1"]),
        K::Onshelfholds => choices(&["0", "1", "2"]),
        K::Opacitemholds => choices(&["Y", "N", "F"]),
        K::Holdallowed => choices(&[
            "not_allowed",
            "from_home_library",
            "from_any_library",
            "from_local_hold_group",
        ]),
        K::HoldFulfillmentPolicy => choices(&[
            "any",
            "homebranch",
            "holdingbranch",
            "holdgroup",
            "patrongroup",
        ]),
        K::Returnbranch => choices(&[
            "homebranch",
            "holdingbranch",
            "noreturn",
            "returnbylibrarygroup",
        ]),
        K::Lostreturn | K::Processingreturn => {
            choices(&["refund", "refund_unpaid", "charge", "restore", "0"])
        }
        K::Hardduedate | K::NoAutoRenewalAfterHardLimit => check_date(value),
        K::Rentaldiscount => is_plain_decimal(value)
            .then_some(())
            .ok_or(RuleValueError::Discount),
        K::ExpireReservesCharge | K::LostItemProcessingFee => is_plain_decimal(value)
            .then_some(())
            .ok_or(RuleValueError::NotDecimal),
        K::Chargeperiod
        | K::Decreaseloanholds
        | K::Finedays
        | K::Firstremind
        | K::HoldsPerDay
        | K::HoldsPerRecord
        | K::HoldsPickupPeriod
        | K::InterlibraryBranchOpen
        | K::InterlibraryBranchYear
        | K::InterlibraryPatronOpen
        | K::InterlibraryPatronYear
        | K::Issuelength
        | K::MaxHolds
        | K::Maxissueqty
        | K::Maxonsiteissueqty
        | K::Maxsuspensiondays
        | K::NoAutoRenewalAfter
        | K::Noautorenewalbefore
        | K::Norenewalbefore
        | K::PatronMaxissueqty
        | K::PatronMaxonsiteissueqty
        | K::Renewalperiod
        | K::Renewalsallowed
        | K::Reservesallowed
        | K::SuspensionChargeperiod => (value.bytes().all(|b| b.is_ascii_digit())
            && value.parse::<u32>().is_ok())
        .then_some(())
        .ok_or(RuleValueError::WholeNumber),
        // The shared check covers marked amounts. The staff command rejects hidden kinds.
        K::EnrolmentFee
        | K::Fine
        | K::HoldFee
        | K::Overduefinescap
        | K::RentalFee
        | K::RentalFeeDaily
        | K::RentalFeeHourly
        | K::Note
        | K::ArticleRequestFee
        | K::ArticleRequests
        | K::BookingsLeadPeriod
        | K::BookingsTrailPeriod
        | K::OnShelfRecalls
        | K::OpenArticleRequestsLimit
        | K::RecallDueDateInterval
        | K::RecallOverdueFine
        | K::RecallShelfTime
        | K::RecallsAllowed
        | K::RecallsPerRecord
        | K::UnseenRenewalsAllowed => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circulation_rules::{RuleEffect, rule_effect};

    #[test]
    fn every_decision_rejects_unknown_text_and_keeps_the_blank_convention() {
        let any = RuleScopeKey::default();
        for kind in RuleKind::ALL {
            let value = |s| checked_staff_value(kind, &any, s);
            assert_eq!(value(None), Ok(None));
            assert_eq!(
                value(Some("")),
                Ok(kind.info().can_be_blank.then(String::new)),
                "{kind:?}"
            );
            match rule_effect(kind) {
                RuleEffect::Decides => assert!(value(Some("unknown")).is_err(), "{kind:?}"),
                RuleEffect::Note => {
                    assert_eq!(value(Some("unknown")), Ok(Some("unknown".to_owned())))
                }
                _ => {}
            }
        }
    }

    #[test]
    fn the_formats_accept_whole_codes_dates_and_amounts_only() {
        use RuleKind as K;
        for (kind, valid, invalid) in [
            (K::Issuelength, "0", "+1"),
            (K::HoldsPerDay, "04", "4.0"),
            (K::InterlibraryPatronOpen, "1", "4294967296"),
            (K::AutoRenew, "0", "2"),
            (K::Daysmode, "Dayweek", "dayweek"),
            (K::Lengthunit, "hours", "hour"),
            (K::Hardduedatecompare, "-1", "-2"),
            (K::Onshelfholds, "2", "3"),
            (K::Opacitemholds, "F", "f"),
            (K::Holdallowed, "from_local_hold_group", "any"),
            (K::HoldFulfillmentPolicy, "patrongroup", "not_allowed"),
            (K::Returnbranch, "returnbylibrarygroup", "home"),
            (K::Lostreturn, "refund_unpaid", "1"),
            (K::Processingreturn, "0", "none"),
            (K::Hardduedate, "2028-02-29", "2027-02-29"),
            (
                K::NoAutoRenewalAfterHardLimit,
                "2026-06-05",
                "2026-06-05T00:00:00",
            ),
            (K::Rentaldiscount, "12.5", "-0.5"),
            (
                K::RentalFee,
                "92233720368547758.074",
                "92233720368547758.075",
            ),
            (K::ExpireReservesCharge, "0.25", "0.25x"),
            (K::LostItemProcessingFee, "1.50", "1.50,55"),
        ] {
            let check = |s| checked_staff_value(kind, &RuleScopeKey::default(), Some(s));
            assert_eq!(check(valid), Ok(Some(valid.to_owned())), "{kind:?}");
            assert!(check(invalid).is_err(), "{kind:?}");
        }
    }
}
