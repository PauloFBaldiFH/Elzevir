// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;

use super::*;
use crate::koha_left_behind::Topic;
use crate::koha_migration::RuleLeftover;
use crate::koha_switch_report::RuleFate;
use crate::koha_switch_report::notices::SwitchNotice;

const COPY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

fn preference(name: &str, fate: PreferenceFate) -> PreferenceLine {
    PreferenceLine {
        name: name.to_owned(),
        fate,
    }
}

const fn rule(id: u64, fate: RuleFate) -> RuleLine {
    RuleLine {
        id,
        rule: None,
        fate,
    }
}

fn preview() -> SwitchPreview {
    SwitchPreview {
        dump: DumpId::from_hex(COPY).unwrap(),
        lists: SwitchReport {
            preferences: vec![
                preference("Applied", PreferenceFate::Field("field".to_owned())),
                preference("Fixed", PreferenceFate::Fixed),
                preference("Kept", PreferenceFate::NoFieldYet),
                preference("Unknown", PreferenceFate::NotInVersion),
                // Written by Koha's installer, in every library.
                preference("Version", PreferenceFate::NotInVersion),
                preference("marcflavour", PreferenceFate::NotInVersion),
            ],
            rules: vec![
                rule(1, RuleFate::Decides),
                rule(2, RuleFate::Left(RuleLeftover::UnknownKind)),
            ],
            start: SwitchStart::default(),
            notices: vec![SwitchNotice::LongOverdueOff {
                days: 180,
                loans: 3,
            }],
        },
        overdue_left: vec![(7, OverdueLeftover::Days)],
        left_behind: LeftBehind {
            lines: vec![LeftLine::Counted {
                topic: Topic::OfflineOperations,
                count: 2,
            }],
        },
    }
}

#[test]
fn every_line_without_its_whole_effect_is_in_one_group() {
    let preview = preview();
    let counts: Vec<(PreviewGroup, usize)> = PreviewGroup::ALL
        .into_iter()
        .map(|group| (group, preview.lines(group).len()))
        .filter(|(_, count)| *count > 0)
        .collect();
    assert_eq!(
        counts,
        [
            (PreviewGroup::Notices, 1),
            (PreviewGroup::Left(Group::FinishFirst), 1),
            (PreviewGroup::RulesNotBrought, 1),
            (PreviewGroup::OverdueRules, 1),
            (PreviewGroup::PreferencesUnknown, 1),
            (PreviewGroup::PreferencesWithoutEffect, 1),
            (PreviewGroup::PreferencesNotBrought, 1),
        ]
    );
    assert!(matches!(
        preview.lines(PreviewGroup::PreferencesUnknown).as_slice(),
        [PreviewLine::Preference(line)] if line.name == "Unknown"
    ));
}

#[test]
fn every_group_of_what_stays_in_koha_is_in_the_report() {
    let groups: BTreeSet<PreviewGroup> = PreviewGroup::ALL.into_iter().collect();
    assert_eq!(groups.len(), PreviewGroup::ALL.len());
    for group in Group::ALL {
        assert!(groups.contains(&PreviewGroup::Left(group)), "{group:?}");
    }
}

#[test]
fn a_copy_is_named_by_a_whole_sha_256() {
    let copy = DumpId::from_hex(COPY).unwrap();
    assert_eq!(copy.short(), "001122334455");
    assert_eq!(copy.to_string(), "001122334455");
    for wrong in ["", "00", &COPY.to_uppercase(), &format!("{COPY}0")] {
        assert_eq!(DumpId::from_hex(wrong), None, "{wrong}");
    }
    let logged = serde_json::to_string(&copy).unwrap();
    assert_eq!(serde_json::from_str::<DumpId>(&logged).unwrap(), copy);
    assert!(serde_json::from_str::<DumpId>("\"00\"").is_err());
}

#[test]
fn a_report_of_an_earlier_version_says_nothing_of_how_the_switch_started() {
    let old: SwitchReport = serde_json::from_str(r#"{"preferences":[],"rules":[]}"#).unwrap();
    assert_eq!(old.start, SwitchStart::Unrecorded);
}

/// docs/specs/migration/gaps.md, "Where each gap stands": a row `| G1, name | **state** …`.
#[test]
fn the_points_of_the_rehearsal_stand_as_the_specification_says() {
    let page = include_str!("../../../../../docs/specs/migration/gaps.md");
    let written: Vec<(u8, GapState)> = page
        .lines()
        .filter_map(|line| {
            let (number, rest) = line.strip_prefix("| G")?.split_once(", ")?;
            let state = rest.split_once("| **")?.1.split_once("**")?.0;
            let state = match state {
                "resolved" => GapState::Resolved,
                "accepted" => GapState::Accepted,
                "pending" => GapState::Pending,
                _ => return None,
            };
            Some((number.parse().ok()?, state))
        })
        .collect();
    assert_eq!(written, GAPS);
}
