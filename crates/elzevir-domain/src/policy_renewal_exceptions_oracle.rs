// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal rows of the block matrix against Koha's own code, recorded by
//! `tools/koha-parity/renewal_overrides.pl` (docs/specs/circulation/desk-exceptions.md,
//! item 47): each reason against a renewal, and six pairs of them, asked plainly, with
//! Koha's override of the limits and with its override of the debt.

use super::*;
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::renewal::{RenewalFacts, RenewalRefusal, can_renew, can_renew_by_exception};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-renewal-overrides-oracle.tsv");

/// Where the exception of the debt row alone answers other than Koha's override of the
/// debt. An overdue loan always passes through an exception (item 17), and what stands
/// behind the debt is told instead of being renewed past in silence (DEV-0051).
const DIFFERS: [(&str, &str); 4] = [
    ("overdue", "renews"),
    ("debt+hold", "on_reserve"),
    ("debt+early", "too_soon"),
    ("overdue+debt", "renews"),
];

fn answer(decided: Result<(), RenewalRefusal>) -> &'static str {
    match decided {
        Ok(()) => "renews",
        Err(RenewalRefusal::TooMany { .. }) => "too_many",
        Err(RenewalRefusal::TooSoon { .. }) => "too_soon",
        Err(RenewalRefusal::Restricted { .. }) => "restriction",
        Err(RenewalRefusal::Overdue { .. }) => "overdue",
        Err(RenewalRefusal::TooMuchOwing { .. }) => "too_much_owing",
        Err(RenewalRefusal::OnHold) => "on_reserve",
        Err(other) => panic!("{other:?}"),
    }
}

fn rules(case: &str) -> Vec<CirculationRule> {
    let rule = |kind, value: &str| CirculationRule {
        kind,
        scope: RuleScopeKey::default(),
        value: value.to_owned(),
    };
    let allowed = if case.contains("count") { "0" } else { "5" };
    let mut rules = vec![rule(elzevir_data::RuleKind::Renewalsallowed, allowed)];
    if case.contains("early") {
        rules.push(rule(elzevir_data::RuleKind::Norenewalbefore, "2"));
    }
    rules
}

fn facts<'a>(case: &str, rules: &'a [CirculationRule]) -> RenewalFacts<'a> {
    let now = jiff::civil::date(2026, 12, 27)
        .at(10, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let due = if case.contains("overdue") { -3 } else { 10 };
    RenewalFacts {
        expired: false,
        automatic: None,
        rules,
        at: RuleScopeKey::default(),
        due: now.checked_add(jiff::Span::new().days(due)).unwrap(),
        renewals: 0,
        on_site: false,
        restricted: case.contains("restricted"),
        other_overdue: false,
        balance: Money(if case.contains("debt") { 5_000 } else { 0 }),
        on_hold: case.contains("hold"),
        recalled: false,
        left_out: None,
        wanted_back: None,
        now,
    }
}

/// The settings of the recording, with the three rows as given: limit, debt, hold.
fn settings(rows: (bool, bool, bool)) -> RenewalSettings {
    settings_in(rows, false)
}

/// The same, with the choice of passing the other reasons in silence (`as_koha`).
fn settings_in((limit, debt, hold): (bool, bool, bool), as_koha: bool) -> RenewalSettings {
    let row = CirculationRow {
        overdues_block_renewing: Some(OverduesBlockRenewing::Block),
        restriction_blocks_renewing: Some(true),
        allow_renewal_limit_override: Some(limit),
        allow_renewal_debt_override: Some(debt),
        allow_renewal_on_hold_override: Some(hold),
        renewal_exception_passes_rest: Some(as_koha),
        ..CirculationRow::EMPTY
    };
    RenewalSettings {
        fine_limit: Resolved::koha_default(Some(Money(500))),
        ..CirculationPolicy::resolve(&CirculationFile::default(), &row).renewal()
    }
}

/// Koha: `C4::Circulation::CanBookBeRenewed` and the override of `circ/renew.pl`.
#[test]
fn a_renewal_passes_what_koha_passes_and_tells_what_koha_hides() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    // Thirteen cases, each asked in four ways.
    assert_eq!(lines.len(), 52);
    for fields in lines {
        let [case, asked, koha] = fields[..] else {
            panic!("{fields:?}");
        };
        let rules = rules(case);
        let facts = facts(case, &rules);
        let own = match asked {
            // Without the preference, Koha's override of the debt changes nothing.
            "plain" | "debt not allowed" => {
                can_renew(&facts, &settings((false, false, false)), false)
            }
            "limit" => can_renew(&facts, &settings((false, false, false)), true),
            "debt" => can_renew_by_exception(&facts, &settings((false, true, false))),
            other => panic!("{other}"),
        };
        let expected = DIFFERS
            .iter()
            .find(|(differs, _)| asked == "debt" && *differs == case)
            .map_or(koha, |(_, own)| own);
        assert_eq!(answer(own), expected, "{fields:?}");
        // The library that chose Koha's way gets Koha's answer to the debt, and only an
        // overdue loan, which always passes an exception, differs.
        if asked == "debt" && !case.contains("overdue") {
            let as_koha = settings_in((false, true, false), true);
            assert_eq!(
                answer(can_renew_by_exception(&facts, &as_koha)),
                koha,
                "{fields:?}"
            );
        }
    }
}

/// Koha's way, chosen by the library, for the limits: `override_limit` passes everything
/// but a hold, whichever rows are open, once the first reason is an open row.
#[test]
fn a_library_that_chose_kohas_way_renews_past_the_rest_in_silence() {
    let decided = |case: &str, rows| {
        let rules = rules(case);
        let settings = settings_in(rows, true);
        answer(can_renew_by_exception(&facts(case, &rules), &settings))
    };
    for fields in ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
    {
        let [case, "limit", koha] = fields[..] else {
            continue;
        };
        // The page offers the override of the limits when a limit is the first reason.
        if !case.starts_with("debt") && !case.starts_with("hold") {
            let own = decided(case, (true, false, false));
            assert_eq!(own, koha, "{fields:?}");
        }
    }
    assert_eq!(decided("count+hold", (true, false, true)), "renews");
    assert_eq!(decided("early+hold", (false, false, true)), "renews");
    // A first reason that is not open still refuses.
    assert_eq!(decided("count+debt", (false, true, true)), "too_many");
    assert_eq!(decided("debt+hold", (true, false, true)), "too_much_owing");
}

/// One exception goes past every row the library opened, and each row it did not open
/// still refuses, whatever else the exception passes.
#[test]
fn an_exception_passes_only_the_rows_the_library_opened() {
    let decided = |case: &str, rows| {
        let rules = rules(case);
        answer(can_renew_by_exception(
            &facts(case, &rules),
            &settings(rows),
        ))
    };
    for (case, closed) in [
        ("count", "too_many"),
        ("early", "too_soon"),
        ("restricted", "restriction"),
    ] {
        assert_eq!(decided(case, (true, false, false)), "renews");
        assert_eq!(decided(case, (false, true, true)), closed);
    }
    assert_eq!(decided("hold", (false, false, true)), "renews");
    assert_eq!(decided("hold", (true, true, false)), "on_reserve");
    assert_eq!(decided("debt", (true, false, true)), "too_much_owing");
    assert_eq!(decided("count+debt+hold", (true, true, true)), "renews");
    assert_eq!(
        decided("count+debt+hold", (true, true, false)),
        "on_reserve"
    );
    assert_eq!(
        decided("count+debt", (true, false, false)),
        "too_much_owing"
    );
    // Koha's hold override says nothing of a renewal asked too early; this one does.
    assert_eq!(decided("early+hold", (false, false, true)), "too_soon");
    // An overdue loan passes with no row open (item 17).
    assert_eq!(decided("overdue", (false, false, false)), "renews");
}

/// No row opens an on-site loan, an Item the library leaves out or a partner's book.
#[test]
fn an_exception_never_passes_what_no_row_opens() {
    let rules = rules("none");
    let all = settings((true, true, true));
    let mut on_site = facts("none", &rules);
    on_site.on_site = true;
    assert_eq!(
        can_renew_by_exception(&on_site, &all),
        Err(RenewalRefusal::OnSite)
    );
    let mut left_out = facts("none", &rules);
    left_out.left_out = Some(crate::no_renewal::NoRenewal::Collection(None));
    assert!(matches!(
        can_renew_by_exception(&left_out, &all),
        Err(RenewalRefusal::LeftOut { .. })
    ));
    let mut wanted = facts("none", &rules);
    wanted.wanted_back = Some(wanted.due.clone());
    assert!(matches!(
        can_renew_by_exception(&wanted, &all),
        Err(RenewalRefusal::WantedBack { .. })
    ));
}
