// SPDX-License-Identifier: GPL-3.0-or-later
//! Vendors and their contacts through the writer (docs/specs/acquisitions/vendors.md,
//! items 1 to 8, tests 1 to 7).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{
    VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::vendor::{Contact, ContactProblem, Vendor, VendorRefusal};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> (ElzevirStore, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "periodicos".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::Vendors]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    (store, staff)
}

fn contact(name: &str, email: &str) -> Contact {
    Contact {
        name: name.to_owned(),
        email: email.to_owned(),
        ..Contact::default()
    }
}

fn vendor(name: &str, contacts: Vec<Contact>) -> Vendor {
    Vendor {
        name: name.to_owned(),
        active: true,
        notes: "Assinaturas anuais".to_owned(),
        contacts,
        purchasing: elzevir_domain::acquisitions::purchasing::Purchasing::default(),
    }
}

fn saved(result: Result<VendorOutput, VendorsError>) -> (VendorId, i64) {
    match result {
        Ok(VendorOutput::Saved { id, row_version }) => (id, row_version),
        other => panic!("expected a saved vendor, got {other:?}"),
    }
}

fn refusal(result: Result<VendorOutput, VendorsError>) -> VendorChangeRefusal {
    match result {
        Err(VendorsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_vendor_keeps_its_contacts_in_order_and_saving_replaces_them() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let claims = Contact {
        serial_claims: true,
        serials_primary: true,
        ..contact("Reclamações", "reclamacoes@example.org")
    };
    let (id, version) = saved(store.change(
        staff,
        VendorCommand::Add(vendor(
            "Agência Sul",
            vec![contact("Ana Souza", "ana@example.org"), claims.clone()],
        )),
    ));
    let read = store.vendor(id).unwrap().unwrap();
    assert_eq!(read.row_version, version);
    let names: Vec<_> = read
        .vendor
        .contacts
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["Ana Souza", "Reclamações"]);
    assert_eq!(read.vendor.contacts[1], claims);

    let (_, edited) = saved(store.change(
        staff,
        VendorCommand::Edit {
            id,
            row_version: version,
            vendor: Vendor {
                active: false,
                ..vendor("Agência Sul Ltda.", vec![claims])
            },
        },
    ));
    let read = store.vendor(id).unwrap().unwrap();
    assert_eq!(read.row_version, edited);
    assert_eq!(read.vendor.name, "Agência Sul Ltda.");
    assert!(!read.vendor.active);
    assert_eq!(read.vendor.contacts.len(), 1);
    let listed = store.vendors().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].contacts, 1);
    assert!(!listed[0].active);
}

#[test]
fn empty_rows_are_dropped_and_rows_with_only_a_flag_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let only_flag = Contact {
        serials_primary: true,
        ..Contact::default()
    };
    let (id, _) = saved(store.change(
        staff,
        VendorCommand::Add(vendor(
            "Livraria Centro",
            vec![Contact::default(), only_flag.clone()],
        )),
    ));
    assert_eq!(
        store.vendor(id).unwrap().unwrap().vendor.contacts,
        [only_flag]
    );
}

#[test]
fn contacts_that_break_a_rule_are_refused_by_row() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let claims_without_email = Contact {
        serial_claims: true,
        ..contact("Balcão", "")
    };
    let primary = Contact {
        serials_primary: true,
        ..contact("Ana", "ana@example.org")
    };
    let cases = [
        (
            vec![contact("Ana", "ana@example.org"), claims_without_email],
            2,
            ContactProblem::ClaimsWithoutEmail,
        ),
        (
            vec![contact("Ana", "ana.example.org")],
            1,
            ContactProblem::Email,
        ),
        (
            vec![primary.clone(), primary],
            2,
            ContactProblem::SecondPrimary,
        ),
    ];
    for (contacts, row, problem) in cases {
        assert_eq!(
            refusal(store.change(staff, VendorCommand::Add(vendor("Editora", contacts)))),
            VendorChangeRefusal::Invalid(VendorRefusal::Contact { row, problem })
        );
    }
    assert!(store.vendors().unwrap().is_empty());
}

#[test]
fn limits_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let add = |vendor: Vendor| refusal(store.change(staff, VendorCommand::Add(vendor)));
    assert_eq!(
        add(vendor(&"n".repeat(201), Vec::new())),
        VendorChangeRefusal::Invalid(VendorRefusal::NameTooLong)
    );
    assert_eq!(
        add(vendor(" ", Vec::new())),
        VendorChangeRefusal::Invalid(VendorRefusal::NameMissing)
    );
    assert_eq!(
        add(vendor("Editora", vec![contact("Ana", "a@example.org"); 51])),
        VendorChangeRefusal::Invalid(VendorRefusal::TooManyContacts { count: 51 })
    );
    assert_eq!(
        add(Vendor {
            notes: "n".repeat(2_001),
            ..vendor("Editora", Vec::new())
        }),
        VendorChangeRefusal::Invalid(VendorRefusal::NotesTooLong)
    );
    let (id, _) = saved(store.change(
        staff,
        VendorCommand::Add(vendor(
            &"n".repeat(200),
            vec![contact("Ana", "a@example.org"); 50],
        )),
    ));
    assert_eq!(store.vendor(id).unwrap().unwrap().vendor.contacts.len(), 50);
}

#[test]
fn a_change_made_on_an_old_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (id, first) = saved(store.change(staff, VendorCommand::Add(vendor("Editora", Vec::new()))));
    let edit = |row_version: i64, name: &str| {
        store.change(
            staff,
            VendorCommand::Edit {
                id,
                row_version,
                vendor: vendor(name, Vec::new()),
            },
        )
    };
    let (_, second) = saved(edit(first, "Editora Norte"));
    assert_eq!(
        refusal(edit(first, "Editora Sul")),
        VendorChangeRefusal::Stale
    );
    assert_eq!(
        refusal(store.change(
            staff,
            VendorCommand::Delete {
                id,
                row_version: first
            }
        )),
        VendorChangeRefusal::Stale
    );
    saved(edit(second, "Editora Sul"));
    assert_eq!(
        store.vendor(id).unwrap().unwrap().vendor.name,
        "Editora Sul"
    );
}

#[test]
fn deleting_a_vendor_takes_its_contacts_and_unknown_ones_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (id, version) = saved(store.change(
        staff,
        VendorCommand::Add(vendor("Editora", vec![contact("Ana", "a@example.org")])),
    ));
    assert_eq!(
        store
            .change(
                staff,
                VendorCommand::Delete {
                    id,
                    row_version: version
                }
            )
            .unwrap(),
        VendorOutput::Deleted(id)
    );
    assert!(store.vendor(id).unwrap().is_none());
    assert!(store.vendors().unwrap().is_empty());
    assert_eq!(
        refusal(store.change(
            staff,
            VendorCommand::Delete {
                id,
                row_version: version
            }
        )),
        VendorChangeRefusal::Unknown(id)
    );
}

/// B10 of the code audit: the new vendor got the number of the deleted one, and its History
/// opened with the other's past.
#[test]
fn a_new_vendor_never_gets_the_number_of_a_deleted_one() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let add = |name| saved(store.change(staff, VendorCommand::Add(vendor(name, Vec::new()))));
    let (old, row_version) = add("Editora");
    store
        .change(
            staff,
            VendorCommand::Delete {
                id: old,
                row_version,
            },
        )
        .unwrap();
    let (new, _) = add("Livraria");
    assert_ne!(new, old);
    let past: Vec<String> = store
        .readers()
        .read(|c| {
            c.prepare(
                "SELECT l.kind FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                 WHERE e.entity_kind = ?1 AND e.entity_id = ?2 ORDER BY l.seq",
            )?
            .query_map(
                [
                    elzevir_app::audit_entities::AuditEntity::Vendor.number(),
                    new.0,
                ],
                |row| row.get(0),
            )?
            .collect::<Result<_, _>>()
        })
        .unwrap();
    assert_eq!(past.len(), 1, "{past:?}");
}

#[test]
fn the_list_is_by_name_without_regard_to_case() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    for name in ["editora Beta", "Agência", "Editora alfa", "agência"] {
        saved(store.change(staff, VendorCommand::Add(vendor(name, Vec::new()))));
    }
    let names: Vec<_> = store
        .vendors()
        .unwrap()
        .into_iter()
        .map(|line| line.name)
        .collect();
    assert_eq!(
        names,
        ["Agência", "agência", "Editora alfa", "editora Beta"]
    );
}
