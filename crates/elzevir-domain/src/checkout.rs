// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a checkout may happen: the patron's and the Item's state and the loan limits of
//! the circulation rules (docs/specs/circulation/checkout.md).
//!
//! Each check answers like Koha's `CanBookBeIssued`: a reason that makes the checkout
//! impossible, one the staff may confirm, or an alert that does not stop it.

use elzevir_data::RuleKind;
use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use jiff::civil::{Date, DateTime};

use crate::account::{DebtCheck, DebtSettings, check_debt};
use crate::audience::YoungerThanAudience;
use crate::catalog::{BranchId, Money, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::due_date::{DaysMode, HardDueDate, HardDueDateCompare, LengthUnit, LoanRule};
use crate::high_holds::HighHolds;
use crate::patron::PatronCategoryId;
use crate::pieces::PartsTold;
use crate::policy::{Resolved, Source};
use crate::previous_loan::{AskPreviousLoan, PreviousLoan};
use crate::repeated_reading::repeats;
use crate::suspension::SuspensionEnd;

/// One loan the patron has now, as the limits count it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentLoan {
    /// The branch that controls the loan (Koha's `CircControl`): the one whose rules apply
    /// to its Item.
    pub branch: BranchId,
    /// The Item's circulation policy.
    pub policy: PolicyId,
    /// Whether it is an on-site checkout.
    pub on_site: bool,
}

/// The checkout being asked for, as the limits see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitQuery {
    /// The branch that controls this checkout.
    pub branch: BranchId,
    /// The patron's category.
    pub category: PatronCategoryId,
    /// The Item's circulation policy.
    pub policy: PolicyId,
    /// Whether it is an on-site checkout.
    pub on_site: bool,
    /// Whether an on-site checkout of this Item by this patron becomes a normal one
    /// (`SwitchOnSiteCheckouts`), so that it does not count twice.
    pub switching_on_site: bool,
    /// Whether on-site loans count toward the loan limit too
    /// (`ConsiderOnSiteCheckoutsAsNormalCheckouts`).
    pub on_site_counts_as_normal: bool,
}

/// Why the loan limits stop a checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooManyReason {
    /// Too many checkouts.
    Checkouts,
    /// Too many on-site checkouts.
    OnSiteCheckouts,
    /// No rule sets a limit, so nothing may be lent (Koha: `NO_RULE_DEFINED`).
    NoRuleDefined,
}

/// The limit a checkout would pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooMany {
    /// Which limit.
    pub reason: TooManyReason,
    /// The loans counted against it; 0 when no rule is defined.
    pub count: u32,
    /// The limit as the rule stores it; `"0"` when no rule is defined.
    pub max_allowed: String,
    /// Where the rule that set the limit applies, when one did.
    pub rule: Option<RuleScopeKey>,
    /// The kind of that rule, or the kind no rule set (`maxissueqty`), so that the refusal
    /// names the rule (docs/specs/circulation/checkout.md, item 25).
    pub kind: RuleKind,
}

impl TooMany {
    /// Whether the limit is zero, which Koha also reports as "this patron cannot borrow
    /// this" (`PATRON_CANT`).
    #[must_use]
    pub fn allows_none(&self) -> bool {
        perl_number_ceiling(&self.max_allowed) == 0
    }
}

/// Perl's numeric reading of a rule value, rounded up, for comparing it with a count:
/// the leading decimal number, or 0 when there is none.
pub(crate) fn perl_number_ceiling(value: &str) -> u64 {
    let text = value.trim_start();
    let whole_end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (whole, rest) = text.split_at(whole_end);
    let whole: u64 = whole.parse().unwrap_or(0);
    let has_fraction = rest.strip_prefix('.').is_some_and(|fraction| {
        fraction
            .chars()
            .take_while(char::is_ascii_digit)
            .any(|digit| digit != '0')
    });
    whole.saturating_add(u64::from(has_fraction))
}

/// The counts and limits of one check (Koha's `_check_max_qty` parameters).
struct Counted<'a> {
    count: u32,
    on_site_count: u32,
    max: Option<&'a str>,
    max_on_site: Option<&'a str>,
    rule: Option<RuleScopeKey>,
    on_site_rule: Option<RuleScopeKey>,
    kind: RuleKind,
    on_site_kind: RuleKind,
}

/// Koha: `C4::Circulation::_check_max_qty`.
fn check_max(query: &LimitQuery, counted: &Counted<'_>) -> Option<TooMany> {
    if query.on_site
        && let Some(max_on_site) = counted.max_on_site
    {
        if max_on_site.is_empty() {
            return None;
        }
        if u64::from(counted.on_site_count) >= perl_number_ceiling(max_on_site) {
            return Some(TooMany {
                reason: TooManyReason::OnSiteCheckouts,
                count: counted.on_site_count,
                max_allowed: max_on_site.to_owned(),
                rule: counted.on_site_rule,
                kind: counted.on_site_kind,
            });
        }
    }
    // Perl compares an undefined limit as an empty text: no limit.
    let max = counted.max.unwrap_or("");
    if query.on_site_counts_as_normal {
        if max.is_empty() {
            return None;
        }
        let delta = u64::from(query.switching_on_site);
        if u64::from(counted.count) >= perl_number_ceiling(max).saturating_add(delta) {
            return Some(TooMany {
                reason: TooManyReason::Checkouts,
                count: counted.count,
                max_allowed: max.to_owned(),
                rule: counted.rule,
                kind: counted.kind,
            });
        }
    } else if !query.on_site {
        if max.is_empty() {
            return None;
        }
        let normal = counted.count.saturating_sub(counted.on_site_count);
        if u64::from(normal) >= perl_number_ceiling(max) {
            return Some(TooMany {
                reason: TooManyReason::Checkouts,
                count: normal,
                max_allowed: max.to_owned(),
                rule: counted.rule,
                kind: counted.kind,
            });
        }
    }
    None
}

fn count(loans: &[&CurrentLoan]) -> (u32, u32) {
    let total = u32::try_from(loans.len()).unwrap_or(u32::MAX);
    let on_site =
        u32::try_from(loans.iter().filter(|loan| loan.on_site).count()).unwrap_or(u32::MAX);
    (total, on_site)
}

/// Whether the patron already has as many loans as the rules allow.
///
/// Loans are counted for the rule `maxissueqty` that applies to the checkout: those of its
/// branch when it names one, and of its policy when it names one. A rule for any policy
/// counts only the loans of policies no `maxissueqty` rule of that branch and category
/// names. Then every loan of the branch counts against `patron_maxissueqty`. With no rule
/// at all, nothing may be lent.
///
/// Koha: `C4::Circulation::TooMany`, with `CircControl` resolved by the caller into the
/// loans' and the checkout's branch, and without parent item types, which Elzevir's
/// circulation policies do not have.
#[must_use]
pub fn too_many(
    rules: &[CirculationRule],
    query: &LimitQuery,
    loans: &[CurrentLoan],
) -> Option<TooMany> {
    let at = RuleScopeKey {
        branch: Some(query.branch),
        category: Some(query.category),
        policy: Some(query.policy),
    };
    let max_rule = effective_rule(rules, RuleKind::Maxissueqty, &at);
    let on_site_rule = effective_rule(rules, RuleKind::Maxonsiteissueqty, &at);
    if let Some(max_rule) = max_rule
        && !max_rule.value.is_empty()
    {
        let counted: Vec<&CurrentLoan> = loans
            .iter()
            .filter(|loan| {
                max_rule
                    .scope
                    .branch
                    .is_none_or(|branch| loan.branch == branch)
            })
            .filter(|loan| match max_rule.scope.policy {
                Some(policy) => loan.policy == policy,
                None => !policy_has_own_limit(rules, max_rule, query.category, loan.policy),
            })
            .collect();
        let (total, on_site) = count(&counted);
        let found = check_max(
            query,
            &Counted {
                count: total,
                on_site_count: on_site,
                max: Some(&max_rule.value),
                max_on_site: on_site_rule.map(|rule| rule.value.as_str()),
                rule: Some(max_rule.scope),
                on_site_rule: on_site_rule.map(|rule| rule.scope),
                kind: RuleKind::Maxissueqty,
                on_site_kind: RuleKind::Maxonsiteissueqty,
            },
        );
        if found.is_some() {
            return found;
        }
    }
    if let found @ Some(_) = patron_limit(rules, query, loans) {
        return found;
    }
    let patron_at = RuleScopeKey { policy: None, ..at };
    let patron_max = effective_rule(rules, RuleKind::PatronMaxissueqty, &patron_at);
    if max_rule.is_none() && patron_max.is_none() {
        return Some(TooMany {
            reason: TooManyReason::NoRuleDefined,
            count: 0,
            max_allowed: "0".to_owned(),
            rule: None,
            kind: RuleKind::Maxissueqty,
        });
    }
    None
}

/// The limit on every loan of the patron at the checkout's branch, whatever the Item's
/// policy (`patron_maxissueqty` and `patron_maxonsiteissueqty`), when the patron has
/// reached it: every checkout there passes it, so the patron's situation states it
/// (docs/specs/circulation/patrons.md, item 39). `query.policy` is not read.
///
/// Koha: the second `_check_max_qty` of `C4::Circulation::TooMany`.
#[must_use]
pub fn patron_limit(
    rules: &[CirculationRule],
    query: &LimitQuery,
    loans: &[CurrentLoan],
) -> Option<TooMany> {
    let patron_at = RuleScopeKey {
        branch: Some(query.branch),
        category: Some(query.category),
        policy: None,
    };
    let patron_max = effective_rule(rules, RuleKind::PatronMaxissueqty, &patron_at)
        .filter(|rule| !rule.value.is_empty())?;
    let patron_max_on_site = effective_rule(rules, RuleKind::PatronMaxonsiteissueqty, &patron_at);
    let of_branch: Vec<&CurrentLoan> = loans
        .iter()
        .filter(|loan| loan.branch == query.branch)
        .collect();
    let (total, on_site) = count(&of_branch);
    // Koha reads the on-site limit with `|| undef`, so "0" and "" mean no limit.
    let max_on_site = patron_max_on_site
        .map(|rule| rule.value.as_str())
        .filter(|value| !value.is_empty() && *value != "0");
    check_max(
        query,
        &Counted {
            count: total,
            on_site_count: on_site,
            max: Some(&patron_max.value),
            max_on_site,
            rule: Some(patron_max.scope),
            on_site_rule: None,
            kind: RuleKind::PatronMaxissueqty,
            on_site_kind: RuleKind::PatronMaxonsiteissueqty,
        },
    )
}

/// Whether `policy` has a `maxissueqty` rule of its own at the branch of `general` for its
/// category or the patron's, so that loans of it do not count against `general`.
fn policy_has_own_limit(
    rules: &[CirculationRule],
    general: &CirculationRule,
    category: PatronCategoryId,
    policy: PolicyId,
) -> bool {
    rules.iter().any(|rule| {
        rule.kind == RuleKind::Maxissueqty
            && rule.scope.branch == general.scope.branch
            && (rule.scope.category == general.scope.category
                || rule.scope.category == Some(category))
            && rule.scope.policy == Some(policy)
    })
}

/// Where a lent Item is now, as the checkout sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanHolder {
    /// On loan to the patron asking.
    ThisPatron,
    /// On loan to the patron asking, inside the library, and the on-site loan ends as the
    /// usual one starts (`SwitchOnSiteCheckouts`).
    ThisPatronOnSite,
    /// On loan to another patron.
    AnotherPatron,
    /// On loan to another patron, and the network does not take its return at this desk.
    AnotherPatronElsewhere {
        /// The branch to return it at.
        return_to: BranchId,
        /// Where `AllowReturnToBranch`, which refuses, comes from.
        origin: Source,
    },
    /// At a partner library, which asked for it (interlibrary-loan.md, item 44). In Koha the
    /// partner is another patron.
    Partner,
}

impl LoanHolder {
    /// The Item the patron asking already has, lent on site at `on_site_since` or for home
    /// (`None`), when a checkout at `at` is `on_site` or not, and the library `switches`
    /// on-site loans. A reading that repeats the checkout that made the loan changes nothing:
    /// a reader that beeped twice must not send the Item home.
    ///
    /// Koha: `C4::Circulation::CanBookBeIssued` (`ONSITE_CHECKOUT_WILL_BE_SWITCHED`), which
    /// also "switches" an on-site loan to another on-site one.
    #[must_use]
    pub fn this_patron(
        on_site_since: Option<&jiff::Zoned>,
        (at, on_site): (&jiff::Zoned, bool),
        switches: bool,
    ) -> Self {
        match on_site_since {
            Some(since) if switches && !on_site && !repeats(since, at) => Self::ThisPatronOnSite,
            _ => Self::ThisPatron,
        }
    }
}

/// The Item's status numbers (0 is normal) and its current loan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemFacts {
    /// Not for loan; any value other than 0, negative ones too, counts.
    pub not_for_loan: i64,
    /// Withdrawn.
    pub withdrawn: i64,
    /// Restricted; only `1` counts, as in Koha.
    pub restricted: i64,
    /// Lost.
    pub lost: i64,
    /// Who has it, if anyone.
    pub on_loan: Option<LoanHolder>,
}

/// What a lost Item does to a checkout (`IssueLostItem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostItemCheckout {
    /// The staff must confirm.
    Confirm,
    /// The staff are told.
    Alert,
    /// Nothing.
    Nothing,
}

impl LostItemCheckout {
    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Alert => "alert",
            Self::Nothing => "nothing",
        }
    }

    /// The value Koha names `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"confirm" => Some(Self::Confirm),
            b"alert" => Some(Self::Alert),
            b"nothing" => Some(Self::Nothing),
            _ => None,
        }
    }
}

/// Which Items held for someone else a self-service terminal lends, whatever the desk does.
///
/// Koha: `AllowItemsOnHoldCheckoutSIP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalHeldItems {
    /// None (`0`).
    None,
    /// Those that answer a hold still in the queue (`1`).
    Queue,
    /// Those too that wait on the hold shelf or travel to it (`2`).
    All,
}

impl TerminalHeldItems {
    /// The name of the value in the registry and the institution row.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Queue => "queue",
            Self::All => "all",
        }
    }

    /// The value of that name, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"none" => Some(Self::None),
            b"queue" => Some(Self::Queue),
            b"all" => Some(Self::All),
            _ => None,
        }
    }

    /// The value of Koha's number, `None` for a text its form does not offer.
    #[must_use]
    pub fn from_koha(text: &str) -> Option<Self> {
        match text.trim() {
            "" | "0" => Some(Self::None),
            "1" => Some(Self::Queue),
            "2" => Some(Self::All),
            _ => None,
        }
    }

    /// Koha's default, as the registry declares it.
    #[must_use]
    pub const fn koha_default() -> Self {
        if let ChoiceType::Options { koha_default, .. } =
            ChoiceKey::TerminalLendsHeldItems.info().value
            && let Some(value) = Self::from_name(koha_default)
        {
            return value;
        }
        Self::None
    }

    /// Whether an Item held so for someone else is lent.
    ///
    /// Koha: `C4::SIP::ILS::Transaction::Checkout::do_checkout`.
    #[must_use]
    pub const fn lends(self, held: HeldFor) -> bool {
        match held {
            HeldFor::Reserved => matches!(self, Self::Queue | Self::All),
            HeldFor::Waiting | HeldFor::InTransit => matches!(self, Self::All),
        }
    }
}

/// What an overdue loan of the patron does to a checkout (`OverduesBlockCirc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverduesBlockCheckout {
    /// Nothing (`noblock`).
    Allow,
    /// The staff must confirm (`confirmation`).
    Confirm,
    /// Nothing is lent (`block`).
    Block,
}

impl OverduesBlockCheckout {
    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Allow => "noblock",
            Self::Confirm => "confirmation",
            Self::Block => "block",
        }
    }

    /// The value Koha names `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"noblock" => Some(Self::Allow),
            b"confirmation" => Some(Self::Confirm),
            b"block" => Some(Self::Block),
            _ => None,
        }
    }
}

/// The patron is younger than the Work's audience.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooYoung {
    /// The age the audience starts at.
    pub from: u8,
    /// Where the choice that minds it comes from.
    pub origin: Source,
}

/// The library's settings for checkouts, with Koha's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CheckoutSettings {
    /// `AllowTooManyOverride` (Koha: on).
    pub allow_too_many_override: bool,
    /// `AllowNotForLoanOverride` (Koha: off).
    pub allow_not_for_loan_override: bool,
    /// `IssueLostItem` (Koha: alert), with its source, which the confirmation carries.
    pub lost_item: Resolved<LostItemCheckout>,
    /// `AutoReturnCheckedOutItems` (Koha: off).
    pub auto_return_checked_out: bool,
    /// `OverduesBlockCirc` (Koha: `noblock`), with its source, which the reason carries.
    pub overdues: Resolved<OverduesBlockCheckout>,
    /// What a Work for older people does (`AgeRestrictionMarker`,
    /// `AgeRestrictionOverride`).
    pub younger_than_audience: Resolved<YoungerThanAudience>,
    /// Whether a title the patron had before asks to confirm (`CheckPrevCheckout`).
    pub ask_previous_loan: Resolved<AskPreviousLoan>,
    /// `AllowMultipleIssuesOnABiblio` (Koha: on), with its source, which the confirmation
    /// carries.
    pub several_copies: Resolved<bool>,
    /// `AllowHoldCheckoutOverride` (Koha: on), with its source, which the refusal carries.
    pub held_item: Resolved<bool>,
    /// Whether the desk says that every part of the Item is there (`CircConfirmItemParts`).
    pub confirm_parts: Resolved<bool>,
    /// What debts do.
    pub debt: DebtSettings,
}

/// The Koha defaults, for unit tests; operations take theirs from
/// [`crate::policy::CirculationPolicy`].
#[cfg(test)]
impl Default for CheckoutSettings {
    fn default() -> Self {
        crate::policy::CirculationPolicy::koha_defaults().checkout()
    }
}

/// A reason the checkout cannot happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Impossible {
    /// The patron is suspended (`DEBARRED`, with `USERBLOCKEDWITHENDDATE` or
    /// `USERBLOCKEDNOENDDATE`).
    Suspended(SuspensionEnd),
    /// The patron has overdue loans (`USERBLOCKEDOVERDUE`).
    Overdue(OverdueLoans),
    /// The patron's registration has expired, on this day (`EXPIRED`).
    PatronExpired(Date),
    /// The patron's guarantees owe more than the limit (`DEBT_GUARANTEES`).
    GuaranteesDebt(Owed),
    /// The patron's family owes more than the limit (`DEBT_GUARANTORS`).
    FamilyDebt(Owed),
    /// The patron owes more than the limit (`DEBT`).
    Debt(Owed),
    /// A loan limit, when it cannot be overridden (`TOO_MANY`).
    TooMany(TooMany),
    /// The Item is not for loan (`NOT_FOR_LOAN`).
    NotForLoan(i64),
    /// The Item is withdrawn (`WTHDRAWN`).
    Withdrawn,
    /// The Item is restricted (`RESTRICTED`).
    Restricted,
    /// Another patron has the Item, and the network does not take its return at this desk
    /// (`RETURN_IMPOSSIBLE`, with `branch_to_return`).
    ReturnElsewhere {
        /// The branch to return it at.
        return_to: BranchId,
        /// Where `AllowReturnToBranch`, which refuses, comes from.
        origin: Source,
    },
    /// The network keeps its branches apart, and the Item is of another one
    /// (`ITEMNOTSAMEBRANCH`, with `itemhomebranch`).
    OtherBranchItem {
        /// The Item's branch.
        branch: BranchId,
        /// Where `IndependentBranches`, which refuses, comes from.
        origin: Source,
    },
    /// The Item answers another patron's hold, and the library lends none of those
    /// (`RESERVE_WAITING`, `TRANSFERRED`, `RESERVED`, which Koha's desk makes blocking).
    Held {
        /// How it answers the hold.
        held: HeldFor,
        /// Where `AllowHoldCheckoutOverride`, which refuses, comes from.
        origin: Source,
    },
    /// The patron is younger than the Work's audience (`AGE_RESTRICTION`).
    TooYoung(TooYoung),
    /// The Item is of a partner library and came for another patron (interlibrary-loan.md,
    /// item 35). Koha lends it to anybody.
    CameForAnother,
}

impl Impossible {
    /// The keys Koha's `CanBookBeIssued` gives this reason in `issuingimpossible`.
    #[must_use]
    pub const fn koha_keys(&self) -> &'static [&'static str] {
        match self {
            Self::Suspended(SuspensionEnd::Day(_)) => &["DEBARRED", "USERBLOCKEDWITHENDDATE"],
            Self::Suspended(SuspensionEnd::WhenLifted) => &["DEBARRED", "USERBLOCKEDNOENDDATE"],
            Self::Overdue(_) => &["USERBLOCKEDOVERDUE"],
            Self::PatronExpired(_) => &["EXPIRED"],
            Self::GuaranteesDebt(_) => &["DEBT_GUARANTEES"],
            Self::FamilyDebt(_) => &["DEBT_GUARANTORS"],
            Self::Debt(_) => &["DEBT"],
            Self::TooMany(_) => &["TOO_MANY"],
            Self::NotForLoan(_) => &["NOT_FOR_LOAN"],
            Self::Withdrawn => &["WTHDRAWN"],
            Self::Restricted => &["RESTRICTED"],
            Self::TooYoung(_) => &["AGE_RESTRICTION"],
            Self::CameForAnother => &[],
            Self::ReturnElsewhere { .. } => &["RETURN_IMPOSSIBLE", "branch_to_return"],
            Self::OtherBranchItem { .. } => &["ITEMNOTSAMEBRANCH", "itemhomebranch"],
            Self::Held { held, .. } => match held {
                HeldFor::Waiting => &["RESERVE_WAITING"],
                HeldFor::InTransit => &["TRANSFERRED"],
                HeldFor::Reserved => &["RESERVED"],
            },
        }
    }
}

/// A reason the staff must confirm before the checkout happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    /// The patron already has the Item: the checkout would renew it (`RENEW_ISSUE`).
    Renew,
    /// Another patron has the Item; it is returned first (`ISSUED_TO_ANOTHER`).
    IssuedToAnother,
    /// A partner library has the Item; it is returned first (`ISSUED_TO_ANOTHER`, for the
    /// partner is a patron in Koha).
    WithPartner,
    /// The patron has overdue loans (`USERBLOCKEDOVERDUE`).
    Overdue(OverdueLoans),
    /// The patron's guarantees owe this (`DEBT_GUARANTEES`).
    GuaranteesDebt(Owed),
    /// The patron's family owes this (`DEBT_GUARANTORS`).
    FamilyDebt(Owed),
    /// The patron owes this (`DEBT`).
    Debt(Owed),
    /// The limit is zero (`PATRON_CANT`).
    PatronCannotBorrow,
    /// A loan limit, when it can be overridden (`TOO_MANY`).
    TooMany(TooMany),
    /// The Item is not for loan (`NOT_FOR_LOAN_FORCING`).
    NotForLoan(i64),
    /// The Item is lost (`ITEM_LOST`).
    Lost {
        /// The Item's lost status.
        lost: i64,
        /// Where `IssueLostItem`, which asks to confirm, comes from.
        origin: Source,
    },
    /// The network keeps its branches apart, and the patron is of another one
    /// (`BORRNOTSAMEBRANCH`).
    OtherBranchPatron {
        /// The patron's branch.
        branch: BranchId,
        /// Where `IndependentBranches`, which asks to confirm, comes from.
        origin: Source,
    },
    /// The Item answers another patron's hold (`RESERVE_WAITING`, `TRANSFERRED`,
    /// `RESERVED`).
    Held(HeldFor),
    /// Many patrons wait for the record: confirming lends for the shorter period, unless
    /// the desk keeps the loan period (`HIGHHOLDS`; docs/specs/circulation/high-holds.md).
    HighHolds {
        /// The shorter loan.
        shortened: HighHolds,
        /// Where `decreaseLoanHighHolds`, which turns the check on, comes from.
        origin: Source,
    },
    /// The desk chose a due date before the day of the checkout, so the loan starts overdue
    /// (`INVALID_DATE`; docs/specs/circulation/checkout.md, item 34).
    DuePast(jiff::Zoned),
    /// The rules make the loan due before the day of the checkout, as a hard due date of a term
    /// that ended does (`INVALID_DATE`; docs/specs/circulation/checkout.md, item 34a).
    RulesDuePast(jiff::Zoned),
    /// The desk chose a due date after the one the loan period gives; Koha lends for any
    /// date without asking (docs/specs/circulation/checkout.md, item 35).
    DueBeyond {
        /// The date chosen.
        chosen: jiff::Zoned,
        /// The due date of the loan period, the latest that needs no exception.
        period: jiff::Zoned,
    },
    /// The patron already has another copy of the title (`BIBLIO_ALREADY_ISSUED`).
    TitleOnLoan {
        /// Where `AllowMultipleIssuesOnABiblio`, which asks to confirm, comes from.
        origin: Source,
    },
    /// The patron is younger than the Work's audience (`AGE_RESTRICTION`).
    TooYoung(TooYoung),
    /// The Item comes with these parts, and the library wants the desk to say that they are
    /// all there (docs/specs/circulation/checkout.md, item 23j).
    Parts {
        /// What the parts are.
        parts: String,
        /// Where the choice comes from.
        origin: Source,
    },
    /// The patron, who keeps a reading history, has or had the title (`CURRENTISSUE`,
    /// `PREVISSUE`).
    PreviousLoan {
        /// Which of the two.
        loan: PreviousLoan,
        /// Where `CheckPrevCheckout`, which asks, comes from.
        origin: Source,
    },
    /// The loan has a fee (`RENTALCHARGE`; docs/specs/circulation/rental-fees.md, item 11).
    RentalFee {
        /// How much it is in all.
        amount: Money,
        /// Where `RentalFeesCheckoutConfirmation`, which asks to confirm, comes from.
        origin: Source,
    },
    /// Somebody else booked the Item for days the loan would reach
    /// (`BOOKED_TO_ANOTHER`; docs/specs/circulation/bookings.md, items 11 and 12).
    Booked {
        /// When the booking begins.
        from: DateTime,
        /// When the loan is due once confirmed; `None` when no time is left before the booking
        /// or the desk keeps the loan period, which only a desk exception does.
        until: Option<DateTime>,
    },
    /// The patron booked the Item for later, and confirming hands it over now
    /// (`BOOKED_EARLY`; docs/specs/circulation/bookings.md, item 14).
    OwnBookingLater {
        /// When the booking begins.
        from: DateTime,
    },
}

impl Confirm {
    /// Whether only a desk exception goes past this reason, with the permission and a
    /// reason (docs/specs/circulation/desk-exceptions.md): a debt above its limit, the loan
    /// limit and an Item not for loan, which ask only when the library's choice sends them
    /// to an exception and block otherwise, and a chosen due date beyond the loan period.
    /// Every other reason asks any desk account to confirm.
    #[must_use]
    pub const fn needs_exception(&self) -> bool {
        match self {
            Self::Debt(owed) | Self::GuaranteesDebt(owed) | Self::FamilyDebt(owed) => {
                owed.passed.limit().is_some()
            }
            Self::Booked { until, .. } => until.is_none(),
            Self::TooMany(_) | Self::NotForLoan(_) | Self::DueBeyond { .. } => true,
            Self::Renew
            | Self::IssuedToAnother
            | Self::WithPartner
            | Self::Overdue(_)
            | Self::DuePast(_)
            | Self::RulesDuePast(_)
            | Self::PatronCannotBorrow
            | Self::Lost { .. }
            | Self::OtherBranchPatron { .. }
            | Self::Held(_)
            | Self::HighHolds { .. }
            | Self::TitleOnLoan { .. }
            | Self::TooYoung(_)
            | Self::PreviousLoan { .. }
            | Self::Parts { .. }
            | Self::OwnBookingLater { .. }
            | Self::RentalFee { .. } => false,
        }
    }

    /// The refusal behind a reason that only a desk exception goes past; any other reason
    /// comes back as it is.
    fn into_impossible(self) -> Result<Impossible, Self> {
        if !self.needs_exception() {
            return Err(self);
        }
        match self {
            Self::Debt(owed) => Ok(Impossible::Debt(owed)),
            Self::GuaranteesDebt(owed) => Ok(Impossible::GuaranteesDebt(owed)),
            Self::FamilyDebt(owed) => Ok(Impossible::FamilyDebt(owed)),
            Self::TooMany(limit) => Ok(Impossible::TooMany(limit)),
            Self::NotForLoan(status) => Ok(Impossible::NotForLoan(status)),
            // A chosen date has no part in an on-site loan, which ends today, and the bookings
            // are read after it.
            other => Err(other),
        }
    }

    /// The key Koha's `CanBookBeIssued` gives this reason in `needsconfirmation`.
    #[must_use]
    pub const fn koha_key(&self) -> &'static str {
        match self {
            Self::Renew => "RENEW_ISSUE",
            Self::IssuedToAnother | Self::WithPartner => "ISSUED_TO_ANOTHER",
            Self::Overdue(_) => "USERBLOCKEDOVERDUE",
            Self::GuaranteesDebt(_) => "DEBT_GUARANTEES",
            Self::FamilyDebt(_) => "DEBT_GUARANTORS",
            Self::Debt(_) => "DEBT",
            Self::PatronCannotBorrow => "PATRON_CANT",
            Self::TooMany(_) => "TOO_MANY",
            Self::NotForLoan(_) => "NOT_FOR_LOAN_FORCING",
            Self::Lost { .. } => "ITEM_LOST",
            Self::OtherBranchPatron { .. } => "BORRNOTSAMEBRANCH",
            Self::TitleOnLoan { .. } => "BIBLIO_ALREADY_ISSUED",
            Self::TooYoung(_) => "AGE_RESTRICTION",
            Self::PreviousLoan { loan, .. } => match loan {
                PreviousLoan::OnLoan => "CURRENTISSUE",
                PreviousLoan::Returned => "PREVISSUE",
            },
            Self::Parts { .. } => "ADDITIONAL_MATERIALS",
            Self::RentalFee { .. } => "RENTALCHARGE",
            Self::Booked { .. } => "BOOKED_TO_ANOTHER",
            Self::OwnBookingLater { .. } => "BOOKED_EARLY",
            Self::Held(held) => held.koha_key(),
            Self::HighHolds { .. } => "HIGHHOLDS",
            Self::DuePast(_) | Self::RulesDuePast(_) => "INVALID_DATE",
            // A name of our own: Koha has no such reason.
            Self::DueBeyond { .. } => "DUE_BEYOND",
        }
    }

    /// What tells this reason from another of its kind, so that a yes to one is not taken as a
    /// yes to the other: a debt that grew, one more overdue loan, another status
    /// (docs/specs/circulation/checkout.md, item 24a). Without spaces.
    #[must_use]
    pub fn mark(&self) -> String {
        let key = self.koha_key();
        match self {
            Self::Debt(owed) | Self::GuaranteesDebt(owed) | Self::FamilyDebt(owed) => {
                format!("{key}:{}", owed.owed.0)
            }
            Self::Overdue(loans) => format!("{key}:{}", loans.count),
            Self::NotForLoan(status) => format!("{key}:{status}"),
            Self::Lost { lost, .. } => format!("{key}:{lost}"),
            Self::WithPartner => format!("{key}:PARTNER"),
            Self::Booked { from, until } => match until {
                Some(until) => format!("{key}:{from}:{until}"),
                None => format!("{key}:{from}"),
            },
            Self::OwnBookingLater { from } => format!("{key}:{from}"),
            _ => key.to_owned(),
        }
    }
}

/// The patron's overdue loans, when they stop a checkout or ask to confirm it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverdueLoans {
    /// How many loans are overdue.
    pub count: usize,
    /// Where `OverduesBlockCirc`, which decided, comes from.
    pub origin: Source,
}

/// A debt that refused a checkout or asks to confirm it, with what it passed, so that the
/// refusal states the value in force and its source (docs/specs/circulation/checkout.md,
/// items 24 to 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owed {
    /// What is owed.
    pub owed: Money,
    /// What the debt passed.
    pub passed: Passed,
}

/// What a debt passed, which decides the refusal or the confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passed {
    /// The library's limit (`noissuescharge`), from where it was resolved.
    Library {
        /// The limit.
        limit: Money,
        /// Its source.
        origin: Source,
    },
    /// The patron category's limit for what the guarantees or the family owe.
    Category {
        /// The limit.
        limit: Money,
    },
    /// No limit: any debt asks to confirm (`AllFinesNeedOverride`), from where that was
    /// resolved.
    AnyDebt(Source),
}

impl Passed {
    /// The limit passed, if a limit decided.
    #[must_use]
    pub const fn limit(&self) -> Option<Money> {
        match self {
            Self::Library { limit, .. } | Self::Category { limit } => Some(*limit),
            Self::AnyDebt(_) => None,
        }
    }
}

impl Owed {
    /// The debt with what it passes: the category's `limit` when one applies to it, else
    /// the library's limit of `settings`, else the rule that any debt asks to confirm.
    #[must_use]
    pub fn against(owed: Money, settings: &DebtSettings, category: Option<Money>) -> Self {
        let over = |limit: &Money| owed > *limit;
        let any_debt = Passed::AnyDebt(settings.all_need_override.source);
        let passed = match category {
            // A category's limit of zero is off (Koha's integer column, false in Perl).
            Some(limit) if limit.0 != 0 && over(&limit) => Passed::Category { limit },
            Some(_) => any_debt,
            None => match settings.limit.value.filter(over) {
                Some(limit) => Passed::Library {
                    limit,
                    origin: settings.limit.source,
                },
                None => any_debt,
            },
        };
        Self { owed, passed }
    }
}

/// How the Item answers another patron's hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldFor {
    /// It waits for them at the pickup branch (`RESERVE_WAITING`).
    Waiting,
    /// It is in transit to their pickup branch (`TRANSFERRED`).
    InTransit,
    /// It may fill their hold (`RESERVED`).
    Reserved,
}

impl HeldFor {
    /// The key Koha's `CanBookBeIssued` gives it.
    #[must_use]
    pub const fn koha_key(self) -> &'static str {
        match self {
            Self::Waiting => "RESERVE_WAITING",
            Self::InTransit => "TRANSFERRED",
            Self::Reserved => "RESERVED",
        }
    }
}

/// Something the staff are told without stopping the checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    /// Another patron had the Item; it is returned first (`RETURNED_FROM_ANOTHER`).
    ReturnedFromAnother,
    /// A partner library had the Item; it is returned first (`RETURNED_FROM_ANOTHER`).
    ReturnedFromPartner,
    /// The patron used the Item inside the library, and that loan ends as this one starts
    /// (`ONSITE_CHECKOUT_WILL_BE_SWITCHED`, a message in Koha).
    SwitchedFromOnSite,
    /// The loan is on site, so it went ahead although this refuses a regular one
    /// (`OnSiteCheckoutsForce`, where Koha says nothing).
    OnSiteAnyway(Impossible),
    /// The Item is lost (`ITEM_LOST`).
    Lost(i64),
    /// The Item comes with these parts (Koha shows them at each checkout).
    Parts(String),
    /// These pieces were already missing (docs/specs/circulation/kits.md, item 9).
    PiecesMissing(String),
    /// The patron owes this, below the limit, and the library chose to warn only
    /// (`AllFinesNeedOverride` off, where Koha says nothing).
    Debt(Owed),
    /// The loan was shortened because many patrons wait for the record; Koha says nothing
    /// once the desk confirmed (docs/specs/circulation/high-holds.md, item 13).
    LoanShortened(HighHolds),
    /// The desk kept the loan period although many patrons wait (`HIGHHOLDS` alert, when
    /// `override_high_holds`).
    LoanNotShortened(HighHolds),
    /// The loan ends before the time somebody else booked, which begins then
    /// (docs/specs/circulation/bookings.md, item 11).
    LoanBeforeBooking(DateTime),
    /// The patron collected what they had booked (`BOOKED`).
    BookingCollected,
}

/// What a network that keeps its branches apart reads of a checkout, by an account that does
/// not work at every branch (docs/specs/circulation/branch-rules.md, item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BranchesApart {
    /// The branch that lends.
    pub desk: BranchId,
    /// The Item's branch, by the network's choice of which one it is.
    pub item: BranchId,
    /// The patron's branch.
    pub patron: BranchId,
    /// Where `IndependentBranches` comes from.
    pub origin: Source,
}

/// Everything a checkout check found, each list in Koha's order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckoutCheck {
    /// Reasons it cannot happen.
    pub impossible: Vec<Impossible>,
    /// Reasons to confirm first.
    pub confirm: Vec<Confirm>,
    /// Things to tell.
    pub alerts: Vec<Alert>,
}

impl CheckoutCheck {
    /// Whether the checkout may happen now, or after the staff confirm.
    #[must_use]
    pub fn is_possible(&self) -> bool {
        self.impossible.is_empty()
    }

    /// The check of an on-site loan where the library lets who is blocked use an Item
    /// inside it: what would refuse the loan, or send it to a desk exception, becomes
    /// something to tell. What asks any desk account to confirm still asks.
    ///
    /// Koha: `circ/circulation.pl` with `OnSiteCheckoutsForce`, which keeps only an unknown
    /// barcode and a calendar with no open day as blocking.
    #[must_use]
    pub fn on_site_anyway(mut self) -> Self {
        let mut passed = std::mem::take(&mut self.impossible);
        self.confirm = std::mem::take(&mut self.confirm)
            .into_iter()
            .filter_map(|reason| match reason.into_impossible() {
                Ok(reason) => {
                    passed.push(reason);
                    None
                }
                Err(reason) => Some(reason),
            })
            .collect();
        self.alerts
            .splice(0..0, passed.into_iter().map(Alert::OnSiteAnyway));
        self
    }
}

/// What some patrons owe, and the limit of the patron's category for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitedDebt {
    /// What they owe: the outstanding debits.
    pub owed: Money,
    /// The category's limit; zero never blocks.
    pub limit: Money,
}

impl LimitedDebt {
    /// The limit that counts: `None` for zero, which is off (Koha's integer column of
    /// the category, false in Perl), unlike the library's limit of zero.
    #[must_use]
    pub const fn limit_in_force(&self) -> Option<Money> {
        if self.limit.0 == 0 {
            None
        } else {
            Some(self.limit)
        }
    }
}

/// What the patron's family owes, for each limit the patron's category sets
/// (docs/specs/circulation/guarantors.md, item 10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FamilyDebt {
    /// What the patron's guarantees owe (Koha: `NoIssuesChargeGuarantees`).
    pub guarantees: Option<LimitedDebt>,
    /// What the patron, their guarantors and those guarantors' guarantees owe, each
    /// counted once (Koha: `NoIssuesChargeGuarantorsWithGuarantees`).
    pub family: Option<LimitedDebt>,
}

/// What the check reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutFacts {
    /// The patron's suspension, while it holds today.
    pub suspended: Option<SuspensionEnd>,
    /// How many loans of the patron are overdue (Koha: `Koha::Patron::has_overdues`).
    pub overdue: usize,
    /// The day the patron's registration expired, when it has expired today.
    pub expired_on: Option<Date>,
    /// What the patron owes: the outstanding debits.
    pub owed: Money,
    /// What the patron's family owes.
    pub family: FamilyDebt,
    /// The Item.
    pub item: ItemFacts,
    /// The loan limit the checkout would pass, from [`too_many`].
    pub too_many: Option<TooMany>,
    /// The hold of another patron the Item answers, if any.
    pub held_for_another: Option<HeldFor>,
    /// Whether the patron has another Item of the same Instance on loan, unless the Instance
    /// is subscribed to: each issue of a serial is an Item of it.
    pub title_on_loan: bool,
    /// The age the Work's audience starts at, when the patron is younger
    /// ([`crate::audience::younger_than`]).
    pub younger_than: Option<u8>,
    /// The loan of the same title the patron has or had, when the library asks about it and
    /// the patron keeps a reading history.
    pub previous_loan: Option<PreviousLoan>,
    /// The parts the Item comes with.
    pub parts: Option<PartsTold>,
    /// The three branches, when they are kept apart.
    pub apart: Option<BranchesApart>,
}

/// An Item is lent only at its own branch, and a patron of another one is confirmed.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`IndependentBranches`).
fn apart_lines(apart: &BranchesApart, check: &mut CheckoutCheck) {
    let origin = apart.origin;
    if apart.item != apart.desk {
        check.impossible.push(Impossible::OtherBranchItem {
            branch: apart.item,
            origin,
        });
    }
    if apart.patron != apart.desk {
        check.confirm.push(Confirm::OtherBranchPatron {
            branch: apart.patron,
            origin,
        });
    }
}

/// The patron's overdue loans, which a suspended patron is not told of: like Koha, the
/// suspension answers first.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`USERBLOCKEDOVERDUE`).
fn overdue_line(facts: &CheckoutFacts, settings: &CheckoutSettings, check: &mut CheckoutCheck) {
    if facts.overdue == 0 || facts.suspended.is_some() {
        return;
    }
    let overdue = OverdueLoans {
        count: facts.overdue,
        origin: settings.overdues.source,
    };
    match settings.overdues.value {
        OverduesBlockCheckout::Allow => {}
        OverduesBlockCheckout::Confirm => check.confirm.push(Confirm::Overdue(overdue)),
        OverduesBlockCheckout::Block => check.impossible.push(Impossible::Overdue(overdue)),
    }
}

/// A title the patron has or had. A copy still with the patron is asked about once, by the
/// choice of several copies when it asks.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`CURRENTISSUE`, `PREVISSUE`).
fn previous_loan_line(
    facts: &CheckoutFacts,
    settings: &CheckoutSettings,
    check: &mut CheckoutCheck,
) {
    let asks = settings.ask_previous_loan;
    let Some(loan) = facts.previous_loan.filter(|loan| {
        asks.value == AskPreviousLoan::Always
            && (*loan == PreviousLoan::Returned || settings.several_copies.value)
    }) else {
        return;
    };
    let origin = asks.source;
    check.confirm.push(Confirm::PreviousLoan { loan, origin });
}

/// The parts the Item comes with: asked about when the library wants, else only told. A loan
/// extended asks too, as in Koha.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`ADDITIONAL_MATERIALS`).
fn parts_line(facts: &CheckoutFacts, settings: &CheckoutSettings, check: &mut CheckoutCheck) {
    let Some(PartsTold { parts, missing }) = facts.parts.clone() else {
        return;
    };
    if settings.confirm_parts.value {
        let origin = settings.confirm_parts.source;
        check.confirm.push(Confirm::Parts { parts, origin });
    } else {
        check.alerts.push(Alert::Parts(parts));
    }
    (check.alerts).extend(missing.map(Alert::PiecesMissing));
}

/// A Work whose audience starts at an age the patron does not have yet.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`AGE_RESTRICTION`).
fn age_line(facts: &CheckoutFacts, settings: &CheckoutSettings, check: &mut CheckoutCheck) {
    let Some(from) = facts.younger_than else {
        return;
    };
    let origin = settings.younger_than_audience.source;
    let too_young = TooYoung { from, origin };
    match settings.younger_than_audience.value {
        YoungerThanAudience::Allow => {}
        YoungerThanAudience::Confirm => check.confirm.push(Confirm::TooYoung(too_young)),
        YoungerThanAudience::Block => check.impossible.push(Impossible::TooYoung(too_young)),
    }
}

/// The patron's own, the guarantees' and the family's debt: what refuses, what asks to
/// confirm, and the warning of a debt that does neither (desk-exceptions.md, item 9).
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`DEBT`, `DEBT_GUARANTEES`, `DEBT_GUARANTORS`).
fn debt_lines(facts: &CheckoutFacts, settings: &CheckoutSettings, check: &mut CheckoutCheck) {
    let limited = |debt: LimitedDebt| {
        let settings = DebtSettings {
            limit: Resolved {
                value: debt.limit_in_force(),
                ..settings.debt.limit
            },
            ..settings.debt
        };
        (check_debt(debt.owed, &settings), Some(debt.limit))
    };
    let debts = [
        (
            facts.family.guarantees.map(limited),
            Impossible::GuaranteesDebt as fn(Owed) -> Impossible,
            Confirm::GuaranteesDebt as fn(Owed) -> Confirm,
        ),
        (
            facts.family.family.map(limited),
            Impossible::FamilyDebt,
            Confirm::FamilyDebt,
        ),
        (
            Some((check_debt(facts.owed, &settings.debt), None)),
            Impossible::Debt,
            Confirm::Debt,
        ),
    ];
    for (found, impossible, confirm) in debts {
        match found {
            Some((DebtCheck::Impossible(owed), category)) => {
                check
                    .impossible
                    .push(impossible(Owed::against(owed, &settings.debt, category)));
            }
            Some((DebtCheck::Confirm(owed), category)) => {
                check
                    .confirm
                    .push(confirm(Owed::against(owed, &settings.debt, category)));
            }
            Some((DebtCheck::Clear, _)) | None => {}
        }
    }
    if facts.owed.0 > 0 && check_debt(facts.owed, &settings.debt) == DebtCheck::Clear {
        check
            .alerts
            .push(Alert::Debt(Owed::against(facts.owed, &settings.debt, None)));
    }
}

/// Whether a checkout may happen.
///
/// Koha: `C4::Circulation::CanBookBeIssued`, for the patron's suspension, expiry, debt and
/// family debt, the Item's current loan, the loan limits, the Item's status and the holds
/// it answers.
#[must_use]
pub fn check_checkout(facts: &CheckoutFacts, settings: &CheckoutSettings) -> CheckoutCheck {
    let mut check = CheckoutCheck::default();
    if let Some(end) = facts.suspended {
        check.impossible.push(Impossible::Suspended(end));
    }
    overdue_line(facts, settings, &mut check);
    if let Some(day) = facts.expired_on {
        check.impossible.push(Impossible::PatronExpired(day));
    }
    debt_lines(facts, settings, &mut check);
    age_line(facts, settings, &mut check);
    parts_line(facts, settings, &mut check);
    match facts.item.on_loan {
        Some(LoanHolder::ThisPatron) => check.confirm.push(Confirm::Renew),
        Some(LoanHolder::ThisPatronOnSite) => check.alerts.push(Alert::SwitchedFromOnSite),
        Some(LoanHolder::AnotherPatronElsewhere { return_to, origin }) => {
            let elsewhere = Impossible::ReturnElsewhere { return_to, origin };
            check.impossible.push(elsewhere);
        }
        Some(LoanHolder::AnotherPatron) if settings.auto_return_checked_out => {
            check.alerts.push(Alert::ReturnedFromAnother);
        }
        Some(LoanHolder::AnotherPatron) => check.confirm.push(Confirm::IssuedToAnother),
        Some(LoanHolder::Partner) if settings.auto_return_checked_out => {
            check.alerts.push(Alert::ReturnedFromPartner);
        }
        Some(LoanHolder::Partner) => check.confirm.push(Confirm::WithPartner),
        None => {}
    }
    let renewing = facts.item.on_loan == Some(LoanHolder::ThisPatron);
    if let Some(too_many) = facts.too_many.as_ref().filter(|_| !renewing) {
        if too_many.allows_none() {
            check.confirm.push(Confirm::PatronCannotBorrow);
        }
        if settings.allow_too_many_override {
            check.confirm.push(Confirm::TooMany(too_many.clone()));
        } else {
            check.impossible.push(Impossible::TooMany(too_many.clone()));
        }
    }
    if !renewing {
        previous_loan_line(facts, settings, &mut check);
    }
    let item = &facts.item;
    if item.not_for_loan != 0 {
        if settings.allow_not_for_loan_override {
            check.confirm.push(Confirm::NotForLoan(item.not_for_loan));
        } else {
            check
                .impossible
                .push(Impossible::NotForLoan(item.not_for_loan));
        }
    }
    if item.withdrawn > 0 {
        check.impossible.push(Impossible::Withdrawn);
    }
    if item.restricted == 1 {
        check.impossible.push(Impossible::Restricted);
    }
    if item.lost != 0 {
        match settings.lost_item.value {
            LostItemCheckout::Confirm => check.confirm.push(Confirm::Lost {
                lost: item.lost,
                origin: settings.lost_item.source,
            }),
            LostItemCheckout::Alert => check.alerts.push(Alert::Lost(item.lost)),
            LostItemCheckout::Nothing => {}
        }
    }
    if let Some(apart) = &facts.apart {
        apart_lines(apart, &mut check);
    }
    match facts.held_for_another {
        Some(held) if settings.held_item.value => check.confirm.push(Confirm::Held(held)),
        Some(held) => check.impossible.push(Impossible::Held {
            held,
            origin: settings.held_item.source,
        }),
        None => {}
    }
    if facts.title_on_loan && !settings.several_copies.value && !renewing {
        check.confirm.push(Confirm::TitleOnLoan {
            origin: settings.several_copies.source,
        });
    }
    check
}

/// The loan period of the rules that apply at `at`.
///
/// Like Koha, a missing `issuelength` is 0 days, a missing `renewalperiod` is 0 (an empty
/// one means "use `issuelength`"), any `lengthunit` but `hours` is days, an empty or
/// missing `daysmode` falls back to `use_days_mode`, and a missing `hardduedatecompare`
/// is 0, so a hard due date then fixes every due date. A `hardduedatecompare` other than
/// -1, 0 or 1 never matches, and a hard due date that is not a day is ignored.
///
/// Koha: `C4::Circulation::GetLoanLength`, `C4::Circulation::GetHardDueDate`,
/// `Koha::CirculationRules::get_effective_daysmode`.
#[must_use]
pub fn loan_rule(rules: &[CirculationRule], at: &RuleScopeKey, use_days_mode: &str) -> LoanRule {
    let value = |kind| effective_rule(rules, kind, at).map(|rule| rule.value.as_str());
    let renewal_period = match value(RuleKind::Renewalperiod) {
        None => Some(0),
        Some("") => None,
        Some(period) => Some(perl_whole(period)),
    };
    let days_mode = value(RuleKind::Daysmode)
        .filter(|mode| !mode.is_empty())
        .unwrap_or(use_days_mode);
    let compare = match value(RuleKind::Hardduedatecompare).map_or(0, perl_integer) {
        -1 => Some(HardDueDateCompare::Before),
        0 => Some(HardDueDateCompare::Exactly),
        1 => Some(HardDueDateCompare::After),
        _ => None,
    };
    let hard_due_date = value(RuleKind::Hardduedate)
        .and_then(|text| text.get(..10))
        .and_then(|day| day.parse().ok())
        .zip(compare)
        .map(|(date, compare)| HardDueDate { date, compare });
    LoanRule {
        issue_length: value(RuleKind::Issuelength).map_or(0, perl_whole),
        renewal_period,
        unit: if value(RuleKind::Lengthunit) == Some("hours") {
            LengthUnit::Hours
        } else {
            LengthUnit::Days
        },
        days_mode: DaysMode::from_koha(days_mode),
        hard_due_date,
    }
}

/// Perl's numeric reading of a whole count: the leading digits, or 0.
pub(crate) fn perl_whole(value: &str) -> u32 {
    let text = value.trim_start();
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.get(..end)
        .and_then(|digits| digits.parse().ok())
        .unwrap_or(if end == 0 { 0 } else { u32::MAX })
}

/// Perl's numeric reading of a signed whole number: an optional sign and the leading
/// digits, or 0.
fn perl_integer(value: &str) -> i64 {
    let text = value.trim_start();
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest.get(..end)
        .and_then(|digits| digits.parse::<i64>().ok())
        .map_or(0, |number| sign * number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRANCH: BranchId = BranchId(1);
    const CATEGORY: PatronCategoryId = PatronCategoryId(1);
    const BOOK: PolicyId = PolicyId(1);
    const DVD: PolicyId = PolicyId(2);

    fn rule(kind: RuleKind, policy: Option<PolicyId>, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey {
                branch: Some(BRANCH),
                category: Some(CATEGORY),
                policy,
            },
            value: value.to_owned(),
        }
    }

    fn query(on_site: bool, as_normal: bool) -> LimitQuery {
        LimitQuery {
            branch: BRANCH,
            category: CATEGORY,
            policy: BOOK,
            on_site,
            switching_on_site: false,
            on_site_counts_as_normal: as_normal,
        }
    }

    fn loan(policy: PolicyId, on_site: bool) -> CurrentLoan {
        CurrentLoan {
            branch: BRANCH,
            policy,
            on_site,
        }
    }

    fn reason(found: Option<TooMany>) -> Option<(TooManyReason, u32, String)> {
        found.map(|found| (found.reason, found.count, found.max_allowed))
    }

    // TooMany.t, "no rules exist".
    #[test]
    fn an_on_site_loan_goes_ahead_and_says_what_it_went_past() {
        let limit = too_many(&[], &query(true, true), &[]).unwrap();
        let held = Confirm::Held(HeldFor::Waiting);
        let check = CheckoutCheck {
            impossible: vec![Impossible::Suspended(SuspensionEnd::WhenLifted)],
            confirm: vec![
                Confirm::PatronCannotBorrow,
                Confirm::TooMany(limit.clone()),
                Confirm::NotForLoan(1),
                held.clone(),
            ],
            alerts: vec![Alert::Lost(2)],
        };
        let anyway = check.on_site_anyway();
        assert!(anyway.is_possible());
        assert_eq!(anyway.confirm, [Confirm::PatronCannotBorrow, held]);
        assert_eq!(
            anyway.alerts,
            [
                Alert::OnSiteAnyway(Impossible::Suspended(SuspensionEnd::WhenLifted)),
                Alert::OnSiteAnyway(Impossible::TooMany(limit)),
                Alert::OnSiteAnyway(Impossible::NotForLoan(1)),
                Alert::Lost(2),
            ]
        );
    }

    #[test]
    fn without_rules_nothing_may_be_lent() {
        for on_site in [false, true] {
            let found = too_many(&[], &query(on_site, true), &[]).unwrap();
            assert_eq!(found.reason, TooManyReason::NoRuleDefined);
            assert!(found.allows_none());
        }
    }

    // TooMany.t, "1 Issuingrule exist 0 0: no issue allowed".
    #[test]
    fn a_zero_limit_allows_nothing() {
        let rules = [
            rule(RuleKind::Maxissueqty, None, "0"),
            rule(RuleKind::Maxonsiteissueqty, None, "0"),
        ];
        for as_normal in [false, true] {
            assert_eq!(
                reason(too_many(&rules, &query(false, as_normal), &[])),
                Some((TooManyReason::Checkouts, 0, "0".to_owned()))
            );
            assert_eq!(
                reason(too_many(&rules, &query(true, as_normal), &[])),
                Some((TooManyReason::OnSiteCheckouts, 0, "0".to_owned()))
            );
        }
    }

    // TooMany.t, "1 Issuingrule exist with onsiteissueqty=unlimited".
    #[test]
    fn without_an_on_site_limit_on_site_counts_only_when_it_is_normal() {
        let rules = [rule(RuleKind::Maxissueqty, None, "1")];
        let loans = [loan(BOOK, false)];
        let full = Some((TooManyReason::Checkouts, 1, "1".to_owned()));
        assert_eq!(reason(too_many(&rules, &query(false, false), &loans)), full);
        assert_eq!(reason(too_many(&rules, &query(true, false), &loans)), None);
        assert_eq!(reason(too_many(&rules, &query(false, true), &loans)), full);
        assert_eq!(reason(too_many(&rules, &query(true, true), &loans)), full);
    }

    // TooMany.t, "1 BranchBorrowerCircRule exist: 1 CO allowed, 1 OSCO allowed", second
    // half: one on-site checkout already.
    #[test]
    fn an_on_site_loan_fills_the_on_site_limit() {
        let rules = [
            rule(RuleKind::Maxissueqty, None, "1"),
            rule(RuleKind::Maxonsiteissueqty, None, "1"),
        ];
        let loans = [loan(BOOK, true)];
        assert_eq!(reason(too_many(&rules, &query(false, false), &loans)), None);
        let on_site_full = Some((TooManyReason::OnSiteCheckouts, 1, "1".to_owned()));
        assert_eq!(
            reason(too_many(&rules, &query(true, false), &loans)),
            on_site_full
        );
        assert_eq!(
            reason(too_many(&rules, &query(false, true), &loans)),
            Some((TooManyReason::Checkouts, 1, "1".to_owned()))
        );
        assert_eq!(
            reason(too_many(&rules, &query(true, true), &loans)),
            on_site_full
        );
    }

    // TooMany.t, "empty string means unlimited".
    #[test]
    fn an_empty_limit_is_no_limit() {
        let rules = [rule(RuleKind::Maxissueqty, None, "")];
        assert_eq!(
            reason(too_many(
                &rules,
                &query(false, true),
                &[loan(BOOK, false); 5]
            )),
            None
        );
        let patron = [rule(RuleKind::PatronMaxissueqty, None, "")];
        assert_eq!(reason(too_many(&patron, &query(false, true), &[])), None);
    }

    // TooMany.t, "General vs specific rules limit quantity correctly", without parent types.
    #[test]
    fn a_general_limit_skips_policies_with_their_own() {
        let rules = [
            rule(RuleKind::Maxissueqty, None, "1"),
            rule(RuleKind::Maxissueqty, Some(DVD), "5"),
        ];
        // A DVD on loan does not count against the general limit of a book.
        assert_eq!(
            reason(too_many(&rules, &query(false, true), &[loan(DVD, false)])),
            None
        );
        let dvd = LimitQuery {
            policy: DVD,
            ..query(false, true)
        };
        // A book on loan does not count against the DVD limit.
        assert_eq!(
            reason(too_many(&rules, &dvd, &[loan(BOOK, false); 4])),
            None
        );
        assert_eq!(
            reason(too_many(&rules, &dvd, &[loan(DVD, false); 5])),
            Some((TooManyReason::Checkouts, 5, "5".to_owned()))
        );
    }

    #[test]
    fn the_patron_limit_counts_every_loan_of_the_branch() {
        let rules = [
            rule(RuleKind::Maxissueqty, Some(BOOK), "10"),
            CirculationRule {
                kind: RuleKind::PatronMaxissueqty,
                scope: RuleScopeKey {
                    branch: Some(BRANCH),
                    category: Some(CATEGORY),
                    policy: None,
                },
                value: "2".to_owned(),
            },
        ];
        let loans = [
            loan(BOOK, false),
            loan(DVD, false),
            CurrentLoan {
                branch: BranchId(9),
                policy: BOOK,
                on_site: false,
            },
        ];
        assert_eq!(
            reason(too_many(&rules, &query(false, true), &loans)),
            Some((TooManyReason::Checkouts, 2, "2".to_owned()))
        );
    }

    #[test]
    fn rule_values_read_as_perl_numbers() {
        assert_eq!(perl_number_ceiling("3"), 3);
        assert_eq!(perl_number_ceiling("2.5"), 3);
        assert_eq!(perl_number_ceiling("2.0"), 2);
        assert_eq!(perl_number_ceiling("4 books"), 4);
        assert_eq!(perl_number_ceiling("many"), 0);
    }

    #[test]
    fn checks_follow_koha_order_and_settings() {
        let limit = TooMany {
            reason: TooManyReason::Checkouts,
            count: 3,
            max_allowed: "3".to_owned(),
            rule: None,
            kind: RuleKind::Maxissueqty,
        };
        let facts = CheckoutFacts {
            overdue: 0,
            suspended: Some(SuspensionEnd::Day(jiff::civil::date(2026, 12, 1))),
            expired_on: Some(jiff::civil::date(2026, 11, 30)),
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts {
                not_for_loan: -1,
                withdrawn: 1,
                restricted: 2,
                lost: 1,
                on_loan: Some(LoanHolder::AnotherPatron),
            },
            too_many: Some(limit.clone()),
            held_for_another: Some(HeldFor::Reserved),
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            apart: None,
        };
        let check = check_checkout(&facts, &CheckoutSettings::default());
        assert_eq!(
            check.impossible,
            [
                Impossible::Suspended(SuspensionEnd::Day(jiff::civil::date(2026, 12, 1))),
                Impossible::PatronExpired(jiff::civil::date(2026, 11, 30)),
                Impossible::NotForLoan(-1),
                Impossible::Withdrawn
            ]
        );
        assert_eq!(
            check.confirm,
            [
                Confirm::IssuedToAnother,
                Confirm::TooMany(limit.clone()),
                Confirm::Held(HeldFor::Reserved)
            ]
        );
        assert_eq!(check.alerts, [Alert::Lost(1)]);
        assert!(!check.is_possible());

        let strict = CheckoutSettings {
            allow_too_many_override: false,
            allow_not_for_loan_override: true,
            lost_item: Resolved::koha_default(LostItemCheckout::Confirm),
            auto_return_checked_out: true,
            several_copies: Resolved::koha_default(true),
            held_item: Resolved::koha_default(true),
            overdues: Resolved::koha_default(OverduesBlockCheckout::Block),
            younger_than_audience: Resolved::koha_default(YoungerThanAudience::Allow),
            ask_previous_loan: Resolved::koha_default(AskPreviousLoan::Never),
            confirm_parts: Resolved::koha_default(false),
            debt: DebtSettings::default(),
        };
        let check = check_checkout(&facts, &strict);
        assert_eq!(
            check.impossible,
            [
                Impossible::Suspended(SuspensionEnd::Day(jiff::civil::date(2026, 12, 1))),
                Impossible::PatronExpired(jiff::civil::date(2026, 11, 30)),
                Impossible::TooMany(limit),
                Impossible::Withdrawn
            ]
        );
        assert_eq!(
            check.confirm,
            [
                Confirm::NotForLoan(-1),
                Confirm::Lost {
                    lost: 1,
                    origin: Source::KohaDefault
                },
                Confirm::Held(HeldFor::Reserved)
            ]
        );
        assert_eq!(check.alerts, [Alert::ReturnedFromAnother]);
    }

    /// Koha: `CanBookBeIssued`, `ADDITIONAL_MATERIALS` asks under `CircConfirmItemParts` and is
    /// an alert without it, in a loan extended too.
    #[test]
    fn the_parts_of_an_item_are_told_or_confirmed_as_the_library_chose() {
        let mut facts = CheckoutFacts {
            overdue: 0,
            suspended: None,
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts::default(),
            too_many: None,
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: Some(PartsTold {
                parts: "2 discs".to_owned(),
                missing: None,
            }),
            apart: None,
        };
        let told = check_checkout(&facts, &CheckoutSettings::default());
        assert_eq!(told.alerts, [Alert::Parts("2 discs".to_owned())]);
        // What was already missing is told too (kits.md, item 9).
        let short = CheckoutFacts {
            parts: facts.parts.clone().map(|told| PartsTold {
                missing: Some("1 disc".to_owned()),
                ..told
            }),
            ..facts.clone()
        };
        let missing = Alert::PiecesMissing("1 disc".to_owned());
        assert!(
            check_checkout(&short, &CheckoutSettings::default())
                .alerts
                .contains(&missing)
        );
        assert!(told.is_possible() && told.confirm.is_empty());
        let asking = CheckoutSettings {
            confirm_parts: Resolved::koha_default(true),
            ..CheckoutSettings::default()
        };
        let parts = Confirm::Parts {
            parts: "2 discs".to_owned(),
            origin: Source::KohaDefault,
        };
        let asked = check_checkout(&facts, &asking);
        assert_eq!(asked.confirm, std::slice::from_ref(&parts));
        assert!(asked.alerts.is_empty());
        facts.item.on_loan = Some(LoanHolder::ThisPatron);
        let extended = check_checkout(&facts, &asking);
        assert_eq!(extended.confirm, [parts, Confirm::Renew]);
        facts.parts = None;
        assert_eq!(check_checkout(&facts, &asking).confirm, [Confirm::Renew]);
    }

    #[test]
    fn a_renewal_skips_the_limits_and_a_zero_limit_asks_twice() {
        let zero = TooMany {
            reason: TooManyReason::NoRuleDefined,
            count: 0,
            max_allowed: "0".to_owned(),
            rule: None,
            kind: RuleKind::Maxissueqty,
        };
        let renewing = CheckoutFacts {
            overdue: 0,
            suspended: None,
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts {
                on_loan: Some(LoanHolder::ThisPatron),
                ..ItemFacts::default()
            },
            too_many: Some(zero.clone()),
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            apart: None,
        };
        assert_eq!(
            check_checkout(&renewing, &CheckoutSettings::default()).confirm,
            [Confirm::Renew]
        );
        let new = CheckoutFacts {
            item: ItemFacts::default(),
            ..renewing
        };
        assert_eq!(
            check_checkout(&new, &CheckoutSettings::default()).confirm,
            [Confirm::PatronCannotBorrow, Confirm::TooMany(zero)]
        );
    }

    fn owed(owed: i64, limit: Option<i64>) -> Owed {
        Owed {
            owed: Money(owed),
            passed: match limit {
                Some(limit) => Passed::Category {
                    limit: Money(limit),
                },
                None => Passed::AnyDebt(Source::KohaDefault),
            },
        }
    }

    /// The refusal carries the source of the value the check was given, so the screen
    /// names it without resolving it again (ADR 0021, §3).
    #[test]
    fn a_debt_refusal_carries_the_source_it_was_given() {
        let saved = Source::Institution { row_version: 7 };
        let settings = CheckoutSettings {
            debt: DebtSettings {
                limit: Resolved {
                    value: Some(Money(500)),
                    source: saved,
                },
                ..DebtSettings::default()
            },
            ..CheckoutSettings::default()
        };
        let facts = CheckoutFacts {
            overdue: 0,
            suspended: None,
            expired_on: None,
            owed: Money(501),
            family: FamilyDebt::default(),
            item: ItemFacts::default(),
            too_many: None,
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            apart: None,
        };
        let over = Owed {
            owed: Money(501),
            passed: Passed::Library {
                limit: Money(500),
                origin: saved,
            },
        };
        assert_eq!(
            check_checkout(&facts, &settings).impossible,
            [Impossible::Debt(over)]
        );
        let under = CheckoutFacts {
            owed: Money(300),
            ..facts
        };
        assert_eq!(
            check_checkout(&under, &settings).confirm,
            [Confirm::Debt(Owed {
                owed: Money(300),
                passed: Passed::AnyDebt(Source::KohaDefault),
            })]
        );
    }

    #[test]
    fn the_family_debt_blocks_or_asks_like_the_patron_debt() {
        let debt = |owed, limit| {
            Some(LimitedDebt {
                owed: Money(owed),
                limit: Money(limit),
            })
        };
        let facts = |guarantees, family| CheckoutFacts {
            overdue: 0,
            suspended: None,
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt { guarantees, family },
            item: ItemFacts::default(),
            too_many: None,
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            apart: None,
        };
        let quiet = CheckoutSettings {
            debt: DebtSettings {
                all_need_override: Resolved::koha_default(false),
                ..DebtSettings::default()
            },
            ..CheckoutSettings::default()
        };
        // Over each limit: refused, the guarantees first as in `CanBookBeIssued`.
        let over = check_checkout(&facts(debt(600, 500), debt(1200, 1000)), &quiet);
        assert_eq!(
            over.impossible,
            [
                Impossible::GuaranteesDebt(owed(600, Some(500))),
                Impossible::FamilyDebt(owed(1200, Some(1000)))
            ]
        );
        assert_eq!(over.impossible[0].koha_keys(), ["DEBT_GUARANTEES"]);
        assert_eq!(over.impossible[1].koha_keys(), ["DEBT_GUARANTORS"]);
        // With the override allowed, the staff confirm instead.
        let overridable = CheckoutSettings {
            debt: DebtSettings {
                allow_override: Resolved::koha_default(true),
                ..quiet.debt
            },
            ..quiet
        };
        let asked = check_checkout(&facts(debt(600, 500), None), &overridable);
        assert!(asked.impossible.is_empty());
        assert_eq!(
            asked.confirm,
            [Confirm::GuaranteesDebt(owed(600, Some(500)))]
        );
        assert_eq!(asked.confirm[0].koha_key(), "DEBT_GUARANTEES");
        // At or under the limit, or with a zero limit, nothing; every debt asks when
        // the library says so.
        let under = facts(debt(500, 500), debt(300, 0));
        assert_eq!(check_checkout(&under, &quiet), CheckoutCheck::default());
        assert_eq!(
            check_checkout(&under, &CheckoutSettings::default()).confirm,
            [
                Confirm::GuaranteesDebt(owed(500, None)),
                Confirm::FamilyDebt(owed(300, None))
            ]
        );
        // No limit: no check, whatever they owe.
        assert_eq!(
            check_checkout(&facts(None, None), &CheckoutSettings::default()),
            CheckoutCheck::default()
        );
    }

    #[test]
    fn the_loan_period_reads_rules_like_koha() {
        let at = RuleScopeKey {
            branch: Some(BRANCH),
            category: Some(CATEGORY),
            policy: Some(BOOK),
        };
        let none = loan_rule(&[], &at, "Calendar");
        assert_eq!(none.issue_length, 0);
        assert_eq!(none.renewal_period, Some(0));
        assert_eq!(none.unit, LengthUnit::Days);
        assert_eq!(none.days_mode, DaysMode::Calendar);
        assert_eq!(none.hard_due_date, None);
        let rules = [
            rule(RuleKind::Issuelength, None, "14"),
            rule(RuleKind::Renewalperiod, None, ""),
            rule(RuleKind::Lengthunit, None, "hours"),
            rule(RuleKind::Daysmode, Some(BOOK), ""),
            rule(RuleKind::Hardduedate, None, "2026-12-31"),
        ];
        let read = loan_rule(&rules, &at, "Days");
        assert_eq!(read.issue_length, 14);
        assert_eq!(read.renewal_period, None);
        assert_eq!(read.unit, LengthUnit::Hours);
        assert_eq!(read.days_mode, DaysMode::Days);
        let hard = read.hard_due_date.unwrap();
        assert_eq!(hard.compare, HardDueDateCompare::Exactly);
        assert_eq!(hard.date, jiff::civil::date(2026, 12, 31));
        let before = [
            rule(RuleKind::Hardduedate, None, "2026-12-31"),
            rule(RuleKind::Hardduedatecompare, None, "-1"),
        ];
        let ceiling = loan_rule(&before, &at, "Days").hard_due_date.unwrap();
        assert_eq!(ceiling.compare, HardDueDateCompare::Before);
        let never = [
            rule(RuleKind::Hardduedate, None, "2026-12-31"),
            rule(RuleKind::Hardduedatecompare, None, "2"),
        ];
        assert_eq!(loan_rule(&never, &at, "Days").hard_due_date, None);
        assert_eq!(perl_whole("7 days"), 7);
        assert_eq!(perl_integer(" -1x"), -1);
    }
}
