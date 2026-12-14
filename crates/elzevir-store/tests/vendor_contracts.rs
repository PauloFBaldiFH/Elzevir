// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendors' contracts through the writer (docs/specs/acquisitions/vendors.md, items 21
//! and 22, test 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{
    ContractId, VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::contract::{ContractDraft, ContractRefusal};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

fn account(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, permission]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    match created {
        WriteOutput::StaffCreated(staff) => Some(staff),
        _ => None,
    }
    .unwrap()
}

/// A store with one vendor, a vendors keeper and a contracts keeper.
fn open(dir: &tempfile::TempDir) -> (ElzevirStore, VendorId, StaffId, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let vendors = account(&store, "fornecedores", Permission::Vendors);
    let contracts = account(&store, "contratos", Permission::Contracts);
    let added = store
        .change(
            vendors,
            VendorCommand::Add(Vendor {
                name: "Livraria Fictícia".to_owned(),
                active: true,
                notes: String::new(),
                contacts: Vec::new(),
                purchasing: Purchasing::new_vendor(),
            }),
        )
        .unwrap();
    let VendorOutput::Saved { id, .. } = added else {
        panic!("unexpected answer {added:?}")
    };
    (store, id, vendors, contracts)
}

fn draft(name: &str, start: (i16, i8, i8), end: (i16, i8, i8)) -> ContractDraft {
    ContractDraft {
        name: name.to_owned(),
        description: "Desconto de 10% em periódicos".to_owned(),
        start: Some(date(start.0, start.1, start.2)),
        end: Some(date(end.0, end.1, end.2)),
    }
}

fn refusal(result: Result<VendorOutput, VendorsError>) -> VendorChangeRefusal {
    match result.err() {
        Some(VendorsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_contract_is_stored_changed_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, _, staff) = open(&dir);
    let add = |contract: ContractDraft| {
        store.change(staff, VendorCommand::AddContract { vendor, contract })
    };
    let later = add(draft("Anual 2028", (2028, 1, 1), (2028, 12, 31))).unwrap();
    let first = add(draft("  Anual 2027 ", (2027, 1, 1), (2027, 12, 31))).unwrap();
    let VendorOutput::ContractSaved(first) = first else {
        panic!("unexpected answer {first:?}")
    };
    let listed = store.contracts(vendor).unwrap();
    let names: Vec<_> = listed
        .iter()
        .map(|stored| stored.contract.name.as_str())
        .collect();
    assert_eq!(names, ["Anual 2027", "Anual 2028"], "by start day, trimmed");
    assert_eq!(listed[0].id, first);
    assert_eq!(listed[0].vendor, vendor);
    assert_eq!(listed[0].contract.end, date(2027, 12, 31));
    assert!(matches!(later, VendorOutput::ContractSaved(_)));

    let changed = store
        .change(
            staff,
            VendorCommand::EditContract {
                id: first,
                contract: draft("Anual 2027 (renovado)", (2027, 2, 1), (2027, 6, 30)),
            },
        )
        .unwrap();
    assert_eq!(changed, VendorOutput::ContractSaved(first));
    let stored = store.contracts(vendor).unwrap().remove(0);
    assert_eq!(stored.contract.name, "Anual 2027 (renovado)");
    assert_eq!(stored.contract.start, date(2027, 2, 1));

    let deleted = store
        .change(staff, VendorCommand::DeleteContract(first))
        .unwrap();
    assert_eq!(deleted, VendorOutput::ContractDeleted(first));
    assert_eq!(store.contracts(vendor).unwrap().len(), 1);
    for command in [
        VendorCommand::DeleteContract(first),
        VendorCommand::EditContract {
            id: first,
            contract: draft("A", (2027, 1, 1), (2027, 1, 1)),
        },
    ] {
        assert_eq!(
            refusal(store.change(staff, command)),
            VendorChangeRefusal::UnknownContract(first)
        );
    }
    assert_eq!(
        refusal(store.change(
            staff,
            VendorCommand::AddContract {
                vendor: VendorId(999),
                contract: draft("A", (2027, 1, 1), (2027, 1, 1)),
            }
        )),
        VendorChangeRefusal::Unknown(VendorId(999))
    );
}

#[test]
fn bad_contracts_are_refused_and_name_the_field() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, _, staff) = open(&dir);
    let refused = |contract: ContractDraft| {
        refusal(store.change(staff, VendorCommand::AddContract { vendor, contract }))
    };
    let good = draft("Anual", (2027, 1, 1), (2027, 12, 31));
    assert_eq!(
        refused(draft("Anual", (2027, 12, 31), (2027, 1, 1))),
        VendorChangeRefusal::Contract(ContractRefusal::EndBeforeStart)
    );
    assert_eq!(
        refused(ContractDraft {
            end: None,
            ..good.clone()
        }),
        VendorChangeRefusal::Contract(ContractRefusal::EndMissing)
    );
    assert_eq!(
        refused(ContractDraft {
            start: None,
            ..good.clone()
        }),
        VendorChangeRefusal::Contract(ContractRefusal::StartMissing)
    );
    assert_eq!(
        refused(ContractDraft {
            name: " ".to_owned(),
            ..good.clone()
        }),
        VendorChangeRefusal::Contract(ContractRefusal::NameMissing)
    );
    assert_eq!(
        refused(ContractDraft {
            name: "c".repeat(51),
            ..good
        }),
        VendorChangeRefusal::Contract(ContractRefusal::NameTooLong)
    );
    assert!(store.contracts(vendor).unwrap().is_empty());
}

#[test]
fn each_permission_changes_only_its_own_records() {
    let dir = tempfile::tempdir().unwrap();
    let (store, vendor, vendors, contracts) = open(&dir);
    let contract = draft("Anual", (2027, 1, 1), (2027, 12, 31));
    let not_permitted = |staff: StaffId, command: VendorCommand| {
        let answer = store
            .submit_as(staff.0, WriteCommand::Vendors(command))
            .unwrap()
            .wait();
        assert_eq!(
            answer,
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
                if staff == vendors {
                    Permission::Contracts
                } else {
                    Permission::Vendors
                }
            )))
        );
    };
    not_permitted(
        vendors,
        VendorCommand::AddContract {
            vendor,
            contract: contract.clone(),
        },
    );
    not_permitted(
        vendors,
        VendorCommand::EditContract {
            id: ContractId(1),
            contract: contract.clone(),
        },
    );
    not_permitted(vendors, VendorCommand::DeleteContract(ContractId(1)));
    not_permitted(
        contracts,
        VendorCommand::Delete {
            id: vendor,
            row_version: 1,
        },
    );
    store
        .change(contracts, VendorCommand::AddContract { vendor, contract })
        .unwrap();

    // Deleting the vendor deletes its contracts, as Koha's foreign key does.
    let stored = store.vendor(vendor).unwrap().unwrap();
    store
        .change(
            vendors,
            VendorCommand::Delete {
                id: vendor,
                row_version: stored.row_version,
            },
        )
        .unwrap();
    assert!(store.contracts(vendor).unwrap().is_empty());
}
