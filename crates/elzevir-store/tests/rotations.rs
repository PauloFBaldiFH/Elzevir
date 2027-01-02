// SPDX-License-Identifier: GPL-3.0-or-later
//! Rotations and the limits of Items by branch through the real store: the plan at the desk and
//! on the list of a branch, what a hold, a loan and a transfer limit do to it, and the branch a
//! returned Item goes to (docs/specs/circulation/rotation.md). The days and the branches are
//! those recorded from Koha in `koha-collection-balance-oracle.tsv`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldAside, HoldId, HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::modules::{ModuleCommand, ModuleSettings};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::rotations::{
    DueMove, ItemLimitsChange, Rotation, RotationCommand, RotationDetails, RotationError,
    RotationId, RotationOutput, RotationRefusal, Rotations, SentOnPlan, StageEntry,
};
use elzevir_app::staff::StaffId;
use elzevir_app::transfers::TransferLimitsChange;
use elzevir_data::module::Module;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::{Date, date};

/// The day so many days after the first, at ten in the morning.
fn at(day: i32) -> Zoned {
    let first: Zoned = "2027-02-01T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    first.checked_add(jiff::Span::new().days(day)).unwrap()
}

fn on(day: i32) -> Date {
    at(day).date()
}

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

struct Library {
    path: std::path::PathBuf,
    store: ElzevirStore,
    central: BranchId,
    north: BranchId,
    south: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::Branch, "B2", "Norte"),
        (CodeTable::Branch, "B3", "Sul"),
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
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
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
    let library = Library {
        path: dir.path().join("elzevir.db"),
        central: branch("Central"),
        north: branch("Norte"),
        south: branch("Sul"),
        store,
        category,
        instance,
    };
    let values = [
        ("reservesallowed", "5"),
        // Items on the shelf may be held, as at the oracle's MAIN (holds.md, item 4.8).
        ("onshelfholds", "1"),
        ("maxissueqty", "5"),
        ("renewalsallowed", "2"),
        ("renewalperiod", "7"),
        ("issuelength", "14"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    )
    .unwrap();
    library
}

impl Library {
    fn item(&self, barcode: &str, branch: &str) {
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
                    home_branch: branch.to_owned(),
                    holding_branch: branch.to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: Some("869.3 A474d".to_owned()),
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn patron(&self, cardnumber: &str, surname: &str) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: surname.to_owned(),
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

    fn lend(&self, patron: PatronId, barcode: &str) {
        let done = submit(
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
                at: at(1),
            })),
        );
        assert!(matches!(
            done,
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_)))
        ));
    }

    fn hold(&self, patron: PatronId, barcode: &str, pickup: BranchId) -> HoldId {
        match self.place_hold(patron, barcode, pickup) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => placed.hold,
            other => panic!("{other:?}"),
        }
    }

    /// The desk puts the Item aside for the hold it answers.
    fn set_aside(&self, hold: HoldId, barcode: &str, desk: BranchId, day: i32) {
        let aside = HoldAside {
            hold,
            barcode: barcode.to_owned(),
            desk,
            branch_desk: None,
            at: at(day),
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetHoldAside(aside)),
        )
        .unwrap();
    }

    fn place_hold(
        &self,
        patron: PatronId,
        barcode: &str,
        pickup: BranchId,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level: HoldLevel::Record,
                pickup,
                from: None,
                until: None,
                note: None,
                at: at(1),
                by_patron: false,
                send: None,
            })),
        )
    }

    /// Reads the Item at the desk on the day.
    fn checkin(&self, barcode: &str, desk: BranchId, day: i32) {
        let request = CheckinRequest {
            barcode: barcode.to_owned(),
            desk,
            at: at(day),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(request)),
        )
        .unwrap();
    }

    fn read(&self, sql: &str) -> String {
        rusqlite::Connection::open(&self.path)
            .unwrap()
            .query_row(sql, [], |row| row.get::<_, Option<String>>(0))
            .unwrap()
            .unwrap_or_default()
    }

    fn id(&self, barcode: &str) -> ItemId {
        let id = self.read(&format!(
            "SELECT CAST(id AS TEXT) FROM items WHERE barcode = '{barcode}'"
        ));
        ItemId(id.parse().unwrap())
    }

    /// The home and the place of an Item, its stage and since when, and its open transfer.
    fn stands(&self, barcode: &str) -> String {
        self.read(&format!(
            "SELECT h.name || ' ' || p.name
                 || coalesce(' | ' || s.position || ' ' || coalesce(m.since, 'waits'), ' | none')
                 || coalesce((SELECT ' | ' || b.name || ' ' || t.reason
                              FROM transfers t JOIN branches b ON b.id = t.to_branch
                              WHERE t.item_id = i.id AND t.arrived_at IS NULL), '')
             FROM items i JOIN branches h ON h.id = i.home_branch
             JOIN branches p ON p.id = i.holding_branch
             LEFT JOIN rotation_items m ON m.item_id = i.id
             LEFT JOIN rotation_stages s ON s.id = m.stage_id
             WHERE i.barcode = '{barcode}'"
        ))
    }

    fn act(&self, command: RotationCommand) -> Result<RotationOutput, RotationRefusal> {
        match self.store.change_rotations(StaffId(0), command) {
            Ok(output) => Ok(output),
            Err(RotationError::Refused(refusal)) => Err(refusal),
            Err(error) => panic!("{error}"),
        }
    }

    fn rotation(&self, rotation: RotationId) -> Rotation {
        let all = self.store.rotations().unwrap();
        all.into_iter().find(|one| one.id == rotation).unwrap()
    }

    fn set_stages(
        &self,
        rotation: RotationId,
        stages: Vec<StageEntry>,
    ) -> Result<(), RotationRefusal> {
        let row_version = self.rotation(rotation).row_version;
        self.act(RotationCommand::SetStages {
            rotation,
            row_version,
            stages,
        })
        .map(drop)
    }

    fn switch(&self, rotation: RotationId, on: bool) -> Result<(), RotationRefusal> {
        let row_version = self.rotation(rotation).row_version;
        self.act(RotationCommand::Switch {
            rotation,
            row_version,
            on,
        })
        .map(drop)
    }

    /// A rotation that is on: 10 days at Central, 20 at Norte and 30 at Sul.
    fn round(&self, starts_again: bool, changes_home: bool) -> RotationId {
        let details = details("Letra grande", starts_again, changes_home);
        let Ok(RotationOutput::Rotation(rotation)) = self.act(RotationCommand::Add(details)) else {
            panic!("no rotation");
        };
        let stages = [(self.central, 10), (self.north, 20), (self.south, 30)];
        let stages = stages.map(|(branch, days)| stage(None, branch, days));
        self.set_stages(rotation, stages.into()).unwrap();
        self.switch(rotation, true).unwrap();
        rotation
    }

    /// Adds the Item on the day.
    fn put(&self, rotation: RotationId, barcode: &str, day: i32) {
        let command = RotationCommand::AddItems {
            rotation,
            barcodes: vec![barcode.to_owned()],
            today: on(day),
        };
        assert!(matches!(
            self.act(command),
            Ok(RotationOutput::Added { unknown, .. }) if unknown.is_empty()
        ));
    }

    /// The Items the branch is to send on the day, and where each goes.
    fn due(&self, branch: BranchId, day: i32) -> Vec<(String, String)> {
        let page = self.store.to_send(branch, on(day), 0).unwrap();
        assert_eq!(page.total, page.rows.len());
        (page.rows.into_iter())
            .map(|due| {
                let goes = match due.goes {
                    DueMove::Stage { branch, why } => format!("{branch} {why:?}"),
                    DueMove::Home { branch } => format!("home {branch}"),
                    DueMove::Nowhere => "stays".to_owned(),
                };
                let barred = if due.barred { " barred" } else { "" };
                (due.item.barcode.unwrap(), goes + barred)
            })
            .collect()
    }

    fn send(&self, from: BranchId, barcode: &str, day: i32) -> SentOnPlan {
        let command = RotationCommand::Send {
            from,
            items: vec![self.id(barcode)],
            at: at(day),
        };
        match self.act(command) {
            Ok(RotationOutput::Sent(sent)) => sent,
            other => panic!("{other:?}"),
        }
    }

    fn limit_transfers(&self, blocked: Vec<(BranchId, BranchId)>) {
        let policy = self.store.codes().unwrap().policies.first().unwrap().id;
        let limits = TransferLimitsChange {
            policy,
            blocked,
            read: None,
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetTransferLimits(limits)),
        )
        .unwrap();
    }

    fn limit_items(&self, limits: &[(BranchId, u32)]) {
        let policy = self.store.codes().unwrap().policies.first().unwrap().id;
        let limits = ItemLimitsChange {
            policy,
            limits: limits.to_vec(),
            read: None,
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetItemLimits(limits)),
        )
        .unwrap();
    }

    fn follow_item_limits(&self) {
        let command = CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ItemLimits),
            value: ChoiceValue::Boolean(true),
            row_version: self.store.circulation_row().unwrap().row_version,
            reason: None,
        };
        submit(&self.store, WriteCommand::CirculationSettings(command)).unwrap();
    }
}

fn details(name: &str, starts_again: bool, changes_home: bool) -> RotationDetails {
    RotationDetails {
        name: name.to_owned(),
        note: String::new(),
        starts_again,
        changes_home,
    }
}

const fn stage(id: Option<i64>, branch: BranchId, days: u16) -> StageEntry {
    StageEntry { id, branch, days }
}

/// Switches the module of the rotation, which starts off.
fn switch_module(store: &ElzevirStore, on: bool) {
    let modules = store.modules().unwrap();
    let state = modules
        .iter()
        .find(|state| state.module == Module::Rotation);
    let command = ModuleCommand::Switch {
        module: Module::Rotation,
        on,
        row_version: state.unwrap().row_version,
    };
    store.change_module(StaffId(0), command).unwrap();
}

/// A library with the module on.
fn rotating(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    switch_module(&library.store, true);
    library
}

fn due(barcode: &str, goes: &str) -> Vec<(String, String)> {
    vec![(barcode.to_owned(), goes.to_owned())]
}

#[test]
fn a_rotation_is_kept_and_what_is_wrong_with_it_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let library = rotating(&dir);
    library.item("0001", "B1");
    let Ok(RotationOutput::Rotation(rotation)) =
        library.act(RotationCommand::Add(details("Um", true, false)))
    else {
        panic!("no rotation");
    };
    assert_eq!(
        library.act(RotationCommand::Add(details(" um ", true, false))),
        Err(RotationRefusal::NameTaken)
    );
    let items = RotationCommand::AddItems {
        rotation,
        barcodes: vec!["0001".to_owned()],
        today: on(0),
    };
    assert_eq!(
        library.switch(rotation, true),
        Err(RotationRefusal::NoStage)
    );
    assert_eq!(library.act(items), Err(RotationRefusal::NoStage));
    let first = stage(None, library.central, 10);
    assert_eq!(
        library.set_stages(rotation, vec![stage(None, BranchId(99), 10)]),
        Err(RotationRefusal::UnknownStage)
    );
    library
        .set_stages(rotation, vec![first, stage(None, library.north, 20)])
        .unwrap();
    library.switch(rotation, true).unwrap();
    library.put(rotation, "0001", 0);

    // Somebody read it before it changed.
    let stale = RotationCommand::Remove {
        rotation,
        row_version: 1,
    };
    assert_eq!(library.act(stale), Err(RotationRefusal::Stale));
    // The order changes; the stage with the Item is not taken out, and the other one is.
    let kept = library.rotation(rotation).stages;
    let (central, north) = (kept[0].stage.id.0, kept[1].stage.id.0);
    assert_eq!((kept[0].items, kept[1].items), (1, 0));
    assert_eq!(
        library.set_stages(rotation, vec![stage(Some(north), library.north, 5)]),
        Err(RotationRefusal::StageInUse {
            branch: "Central".to_owned(),
            items: 1
        })
    );
    library
        .set_stages(rotation, vec![stage(Some(central), library.central, 15)])
        .unwrap();
    assert_eq!(
        library.set_stages(rotation, Vec::new()),
        Err(RotationRefusal::NoStage)
    );
    // Removing it leaves the Item where it stands.
    let row_version = library.rotation(rotation).row_version;
    library
        .act(RotationCommand::Remove {
            rotation,
            row_version,
        })
        .unwrap();
    assert_eq!(library.stands("0001"), "Central Central | none");
}

#[test]
fn an_item_goes_round_the_stages_and_keeps_its_home() {
    let dir = tempfile::tempdir().unwrap();
    let library = rotating(&dir);
    library.item("0001", "B1");
    library.item("0002", "B2");
    let rotation = library.round(true, false);
    library.put(rotation, "0001", 0);
    library.put(rotation, "0002", 0);
    assert_eq!(library.stands("0001"), "Central Central | 1 2027-02-01");
    // One that stands elsewhere is asked at the first stage at once.
    assert_eq!(
        library.due(library.north, 0),
        due("0002", "Central OutOfPlace")
    );
    assert_eq!(library.due(library.central, 9), []);
    assert_eq!(
        library.due(library.central, 10),
        due("0001", "Norte DaysOver")
    );

    let sent = library.send(library.central, "0001", 10);
    assert_eq!((sent.sent, sent.changed), (vec![library.id("0001")], 0));
    assert_eq!(
        library.stands("0001"),
        "Central Central | 2 waits | Norte StockrotationAdvance"
    );
    // A second desk finds it gone.
    assert_eq!(library.send(library.central, "0001", 10).changed, 1);
    assert_eq!(library.due(library.central, 10), []);

    library.checkin("0001", library.north, 12);
    assert_eq!(library.stands("0001"), "Central Norte | 2 2027-02-13");
    // Read there before its days are over, it stays, though its home is another.
    library.checkin("0001", library.north, 20);
    assert_eq!(library.stands("0001"), "Central Norte | 2 2027-02-13");
    library.checkin("0001", library.north, 32);
    assert_eq!(
        library.stands("0001"),
        "Central Norte | 3 waits | Sul StockrotationAdvance"
    );
    library.checkin("0001", library.south, 33);
    library.send(library.south, "0001", 63);
    assert_eq!(
        library.stands("0001"),
        "Central Sul | 1 waits | Central StockrotationAdvance"
    );
}

#[test]
fn a_plan_that_ends_sends_the_item_home_or_leaves_it_at_its_last_stage() {
    for (changes_home, stands, left) in [
        (
            false,
            "home Central",
            "Central Norte | none | Central ReturnToHome",
        ),
        (true, "stays", "Norte Norte | none"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = rotating(&dir);
        library.item("0001", "B1");
        let rotation = library.round(false, changes_home);
        let kept = library.rotation(rotation).stages;
        let keep = |seen: &elzevir_app::rotations::StageSeen| {
            stage(Some(seen.stage.id.0), seen.stage.branch, seen.stage.days)
        };
        library
            .set_stages(rotation, kept.iter().take(2).map(keep).collect())
            .unwrap();
        library.put(rotation, "0001", 0);
        library.send(library.central, "0001", 10);
        let home = if changes_home { "Norte" } else { "Central" };
        assert_eq!(
            library.stands("0001"),
            format!("{home} Central | 2 waits | Norte StockrotationAdvance")
        );
        library.checkin("0001", library.north, 11);
        assert_eq!(library.due(library.north, 30), []);
        assert_eq!(library.due(library.north, 31), due("0001", stands));
        library.send(library.north, "0001", 31);
        assert_eq!(library.stands("0001"), left);
    }
}

#[test]
fn a_loan_a_hold_and_a_transfer_limit_make_the_plan_wait() {
    let dir = tempfile::tempdir().unwrap();
    let library = rotating(&dir);
    let patron = library.patron("100", "Silva");
    library.item("0001", "B1");
    let rotation = library.round(true, false);
    library.put(rotation, "0001", 0);
    // On loan it stands on no shelf; at the desk it goes on.
    library.lend(patron, "0001");
    assert_eq!(library.due(library.central, 12), []);
    library.checkin("0001", library.central, 12);
    assert_eq!(
        library.stands("0001"),
        "Central Central | 2 waits | Norte StockrotationAdvance"
    );
    library.checkin("0001", library.north, 13);

    // No transfer from Norte to Sul: it is told, and stays due.
    library.limit_transfers(vec![(library.north, library.south)]);
    assert_eq!(
        library.due(library.north, 33),
        due("0001", "Sul DaysOver barred")
    );
    assert_eq!(library.send(library.north, "0001", 33).barred, 1);
    library.checkin("0001", library.north, 33);
    assert_eq!(library.stands("0001"), "Central Norte | 2 2027-02-14");
    library.limit_transfers(Vec::new());

    // A hold at Norte takes it, and the plan waits.
    let hold = library.hold(patron, "0001", library.north);
    assert_eq!(library.send(library.north, "0001", 33).held, 1);
    library.set_aside(hold, "0001", library.north, 33);
    assert_eq!(library.stands("0001"), "Central Norte | 2 2027-02-14");
    assert_eq!(library.due(library.north, 34), []);
}

#[test]
fn an_item_in_demand_stays_for_the_same_days_once_more() {
    let dir = tempfile::tempdir().unwrap();
    let library = rotating(&dir);
    library.item("0001", "B1");
    library.item("0002", "B2");
    let rotation = library.round(true, true);
    library.put(rotation, "0001", 0);
    library.put(rotation, "0002", 0);
    let keep = |barcode, day| {
        library.act(RotationCommand::KeepLonger {
            rotation,
            item: library.id(barcode),
            today: on(day),
        })
    };
    assert_eq!(keep("0002", 5), Err(RotationRefusal::NotArrived));
    keep("0001", 5).unwrap();
    assert_eq!(library.due(library.central, 19), []);
    assert_eq!(
        library.due(library.central, 20),
        due("0001", "Norte DaysOver")
    );
    keep("0001", 6).unwrap();
    assert_eq!(
        library.due(library.central, 10),
        due("0001", "Norte DaysOver")
    );
    // Asked while it leaves, it comes back, and its home with it.
    library.send(library.central, "0001", 10);
    assert_eq!(
        library.stands("0001"),
        "Norte Central | 2 waits | Norte StockrotationAdvance"
    );
    keep("0001", 11).unwrap();
    assert_eq!(library.stands("0001"), "Central Central | 1 2027-02-12");
}

#[test]
fn with_the_rotation_or_the_module_off_a_return_follows_its_own_rule() {
    let dir = tempfile::tempdir().unwrap();
    let library = rotating(&dir);
    library.item("0001", "B1");
    let rotation = library.round(true, false);
    library.put(rotation, "0001", 0);
    library.switch(rotation, false).unwrap();
    library.checkin("0001", library.central, 15);
    assert_eq!(library.due(library.central, 15), []);
    assert_eq!(library.stands("0001"), "Central Central | 1 2027-02-01");
    library.switch(rotation, true).unwrap();
    switch_module(&library.store, false);
    library.checkin("0001", library.north, 15);
    assert_eq!(
        library.stands("0001"),
        "Central Norte | 1 2027-02-01 | Central ReturnToHome"
    );
}

#[test]
fn a_deleted_item_leaves_its_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let library = rotating(&dir);
    library.item("0001", "B1");
    let rotation = library.round(true, false);
    library.put(rotation, "0001", 0);
    let id = library.id("0001");
    rusqlite::Connection::open(&library.path)
        .unwrap()
        .execute_batch(&format!(
            "PRAGMA foreign_keys = ON; DELETE FROM items WHERE id = {}",
            id.0
        ))
        .unwrap();
    assert_eq!(library.rotation(rotation).items(), 0);
}

#[test]
fn a_returned_item_goes_to_the_emptiest_branch_when_the_library_follows_the_limits() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for number in 1..=4 {
        library.item(&format!("000{number}"), "B1");
    }
    library.item("0005", "B2");
    let (central, north, south) = (library.central, library.north, library.south);
    // Recorded as "the emptiest wins", "the share counts, not the number" and "this branch has
    // no limit": three others here and one there.
    library.limit_items(&[(central, 4), (north, 4)]);
    library.checkin("0001", central, 1);
    assert_eq!(library.stands("0001"), "Central Central | none");
    library.follow_item_limits();
    library.checkin("0001", central, 1);
    assert_eq!(
        library.stands("0001"),
        "Central Central | none | Norte LibraryFloatLimit"
    );
    library.checkin("0001", north, 2);
    // Two there and three here: the next one goes too, and then both have as many.
    library.limit_items(&[(central, 10), (north, 2)]);
    library.checkin("0002", central, 3);
    assert_eq!(library.stands("0002"), "Central Central | none");
    library.limit_items(&[(north, 4)]);
    library.checkin("0002", central, 3);
    assert_eq!(library.stands("0002"), "Central Central | none");
    // A branch it may not go to is passed over for the next one.
    library.limit_items(&[(central, 4), (north, 400), (south, 4)]);
    library.limit_transfers(vec![(central, north)]);
    library.checkin("0002", central, 3);
    assert_eq!(
        library.stands("0002"),
        "Central Central | none | Sul LibraryFloatLimit"
    );
}
