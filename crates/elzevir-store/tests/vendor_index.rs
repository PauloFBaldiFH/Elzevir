// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendors' documents in the acquisitions' search index, kept by the effect outbox
//! (docs/specs/acquisitions/vendors.md, item 24, test 23).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Mutex;

use elzevir_app::acquisition_search::{
    AcquisitionBatch, AcquisitionIndex, LineQuery, VendorDocument, index_acquisitions_until,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::order_lines::LineId;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::SearchError;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::contract::ContractDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

/// An acquisitions index that keeps the vendors' documents in memory.
#[derive(Default)]
struct KeptIndex {
    cursor: Mutex<i64>,
    vendors: Mutex<BTreeMap<i64, VendorDocument>>,
}

impl AcquisitionIndex for KeptIndex {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(*self.cursor.lock().unwrap())
    }

    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
        let mut vendors = self.vendors.lock().unwrap();
        for id in batch.gone_vendors {
            vendors.remove(&id.0);
        }
        for document in batch.vendors {
            vendors.insert(document.id.0, document);
        }
        *self.cursor.lock().unwrap() = batch.cursor;
        Ok(())
    }

    fn find_suggestions(&self, _: &str) -> Result<Vec<SuggestionId>, SearchError> {
        Ok(Vec::new())
    }

    fn find_vendors(&self, _: &str, _: bool) -> Result<Vec<VendorId>, SearchError> {
        Ok(Vec::new())
    }

    fn find_lines(&self, _: &LineQuery) -> Result<Vec<LineId>, SearchError> {
        Ok(Vec::new())
    }

    fn find_invoices(&self, _: &str) -> Result<Vec<elzevir_app::invoices::InvoiceId>, SearchError> {
        Ok(Vec::new())
    }
}

impl KeptIndex {
    /// Indexes what the outbox holds; how many vendors were indexed or removed.
    fn catch_up(&self, store: &ElzevirStore) -> u64 {
        let report =
            index_acquisitions_until(store, store, self, NonZeroUsize::MIN, || false).unwrap();
        report.indexed + report.removed
    }

    fn kept(&self) -> Vec<(i64, String, Vec<String>, bool)> {
        self.vendors
            .lock()
            .unwrap()
            .values()
            .map(|d| (d.id.0, d.name.clone(), d.other_names.clone(), d.active))
            .collect()
    }
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    staff: StaffId,
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: "aquisicao".to_owned(),
                password_hash: String::new(),
                permissions: BTreeSet::from([
                    Permission::StaffInterface,
                    Permission::Vendors,
                    Permission::Contracts,
                ]),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::StaffCreated(staff) = created else {
            panic!("unexpected answer {created:?}")
        };
        Self { dir, store, staff }
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn change(&self, command: VendorCommand) -> VendorOutput {
        self.store.change(self.staff, command).unwrap()
    }

    fn add(&self, vendor: Vendor) -> (VendorId, i64) {
        match self.change(VendorCommand::Add(vendor)) {
            VendorOutput::Saved { id, row_version } => (id, row_version),
            other => panic!("unexpected answer {other:?}"),
        }
    }
}

fn vendor(name: &str, other_names: &[&str]) -> Vendor {
    let mut purchasing = Purchasing::new_vendor();
    purchasing.other_names = other_names.iter().map(|&n| n.to_owned()).collect();
    Vendor {
        name: name.to_owned(),
        active: true,
        notes: String::new(),
        contacts: Vec::new(),
        purchasing,
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|&n| n.to_owned()).collect()
}

#[test]
fn every_change_of_a_vendors_names_reaches_the_acquisitions_index() {
    let library = Library::open();
    let index = KeptIndex::default();
    index.catch_up(&library.store);
    let (exemplo, version) = library.add(vendor("Livraria Exemplo", &["Distribuidora Ação"]));
    let (antiga, _) = library.add(vendor("Papelaria Antiga", &[]));
    assert_eq!(index.catch_up(&library.store), 2);
    assert_eq!(
        index.kept(),
        [
            (
                exemplo.0,
                "Livraria Exemplo".to_owned(),
                names(&["Distribuidora Ação"]),
                true
            ),
            (antiga.0, "Papelaria Antiga".to_owned(), Vec::new(), true),
        ]
    );
    // New other names and the vendor's activity replace the document.
    let changed = Vendor {
        active: false,
        ..vendor("Livraria Exemplo", &["Edições Serra", "Exemplo Livros"])
    };
    library.change(VendorCommand::Edit {
        id: exemplo,
        row_version: version,
        vendor: changed,
    });
    assert_eq!(index.catch_up(&library.store), 1);
    assert_eq!(
        index.kept()[0],
        (
            exemplo.0,
            "Livraria Exemplo".to_owned(),
            names(&["Edições Serra", "Exemplo Livros"]),
            false
        )
    );
    // A contract leaves the names alone, so the vendor is not indexed again.
    let contract = ContractDraft {
        name: "Periódicos 2027".to_owned(),
        description: String::new(),
        start: Some(date(2027, 1, 1)),
        end: Some(date(2027, 12, 31)),
    };
    library.change(VendorCommand::AddContract {
        vendor: antiga,
        contract,
    });
    assert_eq!(index.catch_up(&library.store), 0);
    // A deleted vendor leaves the index.
    library.change(VendorCommand::Delete {
        id: antiga,
        row_version: 1,
    });
    assert_eq!(index.catch_up(&library.store), 1);
    assert_eq!(index.kept().len(), 1);
}

#[test]
fn vendors_stored_before_the_index_are_queued_once_by_its_migration() {
    let library = Library::open();
    let (exemplo, _) = library.add(vendor("Livraria Exemplo", &["Exemplo Livros"]));
    // As a database migrated before item 24: no reindex effects, no triggers.
    let connection = library.connection();
    connection
        .execute_batch(
            "DELETE FROM effect_outbox WHERE kind = 'acquisitions.reindex_vendor';
             DROP TRIGGER vendor_index_added;
             DROP TRIGGER vendor_index_changed;
             DROP TRIGGER vendor_index_removed;
             DROP TRIGGER vendor_index_other_name_added;
             DROP TRIGGER vendor_index_other_name_changed;
             DROP TRIGGER vendor_index_other_name_removed;",
        )
        .unwrap();
    let index = KeptIndex::default();
    index.catch_up(&library.store);
    assert_eq!(index.kept(), []);
    connection
        .execute_batch(include_str!("../src/vendor_index.sql"))
        .unwrap();
    index.catch_up(&library.store);
    assert_eq!(
        index.kept(),
        [(
            exemplo.0,
            "Livraria Exemplo".to_owned(),
            names(&["Exemplo Livros"]),
            true
        )]
    );
}
