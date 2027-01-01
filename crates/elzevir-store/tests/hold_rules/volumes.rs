// SPDX-License-Identifier: GPL-3.0-or-later
//! A hold that asks for one volume of a title (docs/specs/circulation/volume-holds.md), against
//! what was recorded on the oracle: who answers it, the volume that is gone, the limits and the
//! checkout.

use elzevir_app::circulation_settings::ChoiceValue;
use elzevir_app::holds_to_pull::{PullFilter, PullOrder, PullPart};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::loans::LoanDesk as _;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::ItemId;

use super::*;

const RECORDED: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-volume-holds-oracle.tsv");

/// The recorded cases of `subject`, without its name.
fn recorded(subject: &str) -> Vec<Vec<&'static str>> {
    let cases: Vec<Vec<_>> = RECORDED
        .lines()
        .filter_map(|line| line.strip_prefix(subject)?.strip_prefix('\t'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert!(!cases.is_empty(), "nothing recorded of {subject}");
    cases
}

/// A title with a copy of volume 1, one of volume 2 and one that says none, by barcode.
const COPIES: [(&str, Option<&str>); 3] = [
    ("0001", Some("v. 1")),
    ("0002", Some("V.2")),
    ("0003", None),
];

/// A library that takes holds by volume, with `per_record` holds of a patron on each title.
fn volumes(per_record: &str) -> Library {
    let library = library(Some("1"));
    for (barcode, volume) in COPIES {
        library.volume(barcode, volume);
    }
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("holds_per_record".to_owned(), Some(per_record.to_owned()))],
        })),
    )
    .unwrap();
    library.choose(ChoiceKey::HoldByVolume, ChoiceValue::Boolean(true));
    library
}

impl Library {
    /// Adds an Item of `volume`, as its designation says it.
    fn volume(&self, barcode: &str, volume: Option<&str>) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: volume.map(str::to_owned),
                    barcode: Some(barcode.to_owned()),
                    ..ItemData::new("B1", "P1")
                },
            }))),
        )
        .unwrap();
    }

    /// Asks for `what`: "1" and "2" are the volumes, "any" is the title.
    fn ask_for(&self, patron: PatronId, what: &str) -> Outcome {
        match what {
            "1" => self.hold(patron, "0001", HoldLevel::Volume, false),
            "2" => self.hold(patron, "0002", HoldLevel::Volume, false),
            _ => self.hold(patron, "0001", HoldLevel::Record, false),
        }
    }

    /// The hold the Item answers as it comes back, told by its patron's card.
    fn answered(&self, barcode: &str) -> Option<String> {
        let back = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.central,
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        );
        let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) = back else {
            panic!("{back:?}");
        };
        let hold = done.hold.as_ref()?.found.hold();
        Some(self.text(
            "SELECT p.cardnumber FROM holds h JOIN patrons p ON p.id = h.patron_id WHERE h.id = ?1",
            hold.0,
        ))
    }

    fn text(&self, sql: &str, id: i64) -> String {
        (self.store.readers())
            .read(|c| c.query_row(sql, [id], |row| row.get(0)))
            .unwrap()
    }

    fn delete(&self, item: i64) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::DeleteItems(ItemDeletion {
                items: vec![ItemId(item)],
                delete_empty: false,
            })),
        )
        .unwrap();
    }

    /// The barcodes of the list of holds to pull.
    fn pulled(&self) -> Vec<String> {
        let today = date(2026, 11, 20);
        let filter = PullFilter::opening(today, today, None);
        let page = (self.store)
            .holds_to_pull(filter, today, PullOrder::default(), PullPart::Whole)
            .unwrap();
        (page.rows.iter())
            .flat_map(|row| row.items.iter().map(|item| item.barcode.clone()))
            .collect()
    }
}

/// Item 9: an Item goes to the first hold of the queue it may fill.
#[test]
fn an_item_answers_the_first_hold_of_its_volume_or_of_any() {
    for case in recorded("volume") {
        let [name, answers @ ..] = case.as_slice() else {
            panic!("{case:?}");
        };
        let library = volumes("1");
        let asked: Vec<&str> = (name.strip_prefix("holds of ").unwrap())
            .split(' ')
            .collect();
        for (at, what) in (1..).zip(&asked) {
            assert_eq!(
                library.ask_for(library.patron(what), what),
                Ok(at),
                "{name}"
            );
        }
        assert_eq!(answers.len(), COPIES.len());
        for ((barcode, _), answer) in COPIES.iter().zip(answers) {
            let expected = (*answer != "none").then(|| answer.strip_prefix("hold of ").unwrap());
            assert_eq!(
                library.answered(barcode).as_deref(),
                expected,
                "{name}: {barcode}"
            );
        }
    }
}

/// Item 11, and the oracle's last two cases: the hold stays, and any Item answers it.
#[test]
fn a_volume_that_is_gone_leaves_a_hold_any_item_answers() {
    for case in recorded("gone") {
        assert_eq!(
            case.get(1..),
            Some(&["yes", "no", "the hold"][..]),
            "{case:?}"
        );
    }
    let library = volumes("1");
    library.ask_for(library.patron("Ana"), "2").unwrap();
    assert_eq!(library.answered("0001"), None);
    assert_eq!(library.pulled(), ["0002"]);
    let gone = |library: &Library| {
        let queue = library.store.title_queue(library.instance).unwrap();
        queue
            .unwrap()
            .queue
            .first()
            .unwrap()
            .volume
            .clone()
            .unwrap()
            .gone
    };
    assert!(!gone(&library));
    library.delete(2);
    assert!(gone(&library));
    assert_eq!(library.answered("0001").as_deref(), Some("Ana"));
    assert_eq!(library.pulled().len(), 2);
    // An Item of the volume came back: the hold is of the volume again.
    library.volume("0004", Some("v.2"));
    assert_eq!(library.answered("0001"), None);
    assert_eq!(library.answered("0004").as_deref(), Some("Ana"));
}

/// Item 6: a second volume is one more hold on the title.
#[test]
fn a_second_volume_counts_as_one_more_hold_on_the_title() {
    for (case, per_record) in recorded("limit").iter().zip(["1", "2"]) {
        let library = volumes(per_record);
        let patron = library.patron("Ana");
        library.ask_for(patron, "1").unwrap();
        let second = library.ask_for(patron, "2");
        match case.as_slice() {
            [_, "OK"] => assert_eq!(second, Ok(2)),
            [_, _] => assert!(
                matches!(second, Err(HoldRefusal::TooManyHoldsForThisRecord { .. })),
                "{second:?}"
            ),
            other => panic!("{other:?}"),
        }
    }
}

/// Item 13: who holds a volume and borrows the other has the hold filled, as in Koha.
#[test]
fn borrowing_any_volume_fills_the_hold_of_the_borrower() {
    let filled: Vec<_> = recorded("loan")
        .into_iter()
        .filter(|case| case.last() == Some(&"filled"))
        .collect();
    assert_eq!(filled.len(), 2);
    for borrowed in ["0001", "0002"] {
        let library = volumes("1");
        let patron = library.patron("Ana");
        library.ask_for(patron, "1").unwrap();
        library.lend(patron, borrowed);
        assert_eq!(
            library.text(
                "SELECT outcome || ' ' || volume FROM ended_holds WHERE id = ?1",
                1
            ),
            "FILLED v. 1"
        );
    }
}

/// Items 2 and 7: a hold by volume needs the choice of the library and an Item that says one.
#[test]
fn without_the_choice_or_a_volume_there_is_nothing_to_hold() {
    let library = volumes("1");
    let patron = library.patron("Ana");
    let place = |barcode: &str| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level: HoldLevel::Volume,
                pickup: library.central,
                from: None,
                until: None,
                note: None,
                at: AT.parse().unwrap(),
                send: None,
                by_patron: true,
            })),
        )
    };
    let refused = |answer| {
        matches!(
            answer,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Hold(HoldRefused::NoVolumes)
            )))
        )
    };
    let offered = |who| {
        let volumes = library.store.hold_volumes(library.instance, who).unwrap();
        (volumes.into_iter())
            .map(|volume| format!("{} by {}", volume.volume, volume.barcode))
            .collect::<Vec<_>>()
    };
    let today = date(2026, 11, 20);
    assert!(refused(place("0003")));
    assert_eq!(offered(None), ["v. 1 by 0001", "V.2 by 0002"]);
    assert_eq!(
        offered(Some((patron, today))),
        ["v. 1 by 0001", "V.2 by 0002"]
    );
    library.choose(ChoiceKey::HoldByVolume, ChoiceValue::Boolean(false));
    assert!(refused(place("0001")));
    assert!(offered(None).is_empty());
    library.choose(ChoiceKey::HoldByVolume, ChoiceValue::Boolean(true));
    assert!(place("0001").is_ok());
}
