// SPDX-License-Identifier: GPL-3.0-or-later
//! `onshelfholds` decides whether an Item on the shelf may be held, at the desk and on the
//! OPAC alike (docs/specs/circulation/holds.md, items 4.8 and 6; evolution item W2-20).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldAside, HoldId, HoldLevel, HoldRefused, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::hold::HoldRefusal;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const AT: &str = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]";

/// What a hold request came to: its place in the queue, or the rule that refused it.
type Outcome = Result<u32, HoldRefusal>;

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

/// A library with one record, holds allowed and `onshelfholds` set to `on_shelf`, or not
/// set at all.
fn library(on_shelf: Option<&str>) -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    let mut values = vec![
        ("reservesallowed", "5"),
        ("maxissueqty", "5"),
        ("issuelength", "14"),
    ];
    values.extend(on_shelf.map(|value| ("onshelfholds", value)));
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .into_iter()
                .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
                .collect(),
        })),
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        central,
        category,
        instance,
    }
}

impl Library {
    fn item(&self, barcode: &str, status: ItemStatus) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "B1".to_owned(),
                    holding_branch: "B1".to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status,
                    acquired_on: None,
                    notes: ItemNotes::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn patron(&self, cardnumber: &str) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Leitora".to_owned(),
                first_name: Some("Ana".to_owned()),
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.central,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patron
    }

    /// A hold asked for at the desk or, with `by_patron`, on the OPAC.
    fn hold(&self, patron: PatronId, barcode: &str, level: HoldLevel, by_patron: bool) -> Outcome {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                patron,
                barcode: barcode.to_owned(),
                level,
                pickup: self.central,
                at: AT.parse().unwrap(),
                by_patron,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => {
                Ok(placed.priority)
            }
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
                HoldRefused::Rules(refusal),
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn lend(&self, patron: PatronId, barcode: &str) {
        let lent = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site: false,
                confirmed: true,
                exception: None,
                at: AT.parse().unwrap(),
            })),
        );
        assert!(
            matches!(
                lent,
                Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_)))
            ),
            "{lent:?}"
        );
    }
}

impl Library {
    /// Checks the Item in and sets it aside for the only hold there is.
    fn give_back_and_set_aside(&self, barcode: &str) {
        let returned = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.central,
                at: AT.parse().unwrap(),
            })),
        );
        assert!(returned.is_ok(), "{returned:?}");
        let hold = self
            .store
            .readers()
            .read(|c| c.query_row("SELECT id FROM holds", [], |row| row.get(0)))
            .unwrap();
        let aside = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
                hold: HoldId(hold),
                barcode: barcode.to_owned(),
                desk: self.central,
                at: AT.parse().unwrap(),
            })),
        );
        assert!(aside.is_ok(), "{aside:?}");
    }
}

/// Pass 2 probe `p2_rule_kinds_without_effect`, `onshelfholds` part, inverted: one Item on
/// the shelf, a record hold asked on the OPAC. Until W2-20 the three values gave the same
/// outcome; now each decides as Koha's `IsAvailableForItemLevelRequest` does.
#[test]
fn onshelfholds_decides_since_w2_20() {
    let outcome = |value: &str| {
        let library = library(Some(value));
        library.item("0001", ItemStatus::default());
        let patron = library.patron("000123");
        library.hold(patron, "0001", HoldLevel::Record, true)
    };
    let outcomes: Vec<Outcome> = ["0", "1", "2"].into_iter().map(outcome).collect();
    assert_eq!(
        outcomes,
        [
            Err(HoldRefusal::OnShelf),
            Ok(1),
            Err(HoldRefusal::OtherOnShelf)
        ]
    );
    assert!(outcomes.iter().any(|outcome| *outcome != outcomes[0]));
}

#[test]
fn without_a_rule_only_an_item_that_is_out_is_held() {
    let library = library(None);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    let ana = library.patron("000123");
    let bia = library.patron("000124");
    // The desk decides as the OPAC does.
    assert_eq!(
        library.hold(ana, "0001", HoldLevel::Record, false),
        Err(HoldRefusal::OnShelf)
    );
    library.lend(bia, "0002");
    assert_eq!(
        library.hold(ana, "0001", HoldLevel::Item, false),
        Err(HoldRefusal::OnShelf)
    );
    assert_eq!(library.hold(ana, "0002", HoldLevel::Item, true), Ok(1));
}

#[test]
fn if_all_unavailable_waits_until_every_item_is_out() {
    let library = library(Some("2"));
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    let ana = library.patron("000123");
    let bia = library.patron("000124");
    library.lend(bia, "0002");
    // The Item lent may not be held while the other is on the shelf.
    assert_eq!(
        library.hold(ana, "0002", HoldLevel::Item, false),
        Err(HoldRefusal::OtherOnShelf)
    );
    library.lend(bia, "0001");
    assert_eq!(library.hold(ana, "0001", HoldLevel::Record, true), Ok(1));
}

#[test]
fn an_item_set_aside_for_a_hold_is_out() {
    let library = library(Some("0"));
    library.item("0001", ItemStatus::default());
    let ana = library.patron("000123");
    let bia = library.patron("000124");
    library.lend(bia, "0001");
    assert_eq!(library.hold(ana, "0001", HoldLevel::Record, false), Ok(1));
    // Returned, the Item is set aside for Ana's hold, so it is out for a second patron.
    library.give_back_and_set_aside("0001");
    let caio = library.patron("000125");
    // Ana's hold left the queue when it was set aside, so Caio is first.
    assert_eq!(library.hold(caio, "0001", HoldLevel::Record, true), Ok(1));
}

#[test]
fn lost_withdrawn_and_not_for_loan_items_are_never_held_but_ordered_ones_are() {
    let library = library(Some("1"));
    library.item(
        "0001",
        ItemStatus {
            lost: 1,
            ..ItemStatus::default()
        },
    );
    library.item(
        "0002",
        ItemStatus {
            withdrawn: 1,
            ..ItemStatus::default()
        },
    );
    library.item(
        "0003",
        ItemStatus {
            not_for_loan: 1,
            ..ItemStatus::default()
        },
    );
    let ana = library.patron("000123");
    for barcode in ["0001", "0002", "0003"] {
        assert_eq!(
            library.hold(ana, barcode, HoldLevel::Item, false),
            Err(HoldRefusal::OutOfCirculation),
            "{barcode}"
        );
    }
    assert_eq!(
        library.hold(ana, "0001", HoldLevel::Record, false),
        Err(HoldRefusal::OutOfCirculation)
    );
    // Ordered (a negative value) is out, so even "If any unavailable" takes it; damaged is
    // on the shelf (`AllowHoldsOnDamagedItems`).
    let ordered = self::library(Some("0"));
    ordered.item(
        "0004",
        ItemStatus {
            not_for_loan: -1,
            ..ItemStatus::default()
        },
    );
    ordered.item(
        "0005",
        ItemStatus {
            damaged: 1,
            ..ItemStatus::default()
        },
    );
    let bia = ordered.patron("000124");
    assert_eq!(
        ordered.hold(bia, "0005", HoldLevel::Item, false),
        Err(HoldRefusal::OnShelf)
    );
    assert_eq!(ordered.hold(bia, "0004", HoldLevel::Item, false), Ok(1));
}

/// The recording of `tools/koha-parity/on_shelf_holds.pl`.
const ORACLE: &str = include_str!("data/koha-on-shelf-holds-oracle.tsv");

impl Library {
    /// Sets `onshelfholds` to `value`, or removes it.
    fn on_shelf_rule(&self, value: Option<&str>) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: [("onshelfholds".to_owned(), value.map(str::to_owned))]
                    .into_iter()
                    .collect(),
            })),
        )
        .unwrap();
    }

    /// Adds an Item standing as the recording says: on the shelf, lent, lost, ordered,
    /// damaged, or set aside for another patron's hold.
    fn item_in(&self, barcode: &str, state: &str, other: PatronId) {
        let status = match state {
            "lost" => ItemStatus {
                lost: 1,
                ..ItemStatus::default()
            },
            "ordered" => ItemStatus {
                not_for_loan: -1,
                ..ItemStatus::default()
            },
            "damaged" => ItemStatus {
                damaged: 1,
                ..ItemStatus::default()
            },
            "shelf" | "lent" | "waiting" => ItemStatus::default(),
            other => panic!("unknown state {other}"),
        };
        self.item(barcode, status);
        match state {
            "lent" => self.lend(other, barcode),
            "waiting" => {
                let lender = self.patron(&format!("L{barcode}"));
                self.lend(lender, barcode);
                assert!(self.hold(other, barcode, HoldLevel::Item, false).is_ok());
                self.give_back_and_set_aside(barcode);
            }
            _ => {}
        }
    }
}

/// Whether the hold was placed, or refused for where the Item stands.
fn offered(outcome: &Outcome) -> bool {
    match outcome {
        Ok(_) => true,
        Err(HoldRefusal::OnShelf | HoldRefusal::OtherOnShelf | HoldRefusal::OutOfCirculation) => {
            false
        }
        Err(other) => panic!("refused for another reason: {other:?}"),
    }
}

/// Koha: `C4::Reserves::IsAvailableForItemLevelRequest` with `CanItemBeReserved`, as
/// `reserve/request.pl` and `opac-reserve.pl` offer an Item and a record. Every case of the
/// recording, at the desk for the Items and on the OPAC for the record, gives Koha's answer.
#[test]
fn where_the_item_stands_decides_as_koha_decides() {
    let cases: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(cases.len(), 32);
    for fields in cases {
        let [
            value,
            a,
            b,
            a_status,
            a_available,
            b_status,
            b_available,
            record,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        assert_eq!((a_status, b_status), ("OK", "OK"), "{fields:?}");
        // The states are set up with holds allowed on the shelf, then the case's rule.
        let library = library(Some("1"));
        let other = library.patron("000900");
        library.item_in("000A", a, other);
        library.item_in("000B", b, other);
        library.on_shelf_rule((value != "none").then_some(value));
        let asks = |card| library.patron(card);
        let got = [
            offered(&library.hold(asks("000901"), "000A", HoldLevel::Item, false)),
            offered(&library.hold(asks("000902"), "000B", HoldLevel::Item, false)),
            offered(&library.hold(asks("000903"), "000A", HoldLevel::Record, true)),
        ];
        assert_eq!(
            got,
            [a_available == "1", b_available == "1", record == "1"],
            "{fields:?}"
        );
    }
}
