// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold rules that decide since evolution items W2-20 and W2-22: `onshelfholds`, whether an Item
//! on the shelf may be held, at the desk and on the OPAC alike, and `opacitemholds`,
//! whether the patron may or must choose the Item (docs/specs/circulation/holds.md, items
//! 4.8, 4.9 and 6), and `waiting_hold_cancellation`, whether the patron may ask to cancel
//! a waiting hold (items 41 to 46); and moving a hold in the queue of its title (items 52
//! to 58); and the patron who moves their own hold to another pickup branch
//! (docs/specs/opac/patron-account.md, item 25b).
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

mod any_edition;
mod bookings;
mod branch_desks;
mod cancellation_notice;
mod cancellation_requests;
mod high_holds;
mod item_gone;
mod move_hold;
mod no_pickup;
mod on_shelf;
mod opac_item;
mod pickup_change;
mod recalls;
mod sent_twice;
mod sent_when_cancelled;
mod suggester_hold;
mod volumes;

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
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

/// A record with its own Work, both named `title`.
fn record(store: &ElzevirStore, title: &str) -> InstanceId {
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.to_owned(),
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
                title: title.to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    instance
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
        (CodeTable::ItemType, "P2", "Periódicos"),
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
    let instance = record(&store, "Dom Casmurro");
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
        dir,
        store,
        central,
        category,
        instance,
    }
}

impl Library {
    fn item(&self, barcode: &str, status: ItemStatus) {
        self.item_of("P1", barcode, status);
    }

    /// Adds an Item of the Item type `item_type`.
    fn item_of(&self, item_type: &str, barcode: &str, status: ItemStatus) {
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
                    item_type: item_type.to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status,
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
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
                preferred_name: None,
                second_email: None,
                external_id: None,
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
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level,
                pickup: self.central,
                from: None,
                until: None,
                note: None,
                at: AT.parse().unwrap(),
                send: None,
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
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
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
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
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
                branch_desk: None,
                at: AT.parse().unwrap(),
            })),
        );
        assert!(aside.is_ok(), "{aside:?}");
    }
}
