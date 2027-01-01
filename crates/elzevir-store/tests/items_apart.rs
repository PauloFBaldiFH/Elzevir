// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a library keeps to who works at their home branch, through the real command
//! handler (docs/specs/operations/staff-profiles.md, item 42e; evolution roadmap item
//! R-02), with two fictitious branches.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::batch::{ItemSet, ItemsChange};
use elzevir_app::branch_groups::{BranchGroupChange, BranchGroupId, GroupContent};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_app::item_list::{ItemListChange, ItemResult, ListSet};
use elzevir_app::item_move::ItemMove;
use elzevir_app::item_status::{ItemStatusChange, ItemStatusRefusal, StatusKind};
use elzevir_app::items::{
    ItemColumn, ItemGridSource, ItemRow, ItemsUpdate, RowProblem, RowRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_marc::Limits;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

/// A title with one Item of each branch, and an account that works at the first only.
struct Network {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    desk: StaffId,
    instance: InstanceId,
    here: BranchId,
    there: BranchId,
    ours: ItemId,
    theirs: ItemId,
}

fn network() -> Network {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let sent = |command| store.submit(command).unwrap().wait().unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let branches = codes.branches.into_iter();
    let types = codes.item_types.into_iter();
    for (table, code) in branches
        .map(|code| (CodeTable::Branch, code))
        .chain(types.map(|code| (CodeTable::ItemType, code)))
    {
        sent(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                name: code.clone(),
                code,
            },
        ])));
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    let account = |login: &str, permissions: &[Permission]| {
        let created = sent(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions.iter().copied().collect(),
        }));
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected an account, got {created:?}")
        };
        id
    };
    let manager = account(
        "gestora",
        &[Permission::StaffInterface, Permission::StaffAccounts],
    );
    let desk = account(
        "catalogo",
        &[
            Permission::StaffInterface,
            Permission::Cataloguing,
            Permission::DeleteItems,
            Permission::DeleteRecords,
            Permission::OperateDesk,
            Permission::CirculationBackOffice,
        ],
    );
    let created = sent(WriteCommand::Catalog(CatalogCommand::CreateBranch {
        name: "Leste".to_owned(),
    }));
    let WriteOutput::Catalog(CatalogOutput::Branch(there)) = created else {
        panic!("expected a branch, got {created:?}")
    };
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (instance, ours, theirs, here) = database
        .query_row(
            "SELECT instance_id, min(id), max(id), min(home_branch) FROM items
             GROUP BY instance_id HAVING count(*) = 2 AND count(DISTINCT home_branch) = 1
             ORDER BY instance_id LIMIT 1",
            [],
            |row| {
                Ok((
                    InstanceId(row.get(0)?),
                    ItemId(row.get(1)?),
                    ItemId(row.get(2)?),
                    BranchId(row.get(3)?),
                ))
            },
        )
        .unwrap();
    database
        .execute(
            "UPDATE items SET home_branch = ?1, sublocation_id = NULL, collection_id = NULL
             WHERE id = ?2",
            [there.0, theirs.0],
        )
        .unwrap();
    store
        .change(
            manager,
            ProfileCommand::SetReach {
                staff: desk,
                reach: Reach::Only([here].into()),
            },
        )
        .unwrap();
    Network {
        dir,
        store,
        desk,
        instance,
        here,
        there,
        ours,
        theirs,
    }
}

impl Network {
    fn keep_items_apart(&self) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute("UPDATE staff_settings SET branches_kept_apart = 1", [])
            .unwrap();
    }

    fn send(&self, command: WriteCommand) -> Result<WriteOutput, WriteRefusal> {
        match self.store.submit_as(self.desk.0, command).unwrap().wait() {
            Ok(done) => Ok(done),
            Err(CommandFailed::Rejected(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn catalog(&self, command: CatalogCommand) -> Result<CatalogOutput, CatalogRefusal> {
        match self.send(WriteCommand::Catalog(command)) {
            Ok(WriteOutput::Catalog(done)) => Ok(done),
            Err(WriteRefusal::Catalog(refusal)) => Err(refusal),
            other => panic!("not an answer of the catalog: {other:?}"),
        }
    }

    /// The grid saved with `change` made to each Item's row, as the screen sends them all.
    fn save(&self, change: impl Fn(&mut ItemRow)) -> Result<CatalogOutput, CatalogRefusal> {
        let rows = self
            .store
            .grid_items(self.instance)
            .unwrap()
            .into_iter()
            .map(|item| {
                let mut row = ItemRow {
                    id: Some(item.id),
                    fields: item.fields,
                    replacement_price: elzevir_app::items::ReplacementPrice::Kept,
                };
                change(&mut row);
                row
            })
            .collect();
        self.catalog(CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: self.instance,
            row_version: self.version(),
            rows,
            automatic: None,
        })))
    }

    fn version(&self) -> i64 {
        self.store.instance(self.instance).unwrap().unwrap().version
    }

    fn status(&self, item: ItemId) -> Result<WriteOutput, WriteRefusal> {
        self.send(WriteCommand::Circulation(
            CirculationCommand::SetItemStatus(ItemStatusChange {
                desk: None,
                item,
                kind: StatusKind::Damaged,
                from: 0,
                to: 1,
                at: now(),
                price: None,
            }),
        ))
    }
}

fn now() -> jiff::Zoned {
    "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn refused_row(row: usize, column: ItemColumn) -> CatalogRefusal {
    CatalogRefusal::ItemRows(vec![RowRefusal {
        row,
        column,
        problem: RowProblem::OtherBranch,
    }])
}

#[test]
fn the_grid_saves_the_items_of_the_accounts_branch_and_refuses_the_others() {
    let network = network();
    let note = |item: ItemId| {
        move |row: &mut ItemRow| {
            if row.id == Some(item) {
                row.fields.copy_number = Some("ex. 9".to_owned());
            }
        }
    };
    // Off, as every library starts: nothing is refused.
    network.save(note(network.theirs)).unwrap();
    network.keep_items_apart();
    // The row of the other branch goes along as it is.
    network.save(note(network.ours)).unwrap();
    let theirs = |row: &mut ItemRow| {
        if row.id == Some(network.theirs) {
            row.fields.copy_number = None;
        }
    };
    assert_eq!(
        network.save(theirs).unwrap_err(),
        refused_row(1, ItemColumn::Row)
    );
    // Nor does an Item leave for a branch where the account does not work.
    let away = |row: &mut ItemRow| {
        if row.id == Some(network.ours) {
            row.fields.home_branch = network.there;
            row.fields.location = None;
            row.fields.collection = None;
        }
    };
    assert_eq!(
        network.save(away).unwrap_err(),
        refused_row(0, ItemColumn::HomeBranch)
    );
}

#[test]
fn lists_and_batches_say_which_items_are_of_another_branch() {
    let network = network();
    network.keep_items_apart();
    let both = vec![network.ours, network.theirs];
    let set = vec![ListSet::HoldingBranch(network.here)];
    let change = ItemListChange::new(both, set, now()).unwrap();
    let CatalogOutput::ItemListChanged(outcomes) = network
        .catalog(CatalogCommand::ChangeItemList(Box::new(change)))
        .unwrap()
    else {
        panic!("not a list change")
    };
    let theirs = outcomes
        .iter()
        .find(|outcome| outcome.item == network.theirs)
        .unwrap();
    assert_eq!(
        theirs.result,
        ItemResult::Refused {
            problems: vec![(ItemColumn::Row, RowProblem::OtherBranch)]
        }
    );
    assert!(outcomes.iter().any(|outcome| {
        outcome.item == network.ours && !matches!(outcome.result, ItemResult::Refused { .. })
    }));

    let refused = network
        .catalog(CatalogCommand::ChangeItems(Box::new(ItemsChange {
            instances: vec![network.instance],
            set: vec![ItemSet::HoldingBranch(network.here)],
        })))
        .unwrap_err();
    let CatalogRefusal::BatchItems(items) = refused else {
        panic!("not a refused batch: {refused:?}")
    };
    assert_eq!(items.len(), 1);
    assert!(
        items
            .iter()
            .all(|item| { item.item == network.theirs && item.problem == RowProblem::OtherBranch })
    );
}

#[test]
fn an_item_of_another_branch_is_not_deleted_moved_or_marked() {
    let network = network();
    network.keep_items_apart();
    let refused = CirculationRefusal::ItemStatus(ItemStatusRefusal::OtherBranch);
    assert_eq!(
        network.status(network.theirs),
        Err(WriteRefusal::Circulation(refused))
    );
    network.status(network.ours).unwrap();

    let elsewhere = InstanceId(network.instance.0 + 1);
    let moved = network.catalog(CatalogCommand::MoveItem(ItemMove {
        item: network.theirs,
        version: network.version(),
        to: elsewhere,
    }));
    assert_eq!(moved, Err(refused_row(0, ItemColumn::Row)));

    let CatalogOutput::ItemsDeleted(deleted) = network
        .catalog(CatalogCommand::DeleteItems(
            ItemDeletion::new(vec![network.ours, network.theirs]).unwrap(),
        ))
        .unwrap()
    else {
        panic!("not a deletion")
    };
    let results: Vec<_> = deleted.items.iter().map(|outcome| outcome.result).collect();
    assert_eq!(
        results,
        [
            DeletedResult::Deleted,
            DeletedResult::Refused(DeleteRefusal::OtherBranch),
        ]
    );
}

/// A group of branches that changes only its own Items (branch-groups.md, item 11c).
///
/// Koha: `Koha::Patron::can_edit_items_from`, with `ft_limit_item_editing`.
#[test]
fn a_group_keeps_its_items_to_who_works_in_it() {
    let network = network();
    let group = |id: i64, branches: &[BranchId], marked: bool| {
        let content = GroupContent {
            name: format!("Group {id}"),
            holds: false,
            returns: false,
            public_search: false,
            staff_search: false,
            patrons_seen: false,
            items_changed: marked,
            branches: branches.to_vec(),
        };
        let change = if id == 0 {
            BranchGroupChange::Create(content)
        } else {
            BranchGroupChange::Update {
                group: BranchGroupId(id),
                content,
            }
        };
        let command = WriteCommand::Circulation(CirculationCommand::ChangeBranchGroup(change));
        network.store.submit(command).unwrap().wait().unwrap();
    };
    let refused = Err(WriteRefusal::Circulation(CirculationRefusal::ItemStatus(
        ItemStatusRefusal::OtherBranch,
    )));
    // A group of another branch limits nobody here.
    group(0, &[network.there], true);
    network.status(network.theirs).unwrap();
    group(1, &[network.here], true);
    assert_eq!(network.status(network.theirs), refused);
    // Once their branch is in the group, the Item is of the group. It is marked already, so
    // the change is refused for that and not for the branch.
    group(1, &[network.here, network.there], true);
    let marked = network.status(network.theirs);
    assert!(marked.is_err() && marked != refused, "{marked:?}");
    // Branches kept apart come first.
    network.keep_items_apart();
    assert_eq!(network.status(network.theirs), refused);
}
