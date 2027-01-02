// SPDX-License-Identifier: GPL-3.0-or-later
//! Circulation rules: where each value comes from, and what a value may be
//! (docs/specs/circulation/rules.md).
//!
//! A rule is a value for one [`RuleKind`] at one scope: a branch, a patron category and a
//! circulation policy, each of them given or left as "any". Koha's third dimension is the
//! item type; in Elzevir it is the circulation policy the Item carries.

use elzevir_data::policy_choice::DeclaredEffect;
use elzevir_data::{RuleKind, RuleScope};
use jiff::civil::Date;

use crate::account::rule_money;
use crate::catalog::{BranchId, PolicyId};
use crate::patron::PatronCategoryId;

/// Longest rule value (Koha: `circulation_rules.rule_value`, `varchar(32)`).
pub const MAX_RULE_VALUE: usize = 32;

/// Where a rule applies; `None` is "any" (Koha's `*`).
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct RuleScopeKey {
    /// The branch.
    pub branch: Option<BranchId>,
    /// The patron category.
    pub category: Option<PatronCategoryId>,
    /// The circulation policy of the Item.
    pub policy: Option<PolicyId>,
}

impl RuleScopeKey {
    /// Whether a rule set at `self` applies to a loan at `at`: every dimension the rule
    /// names is the one asked for, and a dimension asked as "any" takes only rules for any.
    #[must_use]
    pub fn covers(&self, at: &Self) -> bool {
        fn fits<T: PartialEq + Copy>(rule: Option<T>, asked: Option<T>) -> bool {
            rule.is_none() || rule == asked
        }
        fits(self.branch, at.branch)
            && fits(self.category, at.category)
            && fits(self.policy, at.policy)
    }

    /// The widest scope both `self` and `other` cover; `None` when no loan is of both.
    #[must_use]
    pub fn meet(&self, other: &Self) -> Option<Self> {
        let both = Self {
            branch: self.branch.or(other.branch),
            category: self.category.or(other.category),
            policy: self.policy.or(other.policy),
        };
        (self.covers(&both) && other.covers(&both)).then_some(both)
    }

    /// How specific the scope is, branch first, then category, then policy: the order in
    /// which a more specific rule wins.
    const fn specificity(&self) -> (bool, bool, bool) {
        (
            self.branch.is_some(),
            self.category.is_some(),
            self.policy.is_some(),
        )
    }

    /// Whether the dimension is given.
    #[must_use]
    pub const fn names(&self, dimension: RuleScope) -> bool {
        match dimension {
            RuleScope::Branch => self.branch.is_some(),
            RuleScope::PatronCategory => self.category.is_some(),
            RuleScope::ItemType => self.policy.is_some(),
        }
    }
}

/// One stored rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CirculationRule {
    /// What it sets.
    pub kind: RuleKind,
    /// Where it applies.
    pub scope: RuleScopeKey,
    /// The value as stored; an empty text is a value, not an absence.
    pub value: String,
}

/// Whether `holds` is true of the value of `kind` that applies at `at`, and at every narrower
/// scope where another rule of `kind` begins to count: whether it is true of every loan that
/// `at` covers.
pub(crate) fn everywhere(
    rules: &[CirculationRule],
    kind: RuleKind,
    at: &RuleScopeKey,
    holds: impl Fn(Option<&str>) -> bool,
) -> bool {
    rules
        .iter()
        .filter(|rule| rule.kind == kind)
        .filter_map(|rule| at.meet(&rule.scope))
        .chain([*at])
        .all(|at| holds(effective_rule(rules, kind, &at).map(|rule| rule.value.as_str())))
}

/// The rule of `kind` that applies at `at`: among the rules whose scope covers `at`, the
/// one with a branch wins over any without, then one with a category, then one with a
/// policy. The rule returned carries its scope, which says where the value came from.
///
/// Koha: `Koha::CirculationRules::get_effective_rule` (ordered by branch, category and
/// item type, descending, so that `NULL`, "any", comes last).
#[must_use]
pub fn effective_rule<'a>(
    rules: &'a [CirculationRule],
    kind: RuleKind,
    at: &RuleScopeKey,
) -> Option<&'a CirculationRule> {
    resolve(rules.iter(), kind, at)
}

fn resolve<'a>(
    rules: impl Iterator<Item = &'a CirculationRule>,
    kind: RuleKind,
    at: &RuleScopeKey,
) -> Option<&'a CirculationRule> {
    rules
        .filter(|rule| rule.kind == kind && rule.scope.covers(at))
        .max_by_key(|rule| rule.scope.specificity())
}

/// Evidence for the effective column of the circulation rules table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleExplanation<'a> {
    /// The stored rule returned by normal resolution, including a deliberate blank.
    pub effective: &'a CirculationRule,
    /// The next matching rule and the dimension that gave the effective rule priority.
    pub alternative: Option<(&'a CirculationRule, RuleScope)>,
}

/// Explain the saved rules at this scope without evaluating a loan. Only the
/// administration view needs a second lookup, excluding the winning scope.
#[must_use]
pub fn explain_rule<'a>(
    rules: &'a [CirculationRule],
    kind: RuleKind,
    at: &RuleScopeKey,
) -> Option<RuleExplanation<'a>> {
    let effective = effective_rule(rules, kind, at)?;
    let alternative = if effective.scope == RuleScopeKey::default() {
        None
    } else {
        let others = rules.iter().filter(|rule| rule.scope != effective.scope);
        resolve(others, kind, at).map(|next| {
            let dimension = if effective.scope.branch != next.scope.branch {
                RuleScope::Branch
            } else if effective.scope.category != next.scope.category {
                RuleScope::PatronCategory
            } else {
                RuleScope::ItemType
            };
            (next, dimension)
        })
    };
    Some(RuleExplanation {
        effective,
        alternative,
    })
}

/// Why a rule value cannot be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RuleValueError {
    /// The kind is not set per this dimension, so the scope must leave it as "any".
    #[error("this rule is not set per {0:?}")]
    OutOfScope(RuleScope),
    /// An amount of money that is not digits with an optional decimal part.
    #[error("not an amount of money")]
    NotDecimal,
    /// The amount cannot be represented after rounding to cents.
    #[error("the amount is too large")]
    AmountOutOfRange,
    /// A count or duration needs a nonnegative integer.
    #[error("expected a whole number from zero")]
    WholeNumber,
    /// A new loan, renewal or pickup period must fit the staff entry range.
    #[error("expected a whole number from 0 to 3650")]
    PeriodOutOfRange,
    /// A rental discount needs a nonnegative percentage.
    #[error("expected a nonnegative percentage")]
    Discount,
    /// A full calendar date is required.
    #[error("expected a date in YYYY-MM-DD")]
    Date,
    /// The value must be one of these codes.
    #[error("expected one of {0:?}")]
    Choice(&'static [&'static str]),
    /// Longer than [`MAX_RULE_VALUE`] characters.
    #[error("the value is too long")]
    TooLong,
}

/// The value to store for `kind` at `scope`: `None` removes the rule. An empty value
/// removes it too when the kind cannot be blank.
///
/// # Errors
///
/// [`RuleValueError`] when the scope names a dimension the kind is not set by, a
/// marked monetary value is not a plain decimal, an amount overflows cents, or
/// the value is too long. New staff writes also go through [`checked_staff_value`].
///
/// Koha: `Koha::CirculationRules::set_rule`.
pub fn checked_value(
    kind: RuleKind,
    scope: &RuleScopeKey,
    value: Option<&str>,
) -> Result<Option<String>, RuleValueError> {
    for dimension in [
        RuleScope::Branch,
        RuleScope::PatronCategory,
        RuleScope::ItemType,
    ] {
        if scope.names(dimension) && !kind.is_scoped_by(dimension) {
            return Err(RuleValueError::OutOfScope(dimension));
        }
    }
    let info = kind.info();
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() && !info.can_be_blank {
        return Ok(None);
    }
    if is_amount(kind) && !rule_amount_fits(value) {
        return Err(RuleValueError::AmountOutOfRange);
    }
    if value.chars().count() > MAX_RULE_VALUE {
        return Err(RuleValueError::TooLong);
    }
    if info.is_monetary && !value.is_empty() && !is_plain_decimal(value) {
        return Err(RuleValueError::NotDecimal);
    }
    Ok(Some(value.to_owned()))
}

/// `^\d+(\.\d+)?$`.
fn is_plain_decimal(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    digits(whole) && fraction.is_none_or(digits)
}

/// Both extra fees are charged in cents even though Koha does not mark them as money.
const fn is_amount(kind: RuleKind) -> bool {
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

fn whole_number(value: &str, max: u32) -> bool {
    value.bytes().all(|b| b.is_ascii_digit()) && value.parse::<u32>().is_ok_and(|n| n <= max)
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
        K::OnShelfRecalls => choices(&["any", "all"]),
        K::ArticleRequests => choices(&["no", "yes", "bib_only", "item_only"]),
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
        K::BookingsLeadPeriod
        | K::BookingsTrailPeriod
        | K::Decreaseloanholds
        | K::HoldsPickupPeriod
        | K::Issuelength
        | K::NoAutoRenewalAfter
        | K::Noautorenewalbefore
        | K::Norenewalbefore
        | K::RecallDueDateInterval
        | K::RecallShelfTime
        | K::Renewalperiod => whole_number(value, 3_650)
            .then_some(())
            .ok_or(RuleValueError::PeriodOutOfRange),
        K::Chargeperiod
        | K::Finedays
        | K::Firstremind
        | K::HoldsPerDay
        | K::HoldsPerRecord
        | K::InterlibraryBranchOpen
        | K::InterlibraryBranchYear
        | K::InterlibraryPatronOpen
        | K::InterlibraryPatronYear
        | K::MaxHolds
        | K::Maxissueqty
        | K::Maxonsiteissueqty
        | K::Maxsuspensiondays
        | K::OpenArticleRequestsLimit
        | K::PatronMaxissueqty
        | K::PatronMaxonsiteissueqty
        | K::RecallsAllowed
        | K::RecallsPerRecord
        | K::Renewalsallowed
        | K::Reservesallowed
        | K::SuspensionChargeperiod => whole_number(value, u32::MAX)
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
        | K::RecallOverdueFine
        | K::UnseenRenewalsAllowed => Ok(()),
    }
}

/// What a stored value of a kind does in this version (docs/specs/circulation/rules.md,
/// items 16 to 19). Decision D3 of the v7.5 audit: values are kept whatever the effect.
///
/// The same declared effects as the policy choices (ADR 0021, item 6): a rule without effect
/// says why with a [`PendingRule`], a hidden one names its [`AbsentModule`].
pub type RuleEffect = DeclaredEffect<PendingRule, AbsentModule>;

/// Why a stored rule has no effect yet, and the roadmap item that gives it one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PendingRule {
    /// The shorter loan when holds queue, until evolution item W2-20 gave it its effect.
    /// No kind is pending for it any more; switch reports stored before still name it.
    HoldRules,
    /// The patron asking to cancel a hold already waiting, until evolution item W2-22 gave
    /// it its effect. No kind is pending for it any more; switch reports stored before
    /// still name it.
    WaitingHoldCancellation,
    /// Hold, expired hold and rental charges, until evolution item W2-33 gave them their
    /// effect. No kind is pending for it any more; switch reports stored before still name it.
    Fees,
}

/// The module a hidden rule belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AbsentModule {
    /// Recalls, until evolution card H-01a gave its rules their effect. No kind is hidden for
    /// it any more; switch reports stored before still name it.
    Recalls,
    /// Item bookings, until evolution card H-01b gave its rules their effect. No kind is hidden
    /// for it any more; switch reports stored before still name it.
    Bookings,
    /// Copies of articles, until evolution item W7-11 gave their rules their effect. No kind is
    /// hidden for it any more; switch reports stored before still name it.
    ArticleRequests,
    /// Renewals counted as "unseen" (Koha's `UnseenRenewals`), which nothing triggers.
    UnseenRenewals,
}

/// The declared effect of `kind`. The `match` names every kind, so a kind added to Koha's
/// list without a declared effect does not compile.
#[must_use]
pub const fn rule_effect(kind: RuleKind) -> RuleEffect {
    use RuleKind as K;
    match kind {
        K::AutoRenew
        | K::BookingsLeadPeriod
        | K::BookingsTrailPeriod
        | K::CapFineToReplacementPrice
        | K::Chargeperiod
        | K::ChargeperiodChargeAt
        | K::Daysmode
        | K::Decreaseloanholds
        | K::EnrolmentFee
        | K::FillOtherBiblioHoldsPolicy
        | K::ExpireReservesCharge
        | K::Fine
        | K::Finedays
        | K::HoldFee
        | K::Firstremind
        | K::Hardduedate
        | K::Hardduedatecompare
        | K::HoldFulfillmentPolicy
        | K::Holdallowed
        | K::InterlibraryBranchOpen
        | K::InterlibraryBranchYear
        | K::InterlibraryPatronOpen
        | K::InterlibraryPatronYear
        | K::InterlibraryRequests
        | K::HoldsPerDay
        | K::HoldsPerRecord
        | K::HoldsPickupPeriod
        | K::Issuelength
        | K::Lengthunit
        | K::LostItemProcessingFee
        | K::Lostreturn
        | K::MaxHolds
        | K::Maxissueqty
        | K::Maxonsiteissueqty
        | K::Maxsuspensiondays
        | K::NoAutoRenewalAfter
        | K::NoAutoRenewalAfterHardLimit
        | K::Noautorenewalbefore
        | K::Norenewalbefore
        | K::Onshelfholds
        | K::Opacitemholds
        | K::Overduefinescap
        | K::PatronMaxissueqty
        | K::PatronMaxonsiteissueqty
        | K::Processingreturn
        | K::Renewalperiod
        | K::Rentaldiscount
        | K::RentalFee
        | K::RentalFeeDaily
        | K::RentalFeeHourly
        | K::Renewalsallowed
        | K::Reservesallowed
        | K::Returnbranch
        | K::SuspensionChargeperiod
        | K::RecallsAllowed
        | K::RecallsPerRecord
        | K::OnShelfRecalls
        | K::RecallDueDateInterval
        | K::RecallOverdueFine
        | K::RecallShelfTime
        | K::WaitingHoldCancellation
        | K::ArticleRequests
        | K::ArticleRequestFee
        | K::OpenArticleRequestsLimit => RuleEffect::Decides,
        K::Note => RuleEffect::Note,
        K::UnseenRenewalsAllowed => RuleEffect::Hidden(AbsentModule::UnseenRenewals),
    }
}

/// Whether a rule of `kind` sets what the library charges or gives back, or how long it
/// suspends a patron. Changing one needs the permission for money and patron blocks, and
/// any other kind the one for circulation (docs/specs/operations/staff-profiles.md,
/// item 43d).
#[must_use]
pub const fn charges_or_blocks(kind: RuleKind) -> bool {
    use RuleKind as K;
    matches!(
        kind,
        K::ArticleRequestFee
            | K::CapFineToReplacementPrice
            | K::Chargeperiod
            | K::ChargeperiodChargeAt
            | K::EnrolmentFee
            | K::ExpireReservesCharge
            | K::Fine
            | K::Finedays
            | K::Firstremind
            | K::HoldFee
            | K::LostItemProcessingFee
            | K::Lostreturn
            | K::Maxsuspensiondays
            | K::Overduefinescap
            | K::Processingreturn
            | K::RecallOverdueFine
            | K::Rentaldiscount
            | K::RentalFee
            | K::RentalFeeDaily
            | K::RentalFeeHourly
            | K::SuspensionChargeperiod
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
                    assert_eq!(value(Some("unknown")), Ok(Some("unknown".to_owned())));
                }
                _ => {}
            }
        }
    }

    #[test]
    fn staff_period_limits_leave_imports_and_counts_unchanged() {
        use RuleKind as K;
        let scope = RuleScopeKey::default();
        for kind in [
            K::Issuelength,
            K::Renewalperiod,
            K::Decreaseloanholds,
            K::Norenewalbefore,
            K::Noautorenewalbefore,
            K::NoAutoRenewalAfter,
            K::HoldsPickupPeriod,
            K::RecallDueDateInterval,
            K::RecallShelfTime,
            K::BookingsLeadPeriod,
            K::BookingsTrailPeriod,
        ] {
            let staff = |value| checked_staff_value(kind, &scope, Some(value));
            for value in ["0", "3650", "003650"] {
                assert_eq!(staff(value), Ok(Some(value.to_owned())), "{kind:?}");
            }
            for value in ["3651", "4294967295", "4294967296", "-1", "3.5"] {
                assert_eq!(
                    staff(value),
                    Err(RuleValueError::PeriodOutOfRange),
                    "{kind:?} {value}"
                );
                assert_eq!(
                    checked_value(kind, &scope, Some(value)),
                    Ok(Some(value.to_owned()))
                );
            }
        }
        assert!(checked_staff_value(K::Renewalsallowed, &scope, Some("3651")).is_ok());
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

    /// Koha marks the kinds that are amounts; each of them charges, whatever else does.
    #[test]
    fn every_amount_of_money_charges_or_blocks() {
        for kind in RuleKind::ALL {
            assert!(
                !kind.info().is_monetary || charges_or_blocks(kind),
                "{}",
                kind.koha_name()
            );
        }
        assert!(!charges_or_blocks(RuleKind::Issuelength));
        assert!(!charges_or_blocks(RuleKind::Returnbranch));
    }

    fn at(branch: Option<i64>, category: Option<i64>, policy: Option<i64>) -> RuleScopeKey {
        RuleScopeKey {
            branch: branch.map(BranchId),
            category: category.map(PatronCategoryId),
            policy: policy.map(PolicyId),
        }
    }

    fn rule(scope: RuleScopeKey, value: &str) -> CirculationRule {
        CirculationRule {
            kind: RuleKind::Issuelength,
            scope,
            value: value.to_owned(),
        }
    }

    #[test]
    fn a_branch_wins_over_a_category_and_a_category_over_a_policy() {
        let rules = [
            rule(at(None, None, None), "21"),
            rule(at(None, Some(2), None), "7"),
            rule(at(None, None, Some(3)), "3"),
            rule(at(Some(1), None, Some(3)), "2"),
            rule(at(None, Some(2), Some(3)), "5"),
            rule(at(Some(1), None, None), "14"),
        ];
        let value = |key| {
            effective_rule(&rules, RuleKind::Issuelength, &key).map(|rule| rule.value.as_str())
        };
        assert_eq!(value(at(Some(1), Some(2), Some(3))), Some("2"));
        assert_eq!(value(at(Some(1), Some(2), Some(4))), Some("14"));
        assert_eq!(value(at(None, Some(2), Some(3))), Some("5"));
        assert_eq!(value(at(None, Some(2), None)), Some("7"));
        assert_eq!(value(at(None, None, None)), Some("21"));
        assert_eq!(value(at(Some(9), Some(9), Some(9))), Some("21"));
        assert_eq!(
            effective_rule(&rules, RuleKind::Fine, &at(None, None, None)),
            None
        );
    }

    #[test]
    fn the_explanation_compares_only_saved_matches_of_this_kind() {
        let branch = at(Some(1), None, None);
        let category = at(None, Some(2), None);
        let policy = at(None, None, Some(3));
        let all = at(Some(1), Some(2), Some(3));
        let mut other = rule(all, "9");
        other.kind = RuleKind::Fine;
        let rules = [
            rule(category, "7"),
            rule(at(Some(4), Some(2), Some(3)), "999"),
            rule(RuleScopeKey::default(), "21"),
            rule(policy, "7"),
            rule(branch, ""),
            other,
        ];
        let comparison = |scope| {
            let result = explain_rule(&rules, RuleKind::Issuelength, &scope)?;
            let (next, reason) = result.alternative?;
            Some((result.effective.value.as_str(), next.scope, reason))
        };
        assert_eq!(comparison(all), Some(("", category, RuleScope::Branch)));
        assert_eq!(
            comparison(at(None, Some(2), Some(3))),
            Some(("7", policy, RuleScope::PatronCategory))
        );
        assert_eq!(
            comparison(policy),
            Some(("7", RuleScopeKey::default(), RuleScope::ItemType))
        );
        assert_eq!(comparison(RuleScopeKey::default()), None);
        assert!(explain_rule(&rules, RuleKind::Fine, &category).is_none());
    }

    #[test]
    fn values_follow_the_kind() {
        let any = RuleScopeKey::default();
        assert_eq!(
            checked_value(RuleKind::Fine, &any, Some("1.50")),
            Ok(Some("1.50".to_owned()))
        );
        assert_eq!(
            checked_value(RuleKind::Fine, &any, Some("1,50")),
            Err(RuleValueError::NotDecimal)
        );
        assert_eq!(
            checked_value(RuleKind::Fine, &any, Some(".5")),
            Err(RuleValueError::NotDecimal)
        );
        assert_eq!(
            checked_value(RuleKind::Fine, &any, Some("")),
            Ok(Some(String::new()))
        );
        // A kind that cannot be blank is removed by an empty value.
        assert_eq!(
            checked_value(RuleKind::Holdallowed, &any, Some("")),
            Ok(None)
        );
        assert_eq!(
            checked_value(RuleKind::Note, &any, Some(&"x".repeat(33))),
            Err(RuleValueError::TooLong)
        );
        // `max_holds` is set per branch and category, never per policy.
        assert_eq!(
            checked_value(RuleKind::MaxHolds, &at(None, None, Some(1)), Some("3")),
            Err(RuleValueError::OutOfScope(RuleScope::ItemType))
        );
    }

    #[test]
    fn the_declared_effects_count_64_shown_and_1_hidden() {
        let effects: Vec<RuleEffect> = RuleKind::ALL
            .iter()
            .map(|kind| rule_effect(*kind))
            .collect();
        let count = |wanted: fn(&RuleEffect) -> bool| effects.iter().filter(|e| wanted(e)).count();
        assert_eq!(effects.len(), 66);
        assert_eq!(count(|e| matches!(e, RuleEffect::Decides)), 64);
        assert_eq!(count(|e| matches!(e, RuleEffect::Note)), 1);
        assert_eq!(
            count(|e| matches!(e, RuleEffect::StoredWithoutEffect(_))),
            0
        );
        assert_eq!(count(|e| matches!(e, RuleEffect::Hidden(_))), 1);
    }
}
