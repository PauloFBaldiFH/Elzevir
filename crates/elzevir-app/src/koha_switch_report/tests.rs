// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::circulation_rules::AbsentModule;

use super::*;
use crate::koha_prefs::{KohaPreference, PrefsDump, prefs_config};

fn dump(preferences: &[(&str, &str)]) -> PrefsDump {
    PrefsDump {
        preferences: preferences
            .iter()
            .map(|(name, value)| KohaPreference {
                name: (*name).to_owned(),
                value: (*value).to_owned(),
            })
            .collect(),
        ..PrefsDump::default()
    }
}

/// Fictional preferences, one for each reason of the three lists, and one at default.
const PREFERENCES: [(&str, &str); 15] = [
    ("ExpireReservesMaxPickUpDelay", "1"),
    ("PatronAnonymizeDelay", "three years"),
    ("LocalPreference", "x"),
    ("SMSSendPassword", "fictional"),
    ("virtualshelves", "0"),
    ("OPACUserJS", "void 0;"),
    ("UsageStats", "1"),
    ("PreservationModule", "1"),
    ("ArticleRequests", "1"),
    ("useDaysMode", "Days"),
    ("finesCalendar", "ignoreCalendar"),
    ("dateformat", "iso"),
    ("MARCOrgCode", "XX-Fic"),
    ("maxoutstanding", "5"),
    ("WebBasedSelfCheck", "1"),
];

fn fate(lines: &[PreferenceLine], name: &str) -> PreferenceFate {
    let found: Vec<&PreferenceLine> = lines.iter().filter(|line| line.name == name).collect();
    assert_eq!(
        found.len(),
        1,
        "{name} must be in exactly one list: {lines:?}"
    );
    found.first().unwrap().fate.clone()
}

#[test]
fn every_preference_off_its_default_is_in_exactly_one_list_with_its_reason() {
    let report = prefs_config(&dump(&PREFERENCES)).report;
    let lines = &report.lines;
    assert_eq!(
        fate(lines, "ExpireReservesMaxPickUpDelay"),
        PreferenceFate::Choice("circulation.holds.expire_waiting_holds".to_owned())
    );
    // A value the field does not take is not brought, with the field named.
    assert_eq!(
        fate(lines, "PatronAnonymizeDelay"),
        PreferenceFate::FieldRefuses("[privacy] anonymize_expired_days".to_owned())
    );
    assert_eq!(fate(lines, "LocalPreference"), PreferenceFate::NotInVersion);
    assert_eq!(fate(lines, "SMSSendPassword"), PreferenceFate::Secret);
    assert_eq!(fate(lines, "virtualshelves"), PreferenceFate::Fixed);
    assert_eq!(fate(lines, "OPACUserJS"), PreferenceFate::Interface);
    assert_eq!(fate(lines, "UsageStats"), PreferenceFate::Platform);
    assert_eq!(
        fate(lines, "PreservationModule"),
        PreferenceFate::LaterModule
    );
    // A choice a roadmap card creates, and a field still to be written.
    assert_eq!(fate(lines, "ArticleRequests"), PreferenceFate::NoFieldYet);
    assert_eq!(fate(lines, "useDaysMode"), PreferenceFate::BecomesRule);
    // A policy choice since W1-8d: the switch saves it under Administration.
    assert!(matches!(
        fate(lines, "finesCalendar"),
        PreferenceFate::Choice(_)
    ));
    assert_eq!(fate(lines, "dateformat"), PreferenceFate::Interface);
    assert_eq!(fate(lines, "WebBasedSelfCheck"), PreferenceFate::AddStation);
    // A policy choice since W4-18, which the authorities also read.
    assert!(matches!(
        fate(lines, "MARCOrgCode"),
        PreferenceFate::Choice(_)
    ));
    // At Koha's default: counted, in no list.
    assert!(lines.iter().all(|line| line.name != "maxoutstanding"));
    assert_eq!(report.at_default, 1);
    assert_eq!(lines.len() + report.at_default, PREFERENCES.len());
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);

    let mut switch = SwitchReport {
        preferences: report.lines,
        ..SwitchReport::default()
    };
    switch.read_by_the_switch(&KohaHiding::default(), &KohaPlan::default());
    assert!(matches!(
        fate(&switch.preferences, "MARCOrgCode"),
        PreferenceFate::Choice(_)
    ));
    assert_eq!(
        fate(&switch.preferences, "useDaysMode"),
        PreferenceFate::Step(SwitchStep::GeneralRule)
    );
    assert_eq!(
        fate(&switch.preferences, "dateformat"),
        PreferenceFate::Step(SwitchStep::Languages)
    );
    assert_eq!(switch.counts(), [5, 2, 7]);
}

#[test]
fn a_form_koha_does_not_offer_is_refused_also_by_the_switch() {
    let report = prefs_config(&dump(&[("dateformat", "ymd"), ("OPACLanguages", "fr-FR")])).report;
    let mut switch = SwitchReport {
        preferences: report.lines,
        ..SwitchReport::default()
    };
    switch.read_by_the_switch(&KohaHiding::default(), &KohaPlan::default());
    for (name, field) in [
        ("dateformat", "date_form"),
        ("OPACLanguages", "opac_languages"),
    ] {
        assert_eq!(
            fate(&switch.preferences, name),
            PreferenceFate::FieldRefuses(field.to_owned())
        );
    }
}

fn rule(id: u64, name: &str, value: &str) -> KohaRule {
    KohaRule {
        id,
        branch: None,
        category: Some("FIC".to_owned()),
        item_type: None,
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

#[test]
fn each_rule_goes_by_its_declared_effect_or_the_reason_it_was_left_out() {
    let plan = KohaPlan {
        rules: vec![
            rule(1, "maxissueqty", "5"),
            rule(2, "note", "Fictional note"),
            rule(3, "rentaldiscount", "10"),
            rule(4, "unseen_renewals_allowed", "2"),
            rule(6, "maxissueqty", "3"),
        ],
        rules_left: vec![(5, RuleLeftover::Incomplete)],
        fines_off: vec![rule(7, "fine", "0.50")],
        // Not a rule of Koha: its preference says what became of it.
        rules_of_preferences: vec![rule(0, "daysmode", "Days")],
        ..KohaPlan::default()
    };
    let mut report = SwitchReport::default();
    report.add_rules(&plan, &[(6, RuleLeftover::UnknownCategory)]);
    let fates: Vec<(u64, RuleFate)> = report
        .rules
        .iter()
        .map(|line| (line.id, line.fate))
        .collect();
    assert_eq!(
        fates,
        [
            (1, RuleFate::Decides),
            (2, RuleFate::Note),
            (3, RuleFate::Decides),
            (4, RuleFate::Hidden(AbsentModule::UnseenRenewals)),
            (5, RuleFate::Left(RuleLeftover::Incomplete)),
            (6, RuleFate::Left(RuleLeftover::UnknownCategory)),
            (7, RuleFate::Left(RuleLeftover::FinesOff)),
        ]
    );
    // The hidden kind keeps its value in the report.
    assert_eq!(
        report.rules.get(3).unwrap().rule.as_ref().unwrap().value,
        "2"
    );
    assert!(report.rules.get(4).unwrap().rule.is_none());
    assert_eq!(report.counts(), [3, 1, 3]);
    let stored: Vec<u64> = report
        .lines(Outcome::StoredWithoutEffect)
        .map(|line| match line {
            ReportLine::Rule(rule) => rule.id,
            ReportLine::Preference(_) => 0,
        })
        .collect();
    assert_eq!(stored, [4]);
}

/// Item 11a: a suspension Koha gives to loans by the hour has no effect here (DEV-0058).
#[test]
fn a_suspension_of_loans_by_the_hour_is_told() {
    let of = |id, name: &str, value: &str, item_type: Option<&str>| KohaRule {
        category: None,
        item_type: item_type.map(str::to_owned),
        ..rule(id, name, value)
    };
    let plan = KohaPlan {
        rules: vec![
            of(1, "finedays", "1", None),
            of(2, "lengthunit", "days", None),
            of(3, "lengthunit", "hours", Some("FICT-A")),
            of(4, "finedays", "2", Some("FICT-A")),
            of(5, "finedays", "3", Some("FICT-B")),
            of(6, "finedays", "0", Some("FICT-C")),
            of(7, "lengthunit", "hours", Some("FICT-C")),
            // Of a category that did not come, so its unit counts for nothing.
            of(8, "lengthunit", "hours", Some("FICT-B")),
            of(9, "lengthunit", "hours", Some("FICT-D")),
        ],
        ..KohaPlan::default()
    };
    let mut report = SwitchReport::default();
    report.add_rules(&plan, &[(8, RuleLeftover::UnknownCategory)]);
    let suspensions: Vec<(u64, RuleFate)> = report
        .rules
        .iter()
        .filter(|line| [1, 4, 5, 6].contains(&line.id))
        .map(|line| (line.id, line.fate))
        .collect();
    assert_eq!(
        suspensions,
        [
            (1, RuleFate::SuspendsByTheDay),
            (4, RuleFate::NeverSuspends),
            (5, RuleFate::Decides),
            (6, RuleFate::Decides),
        ]
    );
    assert_eq!(report.counts(), [7, 1, 1]);
}
