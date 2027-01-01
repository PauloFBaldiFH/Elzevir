// SPDX-License-Identifier: GPL-3.0-or-later
//! A hold the rules refuse, placed by the staff through a desk exception
//! (docs/specs/circulation/desk-exceptions.md, items 37 and 38).

use elzevir_app::desk_exceptions::{DeskException, DeskExceptionRefusal};
use elzevir_app::holds::{HoldExceptionRefusal, HoldLevel, HoldRefused, HoldRequest};
use elzevir_domain::hold::HoldRefusal;

use super::*;

fn allow(library: &Library) {
    change(
        library,
        CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::AllowHoldPolicyOverride),
                ChoiceValue::Boolean(true),
            )],
        },
    )
    .unwrap();
}

fn hold(
    library: &Library,
    pickup: BranchId,
    exception: Option<DeskException>,
    by_patron: bool,
) -> Result<(), HoldRefused> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception,
            patron: library.patron,
            barcode: "0001".to_owned(),
            level: HoldLevel::Item,
            pickup,
            from: None,
            until: None,
            note: None,
            at: "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            send: None,
            by_patron,
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(_))) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn because(note: &str) -> DeskException {
    DeskException {
        reason: None,
        note: note.to_owned(),
        authorized_by: None,
    }
}

/// Every recorded case the staff also meet here: the hold is placed when nothing is against
/// it, or when the library lets an exception through and the staff open one. Koha's API
/// lets the second hold on the same Item through too; its staff page, which the desk
/// follows, does not.
#[test]
fn an_exception_places_what_koha_places() {
    let recorded = include_str!("../../../elzevir-domain/tests/data/koha-hold-override-oracle.tsv");
    let mut compared = 0;
    for line in recorded.lines().filter(|line| !line.starts_with('#')) {
        let [case, allowed, asked, status, _] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        let mut pickup = library.central;
        library.rules(&[("reservesallowed", "5"), ("holds_per_record", "5")]);
        match case {
            "none" => {}
            "no holds" => library.rules(&[("reservesallowed", "0")]),
            "pickup" => {
                library.rules(&[("hold_fulfillment_policy", "homebranch")]);
                pickup = library.annex;
            }
            "already on hold" => hold(&library, pickup, None, false).unwrap(),
            // An expired or indebted patron does not stop the staff, and an Item not for
            // loan is answered by the shelf rules (holds.md, items 3 and 4.8).
            _ => continue,
        }
        if allowed == "1" {
            allow(&library);
        }
        let exception = (asked == "1").then(|| because("Teacher"));
        let placed = hold(&library, pickup, exception, false);
        let page_refuses = case == "already on hold";
        assert_eq!(
            placed.is_ok(),
            status == "201" && !page_refuses,
            "{line}: {placed:?}"
        );
        compared += 1;
    }
    assert_eq!(compared, 16);
}

#[test]
fn the_exception_needs_its_reason_and_is_never_a_patrons() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("reservesallowed", "0")]);
    let rule = || HoldRefusal::NoReservesAllowed;
    let place = |exception, by_patron| hold(&library, library.central, exception, by_patron);
    assert_eq!(
        place(Some(because("Teacher")), false),
        Err(HoldRefused::Rules(rule()))
    );
    allow(&library);
    assert_eq!(
        place(None, false),
        Err(HoldRefused::Exception(HoldExceptionRefusal::Needed(rule())))
    );
    assert_eq!(
        place(Some(because("")), false),
        Err(HoldRefused::Exception(HoldExceptionRefusal::Reason(
            DeskExceptionRefusal::NoteRequired
        )))
    );
    assert_eq!(
        place(Some(because("Teacher")), true),
        Err(HoldRefused::Rules(rule()))
    );
    place(Some(because("Teacher")), false).unwrap();
}
