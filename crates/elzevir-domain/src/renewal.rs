// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a loan may be renewed (docs/specs/circulation/renewal.md).
//!
//! Restrictions do not block a renewal (`RestrictionBlockRenewing` is off by default); the
//! OPAC refuses a restricted patron before asking (docs/specs/opac/patron-account.md).

use elzevir_data::RuleKind;
use jiff::{Span, Zoned};

use crate::auto_renewal::automatic_ends;
use crate::catalog::Money;
use crate::checkout::{perl_number_ceiling, perl_whole};
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::no_renewal::NoRenewal;
use crate::policy::{Resolved, Source};

/// When overdue loans block a renewal (`OverduesBlockRenewing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverduesBlockRenewing {
    /// They do not (Koha's default, `allow`).
    Allow,
    /// Any overdue loan of the patron blocks every renewal (`block`).
    Block,
    /// Only the loan itself being overdue blocks it (`blockitem`).
    BlockItem,
}

impl OverduesBlockRenewing {
    /// Every value, in the order of Koha's list.
    pub const ALL: [Self; 3] = [Self::Allow, Self::Block, Self::BlockItem];

    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Block => "block",
            Self::BlockItem => "blockitem",
        }
    }

    /// The value Koha names `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"allow" => Some(Self::Allow),
            b"block" => Some(Self::Block),
            b"blockitem" => Some(Self::BlockItem),
            _ => None,
        }
    }
}

/// How `norenewalbefore` counts (`NoRenewalBeforePrecision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRenewalBeforePrecision {
    /// From the due date and time (Koha's default, `exact_time`).
    ExactTime,
    /// From the start of that day, for loans in days (`date`).
    Date,
}

/// What becomes of the reasons behind the one a desk exception passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonsBehind {
    /// The first that the library did not open still refuses, so the desk is told of it.
    Told,
    /// They pass in silence, as in Koha (DEV-0051).
    Passed,
}

/// What the library lets a desk exception renew past (docs/specs/circulation/desk-exceptions.md,
/// items 44 to 46), all off by default. An overdue loan always passes through one (item 17),
/// and an on-site loan, an Item left out and one its partner wants back never do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenewalExceptions {
    /// `AllowRenewalLimitOverride`: the count, the earliest date, the restriction and what
    /// ends the renewals of a loan that renews itself.
    pub limit: bool,
    /// `AllowFineOverrideRenewing`: the debt over the renewal limit.
    pub debt: bool,
    /// `AllowRenewalOnHoldOverride`: a hold that waits for the Item.
    pub hold: bool,
    /// What becomes of the other reasons.
    pub behind: ReasonsBehind,
}

impl RenewalExceptions {
    /// Koha's defaults: only an overdue loan passes.
    pub const NONE: Self = Self {
        limit: false,
        debt: false,
        hold: false,
        behind: ReasonsBehind::Told,
    };

    /// Koha's `override_limit`, which passes everything the staff may but a hold.
    const STAFF_OVERRIDE: Self = Self {
        limit: true,
        debt: true,
        hold: false,
        behind: ReasonsBehind::Told,
    };

    /// Whether an exception renews past `refusal`.
    #[must_use]
    pub const fn pass(self, refusal: &RenewalRefusal) -> bool {
        match refusal {
            RenewalRefusal::OnSite
            | RenewalRefusal::LeftOut { .. }
            | RenewalRefusal::WantedBack { .. }
            | RenewalRefusal::Recalled
            | RenewalRefusal::Booked { .. }
            | RenewalRefusal::NoMoreTime { .. } => false,
            RenewalRefusal::Overdue { .. } => true,
            RenewalRefusal::TooMany { .. }
            | RenewalRefusal::TooSoon { .. }
            | RenewalRefusal::Restricted { .. }
            | RenewalRefusal::AutomaticExpired { .. }
            | RenewalRefusal::AutomaticTooLate { .. } => self.limit,
            RenewalRefusal::TooMuchOwing { .. } | RenewalRefusal::AutomaticDebt { .. } => self.debt,
            RenewalRefusal::OnHold => self.hold,
        }
    }
}

/// The library's settings for renewals, with Koha's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenewalSettings {
    /// `OverduesBlockRenewing`, with its source, which the refusal carries.
    pub overdues: Resolved<OverduesBlockRenewing>,
    /// `NoRenewalBeforePrecision`.
    pub precision: NoRenewalBeforePrecision,
    /// `FineNoRenewals`: a balance above it blocks; `None` never blocks. With its source,
    /// which the refusal carries.
    pub fine_limit: Resolved<Option<Money>>,
    /// `RestrictionBlockRenewing` (Koha: off): a suspended or restricted patron renews
    /// nothing. With its source, which the refusal carries.
    pub restriction: Resolved<bool>,
    /// `FineNoRenewalsBlockAutoRenew` (Koha: off): the automatic renewal looks at the debt
    /// before anything else, and with no limit any debt refuses it.
    pub debt_first_when_automatic: Resolved<bool>,
    /// `FineNoRenewalsIncludeCredits` (Koha: on): unused credits lower the debt.
    pub credits_lower_debt: bool,
    /// `BlockExpiredPatronOpacActions` with `renew` (Koha: without): no loan of a patron
    /// whose enrolment ended is renewed by itself.
    pub expired_stops_automatic: Resolved<bool>,
    /// What a desk exception renews past.
    pub exceptions: RenewalExceptions,
}

impl RenewalSettings {
    /// The debt that may stop a renewal: the `balance`, which unused credits lower, or what
    /// is `owed` without them.
    #[must_use]
    pub const fn debt(&self, balance: Money, owed: Money) -> Money {
        if self.credits_lower_debt {
            balance
        } else {
            owed
        }
    }
}

/// The Koha defaults, for unit tests; operations take theirs from
/// [`crate::policy::CirculationPolicy`].
#[cfg(test)]
impl Default for RenewalSettings {
    fn default() -> Self {
        crate::policy::CirculationPolicy::koha_defaults().renewal()
    }
}

/// The loan to renew, as the check reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the loan or its patron, as Koha reads them"
)]
pub struct RenewalFacts<'a> {
    /// The circulation rules.
    pub rules: &'a [CirculationRule],
    /// The control branch, the patron's category and the Item's policy.
    pub at: RuleScopeKey,
    /// When the loan is due.
    pub due: Zoned,
    /// How many times it was renewed.
    pub renewals: u32,
    /// Whether it is a loan inside the library.
    pub on_site: bool,
    /// Whether the patron is suspended or restricted.
    pub restricted: bool,
    /// Whether another loan of the patron is overdue.
    pub other_overdue: bool,
    /// Whether the patron's enrolment ended before today.
    pub expired: bool,
    /// When the loan was made, while it renews itself: marked for it, by a patron who has
    /// automatic renewal on.
    pub automatic: Option<Zoned>,
    /// The debt that may stop the renewal ([`RenewalSettings::debt`]).
    pub balance: Money,
    /// Whether a hold waits for this Item, on it or on its record (Koha: `on_reserve`).
    pub on_hold: bool,
    /// Whether a hold asked for this loan to be returned sooner
    /// (docs/specs/circulation/recall.md, item 16).
    pub recalled: bool,
    /// What the Item has that the library listed as not renewed (renewal.md, item 9b).
    pub left_out: Option<NoRenewal>,
    /// The end of the day a partner library wants its book back, when the Item is one
    /// (interlibrary-loan.md, item 36).
    pub wanted_back: Option<Zoned>,
    /// When the renewal is asked for.
    pub now: Zoned,
}

/// Why a loan may not be renewed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenewalRefusal {
    /// A loan inside the library is not renewed (Koha: `onsite_checkout`).
    #[error("an on-site loan is not renewed")]
    OnSite,
    /// The library does not renew loans of Items like this one (Koha:
    /// `item_denied_renewal`); not overridden.
    #[error("the library does not renew items like this one")]
    LeftOut {
        /// What the Item has.
        by: NoRenewal,
    },
    /// The Item is of a partner library, which wants it back by the day the loan is due, or
    /// sooner; not overridden. Koha renews it past that day.
    #[error("the partner library wants the book back")]
    WantedBack {
        /// The end of that day.
        by: Zoned,
    },
    /// Somebody who holds the title asked for the loan to be returned sooner (Koha:
    /// `recalled`); not overridden.
    #[error("the loan was asked to be returned sooner")]
    Recalled,
    /// Somebody booked the Item for days the renewed loan would reach (Koha: `booked`;
    /// docs/specs/circulation/bookings.md, item 15); not overridden.
    #[error("the item is booked from {from}")]
    Booked {
        /// The first day of the booking.
        from: jiff::civil::Date,
    },
    /// The rules give the renewed loan no later due date than the one it has, as past a hard due
    /// date (docs/specs/circulation/renewal.md, item 5a); not overridden. Koha renews it, and
    /// spends the renewal.
    #[error("renewing gives no later due date than {due}")]
    NoMoreTime {
        /// The due date the loan keeps.
        due: Zoned,
    },
    /// No more renewals are allowed (Koha: `too_many`).
    #[error("no more renewals are allowed")]
    TooMany {
        /// The renewals already made.
        renewals: u32,
        /// The `renewalsallowed` rule that decided, with its scope; `None` when no rule
        /// covers the loan, which allows none (docs/specs/circulation/renewal.md, item 8).
        /// Boxed so that the refusal stays small in every result that carries it.
        rule: Option<Box<CirculationRule>>,
    },
    /// The patron is suspended or restricted (Koha: `restriction`).
    #[error("the patron is suspended or restricted")]
    Restricted {
        /// Where `RestrictionBlockRenewing`, which blocked, comes from.
        origin: Source,
    },
    /// An overdue loan blocks it (Koha: `overdue`).
    #[error("an overdue loan blocks the renewal")]
    Overdue {
        /// Where `OverduesBlockRenewing`, which blocked, comes from.
        origin: Source,
    },
    /// The patron owes more than `FineNoRenewals` (Koha: `too_much_owing`).
    #[error("the patron owes {owed:?}, more than the renewal limit")]
    TooMuchOwing {
        /// The balance.
        owed: Money,
        /// The limit it passed (`FineNoRenewals`).
        limit: Money,
        /// Where the limit comes from.
        origin: Source,
    },
    /// The loan renews itself, and the library leaves such loans of a patron whose enrolment
    /// ended to the desk (Koha: `auto_account_expired`).
    #[error("the enrolment has ended and the loan renews itself")]
    AutomaticExpired {
        /// Where `BlockExpiredPatronOpacActions`, which blocked, comes from.
        origin: Source,
    },
    /// The loan renews itself, and its rule ended that (Koha: `auto_too_late`).
    #[error("too late for the loan to renew itself")]
    AutomaticTooLate {
        /// The `no_auto_renewal_after` or `no_auto_renewal_after_hard_limit` rule that ended
        /// it, with its scope; boxed like `TooMany`'s.
        rule: Box<CirculationRule>,
    },
    /// The loan renews itself, and the debt is looked at first (Koha: `auto_too_much_owing`).
    #[error("the patron owes {owed:?} and the loan renews itself")]
    AutomaticDebt {
        /// The debt.
        owed: Money,
        /// The limit it passed: zero when the library has none, as Koha compares it then.
        limit: Money,
        /// Where `FineNoRenewalsBlockAutoRenew`, which blocked, comes from.
        origin: Source,
    },
    /// Someone else is waiting for the Item (Koha: `on_reserve`); not overridden.
    #[error("the item is on hold")]
    OnHold,
    /// It is too soon (Koha: `too_soon`).
    #[error("too soon to renew")]
    TooSoon {
        /// The soonest the loan may be renewed.
        soonest: Zoned,
        /// The `norenewalbefore` rule that set it, with its scope; boxed like `TooMany`'s.
        rule: Box<CirculationRule>,
    },
}

/// How many renewals the rules allow the loan at `at` (`renewalsallowed`, read as a Perl
/// number; missing, empty or zero allows none).
#[must_use]
pub fn renewals_allowed(rules: &[CirculationRule], at: &RuleScopeKey) -> u64 {
    effective_rule(rules, RuleKind::Renewalsallowed, at)
        .map_or(0, |rule| perl_number_ceiling(rule.value.as_str()))
}

/// Whether the loan in `facts` may be renewed; `override_limit` is the staff overriding
/// the count, the overdue and fine blocks and the earliest date, but not a hold.
///
/// Like Koha, a missing, empty or zero `renewalsallowed` allows none, and its value is
/// read as a Perl number.
///
/// # Errors
///
/// [`RenewalRefusal`] with the first reason, in Koha's order.
///
/// Koha: `C4::Circulation::CanBookBeRenewed`, `C4::Circulation::GetSoonestRenewDate`,
/// without recalls, bookings and unseen renewals.
pub fn can_renew(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
    override_limit: bool,
) -> Result<(), RenewalRefusal> {
    let passed = override_limit.then_some(RenewalExceptions::STAFF_OVERRIDE);
    first_refusal(facts, settings, passed)
}

/// Whether a desk exception renews the loan in `facts`: it goes past every reason the
/// library lets an exception pass, and the first of the others still refuses, unless the
/// library chose Koha's way (docs/specs/circulation/desk-exceptions.md, items 46 and 46a).
///
/// # Errors
///
/// [`RenewalRefusal`] with the first reason no exception passes, in Koha's order.
///
/// Koha: `circ/renew.pl` (`override_limit`, `override_debt`, `override_holds`), which stops
/// at the first reason and never tells of the ones behind it (DEV-0051).
pub fn can_renew_by_exception(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
) -> Result<(), RenewalRefusal> {
    let opened = settings.exceptions;
    match opened.behind {
        ReasonsBehind::Told => first_refusal(facts, settings, Some(opened)),
        ReasonsBehind::Passed => renew_as_koha(facts, settings, opened),
    }
}

/// The exception as Koha's page gives it: the first reason decides whether one is offered.
/// Past the limits the staff override everything but a hold, which has its own override;
/// past the debt or the hold nothing else is asked.
fn renew_as_koha(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
    opened: RenewalExceptions,
) -> Result<(), RenewalRefusal> {
    let Err(first) = first_refusal(facts, settings, None) else {
        return Ok(());
    };
    if !opened.pass(&first) {
        return Err(first);
    }
    match first {
        RenewalRefusal::TooMuchOwing { .. }
        | RenewalRefusal::AutomaticDebt { .. }
        | RenewalRefusal::OnHold => Ok(()),
        _ => first_refusal(
            facts,
            settings,
            Some(RenewalExceptions {
                hold: opened.hold,
                ..RenewalExceptions::STAFF_OVERRIDE
            }),
        ),
    }
}

/// The first reason against the renewal that `passed` does not go past, in Koha's order.
fn first_refusal(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
    passed: Option<RenewalExceptions>,
) -> Result<(), RenewalRefusal> {
    let automatic = facts
        .automatic
        .as_ref()
        .map(|made| automatic_ends(facts, settings, made));
    let wanted_back = facts.wanted_back.as_ref().filter(|by| **by <= facts.due);
    [
        facts.on_site.then_some(RenewalRefusal::OnSite),
        facts.left_out.map(|by| RenewalRefusal::LeftOut { by }),
        wanted_back.map(|by| RenewalRefusal::WantedBack { by: by.clone() }),
    ]
    .into_iter()
    .chain(automatic.into_iter().flatten())
    .chain(limits(facts, settings))
    .chain([
        facts.recalled.then_some(RenewalRefusal::Recalled),
        facts.on_hold.then_some(RenewalRefusal::OnHold),
        too_soon(facts, settings),
    ])
    .flatten()
    .find(|refusal| !passed.is_some_and(|passed| passed.pass(refusal)))
    .map_or(Ok(()), Err)
}

/// The `norenewalbefore` rule, while its moment has not come.
fn too_soon(facts: &RenewalFacts<'_>, settings: &RenewalSettings) -> Option<RenewalRefusal> {
    let rule = effective_rule(facts.rules, RuleKind::Norenewalbefore, &facts.at)?;
    let soonest = soonest(facts, *settings, Some(rule.value.as_str()))?;
    (soonest > facts.now).then(|| RenewalRefusal::TooSoon {
        soonest,
        rule: Box::new(rule.clone()),
    })
}

/// The count, the restriction, the overdue block and the fine block, in Koha's order.
pub(crate) fn limits(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
) -> [Option<RenewalRefusal>; 4] {
    let rule = effective_rule(facts.rules, RuleKind::Renewalsallowed, &facts.at);
    let allowed = rule.map_or(0, |rule| perl_number_ceiling(&rule.value));
    let count = (u64::from(facts.renewals) >= allowed).then(|| RenewalRefusal::TooMany {
        renewals: facts.renewals,
        rule: rule.cloned().map(Box::new),
    });
    let [restricted, overdue, owing] = blocks(
        settings,
        facts.restricted,
        facts.due < facts.now,
        facts.other_overdue,
        facts.balance,
    );
    [count, restricted, overdue, owing]
}

/// The restriction, the overdue block and the fine block, which hold for the patron's loans
/// whatever their count: `restricted` for a suspended or restricted patron, `this_overdue` for the loan renewed, `other_overdue` for any other loan of the
/// patron. With `this_overdue` false and any loan of the patron as `other_overdue`, a
/// refusal stops every renewal of the patron, so their situation states it
/// (docs/specs/circulation/patrons.md, item 40).
///
/// # Errors
///
/// [`RenewalRefusal::Restricted`], [`RenewalRefusal::Overdue`] or
/// [`RenewalRefusal::TooMuchOwing`], in Koha's order.
///
/// Koha: `C4::Circulation::CanBookBeRenewed` (`restriction`, `overdue`, `too_much_owing`).
pub fn patron_blocks(
    settings: &RenewalSettings,
    restricted: bool,
    this_overdue: bool,
    other_overdue: bool,
    balance: Money,
) -> Result<(), RenewalRefusal> {
    blocks(settings, restricted, this_overdue, other_overdue, balance)
        .into_iter()
        .flatten()
        .next()
        .map_or(Ok(()), Err)
}

/// The three blocks of [`patron_blocks`], each on its own.
fn blocks(
    settings: &RenewalSettings,
    restricted: bool,
    this_overdue: bool,
    other_overdue: bool,
    balance: Money,
) -> [Option<RenewalRefusal>; 3] {
    let overdue = match settings.overdues.value {
        OverduesBlockRenewing::Allow => false,
        OverduesBlockRenewing::Block => this_overdue || other_overdue,
        OverduesBlockRenewing::BlockItem => this_overdue,
    };
    let limit = settings
        .fine_limit
        .value
        .filter(|limit| balance.0 > limit.0);
    [
        (restricted && settings.restriction.value).then_some(RenewalRefusal::Restricted {
            origin: settings.restriction.source,
        }),
        overdue.then_some(RenewalRefusal::Overdue {
            origin: settings.overdues.source,
        }),
        limit.map(|limit| RenewalRefusal::TooMuchOwing {
            owed: balance,
            limit,
            origin: settings.fine_limit.source,
        }),
    ]
}

/// The soonest the loan may be renewed, when `norenewalbefore` is set.
pub(crate) fn soonest(
    facts: &RenewalFacts<'_>,
    settings: RenewalSettings,
    before: Option<&str>,
) -> Option<Zoned> {
    soonest_before(
        (facts.rules, &facts.at),
        &facts.due,
        settings.precision,
        before,
    )
}

/// The soonest a loan due at `due` may be renewed by the `norenewalbefore` rule at `at`;
/// `None` when no rule sets a moment. It is the moment [`can_renew`] refuses before, so a
/// screen that tells it never disagrees with the refusal
/// (docs/specs/circulation/renewal.md, item 20).
///
/// Koha: `C4::Circulation::GetSoonestRenewDate`.
#[must_use]
pub fn renewable_from(
    rules: &[CirculationRule],
    at: &RuleScopeKey,
    due: &Zoned,
    precision: NoRenewalBeforePrecision,
) -> Option<Zoned> {
    let rule = effective_rule(rules, RuleKind::Norenewalbefore, at)?;
    soonest_before((rules, at), due, precision, Some(rule.value.as_str()))
}

fn soonest_before(
    (rules, at): (&[CirculationRule], &RuleScopeKey),
    due: &Zoned,
    precision: NoRenewalBeforePrecision,
    before: Option<&str>,
) -> Option<Zoned> {
    let before = i64::from(perl_whole(before.filter(|value| !value.is_empty())?));
    let hours =
        effective_rule(rules, RuleKind::Lengthunit, at).is_some_and(|rule| rule.value == "hours");
    let span = if hours {
        Span::new().try_hours(before).ok()?
    } else {
        Span::new().try_days(before).ok()?
    };
    let soonest = due.checked_sub(span).ok()?;
    if precision == NoRenewalBeforePrecision::Date && !hours {
        return soonest.start_of_day().ok();
    }
    Some(soonest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{BranchId, PolicyId};
    use crate::patron::PatronCategoryId;

    const AT: RuleScopeKey = RuleScopeKey {
        branch: Some(BranchId(1)),
        category: Some(PatronCategoryId(1)),
        policy: Some(PolicyId(1)),
    };

    fn rule(kind: RuleKind, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey::default(),
            value: value.to_owned(),
        }
    }

    fn on(day: i8, hour: i8) -> Zoned {
        jiff::civil::date(2026, 11, day)
            .at(hour, 0, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap()
    }

    fn facts(rules: &[CirculationRule]) -> RenewalFacts<'_> {
        RenewalFacts {
            expired: false,
            automatic: None,
            rules,
            at: AT,
            due: on(26, 23),
            renewals: 0,
            on_site: false,
            restricted: false,
            other_overdue: false,
            balance: Money(0),
            on_hold: false,
            recalled: false,
            left_out: None,
            wanted_back: None,
            now: on(20, 10),
        }
    }

    fn check(facts: &RenewalFacts<'_>) -> Result<(), RenewalRefusal> {
        can_renew(facts, &RenewalSettings::default(), false)
    }

    #[test]
    fn renewals_are_counted_against_the_rule() {
        // With no rule, the refusal says so: none is allowed.
        assert_eq!(
            check(&facts(&[])),
            Err(RenewalRefusal::TooMany {
                renewals: 0,
                rule: None
            })
        );
        for none in ["", "0", "many"] {
            let rules = [rule(RuleKind::Renewalsallowed, none)];
            assert_eq!(
                check(&facts(&rules)),
                Err(RenewalRefusal::TooMany {
                    renewals: 0,
                    rule: rules.first().cloned().map(Box::new)
                })
            );
        }
        let rules = [rule(RuleKind::Renewalsallowed, "2")];
        assert_eq!(check(&facts(&rules)), Ok(()));
        let used = RenewalFacts {
            renewals: 2,
            ..facts(&rules)
        };
        // The refusal carries the rule that decided, with its value and scope.
        assert_eq!(
            check(&used),
            Err(RenewalRefusal::TooMany {
                renewals: 2,
                rule: rules.first().cloned().map(Box::new)
            })
        );
        assert_eq!(can_renew(&used, &RenewalSettings::default(), true), Ok(()));
        let on_site = RenewalFacts {
            on_site: true,
            ..facts(&rules)
        };
        assert_eq!(
            can_renew(&on_site, &RenewalSettings::default(), true),
            Err(RenewalRefusal::OnSite)
        );
    }

    #[test]
    fn overdue_loans_block_as_the_setting_says() {
        let rules = [rule(RuleKind::Renewalsallowed, "2")];
        let late = RenewalFacts {
            now: on(27, 10),
            ..facts(&rules)
        };
        assert_eq!(check(&late), Ok(()));
        let item = RenewalSettings {
            overdues: Resolved::koha_default(OverduesBlockRenewing::BlockItem),
            ..RenewalSettings::default()
        };
        assert_eq!(
            can_renew(&late, &item, false),
            Err(RenewalRefusal::Overdue {
                origin: Source::KohaDefault
            })
        );
        let other = RenewalFacts {
            other_overdue: true,
            ..facts(&rules)
        };
        assert_eq!(can_renew(&other, &item, false), Ok(()));
        let block = RenewalSettings {
            overdues: Resolved::koha_default(OverduesBlockRenewing::Block),
            ..RenewalSettings::default()
        };
        assert_eq!(
            can_renew(&other, &block, false),
            Err(RenewalRefusal::Overdue {
                origin: Source::KohaDefault
            })
        );
    }

    /// The moment a loan line tells is the moment the renewal is refused before
    /// (docs/specs/circulation/renewal.md, item 20).
    #[test]
    fn the_moment_told_is_the_moment_the_renewal_opens() {
        let rules = [
            rule(RuleKind::Renewalsallowed, "2"),
            rule(RuleKind::Norenewalbefore, "3"),
        ];
        let asked = facts(&rules);
        for precision in [
            NoRenewalBeforePrecision::ExactTime,
            NoRenewalBeforePrecision::Date,
        ] {
            let settings = RenewalSettings {
                precision,
                ..RenewalSettings::default()
            };
            let told = renewable_from(&rules, &asked.at, &asked.due, precision).unwrap();
            let at = |now: Zoned| {
                can_renew(
                    &RenewalFacts {
                        now,
                        ..asked.clone()
                    },
                    &settings,
                    false,
                )
            };
            assert_eq!(at(told.clone()), Ok(()));
            assert!(matches!(
                at(told.checked_sub(Span::new().seconds(1)).unwrap()),
                Err(RenewalRefusal::TooSoon { soonest, .. }) if soonest == told
            ));
        }
        for none in [
            &[rule(RuleKind::Norenewalbefore, "")][..],
            &[rule(RuleKind::Renewalsallowed, "2")][..],
        ] {
            assert_eq!(
                renewable_from(
                    none,
                    &asked.at,
                    &asked.due,
                    NoRenewalBeforePrecision::ExactTime
                ),
                None
            );
        }
    }
    #[test]
    fn a_renewal_may_wait_for_its_earliest_date() {
        let rules = [
            rule(RuleKind::Renewalsallowed, "2"),
            rule(RuleKind::Norenewalbefore, "3"),
        ];
        // Due on the 26th at 23:00: renewable from the 23rd at 23:00.
        assert_eq!(
            check(&facts(&rules)),
            Err(RenewalRefusal::TooSoon {
                soonest: on(23, 23),
                rule: Box::new(rule(RuleKind::Norenewalbefore, "3")),
            })
        );
        let by_date = RenewalSettings {
            precision: NoRenewalBeforePrecision::Date,
            ..RenewalSettings::default()
        };
        let on_the_day = RenewalFacts {
            now: on(23, 10),
            ..facts(&rules)
        };
        assert_eq!(can_renew(&on_the_day, &by_date, false), Ok(()));
        assert!(matches!(
            check(&on_the_day),
            Err(RenewalRefusal::TooSoon { .. })
        ));
        let empty = [
            rule(RuleKind::Renewalsallowed, "2"),
            rule(RuleKind::Norenewalbefore, ""),
        ];
        assert_eq!(check(&facts(&empty)), Ok(()));
    }

    /// The refusal carries the source of the limit and of `OverduesBlockRenewing` as the
    /// check was given them (ADR 0021, §3).
    #[test]
    fn a_renewal_refusal_carries_the_source_it_was_given() {
        let rules = [rule(RuleKind::Renewalsallowed, "2")];
        let saved = Source::Institution { row_version: 2 };
        let settings = RenewalSettings {
            fine_limit: Resolved {
                value: Some(Money(1_000)),
                source: saved,
            },
            overdues: Resolved {
                value: OverduesBlockRenewing::BlockItem,
                source: saved,
            },
            ..RenewalSettings::default()
        };
        let owing = RenewalFacts {
            balance: Money(1_001),
            ..facts(&rules)
        };
        assert_eq!(
            can_renew(&owing, &settings, false),
            Err(RenewalRefusal::TooMuchOwing {
                owed: Money(1_001),
                limit: Money(1_000),
                origin: saved,
            })
        );
        let late = RenewalFacts {
            now: on(27, 10),
            ..facts(&rules)
        };
        assert_eq!(
            can_renew(&late, &settings, false),
            Err(RenewalRefusal::Overdue { origin: saved })
        );
    }

    #[test]
    fn a_balance_over_the_limit_blocks_and_a_hold_blocks_even_an_override() {
        let rules = [rule(RuleKind::Renewalsallowed, "2")];
        let owing = |cents| RenewalFacts {
            balance: Money(cents),
            ..facts(&rules)
        };
        assert_eq!(check(&owing(10_000)), Ok(()));
        assert_eq!(
            check(&owing(10_001)),
            Err(RenewalRefusal::TooMuchOwing {
                owed: Money(10_001),
                limit: Money(10_000),
                origin: Source::KohaDefault,
            })
        );
        assert_eq!(
            can_renew(&owing(10_001), &RenewalSettings::default(), true),
            Ok(())
        );
        let no_limit = RenewalSettings {
            fine_limit: Resolved::koha_default(None),
            ..RenewalSettings::default()
        };
        assert_eq!(can_renew(&owing(90_000), &no_limit, false), Ok(()));
        let held = RenewalFacts {
            on_hold: true,
            recalled: false,
            ..facts(&rules)
        };
        assert_eq!(check(&held), Err(RenewalRefusal::OnHold));
        assert_eq!(
            can_renew(&held, &RenewalSettings::default(), true),
            Err(RenewalRefusal::OnHold)
        );
        // The count comes before the hold, as in Koha.
        let used = RenewalFacts {
            renewals: 2,
            ..held
        };
        assert!(matches!(
            check(&used),
            Err(RenewalRefusal::TooMany { renewals: 2, .. })
        ));
    }

    #[test]
    fn the_rule_says_how_many_renewals_are_allowed() {
        assert_eq!(renewals_allowed(&[], &AT), 0);
        assert_eq!(
            renewals_allowed(&[rule(RuleKind::Renewalsallowed, "3")], &AT),
            3
        );
    }

    #[test]
    fn a_book_a_partner_wants_back_is_renewed_only_when_that_gains_a_day() {
        let rules = [rule(RuleKind::Renewalsallowed, "3")];
        let wanted = |by: Zoned| {
            let mut facts = facts(&rules);
            facts.wanted_back = Some(by);
            facts
        };
        let settings = RenewalSettings::default();
        assert_eq!(can_renew(&wanted(on(27, 23)), &settings, false), Ok(()));
        for by in [on(26, 23), on(25, 23)] {
            let refused = Err(RenewalRefusal::WantedBack { by: by.clone() });
            // Nobody at the desk passes it either.
            for over in [false, true] {
                assert_eq!(can_renew(&wanted(by.clone()), &settings, over), refused);
            }
        }
    }
}
