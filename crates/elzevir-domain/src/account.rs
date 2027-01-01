// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's account: what they owe and how an overdue fine is charged
//! (docs/specs/circulation/account.md).

use elzevir_data::RuleKind;

use crate::catalog::Money;
use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule, everywhere};
use crate::due_date::LengthUnit;
use crate::fine::FineRule;
use crate::policy::Resolved;

/// Why a patron owes something: the types Koha installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum DebitType {
    /// A fee for creating the patron's account (`ACCOUNT`).
    Account,
    /// A fee for renewing the patron's account (`ACCOUNT_RENEW`).
    AccountRenew,
    /// A fee for an article request (`ARTICLE_REQUEST`).
    ArticleRequest,
    /// The replacement price of an Item lost while on loan (`LOST`).
    Lost,
    /// A charge the staff made by hand (`MANUAL`).
    Manual,
    /// A fee for a new card (`NEW_CARD`).
    NewCard,
    /// An overdue fine (`OVERDUE`).
    Overdue,
    /// Money the library paid out to the patron (`PAYOUT`).
    Payout,
    /// The fee for processing a lost Item (`PROCESSING`).
    Processing,
    /// A rental fee (`RENT`).
    Rent,
    /// A daily rental fee (`RENT_DAILY`).
    RentDaily,
    /// A daily rental fee on renewal (`RENT_DAILY_RENEW`).
    RentDailyRenew,
    /// A rental fee on renewal (`RENT_RENEW`).
    RentRenew,
    /// A hold fee (`RESERVE`).
    Reserve,
    /// A fee for a hold left waiting too long (`RESERVE_EXPIRED`).
    ReserveExpired,
    /// A credit that was voided (`VOID`).
    Void,
    /// Something the library sold (`SALE`, the Elzevir's). It comes last, because the reports
    /// number the types by their order.
    Sale,
}

impl DebitType {
    /// Every type, in their order.
    pub const ALL: [Self; 17] = [
        Self::Account,
        Self::AccountRenew,
        Self::ArticleRequest,
        Self::Lost,
        Self::Manual,
        Self::NewCard,
        Self::Overdue,
        Self::Payout,
        Self::Processing,
        Self::Rent,
        Self::RentDaily,
        Self::RentDailyRenew,
        Self::RentRenew,
        Self::Reserve,
        Self::ReserveExpired,
        Self::Void,
        Self::Sale,
    ];

    /// The code stored in the account, Koha's.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Account => "ACCOUNT",
            Self::AccountRenew => "ACCOUNT_RENEW",
            Self::ArticleRequest => "ARTICLE_REQUEST",
            Self::Lost => "LOST",
            Self::Manual => "MANUAL",
            Self::NewCard => "NEW_CARD",
            Self::Overdue => "OVERDUE",
            Self::Payout => "PAYOUT",
            Self::Processing => "PROCESSING",
            Self::Rent => "RENT",
            Self::RentDaily => "RENT_DAILY",
            Self::RentDailyRenew => "RENT_DAILY_RENEW",
            Self::RentRenew => "RENT_RENEW",
            Self::Reserve => "RESERVE",
            Self::ReserveExpired => "RESERVE_EXPIRED",
            Self::Sale => "SALE",
            Self::Void => "VOID",
        }
    }

    /// The type of a stored code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// Why a patron owes less: the types Koha installs, and the two settlements the Elzevir
/// adds (account.md, item 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum CreditType {
    /// A charge cancelled (`CANCELLATION`).
    Cancellation,
    /// The patron settled with something other than money, such as work for the library
    /// (`COMPENSATION`, the Elzevir's).
    Compensation,
    /// A credit the staff gave by hand (`CREDIT`).
    Credit,
    /// A discount on a charge (`DISCOUNT`).
    Discount,
    /// A charge forgiven (`FORGIVEN`).
    Forgiven,
    /// The refund of a lost Item found again (`LOST_FOUND`).
    LostFound,
    /// The refund of an overpayment (`OVERPAYMENT`).
    Overpayment,
    /// The patron paid (`PAYMENT`).
    Payment,
    /// The refund of the processing fee of a lost Item found again (`PROCESSING_FOUND`).
    ProcessingFound,
    /// A purchase (`PURCHASE`).
    Purchase,
    /// A refund (`REFUND`).
    Refund,
    /// The patron brought a copy in place of the material owed (`REPLACEMENT`, the
    /// Elzevir's).
    Replacement,
    /// The library let the debt go (`WRITEOFF`).
    Writeoff,
}

impl CreditType {
    /// Every type, in the order of the codes.
    pub const ALL: [Self; 13] = [
        Self::Cancellation,
        Self::Compensation,
        Self::Credit,
        Self::Discount,
        Self::Forgiven,
        Self::LostFound,
        Self::Overpayment,
        Self::Payment,
        Self::ProcessingFound,
        Self::Purchase,
        Self::Refund,
        Self::Replacement,
        Self::Writeoff,
    ];

    /// The code stored in the account: Koha's, or the Elzevir's for a settlement.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Cancellation => "CANCELLATION",
            Self::Compensation => "COMPENSATION",
            Self::Credit => "CREDIT",
            Self::Discount => "DISCOUNT",
            Self::Forgiven => "FORGIVEN",
            Self::LostFound => "LOST_FOUND",
            Self::Overpayment => "OVERPAYMENT",
            Self::Payment => "PAYMENT",
            Self::ProcessingFound => "PROCESSING_FOUND",
            Self::Purchase => "PURCHASE",
            Self::Refund => "REFUND",
            Self::Replacement => "REPLACEMENT",
            Self::Writeoff => "WRITEOFF",
        }
    }

    /// The type of a stored code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// Whether the credit is the library letting a charge go, with nothing given for it
    /// (account.md, item 47).
    #[must_use]
    pub const fn lets_go(self) -> bool {
        matches!(
            self,
            Self::Cancellation
                | Self::Discount
                | Self::Forgiven
                | Self::LostFound
                | Self::ProcessingFound
                | Self::Refund
                | Self::Writeoff
        )
    }

    /// Whether every Koha installs the type; a Koha line of any other credit code is a
    /// type the library made (koha-circulation.md, item 10).
    #[must_use]
    pub const fn installed_by_koha(self) -> bool {
        !matches!(self, Self::Compensation | Self::Replacement)
    }
}

/// What the staff does at the desk with money owed (account.md, items 10 and 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PaymentKind {
    /// The patron pays.
    Payment,
    /// The library lets the debt go.
    Writeoff,
    /// The patron brings a copy in place of the material owed.
    Replacement,
    /// The patron settles with something other than money.
    Compensation,
}

impl PaymentKind {
    /// The credit it leaves in the account.
    #[must_use]
    pub const fn credit(self) -> CreditType {
        match self {
            Self::Payment => CreditType::Payment,
            Self::Writeoff => CreditType::Writeoff,
            Self::Replacement => CreditType::Replacement,
            Self::Compensation => CreditType::Compensation,
        }
    }
}

/// What the staff do to one charge other than having it paid (account.md, items 45 and 46).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Reduction {
    /// Part or all of it is taken off (`DISCOUNT`).
    Discount,
    /// What was paid is given back (`REFUND`).
    Refund(RefundTo),
}

/// Where a refund goes (account.md, item 46).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum RefundTo {
    /// The patron takes it away (`PAYOUT`).
    Patron,
    /// It stays on the account, for a debt.
    Credit,
}

impl Reduction {
    /// The credit it leaves in the account.
    #[must_use]
    pub const fn credit(self) -> CreditType {
        match self {
            Self::Discount => CreditType::Discount,
            Self::Refund(_) => CreditType::Refund,
        }
    }
}

/// A charge, for how much of it may be discounted or given back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reducible {
    /// Its amount.
    pub amount: Money,
    /// What it still owes.
    pub outstanding: Money,
    /// What was given for it: every credit that paid it but those by which the library let
    /// it go, less what came back as an overpayment when it went down.
    pub given: Money,
    /// The refunds made of it, by the staff or by finding the lost Item.
    pub refunded: Money,
    /// What of those refunds went to the charge itself, so that nobody took it away.
    pub reapplied: Money,
    /// What of `given` was not money: another copy brought in its place, or a compensation.
    pub in_kind: Money,
    /// The discounts made on it.
    pub discounted: Money,
}

impl Reducible {
    /// The most `reduction` may be (account.md, items 45 and 47); never below zero.
    ///
    /// Koha: `Koha::Account::Line::reduce`
    #[must_use]
    pub fn most(self, reduction: Reduction) -> Money {
        let kept = self.amount.0 - self.refunded.0 - self.discounted.0;
        let most = match reduction {
            Reduction::Discount => self.outstanding.0.min(kept),
            Reduction::Refund(_) => (self.given.0 - self.refunded.0).min(kept),
        };
        Money(most.max(0))
    }

    /// How much of the `over` that settled a fine beyond its new amount, `after`, was given
    /// for it and goes back to the patron (account.md, item 5a). What the library let go does
    /// not, and neither does what a refund gave back already.
    ///
    /// Koha: `Koha::Account::Line::adjust` (`OVERPAYMENT`; DEV-0056).
    #[must_use]
    pub fn overpaid(self, after: Money, over: Money) -> Money {
        Money((self.kept().0 - after.0).min(over.0).max(0))
    }

    /// What was given for the charge and has not come back.
    #[must_use]
    pub const fn kept(self) -> Money {
        Money(self.given.0 - self.refunded.0 + self.reapplied.0)
    }

    /// What of [`Self::kept`] was money, which finding the lost Item gives back by itself
    /// (docs/specs/circulation/lost-items.md, item 11).
    ///
    /// Koha: `Koha::Item::_set_found_trigger` (`$total_to_refund`; DEV-0059).
    #[must_use]
    pub fn money_kept(self) -> Money {
        Money((self.kept().0 - self.in_kind.0).max(0))
    }
}

/// An entry the staff put on an account by hand (account.md, item 38).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ManualKind {
    /// The patron owes (`MANUAL`).
    Charge,
    /// An amount in the patron's favour (`CREDIT`).
    Credit,
}

/// How much of a credit goes to each debit, in the order given, and what is left of it.
///
/// Each debit takes what it still owes, while the credit lasts; the debits are
/// `(id, outstanding)` and only those that take something come back.
///
/// Koha: `Koha::Account::Line::apply`
#[must_use]
pub fn apply_credit(credit: Money, debits: &[(i64, Money)]) -> (Vec<(i64, Money)>, Money) {
    let mut left = credit.0;
    let mut applied = Vec::new();
    for &(id, Money(owed)) in debits {
        if left <= 0 {
            break;
        }
        let cancelled = owed.min(left);
        if cancelled > 0 {
            applied.push((id, Money(cancelled)));
            left -= cancelled;
        }
    }
    (applied, Money(left))
}

/// Why a payment or a write-off cannot happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PaymentRefusal {
    /// Nothing, or less than nothing.
    #[error("the amount must be more than zero")]
    NotPositive,
    /// More than what is owed (Koha: `error_over`).
    #[error("the amount is more than the {due:?} owed")]
    OverDue {
        /// What is owed in the debits chosen, or in all of them.
        due: Money,
    },
}

/// Whether `amount` may be paid or written off against `due`.
///
/// # Errors
///
/// [`PaymentRefusal`] when it is not positive or more than is due.
///
/// Koha: `members/paycollect.pl`.
pub const fn check_payment(amount: Money, due: Money) -> Result<(), PaymentRefusal> {
    if amount.0 <= 0 {
        Err(PaymentRefusal::NotPositive)
    } else if amount.0 > due.0 {
        Err(PaymentRefusal::OverDue { due })
    } else {
        Ok(())
    }
}

/// Where an overdue fine stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverdueStatus {
    /// The Item is still on loan, so the fine may still grow (`UNRETURNED`).
    Unreturned,
    /// The Item came back; the fine no longer changes (`RETURNED`).
    Returned,
    /// The Item was declared lost; the fine no longer changes (`LOST`).
    Lost,
    /// The lost Item was found: on a fine, it counts again; on a lost charge, it was
    /// settled by the finding (`FOUND`; docs/specs/circulation/lost-items.md).
    Found,
    /// The loan was renewed; the fine no longer changes, and the loan may grow another
    /// (`RENEWED`).
    Renewed,
}

impl OverdueStatus {
    /// The code stored in the account, Koha's.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unreturned => "UNRETURNED",
            Self::Returned => "RETURNED",
            Self::Lost => "LOST",
            Self::Found => "FOUND",
            Self::Renewed => "RENEWED",
        }
    }
}

/// What charging an overdue fine does to the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FineUpdate {
    /// Nothing changes.
    Nothing,
    /// A new fine of this amount.
    Charge(Money),
    /// The loan's fine becomes this amount.
    Adjust(Money),
}

/// How the loan's fine changes when it is worth `amount`.
///
/// `charged` is the loan's fine still growing, if any; `overdue_outstanding` is what the
/// patron still owes in overdue fines, that one included; `max_fine` is `MaxFine`. A new
/// fine of zero is not charged, and the loan's fine only changes when the cents change.
///
/// Koha: `C4::Overdues::UpdateFine`
#[must_use]
pub fn update_fine(
    amount: Money,
    charged: Option<Money>,
    overdue_outstanding: Money,
    max_fine: Option<Money>,
) -> FineUpdate {
    let mut amount = amount.0;
    // Zero is a cap: no overdue fine is charged (Koha's `0.00`, which Perl reads as true);
    // Koha's `0` and empty mean no cap, which reaches here as `None`.
    // It caps what the patron comes to owe, so it never holds a fine that goes down (DEV-0060).
    let falls = charged.is_some_and(|Money(before)| amount < before);
    if let Some(Money(max)) = max_fine.filter(|_| !falls) {
        let max_increase = max - overdue_outstanding.0;
        if max_increase <= 0 {
            return FineUpdate::Nothing;
        }
        match charged {
            Some(Money(before)) if amount - before > max_increase => amount = before + max_increase,
            None if amount > max_increase => amount = max_increase,
            _ => {}
        }
    }
    match charged {
        Some(Money(before)) if before == amount => FineUpdate::Nothing,
        Some(_) => FineUpdate::Adjust(Money(amount)),
        None if amount == 0 => FineUpdate::Nothing,
        None => FineUpdate::Charge(Money(amount)),
    }
}

/// A fine whose amount changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdjustedFine {
    /// What it still owes.
    pub outstanding: Money,
    /// How much of what settled it, paid or let go, is over its new amount. What was paid of
    /// this goes back to the patron ([`Reducible::overpaid`]).
    pub over: Money,
}

/// What a fine owes, and what is over, after its amount changes from `before` to `after`.
///
/// What was paid stays paid; a fine that goes below what settled it owes nothing.
///
/// Koha: `Koha::Account::Line::adjust`
#[must_use]
pub fn adjust_fine(before: Money, outstanding: Money, after: Money) -> AdjustedFine {
    let left = outstanding.0 + after.0 - before.0;
    AdjustedFine {
        outstanding: Money(left.max(0)),
        over: Money(left.saturating_neg().max(0)),
    }
}

/// The fine part of the rules that apply at `at`, for loans counted in `unit`.
///
/// Missing whole numbers are 0 and missing or empty amounts are none, as Koha reads them.
///
/// Koha: `C4::Overdues::CalcFine` (the rules it reads).
#[must_use]
pub fn fine_rule(rules: &[CirculationRule], at: &RuleScopeKey, unit: LengthUnit) -> FineRule {
    let value = |kind| effective_rule(rules, kind, at).map(|rule| rule.value.as_str());
    let whole = |kind| value(kind).map_or(0, perl_whole);
    let amount = |kind| value(kind).and_then(rule_money);
    FineRule {
        unit,
        grace: whole(RuleKind::Firstremind),
        charge_period: whole(RuleKind::Chargeperiod),
        charge_at_start: whole(RuleKind::ChargeperiodChargeAt) == 1,
        fine: amount(RuleKind::Fine),
        cap: amount(RuleKind::Overduefinescap),
        cap_to_replacement_price: whole(RuleKind::CapFineToReplacementPrice) == 1,
        recall_fine: amount(RuleKind::RecallOverdueFine),
    }
}

/// Whether the `fine` that applies at `at` charges nobody because no loan there has a charging
/// interval (`chargeperiod`), which an empty value or zero leaves out
/// (docs/specs/circulation/rules.md, item 16a).
///
/// Koha: `C4::Overdues::CalcFine`, which charges the same nothing and does not say so.
#[must_use]
pub fn fine_without_interval(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    let fine = effective_rule(rules, RuleKind::Fine, at).and_then(|rule| rule_money(&rule.value));
    fine.is_some_and(|Money(cents)| cents > 0)
        && everywhere(rules, RuleKind::Chargeperiod, at, |period| {
            period.map_or(0, perl_whole) == 0
        })
}

/// Whether a late loan there would cost nothing once somebody asked for it back: the rules
/// allow recalls and charge a `fine`, and give no `recall_overdue_fine`, which takes its place
/// (docs/specs/circulation/rules.md, item 16a).
///
/// Koha: `C4::Overdues::CalcFine`, which charges the same nothing and does not say so.
#[must_use]
pub fn recall_charges_nothing(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    let amount = |kind| effective_rule(rules, kind, at).and_then(|rule| rule_money(&rule.value));
    let allowed = effective_rule(rules, RuleKind::RecallsAllowed, at)
        .is_some_and(|rule| perl_whole(&rule.value) > 0);
    allowed
        && amount(RuleKind::Fine).is_some_and(|Money(cents)| cents > 0)
        && amount(RuleKind::RecallOverdueFine).is_none()
}

/// An amount written in a rule (`0.50`, `1`, `2.5`), in cents; `None` when empty.
///
/// Like Perl, the leading number counts and the rest is ignored; past the cents, the amount
/// is rounded half away from zero, as Koha shows prices.
#[must_use]
pub fn rule_money(value: &str) -> Option<Money> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    let (negative, text) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let digits = |part: &str| {
        part.find(|c: char| !c.is_ascii_digit())
            .map_or(part.len(), |end| end)
    };
    let whole_end = digits(text);
    let whole: i64 = text.get(..whole_end)?.parse().unwrap_or(0);
    let fraction = text
        .get(whole_end..)
        .and_then(|rest| rest.strip_prefix('.'))
        .map_or("", |rest| rest.get(..digits(rest)).unwrap_or(""));
    let mut tenths = fraction.bytes().map(|b| i64::from(b - b'0'));
    let cents = tenths.next().unwrap_or(0) * 10 + tenths.next().unwrap_or(0);
    let round_up = i64::from(tenths.next().unwrap_or(0) >= 5);
    let cents = whole.saturating_mul(100).saturating_add(cents + round_up);
    Some(Money(if negative { -cents } else { cents }))
}

/// The library's settings for debts, with Koha's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DebtSettings {
    /// `noissuescharge` (Koha: 5): above it the patron cannot borrow; zero or none never
    /// blocks. With its source, which a refusal carries (ADR 0021, §3).
    pub limit: Resolved<Option<Money>>,
    /// `AllowFineOverride` (Koha: off): past the limit, a desk exception may lend
    /// (docs/specs/circulation/desk-exceptions.md). With its source, which the exception
    /// carries.
    pub allow_override: Resolved<bool>,
    /// `AllFinesNeedOverride` (Koha: on): any debt asks the staff to confirm. With its
    /// source, which a refusal carries.
    pub all_need_override: Resolved<bool>,
    /// `MaxFine` (Koha: none): the most a patron owes in overdue fines.
    pub max_fine: Option<Money>,
}

/// The Koha defaults, for unit tests; operations take theirs from
/// [`crate::policy::CirculationPolicy`].
#[cfg(test)]
impl Default for DebtSettings {
    fn default() -> Self {
        crate::policy::CirculationPolicy::koha_defaults().debt()
    }
}

/// What a patron's debt does to a checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebtCheck {
    /// Nothing.
    Clear,
    /// The staff must confirm (`DEBT` in `needsconfirmation`).
    Confirm(Money),
    /// The checkout cannot happen (`DEBT` in `issuingimpossible`).
    Impossible(Money),
}

/// What the patron's debt, the outstanding debits, does to a checkout.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`DEBT`, with `IssuingInProcess` off) and
/// `Koha::Patron::is_patron_inside_charge_limits`.
#[must_use]
pub fn check_debt(owed: Money, settings: &DebtSettings) -> DebtCheck {
    // A limit of zero is a limit: any debt passes it (Koha's `0.00`, which Perl reads as
    // true). No limit is `None`.
    let over = settings.limit.value.is_some_and(|limit| owed > limit);
    if over && settings.allow_override.value {
        DebtCheck::Confirm(owed)
    } else if over {
        DebtCheck::Impossible(owed)
    } else if owed.0 > 0 && settings.all_need_override.value {
        DebtCheck::Confirm(owed)
    } else {
        DebtCheck::Clear
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_credit_pays_the_debits_in_order_while_it_lasts() {
        let debits = [
            (1, Money(200)),
            (2, Money(0)),
            (3, Money(600)),
            (4, Money(100)),
        ];
        assert_eq!(
            apply_credit(Money(500), &debits),
            (vec![(1, Money(200)), (3, Money(300))], Money(0))
        );
        assert_eq!(
            apply_credit(Money(1000), &debits),
            (
                vec![(1, Money(200)), (3, Money(600)), (4, Money(100))],
                Money(100)
            )
        );
        assert_eq!(apply_credit(Money(50), &[]), (vec![], Money(50)));
    }

    #[test]
    fn a_payment_is_positive_and_no_more_than_is_due() {
        assert_eq!(
            check_payment(Money(0), Money(100)),
            Err(PaymentRefusal::NotPositive)
        );
        assert_eq!(
            check_payment(Money(101), Money(100)),
            Err(PaymentRefusal::OverDue { due: Money(100) })
        );
        assert_eq!(check_payment(Money(100), Money(100)), Ok(()));
    }

    #[test]
    fn rule_amounts_read_like_perl_numbers() {
        assert_eq!(rule_money(""), None);
        assert_eq!(rule_money("1"), Some(Money(100)));
        assert_eq!(rule_money("0.50"), Some(Money(50)));
        assert_eq!(rule_money("2.5"), Some(Money(250)));
        assert_eq!(rule_money("0.005"), Some(Money(1)));
        assert_eq!(rule_money("0.004"), Some(Money(0)));
        assert_eq!(rule_money("3 reais"), Some(Money(300)));
        assert_eq!(rule_money("abc"), Some(Money(0)));
        assert_eq!(rule_money("-1.25"), Some(Money(-125)));
    }

    // Koha's t/db_dependent/Overdues.t, "UpdateFine tests".
    #[test]
    fn a_fine_is_charged_once_and_then_adjusted() {
        assert_eq!(
            update_fine(Money(0), None, Money(0), None),
            FineUpdate::Nothing
        );
        assert_eq!(
            update_fine(Money(50), None, Money(0), None),
            FineUpdate::Charge(Money(50))
        );
        assert_eq!(
            update_fine(Money(50), Some(Money(50)), Money(50), None),
            FineUpdate::Nothing
        );
        assert_eq!(
            update_fine(Money(80), Some(Money(50)), Money(50), None),
            FineUpdate::Adjust(Money(80))
        );
        assert_eq!(
            update_fine(Money(0), Some(Money(50)), Money(50), None),
            FineUpdate::Adjust(Money(0))
        );
    }

    // Koha's t/db_dependent/Overdues.t, "UpdateFine tests", with `MaxFine` 100.
    #[test]
    fn max_fine_follows_kohas_sequence() {
        let max = Some(Money(10_000));
        let fine = |amount, charged, owed| update_fine(Money(amount), charged, Money(owed), max);
        assert_eq!(fine(5000, None, 0), FineUpdate::Charge(Money(5000)));
        assert_eq!(
            fine(8000, Some(Money(5000)), 5000),
            FineUpdate::Adjust(Money(8000))
        );
        // A second Item: only 20 are left under the cap.
        assert_eq!(fine(3000, None, 8000), FineUpdate::Charge(Money(2000)));
        assert_eq!(fine(4000, Some(Money(2000)), 10_000), FineUpdate::Nothing);
        // 30 paid on the first fine: the second may grow again.
        assert_eq!(
            fine(3000, Some(Money(2000)), 7000),
            FineUpdate::Adjust(Money(3000))
        );
        // The first Item, renewed and late again, gets a new fine capped at 20.
        assert_eq!(fine(3000, None, 8000), FineUpdate::Charge(Money(2000)));
    }

    #[test]
    fn max_fine_caps_what_the_patron_owes_in_fines() {
        let max = Some(Money(300));
        // 2.00 owed elsewhere: a new fine of 5.00 becomes 1.00.
        assert_eq!(
            update_fine(Money(500), None, Money(200), max),
            FineUpdate::Charge(Money(100))
        );
        // At the cap nothing grows.
        assert_eq!(
            update_fine(Money(200), Some(Money(100)), Money(300), max),
            FineUpdate::Nothing
        );
        // A decrease goes through, where Koha changes nothing (DEV-0060).
        assert_eq!(
            update_fine(Money(0), Some(Money(100)), Money(300), max),
            FineUpdate::Adjust(Money(0))
        );
        // The loan's 1.00 counts in what is owed: it grows by the 1.00 left.
        assert_eq!(
            update_fine(Money(500), Some(Money(100)), Money(200), max),
            FineUpdate::Adjust(Money(200))
        );
        // No cap charges it all; a cap of zero (Koha's `0.00`) charges nothing.
        assert_eq!(
            update_fine(Money(500), None, Money(0), None),
            FineUpdate::Charge(Money(500))
        );
        assert_eq!(
            update_fine(Money(500), None, Money(0), Some(Money(0))),
            FineUpdate::Nothing
        );
    }

    #[test]
    fn an_adjusted_fine_keeps_what_was_paid() {
        let adjusted = |outstanding, over| AdjustedFine {
            outstanding: Money(outstanding),
            over: Money(over),
        };
        assert_eq!(
            adjust_fine(Money(100), Money(100), Money(300)),
            adjusted(300, 0)
        );
        assert_eq!(
            adjust_fine(Money(300), Money(100), Money(400)),
            adjusted(200, 0)
        );
        assert_eq!(
            adjust_fine(Money(300), Money(100), Money(200)),
            adjusted(0, 0)
        );
        assert_eq!(
            adjust_fine(Money(300), Money(100), Money(100)),
            adjusted(0, 100)
        );
    }

    /// Koha's own cases (`t/db_dependent/Koha/Account/Line.t`, `adjust() tests`): 40 paid of a
    /// fine that goes from 50 to 30, a fine of 100 written off that goes to 0, and one of 100
    /// with 60 written off and 30 paid that goes to 0.
    #[test]
    fn only_what_was_paid_over_the_new_amount_goes_back() {
        for (amount, outstanding, given, after, back) in [
            (50, 10, 40, 30, 10),
            (100, 0, 0, 0, 0),
            (100, 10, 30, 0, 30),
        ] {
            let fine = Reducible {
                amount: Money(amount),
                outstanding: Money(outstanding),
                given: Money(given),
                refunded: Money(0),
                reapplied: Money(0),
                in_kind: Money(0),
                discounted: Money(0),
            };
            let AdjustedFine { over, .. } =
                adjust_fine(fine.amount, fine.outstanding, Money(after));
            assert_eq!(
                fine.overpaid(Money(after), over),
                Money(back),
                "{amount} to {after}"
            );
        }
    }

    /// One step of a fine: what it is worth now, a payment or something let go of what it
    /// still owes, or a refund of what was paid, taken away or left on the fine.
    #[derive(Debug, Clone, Copy)]
    enum Step {
        Worth(i64),
        Paid(i64),
        LetGo(i64),
        Refunded(i64),
        RefundedToIt(i64),
    }

    fn step() -> impl Strategy<Value = Step> {
        (0..5_u8, 0..2_000_i64).prop_map(|(kind, cents)| match kind {
            0 => Step::Worth(cents),
            1 => Step::Paid(cents),
            2 => Step::LetGo(cents),
            3 => Step::Refunded(cents),
            _ => Step::RefundedToIt(cents),
        })
    }

    proptest! {
        /// Whatever happens to a fine, after its amount changes the library keeps no more of
        /// the patron's money than the fine is worth, and gives back no more than it got.
        #[test]
        fn a_fine_keeps_no_more_than_it_is_worth(steps in proptest::collection::vec(step(), 1..40)) {
            let mut fine = Reducible {
                amount: Money(0),
                outstanding: Money(0),
                given: Money(0),
                refunded: Money(0),
                reapplied: Money(0),
                in_kind: Money(0),
                discounted: Money(0),
            };
            for step in steps {
                let kept = fine.given.0 - fine.refunded.0 + fine.reapplied.0;
                match step {
                    Step::Worth(after) => {
                        let AdjustedFine { outstanding, over } =
                            adjust_fine(fine.amount, fine.outstanding, Money(after));
                        let back = fine.overpaid(Money(after), over);
                        prop_assert!(back.0 >= 0 && back.0 <= kept.max(0));
                        fine.given.0 -= back.0;
                        (fine.amount, fine.outstanding) = (Money(after), outstanding);
                        prop_assert!(kept - back.0 <= after);
                    }
                    Step::Paid(cents) => {
                        let paid = cents.min(fine.outstanding.0);
                        fine.given.0 += paid;
                        fine.outstanding.0 -= paid;
                    }
                    Step::LetGo(cents) => fine.outstanding.0 -= cents.min(fine.outstanding.0),
                    Step::Refunded(cents) => {
                        fine.refunded.0 += cents.min(fine.most(Reduction::Refund(RefundTo::Patron)).0);
                    }
                    Step::RefundedToIt(cents) => {
                        let most = fine.most(Reduction::Refund(RefundTo::Credit)).0;
                        let refund = cents.min(most).min(fine.outstanding.0);
                        fine.refunded.0 += refund;
                        fine.reapplied.0 += refund;
                        fine.outstanding.0 -= refund;
                    }
                }
            }
        }
    }

    #[test]
    fn debts_block_or_ask_like_koha() {
        let settings = DebtSettings::default();
        assert_eq!(check_debt(Money(0), &settings), DebtCheck::Clear);
        assert_eq!(
            check_debt(Money(500), &settings),
            DebtCheck::Confirm(Money(500))
        );
        assert_eq!(
            check_debt(Money(501), &settings),
            DebtCheck::Impossible(Money(501))
        );
        let lenient = DebtSettings {
            allow_override: Resolved::koha_default(true),
            all_need_override: Resolved::koha_default(false),
            ..settings
        };
        assert_eq!(check_debt(Money(300), &lenient), DebtCheck::Clear);
        assert_eq!(
            check_debt(Money(501), &lenient),
            DebtCheck::Confirm(Money(501))
        );
        let no_limit = DebtSettings {
            limit: Resolved::koha_default(None),
            all_need_override: Resolved::koha_default(false),
            ..settings
        };
        assert_eq!(check_debt(Money(10_000), &no_limit), DebtCheck::Clear);
        // A limit of zero (Koha's `0.00`) stops at any debt.
        let zero = DebtSettings {
            limit: Resolved::koha_default(Some(Money(0))),
            ..no_limit
        };
        assert_eq!(check_debt(Money(0), &zero), DebtCheck::Clear);
        assert_eq!(check_debt(Money(1), &zero), DebtCheck::Impossible(Money(1)));
    }

    #[test]
    fn the_fine_rule_reads_the_rules_like_koha() {
        let at = RuleScopeKey {
            branch: None,
            category: None,
            policy: None,
        };
        let rule = |kind, value: &str| CirculationRule {
            kind,
            scope: at,
            value: value.to_owned(),
        };
        let rules = [
            rule(RuleKind::Fine, "0.25"),
            rule(RuleKind::Chargeperiod, "1"),
            rule(RuleKind::Firstremind, "2"),
            rule(RuleKind::Overduefinescap, ""),
        ];
        let read = fine_rule(&rules, &at, LengthUnit::Days);
        assert_eq!(read.fine, Some(Money(25)));
        assert_eq!((read.charge_period, read.grace), (1, 2));
        assert_eq!(read.cap, None);
        assert!(!read.charge_at_start && !read.cap_to_replacement_price);
        assert_eq!(fine_rule(&[], &at, LengthUnit::Days).fine, None);
    }
    /// A fine without an interval charges nobody, unless some loan of the scope has one.
    #[test]
    fn a_fine_without_an_interval_is_told() {
        let any = RuleScopeKey::default();
        let branch = RuleScopeKey {
            branch: Some(crate::catalog::BranchId(1)),
            ..any
        };
        let rule = |kind, scope, value: &str| CirculationRule {
            kind,
            scope,
            value: value.to_owned(),
        };
        let fine = rule(RuleKind::Fine, any, "0.50");
        assert!(!fine_without_interval(&[], &any));
        assert!(!fine_without_interval(
            &[rule(RuleKind::Fine, any, "0.00")],
            &any
        ));
        let mut rules = vec![fine];
        for interval in ["", "0"] {
            assert!(fine_without_interval(&rules, &any), "{interval:?}");
            rules.truncate(1);
            rules.push(rule(RuleKind::Chargeperiod, any, interval));
        }
        rules.push(rule(RuleKind::Chargeperiod, branch, "1"));
        assert!(!fine_without_interval(&rules, &any), "one branch charges");
        assert!(!fine_without_interval(&rules, &branch));
        rules.truncate(1);
        rules.push(rule(RuleKind::Chargeperiod, any, "7"));
        assert!(!fine_without_interval(&rules, &any));
    }

    #[test]
    fn a_recall_that_makes_the_delay_free_is_told() {
        let any = RuleScopeKey::default();
        let rule = |kind, value: &str| CirculationRule {
            kind,
            scope: any,
            value: value.to_owned(),
        };
        let mut rules = vec![rule(RuleKind::Fine, "0.50")];
        assert!(
            !recall_charges_nothing(&rules, &any),
            "no recall is allowed"
        );
        rules.push(rule(RuleKind::RecallsAllowed, "2"));
        assert!(recall_charges_nothing(&rules, &any));
        // A zero somebody wrote is a choice.
        for amount in ["0", "3.00"] {
            rules.truncate(2);
            rules.push(rule(RuleKind::RecallOverdueFine, amount));
            assert!(!recall_charges_nothing(&rules, &any), "{amount}");
        }
    }
}
