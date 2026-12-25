// SPDX-License-Identifier: GPL-3.0-or-later
//! "Closing" and the reversal (docs/specs/circulation/discharge.md, items 12 to 19).

use elzevir_app::restrictions::{
    LiftManualRestriction, RestrictionCause, RestrictionId, RestrictionRefusal,
    StaffRestrictionCommand,
};
use elzevir_domain::suspension::SuspensionEnd;

use super::*;

const EXPIRES: &str = "SELECT expires FROM patrons WHERE id = 1";

#[test]
fn a_closing_cancels_the_holds_restricts_and_ends_the_enrolment() {
    let library = library();
    let ana = library.person("FICT0001");
    library.holds(ana, &[None, Some("W")]);
    // The library tells of a cancelled hold only when a reason is given.
    let notices = library.count("SELECT count(*) FROM notices");
    let id = library.close(ana, 10).unwrap();

    assert_eq!(library.count("SELECT count(*) FROM holds"), 0);
    assert_eq!(
        library.count("SELECT count(*) FROM ended_holds WHERE outcome = 'CANCELLED'"),
        2
    );
    assert_eq!(library.count("SELECT count(*) FROM notices"), notices);
    assert_eq!(library.text(EXPIRES), "2026-12-10");
    let held = library.held(ana, 11);
    let [restriction] = held.as_slice() else {
        panic!("{held:?}");
    };
    assert_eq!(restriction.end, SuspensionEnd::WhenLifted);
    let RestrictionCause::Closing(closing) = &restriction.cause else {
        panic!("{restriction:?}");
    };
    assert_eq!((closing.discharge, closing.since), (id, at(10).date()));
    let issued = library.issued(ana);
    assert_eq!(issued.len(), 1);
    assert!(issued[0].closes() && issued[0].code.is_some());

    // Item 16: neither kind while it is in force.
    let closed = DischargeRefusal::ClosedAlready {
        on: at(10).date(),
        by: None,
    };
    assert_eq!(library.close(ana, 11), Err(closed.clone()));
    assert_eq!(library.issue(ana, 11), Err(closed));
}

#[test]
fn a_closing_refused_changes_nothing() {
    let library = library();
    let ana = library.person("FICT0001");
    library.holds(ana, &[None]);
    library.owes(ana, 1, ManualKind::Charge);
    assert_eq!(
        library.close(ana, 10),
        Err(DischargeRefusal::Obstacles(vec![DischargeObstacle::Debt(
            Money(1)
        )]))
    );
    assert_eq!(library.count("SELECT count(*) FROM holds"), 1);
    assert_eq!(library.text(EXPIRES), "2099-12-31");
    assert!(library.held(ana, 10).is_empty() && library.issued(ana).is_empty());
}

#[test]
fn a_closing_that_fails_halfway_leaves_nothing_behind() {
    let library = library();
    let ana = library.person("FICT0001");
    library.holds(ana, &[None, None]);
    // The last write of the command fails, after the holds, the statement and the
    // restriction.
    library.sql(
        "CREATE TRIGGER broken BEFORE UPDATE OF expires ON patrons
         BEGIN SELECT RAISE(ABORT, 'disk'); END",
    );
    let sent = library
        .store
        .submit(WriteCommand::Circulation(CirculationCommand::Discharge(
            DischargeCommand::Close(library.asked(ana, 10)),
        )))
        .unwrap()
        .wait();
    assert!(!matches!(sent, Ok(_) | Err(CommandFailed::Rejected(_))));
    assert_eq!(library.count("SELECT count(*) FROM holds"), 2);
    assert_eq!(library.count("SELECT count(*) FROM ended_holds"), 0);
    assert!(library.held(ana, 10).is_empty() && library.issued(ana).is_empty());
}

#[test]
fn the_reversal_gives_back_the_enrolment_and_takes_the_restriction_off() {
    let library = library();
    let ana = library.person("FICT0001");
    library.holds(ana, &[None]);
    let id = library.close(ana, 10).unwrap();
    for (reason, refusal) in [
        ("  ".to_owned(), DischargeRefusal::ReasonRequired),
        (
            "é".repeat(501),
            DischargeRefusal::ReasonTooLong { length: 501 },
        ),
    ] {
        assert_eq!(library.reverse(ana, id, (12, &reason)), Err(refusal));
    }
    let twin = library.person("FICT0002");
    assert_eq!(
        library.reverse(twin, id, (12, "Engano")),
        Err(DischargeRefusal::UnknownDischarge)
    );
    // The library stopped issuing them: what it issued may still be reversed.
    library.sql("UPDATE circulation_settings SET use_discharge = NULL");
    library.reverse(ana, id, (12, " Voltou ao curso ")).unwrap();
    assert!(library.held(ana, 12).is_empty());
    assert_eq!(library.text(EXPIRES), "2099-12-31");
    assert_eq!(library.count("SELECT count(*) FROM holds"), 0);
    let reversed = library.issued(ana)[0].reversed.clone().unwrap();
    assert_eq!(
        (reversed.at, reversed.reason.as_deref()),
        (at(12), Some("Voltou ao curso"))
    );
    // Item 19: the second desk is told what the first did.
    assert_eq!(
        library.reverse(ana, id, (13, "Engano")),
        Err(DischargeRefusal::ReversedAlready {
            on: at(12).date(),
            by: None,
        })
    );
    library.sql("UPDATE circulation_settings SET use_discharge = 1");
    library.close(ana, 20).unwrap();
}

#[test]
fn an_enrolment_renewed_or_ended_before_keeps_its_day() {
    let library = library();
    let ana = library.person("FICT0001");
    let id = library.close(ana, 10).unwrap();
    library.sql("UPDATE patrons SET expires = '2027-06-30'");
    library.reverse(ana, id, (12, "Voltou")).unwrap();
    assert_eq!(library.text(EXPIRES), "2027-06-30");

    library.sql("UPDATE patrons SET expires = '2026-11-30'");
    let id = library.close(ana, 13).unwrap();
    assert_eq!(library.text(EXPIRES), "2026-11-30");
    library.reverse(ana, id, (14, "Voltou")).unwrap();
    assert_eq!(library.text(EXPIRES), "2026-11-30");
}

#[test]
fn a_patron_with_a_new_loan_may_have_the_closing_reversed() {
    let library = library();
    let ana = library.person("FICT0001");
    let id = library.close(ana, 10).unwrap();
    library.owes(ana, 500, ManualKind::Charge);
    library.reverse(ana, id, (12, "Engano")).unwrap();
}

#[test]
fn only_the_reversal_lifts_the_restriction_of_a_closing() {
    let library = library();
    let ana = library.person("FICT0001");
    let id = library.close(ana, 10).unwrap();
    let restriction = library.count("SELECT id FROM patron_restrictions");
    let lift = || {
        library
            .store
            .submit(WriteCommand::Circulation(
                CirculationCommand::StaffRestriction(StaffRestrictionCommand::Lift(
                    LiftManualRestriction {
                        patron: ana,
                        restriction: RestrictionId(restriction),
                        reason: "Voltou".to_owned(),
                    },
                )),
            ))
            .unwrap()
            .wait()
    };
    assert_eq!(
        lift(),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Restriction(RestrictionRefusal::OfClosing)
        )))
    );
    // One the staff placed stays when the closing is reversed (item 14).
    library.sql(
        "INSERT INTO patron_restrictions (patron_id, kind, created_at, reason)
         VALUES (1, 'MANUAL', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', 'Dano')",
    );
    library.reverse(ana, id, (12, "Voltou")).unwrap();
    let held = library.held(ana, 12);
    assert!(matches!(
        held.as_slice(),
        [HeldRestriction {
            cause: RestrictionCause::Staff(_),
            ..
        }]
    ));
}

#[test]
fn two_closings_joined_by_a_merge_are_reversed_one_at_a_time() {
    let library = library();
    let (kept, gone) = (library.person("FICT0001"), library.person("FICT0002"));
    let second = library.close(gone, 10).unwrap();
    let first = library.close(kept, 10).unwrap();
    library.submit(WriteCommand::Patrons(PatronCommand::Enrolment(
        EnrolmentCommand::Merge {
            keeper: kept,
            cardnumber: "FICT0002".to_owned(),
            today: date(2026, 12, 20),
        },
    )));
    assert_eq!(library.held(kept, 20).len(), 2);
    library.reverse(kept, second, (21, "Duplicado")).unwrap();
    assert_eq!(library.held(kept, 21).len(), 1);
    assert_eq!(library.text(EXPIRES), "2026-12-10");
    library.reverse(kept, first, (22, "Voltou")).unwrap();
    assert!(library.held(kept, 22).is_empty());
    assert_eq!(library.text(EXPIRES), "2099-12-31");
}

#[test]
fn the_reason_of_a_reversal_goes_with_the_person_also_after_a_merge() {
    let library = library();
    let (kept, gone) = (library.person("FICT0001"), library.person("FICT0002"));
    let id = library.close(gone, 10).unwrap();
    library.reverse(gone, id, (11, "Segredo fictício")).unwrap();
    library.submit(WriteCommand::Patrons(PatronCommand::Enrolment(
        EnrolmentCommand::Merge {
            keeper: kept,
            cardnumber: "FICT0002".to_owned(),
            today: date(2026, 12, 20),
        },
    )));
    let left = "SELECT count(*) FROM audit_log WHERE command LIKE '%Segredo fict%'";
    assert_eq!(library.count(left), 1);
    // Item 26: the entries went to the History of the record kept.
    let shown = format!(
        "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
         WHERE l.kind IN ('circ.close_with_discharge', 'circ.reverse_discharge')
           AND e.entity_kind = {} AND e.entity_id = {}",
        AuditEntity::Patron.number(),
        kept.0
    );
    assert_eq!(library.count(&shown), 2);
    library.submit(WriteCommand::Patrons(PatronCommand::Anonymize(kept)));
    assert_eq!(library.count(left), 0);
}

#[test]
fn a_closed_record_is_not_among_the_enrolments_to_renew() {
    let library = library();
    let (ana, bia) = (library.person("FICT0001"), library.person("FICT0002"));
    let id = library.close(ana, 10).unwrap();
    library.sql("UPDATE patrons SET expires = '2026-12-10'");
    let ending = || {
        library
            .store
            .enrolments_ending_count(EndingFilter {
                from: date(2026, 12, 1),
                to: date(2026, 12, 31),
                branch: None,
                waiting: None,
            })
            .unwrap()
    };
    assert_eq!(ending(), 1);
    library.reverse(ana, id, (12, "Engano")).unwrap();
    library.sql("UPDATE patrons SET expires = '2026-12-10'");
    assert_eq!(ending(), 2);
    let _ = bia;
}
