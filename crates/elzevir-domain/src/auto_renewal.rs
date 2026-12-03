// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the daily run renews a loan marked for automatic renewal
//! (docs/specs/circulation/automatic-renewal.md, items 5 to 8).

use elzevir_data::RuleKind;
use jiff::civil::Date;
use jiff::{Span, Zoned};

use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::renewal::{
    NoRenewalBeforePrecision, RenewalFacts, RenewalRefusal, RenewalSettings, limits,
    renewals_allowed, soonest,
};

/// Why the run does not renew a loan, with Koha's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoRenewalRefusal {
    /// An on-site loan (Koha: `onsite_checkout`).
    OnSite,
    /// Past `no_auto_renewal_after` or its hard limit (Koha: `auto_too_late`).
    TooLate,
    /// Before the soonest moment (Koha: `auto_too_soon`).
    TooSoon,
    /// No renewals left (Koha: `too_many`).
    TooMany,
    /// An overdue loan blocks it (Koha: `overdue`).
    Overdue,
    /// The balance is over the renewal limit (Koha: `too_much_owing`).
    TooMuchOwing,
    /// Someone else waits for the Item (Koha: `on_reserve`).
    OnHold,
}

impl AutoRenewalRefusal {
    /// Koha's name, which the loan stores.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::OnSite => "onsite_checkout",
            Self::TooLate => "auto_too_late",
            Self::TooSoon => "auto_too_soon",
            Self::TooMany => "too_many",
            Self::Overdue => "overdue",
            Self::TooMuchOwing => "too_much_owing",
            Self::OnHold => "on_reserve",
        }
    }
}

/// What the run does with one loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoRenewal {
    /// Renewed; `last` when no renewal is left after it (Koha: `auto_renew_final`).
    Renewed {
        /// The last renewal the rules allow.
        last: bool,
    },
    /// Not renewed.
    Refused(AutoRenewalRefusal),
}

/// The result a renewal that is the last stores on the loan.
pub const LAST_RENEWAL: &str = "auto_renew_final";

impl AutoRenewal {
    /// What the loan stores (Koha: `issues.auto_renew_error`): nothing for a renewal that is
    /// not the last.
    #[must_use]
    pub const fn stored(self) -> Option<&'static str> {
        match self {
            Self::Renewed { last: false } => None,
            Self::Renewed { last: true } => Some(LAST_RENEWAL),
            Self::Refused(refusal) => Some(refusal.code()),
        }
    }

    /// Whether the result changed from `previous`, the stored one: a renewal always does; a
    /// refusal does when its reason differs, except `too_many` after the last renewal.
    ///
    /// Koha: the `$updated` of `Koha::Checkout::attempt_auto_renew`.
    #[must_use]
    pub fn changed(self, previous: Option<&str>) -> bool {
        match self {
            Self::Renewed { .. } => true,
            Self::Refused(refusal) => match previous {
                None => true,
                Some(LAST_RENEWAL) if refusal == AutoRenewalRefusal::TooMany => false,
                Some(stored) => stored != refusal.code(),
            },
        }
    }
}

/// Whether a checkout under the rules at `at` marks the loan for automatic renewal: the
/// `auto_renew` in effect, true as Perl reads a string (neither empty nor `0`).
///
/// Koha: `C4::Circulation::AddIssue`.
#[must_use]
pub fn marks_loan(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    effective_rule(rules, RuleKind::AutoRenew, at)
        .is_some_and(|rule| !matches!(rule.value.as_str(), "" | "0"))
}

/// The automatic-renewal limits of the rules, read where the loan's rules are.
fn too_late(facts: &RenewalFacts<'_>, made: &Zoned) -> bool {
    let value = |kind| {
        effective_rule(facts.rules, kind, &facts.at)
            .map(|rule| rule.value.as_str())
            .filter(|value| !value.is_empty())
    };
    let hours = value(RuleKind::Lengthunit) == Some("hours");
    if let Some(after) = value(RuleKind::NoAutoRenewalAfter) {
        let after = i64::from(perl_whole(after));
        let span = if hours {
            Span::new().try_hours(after)
        } else {
            Span::new().try_days(after)
        };
        // A limit too large for a date is never reached.
        if let Some(latest) = span.ok().and_then(|span| made.checked_add(span).ok())
            && facts.now >= latest
        {
            return true;
        }
    }
    value(RuleKind::NoAutoRenewalAfterHardLimit)
        .and_then(|day| day.get(..10)?.parse::<Date>().ok())
        .and_then(|day| day.to_zoned(facts.now.time_zone().clone()).ok())
        .is_some_and(|limit| facts.now >= limit)
}

/// The soonest moment of an automatic renewal: by `noautorenewalbefore`, or the due date.
fn soonest_automatic(facts: &RenewalFacts<'_>, settings: RenewalSettings) -> Option<Zoned> {
    let before = effective_rule(facts.rules, RuleKind::Noautorenewalbefore, &facts.at)
        .map(|rule| rule.value.as_str());
    if let Some(soonest) = soonest(facts, settings, before) {
        return Some(soonest);
    }
    let days = effective_rule(facts.rules, RuleKind::Lengthunit, &facts.at)
        .is_none_or(|rule| rule.value != "hours");
    if settings.precision == NoRenewalBeforePrecision::Date && days {
        return facts.due.start_of_day().ok();
    }
    Some(facts.due.clone())
}

/// What the run does with the loan in `facts`, made at `made`.
///
/// Koha: `C4::Circulation::CanBookBeRenewed` with `$cron`, `_CanBookBeAutoRenewed` and
/// `GetSoonestRenewDate` with `$is_auto`, with `FineNoRenewalsBlockAutoRenew` off and
/// `BlockExpiredPatronOpacActions` empty.
#[must_use]
pub fn auto_renewal(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
    made: &Zoned,
) -> AutoRenewal {
    use AutoRenewalRefusal as Why;
    if facts.on_site {
        return AutoRenewal::Refused(Why::OnSite);
    }
    if too_late(facts, made) {
        return AutoRenewal::Refused(Why::TooLate);
    }
    if soonest_automatic(facts, *settings).is_some_and(|soonest| soonest > facts.now) {
        return AutoRenewal::Refused(Why::TooSoon);
    }
    if let Err(refusal) = limits(facts, settings) {
        return AutoRenewal::Refused(match refusal {
            RenewalRefusal::Overdue => Why::Overdue,
            RenewalRefusal::TooMuchOwing { .. } => Why::TooMuchOwing,
            _ => Why::TooMany,
        });
    }
    if facts.on_hold {
        return AutoRenewal::Refused(Why::OnHold);
    }
    let allowed = renewals_allowed(facts.rules, &facts.at);
    AutoRenewal::Renewed {
        last: allowed == u64::from(facts.renewals) + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{BranchId, Money, PolicyId};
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

    /// A loan made on the 1st, due on the 15th at 23:59, at the run on `now`.
    fn decide(
        rules: &[CirculationRule],
        now: Zoned,
        change: impl Fn(&mut RenewalFacts<'_>),
    ) -> AutoRenewal {
        let mut facts = RenewalFacts {
            rules,
            at: AT,
            due: jiff::civil::date(2026, 11, 15)
                .at(23, 59, 0, 0)
                .in_tz("America/Sao_Paulo")
                .unwrap(),
            renewals: 0,
            on_site: false,
            other_overdue: false,
            balance: Money(0),
            on_hold: false,
            now,
        };
        change(&mut facts);
        auto_renewal(&facts, &RenewalSettings::default(), &on(1, 10))
    }

    fn base() -> Vec<CirculationRule> {
        vec![rule(RuleKind::Renewalsallowed, "3")]
    }

    #[test]
    fn the_rule_marks_the_loan_as_perl_reads_it() {
        assert!(!marks_loan(&[], &AT));
        assert!(!marks_loan(&[rule(RuleKind::AutoRenew, "0")], &AT));
        assert!(!marks_loan(&[rule(RuleKind::AutoRenew, "")], &AT));
        assert!(marks_loan(&[rule(RuleKind::AutoRenew, "1")], &AT));
    }

    #[test]
    fn without_a_rule_before_it_waits_for_the_due_date() {
        let rules = base();
        assert_eq!(
            decide(&rules, on(15, 12), |_| {}),
            AutoRenewal::Refused(AutoRenewalRefusal::TooSoon)
        );
        assert_eq!(
            decide(&rules, on(16, 1), |_| {}),
            AutoRenewal::Renewed { last: false }
        );
    }

    #[test]
    fn noautorenewalbefore_opens_it_days_before() {
        let mut rules = base();
        rules.push(rule(RuleKind::Noautorenewalbefore, "3"));
        assert_eq!(
            decide(&rules, on(12, 23), |_| {}),
            AutoRenewal::Refused(AutoRenewalRefusal::TooSoon)
        );
        assert_eq!(
            decide(&rules, on(13, 1), |_| {}),
            AutoRenewal::Renewed { last: false }
        );
    }

    #[test]
    fn too_late_comes_before_any_other_reason() {
        let mut rules = base();
        rules.push(rule(RuleKind::NoAutoRenewalAfter, "14"));
        let late = decide(&rules, on(15, 10), |facts| facts.on_hold = true);
        assert_eq!(late, AutoRenewal::Refused(AutoRenewalRefusal::TooLate));
        let mut rules = base();
        rules.push(rule(RuleKind::NoAutoRenewalAfterHardLimit, "2026-11-16"));
        assert_eq!(
            decide(&rules, on(16, 1), |_| {}),
            AutoRenewal::Refused(AutoRenewalRefusal::TooLate)
        );
        // A day before the hard limit, it renews.
        rules.push(rule(RuleKind::Noautorenewalbefore, "3"));
        assert_eq!(
            decide(&rules, on(15, 22), |_| {}),
            AutoRenewal::Renewed { last: false }
        );
    }

    #[test]
    fn the_desk_limits_and_the_hold_refuse_in_koha_order() {
        let rules = base();
        let after = on(16, 1);
        assert_eq!(
            decide(&rules, after.clone(), |facts| facts.renewals = 3),
            AutoRenewal::Refused(AutoRenewalRefusal::TooMany)
        );
        assert_eq!(
            decide(&rules, after.clone(), |facts| {
                facts.balance = Money(10_001);
                facts.on_hold = true;
            }),
            AutoRenewal::Refused(AutoRenewalRefusal::TooMuchOwing)
        );
        assert_eq!(
            decide(&rules, after.clone(), |facts| facts.on_hold = true),
            AutoRenewal::Refused(AutoRenewalRefusal::OnHold)
        );
        assert_eq!(
            decide(&rules, after, |facts| facts.on_site = true),
            AutoRenewal::Refused(AutoRenewalRefusal::OnSite)
        );
    }

    #[test]
    fn the_last_renewal_is_marked_and_too_many_after_it_is_no_change() {
        let rules = base();
        let last = decide(&rules, on(16, 1), |facts| facts.renewals = 2);
        assert_eq!(last, AutoRenewal::Renewed { last: true });
        assert_eq!(last.stored(), Some(LAST_RENEWAL));
        let next = AutoRenewal::Refused(AutoRenewalRefusal::TooMany);
        assert!(!next.changed(Some(LAST_RENEWAL)));
        assert!(next.changed(None));
        assert!(!next.changed(Some("too_many")));
        assert!(next.changed(Some("on_reserve")));
        assert!(AutoRenewal::Renewed { last: false }.changed(Some("on_reserve")));
        assert_eq!(AutoRenewal::Renewed { last: false }.stored(), None);
    }
}
