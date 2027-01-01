// SPDX-License-Identifier: GPL-3.0-or-later
//! An Item checked in on the Koha oracle finds the hold, is set aside for it and fills it
//! when its patron borrows it, as `circ.checkin`, `circ.set_hold_aside` and `circ.checkout`
//! do (docs/specs/circulation/holds.md, items 13 to 17;
//! `scenarios/circulacao/reservas-devolucao.koha.json`).

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests: a missing code or field fails the test"
)]

mod oracle;

use std::collections::BTreeSet;
use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemStatus, NewInstance, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldAside, HoldLevel, HoldRefused, HoldRequest, PatronHold};
use elzevir_app::loans::{CheckinRequest, CheckoutRefusal, CheckoutRequest, LoanDesk};
use elzevir_app::patrons::{PatronCommand, PatronFields, PatronOutput, ReadingHistory};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::checkout::Confirm;
use elzevir_domain::hold::{Found, HoldMatch};
use elzevir_domain::patron::PatronId;
use elzevir_store::CommandFailed;
use jiff::Zoned;
use jiff::civil::{Date, date};
use oracle::{Library, RecordedRules, submit};
use serde::Deserialize;

/// No course changes the Items of the recording, so any day answers the same.
const DAY: Date = date(2026, 11, 20);

fn holds_of(library: &Library, patron: PatronId) -> Vec<PatronHold> {
    library.store.holds(patron, DAY).unwrap()
}

#[derive(Deserialize)]
struct Recording {
    patron: RecordedPatron,
    pickup: String,
    items: Vec<RecordedItem>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct RecordedPatron {
    category: String,
    library: String,
}

#[derive(Deserialize)]
struct RecordedItem {
    barcode: String,
    item_type: String,
    home_library: String,
    holding_library: String,
}

#[derive(Deserialize)]
struct Step {
    rules: Vec<RecordedRules>,
    at: String,
    found: bool,
    status: String,
    priority: u32,
    item_set: bool,
    expiration_date: Date,
    #[serde(flatten)]
    borrowed: Borrowed,
}

/// What lending the Item to the holder did.
#[derive(Deserialize, Debug, PartialEq, Eq)]
struct Borrowed {
    /// Koha asked to confirm a hold.
    held_confirm: bool,
    /// The hold was filled.
    filled: bool,
}

/// Another record, without Items.
fn add_instance(library: &Library) -> elzevir_domain::catalog::InstanceId {
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Obra".to_owned(),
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
                title: "Obra".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    instance
}

/// A moment the oracle wrote in UTC, in the library's time zone.
fn local(at: &str) -> Zoned {
    at.parse::<jiff::Timestamp>()
        .unwrap()
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

/// The branches and item types the recording names, as `(is_branch, code)`.
fn codes(recording: &Recording) -> BTreeSet<(bool, String)> {
    let mut codes = BTreeSet::new();
    codes.insert((true, recording.patron.library.clone()));
    codes.insert((true, recording.pickup.clone()));
    for item in &recording.items {
        codes.insert((true, item.home_library.clone()));
        codes.insert((true, item.holding_library.clone()));
        codes.insert((false, item.item_type.clone()));
    }
    codes
}

#[test]
fn a_returned_item_is_set_aside_as_the_oracle_did() {
    set_aside_as_the_oracle_did(false);
}

/// Koha's check-in page calls the same `ModReserveAffect` when `HoldsAutoFill` is on as when
/// the desk confirms, so the recording answers for both (holds.md, item 14a).
#[test]
fn a_hold_the_checkin_fills_by_itself_ends_as_the_oracle_did() {
    set_aside_as_the_oracle_did(true);
}

/// What the oracle answered, from the recording `file`.
fn recorded<T: serde::de::DeserializeOwned>(file: &str) -> T {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/circulacao");
    serde_json::from_str(&std::fs::read_to_string(folder.join(file)).unwrap()).unwrap()
}

/// Replays the recording, with the hold set aside by the desk or, `by_itself`, by the
/// check-in.
fn set_aside_as_the_oracle_did(by_itself: bool) {
    let recording: Recording = recorded("reservas-devolucao.koha.json");
    let codes = codes(&recording);
    let dir = tempfile::tempdir().unwrap();
    let library = Library::new(
        &dir,
        &codes,
        &recording.patron.library,
        &recording.patron.category,
    );
    let pickup = library.branches[&recording.pickup];
    if by_itself {
        choose_to_fill(&library);
    }
    for (number, (item, step)) in recording.items.iter().zip(&recording.steps).enumerate() {
        let branches = (item.home_library.as_str(), item.holding_library.as_str());
        let status = ItemStatus::default();
        if number == 0 {
            library.add_item(&item.barcode, branches, &item.item_type, status);
        } else {
            let instance = add_instance(&library);
            library.add_item_to(instance, &item.barcode, branches, &item.item_type, status);
        }
        library.set_rules(&step.rules).unwrap();
        let at = local(&step.at);
        let Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) = submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron: library.patron,
                barcode: item.barcode.clone(),
                level: HoldLevel::Record,
                pickup,
                from: None,
                until: None,
                note: None,
                at: at.clone(),
                send: None,
                by_patron: false,
            })),
        ) else {
            panic!("step {number}: no hold");
        };
        let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(back))) = submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: item.barcode.clone(),
                desk: pickup,
                at: at.clone(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: by_itself,
                branch_desk: None,
            })),
        ) else {
            panic!("step {number}: no checkin");
        };
        assert_eq!(
            back.hold.map(|hold| hold.found) == Some(HoldMatch::Reserved(placed.hold)),
            step.found,
            "step {number}"
        );
        assert_eq!(back.set_aside.is_some(), by_itself, "step {number}");
        if !by_itself {
            submit(
                &library.store,
                WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
                    hold: placed.hold,
                    barcode: item.barcode.clone(),
                    desk: pickup,
                    branch_desk: None,
                    at,
                })),
            )
            .unwrap();
        }
        let holds = holds_of(&library, library.patron);
        let hold = holds.iter().find(|hold| hold.id == placed.hold).unwrap();
        assert_eq!(
            (
                hold.found.map(Found::code),
                hold.priority,
                hold.barcode.is_some(),
                hold.expires_on
            ),
            (
                Some(step.status.as_str()),
                step.priority,
                step.item_set,
                Some(step.expiration_date)
            ),
            "step {number}"
        );
        assert_eq!(
            borrow(&library, &item.barcode, pickup, &step.at),
            step.borrowed,
            "step {number}"
        );
    }
}

/// Saves `HoldsAutoFill` on.
fn choose_to_fill(library: &Library) {
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::FillHoldsAtCheckin),
            value: ChoiceValue::Boolean(true),
            row_version: library.store.circulation_row().unwrap().row_version,
            reason: None,
        }),
    )
    .unwrap();
}

/// Lends the Item to the holder, confirming what needs it, and says whether a hold was to
/// confirm and whether the patron's hold is gone.
fn borrow(library: &Library, barcode: &str, desk: BranchId, at: &str) -> Borrowed {
    let lend = |confirmed| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: library.patron,
                barcode: barcode.to_owned(),
                desk,
                on_site: false,
                confirmed,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: local(at),
            })),
        )
    };
    let held_confirm = match lend(false) {
        Ok(_) => false,
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
            CheckoutRefusal::NeedsConfirmation(reasons),
        )))) => {
            lend(true).unwrap();
            reasons
                .iter()
                .any(|reason| matches!(reason, Confirm::Held(_)))
        }
        Err(other) => panic!("{other:?}"),
    };
    Borrowed {
        held_confirm,
        filled: holds_of(library, library.patron).is_empty(),
    }
}

/// The recording of a hold confirmed after another desk lent the Item
/// (`tools/holds-recorder/on_loan.py`).
#[derive(Deserialize)]
struct LentMeanwhile {
    patron: RecordedPatron,
    pickup: String,
    item: RecordedItem,
    rules: Vec<RecordedRules>,
    at: String,
    /// The check-in offered the hold.
    found: bool,
    /// What Koha asked to confirm before lending the Item to another patron.
    lent_confirms: Vec<String>,
    /// Koha did not set the hold aside.
    refused: bool,
    #[serde(flatten)]
    after: AfterRefusal,
}

/// The hold and the Item after the confirmation.
#[derive(Deserialize)]
struct AfterRefusal {
    status: Option<String>,
    priority: u32,
    item_set: bool,
    on_loan: bool,
}

/// The patron the hold is for; the library's own patron is the one who borrows.
fn add_holder(library: &Library, branch: BranchId) -> PatronId {
    let Ok(WriteOutput::Patrons(PatronOutput::Added(holder))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000002".to_owned(),
            surname: "Ficticio".to_owned(),
            first_name: None,
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category: library.category,
            enrolled: date(2026, 1, 1),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no holder");
    };
    holder
}

#[test]
fn a_hold_is_not_set_aside_for_an_item_lent_meanwhile_as_the_oracle_refused() {
    let recording: LentMeanwhile = recorded("reservas-exemplar-emprestado.koha.json");
    let item = &recording.item;
    let codes = BTreeSet::from([
        (true, recording.patron.library.clone()),
        (true, recording.pickup.clone()),
        (true, item.home_library.clone()),
        (true, item.holding_library.clone()),
        (false, item.item_type.clone()),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let library = Library::new(
        &dir,
        &codes,
        &recording.patron.library,
        &recording.patron.category,
    );
    let pickup = library.branches[&recording.pickup];
    library.add_item(
        &item.barcode,
        (item.home_library.as_str(), item.holding_library.as_str()),
        &item.item_type,
        ItemStatus::default(),
    );
    library.set_rules(&recording.rules).unwrap();
    let holder = add_holder(&library, library.branches[&recording.patron.library]);
    let at = local(&recording.at);
    let Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: holder,
            barcode: item.barcode.clone(),
            level: HoldLevel::Record,
            pickup,
            from: None,
            until: None,
            note: None,
            at: at.clone(),
            send: None,
            by_patron: false,
        })),
    ) else {
        panic!("no hold");
    };
    let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(back))) = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: item.barcode.clone(),
            desk: pickup,
            at: at.clone(),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    ) else {
        panic!("no checkin");
    };
    assert_eq!(
        back.hold.map(|hold| hold.found) == Some(HoldMatch::Reserved(placed.hold)),
        recording.found
    );
    // Another desk lends the Item before the hold is confirmed.
    let lent = borrow(&library, &item.barcode, pickup, &recording.at);
    let asked = recording.lent_confirms.contains(&"RESERVED".to_owned());
    assert_eq!(lent.held_confirm, asked);
    let aside = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold: placed.hold,
            barcode: item.barcode.clone(),
            desk: pickup,
            branch_desk: None,
            at,
        })),
    );
    let refused = matches!(
        aside,
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Hold(HoldRefused::ItemOnLoan)
        )))
    );
    assert_eq!(refused, recording.refused, "{aside:?}");
    let holds = holds_of(&library, holder);
    let hold = holds.iter().find(|hold| hold.id == placed.hold).unwrap();
    assert_eq!(
        (
            hold.found.map(Found::code),
            hold.priority,
            hold.barcode.is_some()
        ),
        (
            recording.after.status.as_deref(),
            recording.after.priority,
            recording.after.item_set
        )
    );
    let loans = library.store.loans(library.patron, None, DAY).unwrap();
    assert_eq!(loans.len() == 1, recording.after.on_loan);
}
