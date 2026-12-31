// SPDX-License-Identifier: GPL-3.0-or-later
//! The overdue notices of the days the server was off (docs/specs/circulation/notices.md, item
//! 10a), and whose rules end an overdue restriction in a network (item 17a): declared from
//! `notices.rs`, whose library it uses. The first are the audit's probes of finding RES-3 with
//! their assertions inverted.

use elzevir_app::circulation_settings::OptionName;
use elzevir_app::loans::CheckinRequest;

use super::*;

/// Levels at 3, 5 and 10 days, of which `restricting` restrict.
fn levels(restricting: &[NoticeLevel]) -> Vec<OverdueLevel> {
    [
        (NoticeLevel::First, 3),
        (NoticeLevel::Second, 5),
        (NoticeLevel::Third, 10),
    ]
    .into_iter()
    .map(|(each, delay)| OverdueLevel {
        restrict: restricting.contains(&each),
        ..level(each, delay, EMAIL)
    })
    .collect()
}

/// Ana's loan due on 2026-11-16, and the rule for the adults of any branch.
fn late(dir: &tempfile::TempDir, restricting: &[NoticeLevel]) -> (Library, PatronId) {
    let library = library(dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    library.lend("0001", ana, library.central, "2026-11-02");
    library
        .rule(None, library.adults, levels(restricting))
        .unwrap();
    (library, ana)
}

impl Library {
    fn levels_sent(&self) -> Vec<i64> {
        self.notices().into_iter().map(|notice| notice.1).collect()
    }

    fn restrictions(&self, patron: PatronId) -> i64 {
        self.store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM patron_restrictions WHERE patron_id = ?1",
                    [patron.0],
                    |row| row.get(0),
                )
            })
            .unwrap()
    }

    fn give_back(&self, barcode: &str, desk: BranchId, day: &str) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk,
                at: at(day),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        )
        .unwrap();
    }
}

#[test]
fn a_level_whose_day_passed_with_the_server_off_goes_out_the_day_it_is_on_again() {
    let dir = tempfile::tempdir().unwrap();
    let (library, _) = late(&dir, &[]);
    assert_eq!(library.run("2026-11-18"), 0);
    // The server is off on the 19th, the day of the first level.
    assert_eq!(library.run("2026-11-20"), 1);
    assert_eq!(library.levels_sent(), [1]);
    assert_eq!(library.run("2026-11-21"), 1);
    assert_eq!(library.levels_sent(), [1, 2]);
}

#[test]
fn several_levels_missed_give_one_notice_and_the_restriction_of_any_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana) = late(&dir, &[NoticeLevel::First]);
    assert_eq!(library.run("2026-11-18"), 0);
    // Off from the 19th to the 23rd: the days of the first and of the second level.
    assert_eq!(library.run("2026-11-24"), 1);
    assert_eq!(library.levels_sent(), [2]);
    assert_eq!(library.restrictions(ana), 1);
    assert_eq!(library.run("2026-11-24"), 0);
}

#[test]
fn a_library_with_no_run_yet_sends_nothing_for_the_past() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana) = late(&dir, &[NoticeLevel::First]);
    assert_eq!(library.run("2026-11-20"), 0);
    assert_eq!(library.restrictions(ana), 0);
    assert_eq!(library.run("2026-11-21"), 1);
}

#[test]
fn a_long_time_off_looks_back_31_days_and_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let (library, _) = late(&dir, &[]);
    assert_eq!(library.run("2026-11-18"), 0);
    // 31 days before 2026-12-26 is 2026-11-25: only the third level, of the 26th, is after.
    assert_eq!(library.run("2026-12-26"), 1);
    assert_eq!(library.levels_sent(), [3]);

    let dir = tempfile::tempdir().unwrap();
    let (library, _) = late(&dir, &[]);
    assert_eq!(library.run("2026-11-18"), 0);
    assert_eq!(library.run("2027-02-01"), 0);
}

/// The Central branch restricts at 30 days late and the Annex at 3; Ana has a loan of each.
#[test]
fn each_loan_left_is_judged_by_the_rules_of_its_own_branch() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    let restricts_at = |delay| {
        vec![OverdueLevel {
            restrict: true,
            ..level(NoticeLevel::First, delay, EMAIL)
        }]
    };
    for (branch, delay) in [(library.central, 30), (library.annex, 3)] {
        library
            .rule(Some(branch), library.adults, restricts_at(delay))
            .unwrap();
    }
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::OverdueRestrictionEnd),
            value: ChoiceValue::Option(OptionName("when_no_overdue_causing_debarment")),
            row_version: library.store.circulation_row().unwrap().row_version,
            reason: Some("board decision".to_owned()),
        }),
    )
    .unwrap();
    // Both due on 2026-11-16 and 4 days late on the 20th: only the Annex restricts so soon.
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend_of("B2", "0002", ana, library.annex, "2026-11-02");
    assert_eq!(library.run("2026-11-19"), 1);
    assert_eq!(library.restrictions(ana), 1);

    library.give_back("0001", library.central, "2026-11-20");
    assert_eq!(
        library.restrictions(ana),
        1,
        "the Annex's book still restricts"
    );
    library.give_back("0002", library.annex, "2026-11-20");
    assert_eq!(library.restrictions(ana), 0);
}
