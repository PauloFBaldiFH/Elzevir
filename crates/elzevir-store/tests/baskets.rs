// SPDX-License-Identifier: GPL-3.0-or-later
//! Baskets of orders through the writer (docs/specs/acquisitions/orders.md, items 1 to 4).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::accounts::SendId;
use elzevir_app::baskets::{
    BasketChangeRefusal, BasketCommand, BasketDeletion, BasketHeader, BasketId, BasketOutput,
    Baskets, BasketsError,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{
    ContractId, VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::basket::{BasketDraft, BasketRefusal, ItemsMade};
use elzevir_domain::acquisitions::contract::ContractDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const TODAY: Date = date(2027, 3, 10);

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

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    keeper: StaffId,
    buyer: StaffId,
    vendor: VendorId,
}

fn vendor(store: &ElzevirStore, keeper: StaffId, name: &str, active: bool) -> VendorId {
    let added = store
        .change(
            keeper,
            VendorCommand::Add(Vendor {
                name: name.to_owned(),
                active,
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

/// A store with two branches, a vendor, a keeper of vendors and contracts and a buyer.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');")
        .unwrap();
    let keeper = account(
        &store,
        "fornecedores",
        &[Permission::Vendors, Permission::Contracts],
    );
    let buyer = account(&store, "compras", &[Permission::Orders]);
    let vendor = vendor(&store, keeper, "Livraria Fictícia", true);
    Library {
        _dir: dir,
        store,
        keeper,
        buyer,
        vendor,
    }
}

fn header(name: &str) -> BasketHeader {
    BasketHeader {
        basket: BasketDraft {
            name: name.to_owned(),
            ..BasketDraft::default()
        },
        contract: None,
    }
}

fn add(
    library: &Library,
    actor: StaffId,
    header: BasketHeader,
) -> Result<BasketOutput, BasketsError> {
    library.store.change_baskets(
        actor,
        BasketCommand::Add {
            send: None,
            vendor: library.vendor,
            header,
            today: TODAY,
        },
    )
}

fn added(library: &Library, name: &str) -> BasketId {
    let Ok(BasketOutput::Saved { id, row_version: 1 }) = add(library, library.buyer, header(name))
    else {
        panic!("expected a basket")
    };
    id
}

fn refusal(result: Result<BasketOutput, BasketsError>) -> BasketChangeRefusal {
    match result {
        Err(BasketsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn contract(library: &Library, vendor: VendorId, end: Date) -> ContractId {
    let saved = library
        .store
        .change(
            library.keeper,
            VendorCommand::AddContract {
                vendor,
                contract: ContractDraft {
                    name: "Anual".to_owned(),
                    description: String::new(),
                    start: Some(date(2026, 1, 1)),
                    end: Some(end),
                },
            },
        )
        .unwrap();
    let VendorOutput::ContractSaved(id) = saved else {
        panic!("expected a contract, got {saved:?}")
    };
    id
}

#[test]
fn a_basket_is_kept_with_its_creator_day_and_fields() {
    let library = library();
    let mut full = header("  Livros 2027 ");
    full.basket.note = "Pedido do semestre".to_owned();
    full.basket.vendor_note = "Entregar na central".to_owned();
    full.basket.billing_branch = Some(BranchId(1));
    full.basket.delivery_branch = Some(BranchId(2));
    full.basket.managing_branch = Some(BranchId(1));
    full.basket.standing = true;
    full.basket.items_made = Some(ItemsMade::Receiving);
    let Ok(BasketOutput::Saved { id, row_version: 1 }) = add(&library, library.buyer, full) else {
        panic!("expected a basket")
    };
    let stored = library.store.basket(id).unwrap().unwrap();
    assert_eq!(stored.vendor, library.vendor);
    assert_eq!(stored.basket.name, "Livros 2027");
    assert_eq!(stored.basket.note, "Pedido do semestre");
    assert_eq!(stored.basket.vendor_note, "Entregar na central");
    assert_eq!(stored.basket.billing_branch, Some(BranchId(1)));
    assert_eq!(stored.basket.delivery_branch, Some(BranchId(2)));
    assert!(stored.basket.standing);
    assert_eq!(stored.basket.items_made, Some(ItemsMade::Receiving));
    assert_eq!(stored.creator, Some(library.buyer));
    assert_eq!(stored.created_on, TODAY);
    assert_eq!(stored.closed_on, None);
    assert!(stored.users.is_empty());
    let other = added(&library, "Periódicos");
    let lines = library.store.baskets(library.vendor).unwrap();
    assert_eq!(
        lines.iter().map(|line| line.id).collect::<Vec<_>>(),
        [other, id],
        "newest first"
    );
    assert!(library.store.basket(BasketId(99)).unwrap().is_none());
}

#[test]
fn a_basket_needs_an_active_vendor_known_branches_and_a_name() {
    let library = library();
    let asleep = vendor(&library.store, library.keeper, "Sebo Fictício", false);
    let to = |vendor: VendorId| BasketCommand::Add {
        send: None,
        vendor,
        header: header("Cesta"),
        today: TODAY,
    };
    assert_eq!(
        refusal(library.store.change_baskets(library.buyer, to(asleep))),
        BasketChangeRefusal::InactiveVendor
    );
    assert_eq!(
        refusal(
            library
                .store
                .change_baskets(library.buyer, to(VendorId(99)))
        ),
        BasketChangeRefusal::UnknownVendor(VendorId(99))
    );
    let mut far = header("Cesta");
    far.basket.delivery_branch = Some(BranchId(9));
    assert_eq!(
        refusal(add(&library, library.buyer, far)),
        BasketChangeRefusal::UnknownBranch(BranchId(9))
    );
    assert_eq!(
        refusal(add(&library, library.buyer, header("  "))),
        BasketChangeRefusal::Invalid(BasketRefusal::NameMissing)
    );
    assert!(library.store.baskets(library.vendor).unwrap().is_empty());
}

#[test]
fn a_basket_names_a_contract_of_its_vendor_in_force_and_keeps_an_ended_one() {
    let library = library();
    let current = contract(&library, library.vendor, date(2027, 12, 31));
    let ended = contract(&library, library.vendor, date(2027, 3, 9));
    let last_day = contract(&library, library.vendor, TODAY);
    let elsewhere = vendor(
        &library.store,
        library.keeper,
        "Distribuidora Fictícia",
        true,
    );
    let foreign = contract(&library, elsewhere, date(2027, 12, 31));
    let with = |contract: ContractId| BasketHeader {
        contract: Some(contract),
        ..header("Cesta")
    };
    assert_eq!(
        refusal(add(&library, library.buyer, with(ended))),
        BasketChangeRefusal::ContractEnded
    );
    assert_eq!(
        refusal(add(&library, library.buyer, with(foreign))),
        BasketChangeRefusal::UnknownContract(foreign)
    );
    // A contract is in force through its end day.
    assert!(add(&library, library.buyer, with(last_day)).is_ok());
    let Ok(BasketOutput::Saved { id, .. }) = add(&library, library.buyer, with(current)) else {
        panic!("expected a basket")
    };
    // Once the contract has ended, the basket keeps it on edit but takes no other ended one.
    let later = date(2028, 1, 10);
    let edit = |row_version: i64, header: BasketHeader| BasketCommand::Edit {
        id,
        row_version,
        header,
        today: later,
    };
    let kept = library
        .store
        .change_baskets(library.buyer, edit(1, with(current)));
    assert_eq!(kept, Ok(BasketOutput::Saved { id, row_version: 2 }));
    assert_eq!(
        refusal(
            library
                .store
                .change_baskets(library.buyer, edit(2, with(last_day)))
        ),
        BasketChangeRefusal::ContractEnded
    );
    // A contract or vendor that baskets name is not deleted
    // (docs/specs/acquisitions/vendors.md, items 7 and 22).
    assert_eq!(
        library
            .store
            .change(library.keeper, VendorCommand::DeleteContract(current)),
        Err(VendorsError::Refused(VendorChangeRefusal::ContractInUse {
            baskets: 1
        }))
    );
    assert_eq!(
        library.store.change(
            library.keeper,
            VendorCommand::Delete {
                id: library.vendor,
                row_version: 1,
            }
        ),
        Err(VendorsError::Refused(VendorChangeRefusal::HasBaskets {
            baskets: 2
        }))
    );
    assert!(
        library
            .store
            .change(library.keeper, VendorCommand::DeleteContract(ended))
            .is_ok()
    );
}

#[test]
fn only_its_creator_its_users_and_all_orders_manage_a_basket() {
    let library = library();
    let id = added(&library, "Livros");
    let colleague = account(&library.store, "colega", &[Permission::Orders]);
    let chief = account(&library.store, "chefia", &[Permission::AllOrders]);
    let rename = |row_version: i64, name: &str| BasketCommand::Edit {
        id,
        row_version,
        header: header(name),
        today: TODAY,
    };
    assert_eq!(
        refusal(library.store.change_baskets(colleague, rename(1, "Livros"))),
        BasketChangeRefusal::NotYours
    );
    let users = |row_version: i64, users: Vec<StaffId>| BasketCommand::SetUsers {
        id,
        row_version,
        users,
    };
    assert_eq!(
        refusal(
            library
                .store
                .change_baskets(colleague, users(1, vec![colleague]))
        ),
        BasketChangeRefusal::NotYours
    );
    assert_eq!(
        library
            .store
            .change_baskets(library.buyer, users(1, vec![colleague, colleague])),
        Ok(BasketOutput::Saved { id, row_version: 2 })
    );
    assert_eq!(
        library.store.basket(id).unwrap().unwrap().users,
        [colleague]
    );
    // A user may manage it now; `all_orders` always may.
    assert!(
        library
            .store
            .change_baskets(colleague, rename(2, "Livros 2027"))
            .is_ok()
    );
    assert!(
        library
            .store
            .change_baskets(chief, rename(3, "Livros 2028"))
            .is_ok()
    );
    assert_eq!(
        refusal(library.store.change_baskets(chief, rename(3, "Velha"))),
        BasketChangeRefusal::Stale
    );
    assert_eq!(
        refusal(
            library
                .store
                .change_baskets(chief, users(4, vec![StaffId(99)]))
        ),
        BasketChangeRefusal::UnknownStaff(StaffId(99))
    );
    assert_eq!(
        library.store.basket(id).unwrap().unwrap().users,
        [colleague]
    );
    let gone = BasketCommand::SetUsers {
        id: BasketId(99),
        row_version: 1,
        users: Vec::new(),
    };
    assert_eq!(
        refusal(library.store.change_baskets(chief, gone)),
        BasketChangeRefusal::Unknown(BasketId(99))
    );
}

/// A double click on "Save" of a new basket (orders.md, item 29; audit of rules, ACQ-6).
#[test]
fn a_new_basket_sent_twice_is_one_basket() {
    let library = library();
    let buyer = account(
        &library.store,
        "comprador",
        &[Permission::Orders, Permission::DeleteBaskets],
    );
    let send = |word: &str| {
        library.store.change_baskets(
            buyer,
            BasketCommand::Add {
                send: Some(SendId::of_terminal(&[word])),
                vendor: library.vendor,
                header: header("Livros de janeiro"),
                today: TODAY,
            },
        )
    };
    let Ok(BasketOutput::Saved { id, .. }) = send("first") else {
        panic!("expected a basket")
    };
    assert_eq!(refusal(send("first")), BasketChangeRefusal::AlreadySent(id));
    // Another form with the same words is another basket.
    let Ok(BasketOutput::Saved { id: other, .. }) = send("second") else {
        panic!("expected another basket")
    };
    assert_ne!(other, id);
    // The basket the form made is gone: the form sent again makes it.
    library
        .store
        .change_baskets(
            buyer,
            BasketCommand::Delete(BasketDeletion {
                id,
                row_version: 1,
                delete_records: false,
                at: TODAY.at(12, 0, 0, 0).in_tz("UTC").unwrap(),
            }),
        )
        .unwrap();
    assert!(matches!(send("first"), Ok(BasketOutput::Saved { .. })));
}
