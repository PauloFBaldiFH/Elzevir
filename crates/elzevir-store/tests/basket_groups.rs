// SPDX-License-Identifier: GPL-3.0-or-later
//! Basket groups through the writer (docs/specs/acquisitions/orders.md, item 9).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use elzevir_app::basket_groups::{
    BasketGroups, GroupChangeRefusal, GroupCommand, GroupId, GroupOutput, GroupsError,
    MAX_GROUP_BASKETS,
};
use elzevir_app::baskets::{BasketCommand, BasketHeader, BasketId, BasketOutput, Baskets};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::basket::BasketDraft;
use elzevir_domain::acquisitions::basket_group::{Delivery, GroupDraft, GroupRefusal};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const TODAY: Date = date(2027, 3, 10);

struct Library {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: ElzevirStore,
    grouper: StaffId,
    vendor: VendorId,
    other_vendor: VendorId,
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions
                .iter()
                .copied()
                .chain([Permission::StaffInterface])
                .collect::<BTreeSet<_>>(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn vendor(store: &ElzevirStore, keeper: StaffId, name: &str) -> VendorId {
    let added = store
        .change(
            keeper,
            VendorCommand::Add(Vendor {
                name: name.to_owned(),
                active: true,
                notes: String::new(),
                contacts: Vec::new(),
                purchasing: Purchasing::new_vendor(),
            }),
        )
        .unwrap();
    let VendorOutput::Saved { id, .. } = added else {
        panic!("expected a vendor, got {added:?}")
    };
    id
}

/// A store with two branches, two vendors and a buyer who groups baskets.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');")
        .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    let grouper = account(
        &store,
        "compras",
        &[Permission::Orders, Permission::BasketGroups],
    );
    let vendor_id = vendor(&store, keeper, "Livraria Fictícia");
    let other_vendor = vendor(&store, keeper, "Distribuidora Imaginária");
    Library {
        _dir: dir,
        path,
        store,
        grouper,
        vendor: vendor_id,
        other_vendor,
    }
}

/// A basket of `vendor`, closed when `closed`. Closing a basket needs a line, so the day
/// it closed is set on the row directly, as only the group's rules matter here.
fn basket(library: &Library, vendor: VendorId, name: &str, closed: bool) -> BasketId {
    let added = library
        .store
        .change_baskets(
            library.grouper,
            BasketCommand::Add {
                send: None,
                vendor,
                header: BasketHeader {
                    basket: BasketDraft {
                        name: name.to_owned(),
                        ..BasketDraft::default()
                    },
                    contract: None,
                },
                today: TODAY,
            },
        )
        .unwrap();
    let BasketOutput::Saved { id, .. } = added else {
        panic!("expected a basket, got {added:?}")
    };
    if closed {
        rusqlite::Connection::open(&library.path)
            .unwrap()
            .execute(
                "UPDATE baskets SET closed_on = '2027-03-10' WHERE id = ?1",
                [id.0],
            )
            .unwrap();
    }
    id
}

fn draft(name: &str) -> GroupDraft {
    GroupDraft {
        name: name.to_owned(),
        billing_branch: Some(BranchId(1)),
        delivery: Delivery::Place("Rua Fictícia, 100".to_owned()),
        delivery_comment: "Entregar de manhã".to_owned(),
    }
}

fn change(library: &Library, command: GroupCommand) -> Result<GroupOutput, GroupsError> {
    library.store.change_groups(library.grouper, command)
}

fn refusal(result: Result<GroupOutput, GroupsError>) -> GroupChangeRefusal {
    match result {
        Err(GroupsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn add(library: &Library, name: &str, baskets: Vec<BasketId>) -> GroupId {
    let added = change(
        library,
        GroupCommand::Add {
            vendor: library.vendor,
            group: draft(name),
            baskets,
            closed: false,
        },
    );
    let Ok(GroupOutput::Saved { id, row_version: 1 }) = added else {
        panic!("expected a new group, got {added:?}")
    };
    id
}

#[test]
fn a_group_is_saved_closed_reopened_and_deleted_and_its_baskets_stay() {
    let library = library();
    let first = basket(&library, library.vendor, "Março", true);
    let second = basket(&library, library.vendor, "Abril", true);
    let id = add(&library, "  Remessa de março  ", vec![second, first, first]);
    let stored = library.store.group(id).unwrap().unwrap();
    assert_eq!(stored.group.name, "Remessa de março");
    assert_eq!(stored.group.billing_branch, Some(BranchId(1)));
    assert_eq!(
        stored.group.delivery,
        Delivery::Place("Rua Fictícia, 100".to_owned())
    );
    assert_eq!(stored.baskets, [first, second]);
    assert!(!stored.closed);

    // Editing replaces the fields and the whole list.
    let edited = change(
        &library,
        GroupCommand::Edit {
            id,
            row_version: 1,
            group: GroupDraft {
                delivery: Delivery::Branch(BranchId(2)),
                ..draft("Remessa")
            },
            baskets: vec![second],
        },
    );
    assert_eq!(edited.unwrap(), GroupOutput::Saved { id, row_version: 2 });
    let stored = library.store.group(id).unwrap().unwrap();
    assert_eq!(stored.group.delivery, Delivery::Branch(BranchId(2)));
    assert_eq!(stored.baskets, [second]);

    let closed = change(&library, GroupCommand::Close { id, row_version: 2 });
    assert_eq!(closed.unwrap(), GroupOutput::Saved { id, row_version: 3 });
    let edit_closed = change(
        &library,
        GroupCommand::Edit {
            id,
            row_version: 3,
            group: draft("Outra"),
            baskets: vec![second],
        },
    );
    assert_eq!(refusal(edit_closed), GroupChangeRefusal::Closed);
    let close_again = change(&library, GroupCommand::Close { id, row_version: 3 });
    assert_eq!(refusal(close_again), GroupChangeRefusal::Closed);
    let reopened = change(&library, GroupCommand::Reopen { id, row_version: 3 });
    assert_eq!(reopened.unwrap(), GroupOutput::Saved { id, row_version: 4 });
    let reopen_again = change(&library, GroupCommand::Reopen { id, row_version: 4 });
    assert_eq!(refusal(reopen_again), GroupChangeRefusal::NotClosed);

    let stale = change(&library, GroupCommand::Delete { id, row_version: 3 });
    assert_eq!(refusal(stale), GroupChangeRefusal::Stale);
    let deleted = change(&library, GroupCommand::Delete { id, row_version: 4 });
    assert_eq!(deleted.unwrap(), GroupOutput::Deleted(id));
    assert_eq!(library.store.group(id).unwrap(), None);
    assert!(library.store.basket(second).unwrap().is_some());
    let gone = change(&library, GroupCommand::Delete { id, row_version: 4 });
    assert_eq!(refusal(gone), GroupChangeRefusal::Unknown(id));
}

#[test]
fn a_basket_moves_to_the_group_that_takes_it_and_groups_are_listed_open_first() {
    let library = library();
    let first = basket(&library, library.vendor, "Março", true);
    let second = basket(&library, library.vendor, "Abril", true);
    let older = add(&library, "Primeira", vec![first, second]);
    let newer = add(&library, "Segunda", vec![second]);
    assert_eq!(
        library.store.group(older).unwrap().unwrap().baskets,
        [first]
    );
    assert_eq!(
        library.store.group(newer).unwrap().unwrap().baskets,
        [second]
    );
    change(
        &library,
        GroupCommand::Close {
            id: older,
            row_version: 1,
        },
    )
    .unwrap();
    let listed: Vec<GroupId> = library
        .store
        .groups(library.vendor)
        .unwrap()
        .into_iter()
        .map(|group| group.id)
        .collect();
    assert_eq!(listed, [newer, older]);
    assert!(
        library
            .store
            .groups(library.other_vendor)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_group_takes_closed_baskets_of_its_vendor_and_known_branches() {
    let library = library();
    let open = basket(&library, library.vendor, "Aberta", false);
    let foreign = basket(&library, library.other_vendor, "Alheia", true);
    let closed = basket(&library, library.vendor, "Fechada", true);
    let with = |group: GroupDraft, baskets: Vec<BasketId>, vendor: VendorId| {
        change(
            &library,
            GroupCommand::Add {
                vendor,
                group,
                baskets,
                closed: false,
            },
        )
    };
    let cases = [
        (
            with(draft("Grupo"), vec![open], library.vendor),
            GroupChangeRefusal::BasketOpen(open),
        ),
        (
            with(draft("Grupo"), vec![foreign], library.vendor),
            GroupChangeRefusal::OtherVendor(foreign),
        ),
        (
            with(draft("Grupo"), vec![BasketId(999)], library.vendor),
            GroupChangeRefusal::UnknownBasket(BasketId(999)),
        ),
        (
            with(draft("Grupo"), vec![closed], VendorId(999)),
            GroupChangeRefusal::UnknownVendor(VendorId(999)),
        ),
        (
            with(
                GroupDraft {
                    billing_branch: Some(BranchId(9)),
                    ..draft("Grupo")
                },
                vec![closed],
                library.vendor,
            ),
            GroupChangeRefusal::UnknownBranch(BranchId(9)),
        ),
        (
            with(
                GroupDraft {
                    delivery: Delivery::Branch(BranchId(8)),
                    ..draft("Grupo")
                },
                vec![closed],
                library.vendor,
            ),
            GroupChangeRefusal::UnknownBranch(BranchId(8)),
        ),
        (
            with(draft("   "), vec![closed], library.vendor),
            GroupChangeRefusal::Invalid(GroupRefusal::NameMissing),
        ),
        (
            with(draft(&"g".repeat(51)), vec![closed], library.vendor),
            GroupChangeRefusal::Invalid(GroupRefusal::NameTooLong),
        ),
        (
            with(
                draft("Grupo"),
                vec![closed; MAX_GROUP_BASKETS + 1],
                library.vendor,
            ),
            GroupChangeRefusal::TooManyBaskets,
        ),
    ];
    for (result, expected) in cases {
        assert_eq!(refusal(result), expected);
    }
    assert!(library.store.groups(library.vendor).unwrap().is_empty());

    // A group may start empty, and closed at once (Koha: `closedbg`).
    let added = with(draft("Vazio"), Vec::new(), library.vendor);
    let Ok(GroupOutput::Saved { id, row_version: 1 }) = added else {
        panic!("expected a group, got {added:?}")
    };
    let stored = library.store.group(id).unwrap().unwrap();
    assert!(stored.baskets.is_empty());
    let shut = change(
        &library,
        GroupCommand::Add {
            vendor: library.vendor,
            group: draft("Fechado"),
            baskets: vec![closed],
            closed: true,
        },
    );
    let Ok(GroupOutput::Saved { id: shut, .. }) = shut else {
        panic!("expected a closed group, got {shut:?}")
    };
    assert!(library.store.group(shut).unwrap().unwrap().closed);
}

#[test]
fn deleting_a_basket_takes_it_out_of_its_group() {
    let library = library();
    let first = basket(&library, library.vendor, "Março", true);
    let id = add(&library, "Remessa", vec![first]);
    let deleter = account(
        &library.store,
        "chefia",
        &[Permission::AllOrders, Permission::DeleteBaskets],
    );
    let row_version = library.store.basket(first).unwrap().unwrap().row_version;
    library
        .store
        .change_baskets(
            deleter,
            BasketCommand::Delete(elzevir_app::baskets::BasketDeletion {
                id: first,
                row_version,
                delete_records: false,
                at: jiff::Timestamp::UNIX_EPOCH.in_tz("UTC").unwrap(),
            }),
        )
        .unwrap();
    assert!(library.store.group(id).unwrap().unwrap().baskets.is_empty());
}
