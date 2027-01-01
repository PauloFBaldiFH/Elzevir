// SPDX-License-Identifier: GPL-3.0-or-later
//! A form that places holds, sent twice, places each of them once
//! (docs/specs/circulation/holds.md, item 3c).

use elzevir_app::accounts::SendId;
use elzevir_app::hold_requests::AnyEditionHold;
use elzevir_app::holds::HoldCancellation;
use elzevir_domain::catalog::WorkId;

use super::*;

fn form(name: &str) -> SendId {
    SendId::of_terminal(&[name])
}

/// A library that lets a patron keep several holds of one record, with two Items.
fn several_holds() -> (Library, PatronId) {
    let library = library(Some("1"));
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("holds_per_record".to_owned(), Some("5".to_owned()))],
        })),
    )
    .unwrap();
    library.item("1", ItemStatus::default());
    library.item("2", ItemStatus::default());
    let ana = library.patron("A1");
    (library, ana)
}

impl Library {
    fn sent(
        &self,
        form: Option<&SendId>,
        patron: PatronId,
        (barcode, level): (&str, HoldLevel),
    ) -> Result<HoldId, HoldRefused> {
        let asked = HoldRequest {
            exception: None,
            patron,
            barcode: barcode.to_owned(),
            level,
            pickup: self.central,
            from: None,
            until: None,
            note: None,
            at: AT.parse().unwrap(),
            by_patron: false,
            send: None,
        };
        let command = CirculationCommand::PlaceHold(asked.sent_by(form));
        match submit(&self.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => Ok(placed.hold),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn holds(&self) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row("SELECT count(*) FROM holds", [], |row| row.get(0)))
            .unwrap()
    }
}

#[test]
fn a_form_sent_twice_places_its_hold_once_and_another_form_places_another() {
    let (library, ana) = several_holds();
    let (first, second) = (form("first"), form("second"));
    let record = ("1", HoldLevel::Record);
    let hold = library.sent(Some(&first), ana, record).unwrap();
    assert_eq!(
        library.sent(Some(&first), ana, record),
        Err(HoldRefused::AlreadySent)
    );
    assert_eq!(library.holds(), 1);
    // Two holds asked for on purpose, each in a form of its own, and those of no form.
    library.sent(Some(&second), ana, record).unwrap();
    library.sent(None, ana, record).unwrap();
    library.sent(None, ana, record).unwrap();
    assert_eq!(library.holds(), 4);
    // One form asks for a hold on each Item chosen, and for another patron.
    library
        .sent(Some(&first), ana, ("2", HoldLevel::Item))
        .unwrap();
    let bia = library.patron("B1");
    library.sent(Some(&first), bia, record).unwrap();
    assert_eq!(library.holds(), 6);

    // The hold it placed is gone: the same form places it again.
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::CancelHold(HoldCancellation {
            patron: ana,
            hold,
            at: AT.parse().unwrap(),
            by_patron: false,
            reason: None,
        })),
    )
    .unwrap();
    library.sent(Some(&first), ana, record).unwrap();
    assert_eq!(library.holds(), 6);
}

#[test]
fn a_request_for_any_edition_sent_twice_is_one_request() {
    let (mut library, ana) = several_holds();
    any_edition::take_requests(&library.store, true);
    let second = record(&library.store, "Dom Casmurro, 2005");
    let database = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "UPDATE instances SET work_id = (SELECT work_id FROM instances WHERE id = ?1)",
            [library.instance.0],
        )
        .unwrap();
    let work = database
        .query_row("SELECT DISTINCT work_id FROM instances", [], |row| {
            row.get(0)
        })
        .map(WorkId)
        .unwrap();
    library.instance = second;
    library.item("3", ItemStatus::default());
    let ask = |form: &SendId| {
        let asked = AnyEditionHold {
            patron: ana,
            work,
            pickup: library.central,
            from: None,
            until: None,
            note: None,
            at: AT.parse().unwrap(),
            by_patron: true,
            without: Vec::new(),
            send: None,
        };
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::HoldAnyEdition(
                asked.sent_by(Some(form)),
            )),
        )
    };
    let placed = ask(&form("first"));
    assert!(placed.is_ok(), "{placed:?}");
    assert_eq!(library.holds(), 2);
    let again = ask(&form("first"));
    assert!(
        matches!(
            again,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Hold(HoldRefused::AlreadySent)
            )))
        ),
        "{again:?}"
    );
    assert!(ask(&form("second")).is_ok());
    assert_eq!(library.holds(), 4);
}
