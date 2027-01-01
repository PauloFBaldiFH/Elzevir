// SPDX-License-Identifier: GPL-3.0-or-later
//! Restrictions the staff place on a patron (docs/specs/circulation/suspension.md, items 14
//! to 21; evolution roadmap item W2-11): what they stop, how they are lifted, and what
//! stays of them after a merge and an anonymization.

use elzevir_app::accounts::SendId;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::restrictions::{
    HeldRestriction, LiftManualRestriction, RestrictPatron, RestrictionCause, RestrictionId,
    RestrictionRefusal, RestrictionType, RestrictionTypeChange, RestrictionTypeId,
    StaffRestriction, StaffRestrictionCommand,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::trail::TrailReader;

use super::*;

mod origins;

const PLACED: &str = "2026-11-12T10:00:00-03:00";

fn at(moment: &str) -> Zoned {
    format!("{moment}[America/Sao_Paulo]").parse().unwrap()
}

fn asked(patron: PatronId, until: Option<jiff::civil::Date>) -> RestrictPatron {
    RestrictPatron {
        patron,
        kind: None,
        reason: "Livro devolvido com páginas arrancadas".to_owned(),
        patron_text: None,
        until,
        at: at(PLACED),
        send: None,
    }
}

const fn restricting(asked: RestrictPatron) -> CirculationCommand {
    CirculationCommand::StaffRestriction(StaffRestrictionCommand::Place(asked))
}

const fn lifting(asked: LiftManualRestriction) -> CirculationCommand {
    CirculationCommand::StaffRestriction(StaffRestrictionCommand::Lift(asked))
}

/// The operator's account, with the permission of item 15.
fn operator(library: &Library) -> StaffId {
    submit(
        &library.store,
        WriteCommand::Staff(elzevir_app::commands::StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: elzevir_app::staff::hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::ManageRestrictions].into(),
        }),
    )
    .unwrap();
    StaffId(library.read("SELECT id FROM staff_accounts WHERE login = 'ana'"))
}

fn run(
    library: &Library,
    command: CirculationCommand,
) -> Result<CirculationOutput, RestrictionRefusal> {
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(WriteOutput::Circulation(output)) => Ok(output),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Restriction(refusal),
        ))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn restrict(library: &Library, asked: RestrictPatron) -> RestrictionId {
    match run(library, restricting(asked)) {
        Ok(CirculationOutput::Restricted(id)) => id,
        other => panic!("{other:?}"),
    }
}

fn lift(
    library: &Library,
    restriction: RestrictionId,
    reason: &str,
) -> Result<CirculationOutput, RestrictionRefusal> {
    run(
        library,
        lifting(LiftManualRestriction {
            patron: library.patron,
            restriction,
            reason: reason.to_owned(),
        }),
    )
}

fn held(library: &Library, day: jiff::civil::Date) -> Vec<HeldRestriction> {
    library.store.restrictions(library.patron, day).unwrap()
}

fn lending(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("renewalsallowed", "5"),
        ("renewalperiod", "7"),
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
    ]);
    library
}

#[test]
fn a_restriction_stops_checkouts_and_holds_through_the_day_before_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.lend("0001", PLACED, false).unwrap();
    let ana = operator(&library);
    let placed = library
        .store
        .submit_as(
            ana.0,
            WriteCommand::Circulation(restricting(asked(library.patron, Some(date(2026, 11, 25))))),
        )
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Circulation(CirculationOutput::Restricted(id)) = placed else {
        panic!("{placed:?}");
    };
    assert_eq!(
        held(&library, date(2026, 11, 24)),
        [HeldRestriction {
            cause: RestrictionCause::Staff(StaffRestriction {
                id,
                type_name: None,
                reason: Some("Livro devolvido com páginas arrancadas".to_owned()),
                patron_text: None,
                placed_by: Some("ana".to_owned()),
                placed_on: date(2026, 11, 12),
            }),
            end: SuspensionEnd::Day(date(2026, 11, 25)),
        }]
    );
    assert_eq!(
        library.lend("0002", "2026-11-24T10:00:00-03:00", true),
        Err(CheckoutRefusal::Impossible(vec![Impossible::Suspended(
            SuspensionEnd::Day(date(2026, 11, 25))
        )]))
    );
    // `Library::hold` places it on the 20th.
    assert_eq!(
        library.hold(library.patron, "0002", HoldLevel::Record, library.central),
        Err(HoldRefused::Rules(HoldRefusal::Restricted))
    );
    // Koha's default lets a restricted patron renew (`RestrictionBlockRenewing` off).
    library
        .renew("0001", "2026-11-13T10:00:00-03:00", false)
        .unwrap();
    // On the day it ends it stops nothing.
    assert!(held(&library, date(2026, 11, 25)).is_empty());
    library
        .lend("0002", "2026-11-25T10:00:00-03:00", false)
        .unwrap();
}

#[test]
fn two_restrictions_are_two_and_each_is_lifted_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let short = restrict(&library, asked(library.patron, Some(date(2026, 11, 20))));
    let open_ended = restrict(&library, asked(library.patron, None));
    let ids = |day| -> Vec<RestrictionId> {
        held(&library, day)
            .into_iter()
            .map(|held| match held.cause {
                RestrictionCause::Staff(placed) => placed.id,
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(ids(date(2026, 11, 13)), [short, open_ended]);
    // The one without an end decides, as in Koha.
    assert_eq!(
        library.lend("0001", PLACED, true),
        Err(CheckoutRefusal::Impossible(vec![Impossible::Suspended(
            SuspensionEnd::WhenLifted
        )]))
    );
    assert_eq!(
        lift(&library, open_ended, "  "),
        Err(RestrictionRefusal::ReasonRequired)
    );
    lift(&library, open_ended, "Pagou o livro").unwrap();
    assert_eq!(ids(date(2026, 11, 13)), [short]);
    // Lifted twice, or of another patron: nothing to lift.
    assert_eq!(
        lift(&library, open_ended, "de novo"),
        Err(RestrictionRefusal::UnknownRestriction)
    );
    let other = library.another_patron("000999", library.central);
    let theirs = restrict(&library, asked(other, None));
    assert_eq!(
        lift(&library, theirs, "engano"),
        Err(RestrictionRefusal::UnknownRestriction)
    );
}

#[test]
fn lifting_the_suspension_of_a_late_return_leaves_the_staffs_restriction() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("finedays", "1"),
        ("lengthunit", "days"),
    ]);
    library.lend("0001", PLACED, false).unwrap();
    library
        .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
        .unwrap();
    let placed = restrict(&library, asked(library.patron, None));
    let day = date(2026, 12, 1);
    assert_eq!(held(&library, day).len(), 2);
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::LiftRestriction {
            patron: library.patron,
            kind: elzevir_domain::suspension::RestrictionKind::Suspension,
        }),
    )
    .unwrap();
    let left = held(&library, day);
    assert!(
        matches!(left.as_slice(), [HeldRestriction { cause: RestrictionCause::Staff(kept), .. }]
            if kept.id == placed),
        "{left:?}"
    );
}

#[test]
fn a_restriction_that_would_stop_nothing_or_names_nobody_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let refused = |asked| run(&library, restricting(asked)).unwrap_err();
    let today = date(2026, 11, 12);
    assert_eq!(
        refused(asked(library.patron, Some(today))),
        RestrictionRefusal::EndsAlready {
            until: today,
            today
        }
    );
    assert_eq!(
        refused(asked(PatronId(9_999), None)),
        RestrictionRefusal::UnknownPatron
    );
    assert_eq!(
        refused(RestrictPatron {
            kind: Some(RestrictionTypeId(7)),
            ..asked(library.patron, None)
        }),
        RestrictionRefusal::UnknownType
    );
    let gone = library.another_patron("000998", library.central);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(gone)),
    )
    .unwrap();
    assert_eq!(
        refused(asked(gone, None)),
        RestrictionRefusal::UnknownPatron
    );
    // A refusal writes nothing, in the table or in the log.
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM patron_restrictions"),
        0
    );
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM audit_log WHERE kind = 'circ.restrict'"),
        0
    );
}

#[test]
fn a_type_taken_out_of_the_register_keeps_its_name_on_what_was_placed() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let change = |change| {
        run(
            &library,
            CirculationCommand::StaffRestriction(StaffRestrictionCommand::ChangeType(change)),
        )
    };
    let add = |name: &str| {
        change(RestrictionTypeChange::Add {
            name: name.to_owned(),
        })
    };
    add(" Dano ao acervo ").unwrap();
    add("Conduta").unwrap();
    assert_eq!(add("CONDUTA"), Err(RestrictionRefusal::TypeTaken));
    let types = library.store.restriction_types().unwrap();
    assert_eq!(
        types
            .iter()
            .map(|kind| kind.name.as_str())
            .collect::<Vec<_>>(),
        ["Conduta", "Dano ao acervo"]
    );
    let Some(RestrictionType { id, .. }) = types.last() else {
        panic!("no type");
    };
    let id = *id;
    restrict(
        &library,
        RestrictPatron {
            kind: Some(id),
            ..asked(library.patron, None)
        },
    );
    change(RestrictionTypeChange::Rename {
        id,
        name: "Dano".to_owned(),
    })
    .unwrap();
    change(RestrictionTypeChange::Remove { id }).unwrap();
    assert_eq!(
        change(RestrictionTypeChange::Remove { id }),
        Err(RestrictionRefusal::UnknownType)
    );
    assert_eq!(
        library.read::<String>("SELECT type_name FROM patron_restrictions"),
        "Dano ao acervo"
    );
}

/// A double click on "Restrict" (item 15a; audit of the code, B4).
#[test]
fn a_restriction_sent_twice_is_placed_once() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let day = date(2026, 11, 13);
    let send = |word: &str, moment: &str| {
        run(
            &library,
            restricting(RestrictPatron {
                at: at(moment),
                send: Some(SendId::of_terminal(&[word])),
                ..asked(library.patron, None)
            }),
        )
    };
    let placed = send("first", PLACED);
    let Ok(CirculationOutput::Restricted(id)) = placed else {
        panic!("{placed:?}")
    };
    assert_eq!(
        send("first", "2026-11-12T10:00:01-03:00"),
        Err(RestrictionRefusal::AlreadySent)
    );
    assert_eq!(held(&library, day).len(), 1);
    // Another form with the same text is another decision.
    send("second", "2026-11-12T10:05:00-03:00").unwrap();
    assert_eq!(held(&library, day).len(), 2);
    // Lifted since, it is placed again when it is sent again.
    lift(&library, id, "Conversa com a pessoa").unwrap();
    send("first", "2026-11-12T10:10:00-03:00").unwrap();
    assert_eq!(held(&library, day).len(), 2);
}

#[test]
fn after_a_merge_and_an_anonymization_no_text_about_the_person_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let merged = library.another_patron("000997", library.central);
    restrict(&library, asked(library.patron, None));
    restrict(
        &library,
        RestrictPatron {
            patron_text: Some("Procure a biblioteca para repor o livro".to_owned()),
            ..asked(merged, None)
        },
    );
    let brief = restrict(&library, asked(library.patron, Some(date(2026, 11, 20))));
    lift(&library, brief, "Conversa com a pessoa").unwrap();
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
            keeper: library.patron,
            cardnumber: "000997".to_owned(),
            today: date(2026, 11, 12),
        })),
    )
    .unwrap();
    // Both stay, each a decision of its own, and so does the History of both.
    assert_eq!(held(&library, date(2026, 11, 13)).len(), 2);
    let trail = library
        .store
        .trail(AuditEntity::Patron, library.patron.0, 0, 50)
        .unwrap();
    assert_eq!(
        trail
            .entries
            .iter()
            .filter(|entry| entry.kind == "circ.restrict")
            .count(),
        3
    );
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.patron)),
    )
    .unwrap();
    for text in ["arrancadas", "repor o livro", "Conversa"] {
        assert_eq!(
            library.read::<i64>(&format!(
                "SELECT (SELECT count(*) FROM audit_log WHERE instr(command, '{text}') > 0)
                      + (SELECT count(*) FROM patron_restrictions
                         WHERE instr(coalesce(reason, '') || coalesce(patron_text, ''),
                                     '{text}') > 0)"
            )),
            0,
            "{text}"
        );
    }
    // The commands left in the log can still be read.
    let left: String = library.read(
        "SELECT group_concat(command, char(10)) FROM audit_log
         WHERE kind IN ('circ.restrict', 'circ.lift_manual_restriction')",
    );
    for command in left.lines() {
        serde_json::from_str::<WriteCommand>(command).unwrap();
    }
}

/// What stops the checkout, as `tools/koha-parity/manual_restrictions.pl` recorded it on the
/// oracle: the same restrictions stop it here, until the same day (item 16).
#[test]
fn the_staffs_restrictions_stop_what_koha_stops() {
    let today = date(2026, 11, 12);
    let recorded = include_str!("../data/koha-manual-restrictions-oracle.tsv");
    let mut cases = 0;
    for row in recorded.lines().filter(|row| !row.starts_with('#')) {
        let (restrictions, stops) = row.split_once('\t').unwrap();
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        for restriction in restrictions.split("; ") {
            let (kind, days) = restriction.split_once(' ').unwrap();
            // Straight into the table: a restriction that already ended is refused by the
            // command (item 15), and one that ended since it was placed is not.
            let kind = match kind {
                "SUSPENSION" | "OVERDUES" => kind,
                _ => "MANUAL",
            };
            let end = days
                .parse::<i64>()
                .ok()
                .map(|days| (today + jiff::Span::new().days(days)).to_string());
            connection
                .execute(
                    "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![library.patron.0, kind, end, at(PLACED).to_string()],
                )
                .unwrap();
        }
        drop(connection);
        let expected = match stops {
            "-" => None,
            "lifted" => Some(SuspensionEnd::WhenLifted),
            days => Some(SuspensionEnd::Day(
                today + jiff::Span::new().days(days.parse::<i64>().unwrap()),
            )),
        };
        let lent = library.lend("0001", PLACED, false).map(|_| ());
        assert_eq!(
            lent,
            expected.map_or(Ok(()), |end| Err(CheckoutRefusal::Impossible(vec![
                Impossible::Suspended(end)
            ]))),
            "{restrictions}"
        );
        cases += 1;
    }
    assert_eq!(cases, 14);
}
