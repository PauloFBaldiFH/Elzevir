// SPDX-License-Identifier: GPL-3.0-or-later
//! The last day a patron was active (docs/specs/circulation/lgpd.md, items 61 to 65;
//! evolution roadmap item W4-18), after the `update_lastseen` tests of
//! `t/db_dependent/Koha/Patron.t` of Koha.

use elzevir_app::patrons::PatronDesk;
use elzevir_domain::patron_activity::Activity;

use super::*;

impl Library {
    /// The library counts the activities of `names`, joined by commas.
    fn counts(&self, names: &str) {
        let row_version = self
            .database()
            .query_row("SELECT row_version FROM circulation_settings", [], |row| {
                row.get(0)
            })
            .unwrap();
        submit(
            &self.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(ChoiceKey::PatronActivity),
                value: ChoiceValue::OptionSet(OptionSet::from_text(names).unwrap()),
                row_version,
                reason: None,
            }),
        );
    }

    /// The day of March the record of `patron` keeps.
    fn active(&self, patron: PatronId) -> Option<i8> {
        let record = self.store.patron(patron).unwrap().unwrap();
        record.last_active.map(Date::day)
    }

    /// The day the store has, whatever the page shows.
    fn stored(&self, patron: PatronId) -> Option<String> {
        self.database()
            .query_row(
                "SELECT last_active_on FROM patrons WHERE id = ?1",
                [patron.0],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn notes(&self, activity: Activity, on: i8) {
        self.store
            .note_activity(self.ana, activity, date(2026, 3, on))
            .unwrap();
        // The note is not waited for: a write that is comes after it.
        self.retain(date(2026, 2, 1), None);
    }

    fn noted_commands(&self) -> i64 {
        self.database()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE kind = 'patrons.note_activity'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }
}

#[test]
fn only_what_the_library_counts_moves_the_day_and_it_never_goes_back() {
    let library = library();
    let ana = library.ana;
    library.lend(ana, "0001", 2);
    library.take_back("0001", 3);
    assert_eq!(library.stored(ana), None);

    library.counts("check_out");
    library.lend(ana, "0001", 4);
    assert_eq!(library.active(ana), Some(4));
    library.renew("0001", None, 5);
    library.hold(ana, "0002", 5);
    library.take_back("0001", 6);
    assert_eq!(library.active(ana), Some(4));

    for (activity, day) in [("renewal", 8), ("check_in", 9), ("hold", 10)] {
        library.counts(activity);
        match activity {
            "renewal" => {
                library.lend(ana, "0001", 7);
                library.renew("0001", None, 8);
            }
            "check_in" => library.take_back("0001", 9),
            _ => {
                library.hold(ana, "0001", 10);
            }
        }
        assert_eq!(library.active(ana), Some(day), "{activity}");
    }
    // Someone else's day is their own.
    assert_eq!(library.stored(library.bruno), None);

    library.counts("login");
    library.store.count_sign_in(ana, date(2026, 3, 9)).unwrap();
    library.retain(date(2026, 2, 1), None);
    assert_eq!(library.active(ana), Some(10));
    library.store.count_sign_in(ana, date(2026, 3, 11)).unwrap();
    library.retain(date(2026, 2, 2), None);
    assert_eq!(library.active(ana), Some(11));
}

#[test]
fn a_terminal_writes_the_day_once_and_the_audit_log_does_not_name_who() {
    let library = library();
    library.notes(Activity::Connection, 2);
    assert_eq!(
        (library.active(library.ana), library.noted_commands()),
        (None, 0)
    );

    library.counts("connection,api_verify");
    let version = library
        .store
        .patron(library.ana)
        .unwrap()
        .unwrap()
        .row_version;
    library.notes(Activity::Connection, 3);
    library.notes(Activity::Connection, 3);
    library.notes(Activity::ApiVerify, 3);
    library.notes(Activity::Login, 4);
    assert_eq!(
        (library.active(library.ana), library.noted_commands()),
        (Some(3), 1)
    );
    let record = library.store.patron(library.ana).unwrap().unwrap();
    assert_eq!(record.row_version, version);
    let payload: String = library
        .database()
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'patrons.note_activity'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!payload.contains("atron"), "{payload}");
}

#[test]
fn a_new_patron_is_active_on_the_day_of_the_enrolment() {
    let library = library();
    library.counts("creation");
    let like = library.store.patron(library.ana).unwrap().unwrap().fields;
    let WriteOutput::Patrons(PatronOutput::Added(carla)) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000503".to_owned(),
            first_name: Some("Carla".to_owned()),
            ..like
        }))),
    ) else {
        panic!("no patron");
    };
    assert!(library.stored(carla).is_some());
    assert_eq!(library.stored(library.ana), None);
}

#[test]
fn who_still_comes_after_the_enrolment_ended_is_not_anonymized() {
    let library = library();
    library.counts("connection");
    library.notes(Activity::Connection, 20);
    library
        .database()
        .execute("UPDATE patrons SET expires = '2026-03-01'", [])
        .unwrap();
    let run = |today: Date| {
        let WriteOutput::Patrons(PatronOutput::RetentionApplied(applied)) = submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::ApplyRetention {
                today,
                retention: Retention {
                    anonymize_expired_days: Some(30),
                    ..Retention::default()
                },
            }),
        ) else {
            panic!("no retention");
        };
        applied.anonymized
    };
    // Bruno never came; Ana came 19 days after hers ended.
    assert_eq!(run(date(2026, 4, 1)), 1);
    assert!(library.store.patron(library.ana).unwrap().is_some());
    assert_eq!(run(date(2026, 4, 18)), 0);
    assert_eq!(run(date(2026, 4, 19)), 1);
}

#[test]
fn a_library_that_counts_nothing_keeps_no_day() {
    let library = library();
    library.counts("hold");
    library.hold(library.ana, "0001", 2);
    assert_eq!(library.active(library.ana), Some(2));
    library.counts("");
    library.retain(date(2026, 3, 3), None);
    assert_eq!(library.stored(library.ana), None);
}
