// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the daily run renews a loan marked for automatic renewal
//! (docs/specs/circulation/automatic-renewal.md, items 5 to 8).

use std::collections::HashMap;
use std::hash::BuildHasher;

use elzevir_data::RuleKind;
use jiff::civil::Date;
use jiff::{Span, Zoned};

use crate::catalog::{ItemId, Money};
use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::due_notice::DueNotice;
use crate::patron::PatronId;
use crate::renewal::{
    RenewalFacts, RenewalRefusal, RenewalSettings, limits, renewals_allowed, soonest,
};

/// Why the run does not renew a loan, with Koha's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoRenewalRefusal {
    /// An on-site loan (Koha: `onsite_checkout`).
    OnSite,
    /// The library does not renew loans of Items like this one (Koha:
    /// `item_denied_renewal`).
    LeftOut,
    /// The partner library the Item is of wants it back. Koha renews it.
    WantedBack,
    /// Renewing gives no later due date (renewal.md, item 5a). Koha renews it, every night.
    NoMoreTime,
    /// The patron's enrolment ended, and the library renews nothing for such a patron
    /// (Koha: `auto_account_expired`).
    Expired,
    /// Past `no_auto_renewal_after` or its hard limit (Koha: `auto_too_late`).
    TooLate,
    /// The balance is over the renewal limit, looked at before anything else where the
    /// library chose it (Koha: `auto_too_much_owing`).
    DebtFirst,
    /// Before the soonest moment (Koha: `auto_too_soon`).
    TooSoon,
    /// No renewals left (Koha: `too_many`).
    TooMany,
    /// The patron is suspended or restricted (Koha: `restriction`).
    Restricted,
    /// An overdue loan blocks it (Koha: `overdue`).
    Overdue,
    /// The balance is over the renewal limit (Koha: `too_much_owing`).
    TooMuchOwing,
    /// Somebody asked for this loan to be returned sooner (Koha: `recalled`).
    Recalled,
    /// Somebody booked the Item for days the renewed loan would reach (Koha: `booked`).
    Booked,
    /// Someone else waits for the Item (Koha: `on_reserve`).
    OnHold,
}

impl AutoRenewalRefusal {
    /// Every refusal.
    pub const ALL: [Self; 15] = [
        Self::OnSite,
        Self::LeftOut,
        Self::WantedBack,
        Self::NoMoreTime,
        Self::Expired,
        Self::TooLate,
        Self::DebtFirst,
        Self::TooSoon,
        Self::TooMany,
        Self::Restricted,
        Self::Overdue,
        Self::TooMuchOwing,
        Self::Recalled,
        Self::Booked,
        Self::OnHold,
    ];

    /// Koha's name, which the loan stores.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::OnSite => "onsite_checkout",
            Self::LeftOut => "item_denied_renewal",
            Self::WantedBack => "partner_wants_back",
            Self::NoMoreTime => "no_later_due_date",
            Self::Expired => "auto_account_expired",
            Self::TooLate => "auto_too_late",
            Self::TooSoon => "auto_too_soon",
            Self::TooMany => "too_many",
            Self::Restricted => "restriction",
            Self::Overdue => "overdue",
            Self::DebtFirst => "auto_too_much_owing",
            Self::TooMuchOwing => "too_much_owing",
            Self::Recalled => "recalled",
            Self::Booked => "booked",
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

/// Koha's name of a renewal that is not the last, which a notice lists.
const RENEWAL: &str = "auto_renew";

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

    /// Koha's name of the result, which a notice lists: `auto_renew` for a renewal that is
    /// not the last.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Renewed { last: false } => RENEWAL,
            Self::Renewed { last: true } => LAST_RENEWAL,
            Self::Refused(refusal) => refusal.code(),
        }
    }

    /// The result with Koha's name `code`, if any.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            RENEWAL => Some(Self::Renewed { last: false }),
            LAST_RENEWAL => Some(Self::Renewed { last: true }),
            _ => AutoRenewalRefusal::ALL
                .into_iter()
                .find(|refusal| refusal.code() == code)
                .map(Self::Refused),
        }
    }

    /// Whether the result, changed, gives a notice of its own: a renewal, or a refusal
    /// Koha's cron names; `too_much_owing`, `onsite_checkout` and `auto_too_soon` give none.
    const fn notified_alone(self) -> bool {
        matches!(
            self,
            Self::Renewed { .. }
                | Self::Refused(
                    AutoRenewalRefusal::TooMany
                        | AutoRenewalRefusal::OnHold
                        | AutoRenewalRefusal::Recalled
                        | AutoRenewalRefusal::Booked
                        | AutoRenewalRefusal::LeftOut
                        | AutoRenewalRefusal::WantedBack
                        | AutoRenewalRefusal::NoMoreTime
                        | AutoRenewalRefusal::Restricted
                        | AutoRenewalRefusal::Overdue
                        | AutoRenewalRefusal::TooLate
                        | AutoRenewalRefusal::Expired
                        | AutoRenewalRefusal::DebtFirst
                )
        )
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
///
/// The rule that ended the automatic renewal of the loan made at `made`, if one did.
fn too_late<'a>(facts: &RenewalFacts<'a>, made: &Zoned) -> Option<&'a CirculationRule> {
    let rule =
        |kind| effective_rule(facts.rules, kind, &facts.at).filter(|rule| !rule.value.is_empty());
    let hours = rule(RuleKind::Lengthunit).is_some_and(|rule| rule.value == "hours");
    if let Some(ended) = rule(RuleKind::NoAutoRenewalAfter) {
        let after = i64::from(perl_whole(&ended.value));
        let span = if hours {
            Span::new().try_hours(after)
        } else {
            Span::new().try_days(after)
        };
        // A limit too large for a date is never reached.
        if let Some(latest) = span.ok().and_then(|span| made.checked_add(span).ok())
            && facts.now >= latest
        {
            return Some(ended);
        }
    }
    rule(RuleKind::NoAutoRenewalAfterHardLimit).filter(|ended| {
        ended
            .value
            .get(..10)
            .and_then(|day| day.parse::<Date>().ok())
            .and_then(|day| day.to_zoned(facts.now.time_zone().clone()).ok())
            .is_some_and(|limit| facts.now >= limit)
    })
}

/// What stops a loan that renews itself, made at `made`, whoever renews it: the ended
/// enrolment, the rule that ends automatic renewals and the debt looked at first. With
/// `FineNoRenewalsBlockAutoRenew` on and no limit, any debt refuses, as Perl compares it
/// with an empty string. [`RenewalRefusal::AutomaticExpired`],
/// [`RenewalRefusal::AutomaticTooLate`] and [`RenewalRefusal::AutomaticDebt`], in Koha's
/// order.
///
/// Koha: `C4::Circulation::_CanBookBeAutoRenewed`.
pub(crate) fn automatic_ends(
    facts: &RenewalFacts<'_>,
    settings: &RenewalSettings,
    made: &Zoned,
) -> [Option<RenewalRefusal>; 3] {
    let expired = facts.expired && settings.expired_stops_automatic.value;
    let limit = settings
        .fine_limit
        .value
        .map_or(Money(0), |limit| Money(limit.0.max(0)));
    let owing = settings.debt_first_when_automatic.value && facts.balance > limit;
    [
        expired.then_some(RenewalRefusal::AutomaticExpired {
            origin: settings.expired_stops_automatic.source,
        }),
        too_late(facts, made).map(|rule| RenewalRefusal::AutomaticTooLate {
            rule: Box::new(rule.clone()),
        }),
        owing.then_some(RenewalRefusal::AutomaticDebt {
            owed: facts.balance,
            limit,
            origin: settings.debt_first_when_automatic.source,
        }),
    ]
}

/// The soonest moment of an automatic renewal: by `noautorenewalbefore`, or the day of the due
/// date, so that the run of that day renews before the loan is late (DEV-0092).
fn soonest_automatic(facts: &RenewalFacts<'_>, settings: RenewalSettings) -> Option<Zoned> {
    let before = effective_rule(facts.rules, RuleKind::Noautorenewalbefore, &facts.at)
        .map(|rule| rule.value.as_str());
    if let Some(soonest) = soonest(facts, settings, before) {
        return Some(soonest);
    }
    let days = effective_rule(facts.rules, RuleKind::Lengthunit, &facts.at)
        .is_none_or(|rule| rule.value != "hours");
    if days {
        return facts.due.start_of_day().ok();
    }
    Some(facts.due.clone())
}

/// What the run does with the loan in `facts`, made at `made`.
///
/// Koha: `C4::Circulation::CanBookBeRenewed` with `$cron`, `_CanBookBeAutoRenewed` and
/// `GetSoonestRenewDate` with `$is_auto`.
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
    if facts.left_out.is_some() {
        return AutoRenewal::Refused(Why::LeftOut);
    }
    if let Some(refusal) = automatic_ends(facts, settings, made)
        .into_iter()
        .flatten()
        .next()
    {
        return AutoRenewal::Refused(match refusal {
            RenewalRefusal::AutomaticExpired { .. } => Why::Expired,
            RenewalRefusal::AutomaticTooLate { .. } => Why::TooLate,
            _ => Why::DebtFirst,
        });
    }
    if soonest_automatic(facts, *settings).is_some_and(|soonest| soonest > facts.now) {
        return AutoRenewal::Refused(Why::TooSoon);
    }
    // Asked once it is time, for such a loan is due that day from the start.
    if facts
        .wanted_back
        .as_ref()
        .is_some_and(|by| *by <= facts.due)
    {
        return AutoRenewal::Refused(Why::WantedBack);
    }
    if let Some(refusal) = limits(facts, settings).into_iter().flatten().next() {
        return AutoRenewal::Refused(match refusal {
            RenewalRefusal::Restricted { .. } => Why::Restricted,
            RenewalRefusal::Overdue { .. } => Why::Overdue,
            RenewalRefusal::TooMuchOwing { .. } => Why::TooMuchOwing,
            _ => Why::TooMany,
        });
    }
    if facts.recalled {
        return AutoRenewal::Refused(Why::Recalled);
    }
    if facts.on_hold {
        return AutoRenewal::Refused(Why::OnHold);
    }
    let allowed = renewals_allowed(facts.rules, &facts.at);
    AutoRenewal::Renewed {
        last: allowed == u64::from(facts.renewals) + 1,
    }
}

/// One loan the run looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunResult {
    /// Whose loan.
    pub patron: PatronId,
    /// The Item lent.
    pub item: ItemId,
    /// What the run did.
    pub result: AutoRenewal,
    /// Whether the result changed from the one stored ([`AutoRenewal::changed`]).
    pub changed: bool,
}

/// One result notice the run queues, from the patron's home branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenewalNoticeOut {
    /// To whom.
    pub patron: PatronId,
    /// One notice for all the loans of the run.
    pub digest: bool,
    /// The Items with their results, in the order of the loans.
    pub items: Vec<(ItemId, AutoRenewal)>,
}

/// The result notices of a run, for the patrons who want them: without digest, one per
/// loan renewed or refused with a changed result the cron names; with digest, one per
/// patron with a change other than `auto_too_soon`, listing every loan but those too soon
/// (docs/specs/circulation/automatic-renewal.md, items 10 and 11).
///
/// Koha: `_ProcessRenewals` and `send_digests` of `misc/cronjobs/automatic_renewals.pl`,
/// with `AutoRenewalNotices` = `preferences`.
#[must_use]
pub fn renewal_notices<S: BuildHasher>(
    results: &[RunResult],
    wanted: &HashMap<PatronId, DueNotice, S>,
) -> Vec<RenewalNoticeOut> {
    let too_soon =
        |result: AutoRenewal| result == AutoRenewal::Refused(AutoRenewalRefusal::TooSoon);
    let mut notices: Vec<RenewalNoticeOut> = Vec::new();
    let mut digests: Vec<(RenewalNoticeOut, bool)> = Vec::new();
    for run in results {
        let Some(notice) = wanted.get(&run.patron) else {
            continue;
        };
        if !notice.digest {
            if run.changed && run.result.notified_alone() {
                notices.push(RenewalNoticeOut {
                    patron: run.patron,
                    digest: false,
                    items: vec![(run.item, run.result)],
                });
            }
            continue;
        }
        let at = digests
            .iter()
            .position(|(out, _)| out.patron == run.patron)
            .unwrap_or_else(|| {
                digests.push((
                    RenewalNoticeOut {
                        patron: run.patron,
                        digest: true,
                        items: Vec::new(),
                    },
                    false,
                ));
                digests.len() - 1
            });
        if let Some((out, updated)) = digests.get_mut(at)
            && !too_soon(run.result)
        {
            out.items.push((run.item, run.result));
            *updated |= run.changed;
        }
    }
    notices.extend(
        digests
            .into_iter()
            .filter(|(_, updated)| *updated)
            .map(|(out, _)| out),
    );
    notices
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
            expired: false,
            automatic: None,
            rules,
            at: AT,
            due: jiff::civil::date(2026, 11, 15)
                .at(23, 59, 0, 0)
                .in_tz("America/Sao_Paulo")
                .unwrap(),
            renewals: 0,
            on_site: false,
            restricted: false,
            other_overdue: false,
            balance: Money(0),
            on_hold: false,
            recalled: false,
            left_out: None,
            wanted_back: None,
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
    fn without_a_rule_before_it_waits_for_the_day_it_is_due() {
        let rules = base();
        assert_eq!(
            decide(&rules, on(14, 12), |_| {}),
            AutoRenewal::Refused(AutoRenewalRefusal::TooSoon)
        );
        assert_eq!(
            decide(&rules, on(15, 1), |_| {}),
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

    fn ran(patron: i64, item: i64, result: AutoRenewal, changed: bool) -> RunResult {
        RunResult {
            patron: PatronId(patron),
            item: ItemId(item),
            result,
            changed,
        }
    }

    const RENEWED: AutoRenewal = AutoRenewal::Renewed { last: false };
    const fn refused(why: AutoRenewalRefusal) -> AutoRenewal {
        AutoRenewal::Refused(why)
    }

    #[test]
    fn codes_go_both_ways() {
        for result in [RENEWED, AutoRenewal::Renewed { last: true }]
            .into_iter()
            .chain(AutoRenewalRefusal::ALL.map(AutoRenewal::Refused))
        {
            assert_eq!(AutoRenewal::from_code(result.code()), Some(result));
        }
        assert_eq!(AutoRenewal::from_code("too_unseen"), None);
    }

    #[test]
    fn one_notice_per_loan_for_a_renewal_or_a_changed_refusal_the_cron_names() {
        use AutoRenewalRefusal as Why;
        let wanted = HashMap::from([(PatronId(1), DueNotice::email(false))]);
        let results = [
            ran(1, 1, RENEWED, true),
            ran(1, 2, refused(Why::OnHold), true),
            ran(1, 3, refused(Why::OnHold), false),
            ran(1, 4, refused(Why::TooMuchOwing), true),
            ran(1, 5, refused(Why::TooSoon), true),
            ran(1, 6, refused(Why::OnSite), true),
            ran(2, 7, RENEWED, true),
        ];
        let out = renewal_notices(&results, &wanted);
        assert_eq!(
            out.iter()
                .map(|notice| notice.items.clone())
                .collect::<Vec<_>>(),
            [
                vec![(ItemId(1), RENEWED)],
                vec![(ItemId(2), refused(Why::OnHold))]
            ]
        );
        assert!(out.iter().all(|notice| !notice.digest));
    }

    #[test]
    fn a_digest_lists_every_loan_but_those_too_soon_when_one_changed() {
        use AutoRenewalRefusal as Why;
        let wanted = HashMap::from([
            (PatronId(1), DueNotice::email(true)),
            (PatronId(2), DueNotice::email(true)),
            (PatronId(3), DueNotice::email(true)),
        ]);
        let results = [
            ran(1, 1, RENEWED, true),
            ran(1, 2, refused(Why::TooSoon), true),
            ran(1, 3, refused(Why::OnHold), false),
            ran(2, 4, refused(Why::TooSoon), true),
            ran(2, 5, refused(Why::OnHold), false),
            ran(3, 6, refused(Why::TooMuchOwing), true),
        ];
        let out = renewal_notices(&results, &wanted);
        assert_eq!(
            out,
            [
                RenewalNoticeOut {
                    patron: PatronId(1),
                    digest: true,
                    items: vec![(ItemId(1), RENEWED), (ItemId(3), refused(Why::OnHold))],
                },
                RenewalNoticeOut {
                    patron: PatronId(3),
                    digest: true,
                    items: vec![(ItemId(6), refused(Why::TooMuchOwing))],
                },
            ]
        );
    }
}
