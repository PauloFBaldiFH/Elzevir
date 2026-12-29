// SPDX-License-Identifier: GPL-3.0-or-later
//! The invoices' documents in the acquisitions' search index, kept by the effect outbox
//! (docs/specs/acquisitions/receiving.md, item 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Mutex;

use elzevir_app::acquisition_search::{
    AcquisitionBatch, AcquisitionIndex, InvoiceDocument, LineQuery, index_acquisitions_until,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices,
    InvoicesError,
};
use elzevir_app::order_line_items::OrderItems;
use elzevir_app::order_lines::LineId;
use elzevir_app::order_receipts::{LineReceipt, ReceiptPrice};
use elzevir_app::purchase_fields::{
    FieldPlace, FieldValue, HeldValue, PurchaseField, PurchaseFieldCommand, PurchaseFieldId,
    PurchaseFieldKind, PurchaseFieldRefusal, PurchaseFields, PurchaseFieldsError,
};
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::SearchError;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::InvoiceDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::IdentifierKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

/// An acquisitions index that keeps the invoices' documents in memory.
#[derive(Default)]
struct KeptIndex {
    cursor: Mutex<i64>,
    invoices: Mutex<BTreeMap<i64, InvoiceDocument>>,
}

impl AcquisitionIndex for KeptIndex {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(*self.cursor.lock().unwrap())
    }

    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
        let mut invoices = self.invoices.lock().unwrap();
        for id in batch.gone_invoices {
            invoices.remove(&id.0);
        }
        for document in batch.invoices {
            invoices.insert(document.id.0, document);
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

    fn find_invoices(&self, _: &str) -> Result<Vec<InvoiceId>, SearchError> {
        Ok(Vec::new())
    }
}

impl KeptIndex {
    fn catch_up(&self, store: &ElzevirStore) {
        index_acquisitions_until(store, store, self, NonZeroUsize::MIN, || false).unwrap();
    }

    fn kept(&self, invoice: InvoiceId) -> Option<InvoiceDocument> {
        self.invoices.lock().unwrap().get(&invoice.0).cloned()
    }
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

fn ten() -> Amount {
    Amount::parse("10", DecimalMark::Point).unwrap()
}

/// A store with a vendor, one ordered line of a record with an ISBN, and the
/// accounts that keep vendors and invoices.
fn library(dir: &std::path::Path) -> (ElzevirStore, StaffId, StaffId, VendorId) {
    let store = ElzevirStore::open(
        &dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    let clerk = account(
        &store,
        "notas",
        &[
            Permission::Invoices,
            Permission::DeleteInvoices,
            Permission::MergeInvoices,
            Permission::ReceiveOrders,
        ],
    );
    let VendorOutput::Saved { id: vendor, .. } = Vendors::change(
        &store,
        keeper,
        VendorCommand::Add(Vendor {
            name: "Agência Alfa".to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::new_vendor(),
        }),
    )
    .unwrap() else {
        panic!("expected a vendor")
    };
    let connection = Connection::open(dir.join("elzevir.db")).unwrap();
    connection
        .execute_batch(&format!(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO works (id, title) VALUES (1, 'Rios do interior');
             INSERT INTO instances (id, work_id, title, publisher)
                 VALUES (10, 1, 'Rios do interior', 'Editora Serra');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing)
                 VALUES (1, {vendor}, 'Cesta 1', '2027-01-02', '2027-01-03', 0);
             INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, rate,
                 list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                 estimated, unit, retail_tax_included, retail_tax_excluded,
                 estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                 unit_tax_excluded, tax_value, status, created_on)
                 VALUES (1, 1, 10, 1, 2, 100000, 0, 10000000, 0, 0, 10000000, 10000000,
                     10000000, 10000000, 10000000, 10000000, 10000000, 10000000, 10000000,
                     10000000, 0, 'ordered', '2027-01-02');",
            vendor = vendor.0
        ))
        .unwrap();
    connection
        .execute(
            "INSERT INTO instance_identifiers (instance_id, position, kind, value)
             VALUES (10, 1, ?1, '85-7232-040-x')",
            [i64::from(IdentifierKind::Isbn.code())],
        )
        .unwrap();
    (store, keeper, clerk, vendor)
}

/// One copy of line 1 received on `invoice`.
fn received(store: &ElzevirStore, clerk: StaffId, invoice: InvoiceId) {
    store
        .change_invoices(
            clerk,
            InvoiceCommand::Receive(Box::new(LineReceipt {
                branches: None,
                line: LineId(1),
                line_version: 1,
                invoice,
                invoice_version: 1,
                copies: 1,
                received_on: date(2027, 1, 5),
                today: None,
                early: false,
                fund: FundId(1),
                price: ReceiptPrice::Local(ten()),
                tax_rate: TaxRate::from_ten_thousandths(0).unwrap(),
                replacement: ten(),
                note: String::new(),
                rounding: PriceRounding::Exact,
                items: Vec::new(),
                item_status: ItemStatusChange::Available,
                made: OrderItems::Unchecked,
                suggestion: None,
            })),
        )
        .unwrap();
}

#[test]
fn an_invoice_is_indexed_with_its_vendor_and_the_records_received_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let (store, keeper, clerk, vendor) = library(dir.path());
    let add = |number: &str| {
        let InvoiceOutput::Saved { id, .. } = store
            .change_invoices(
                clerk,
                InvoiceCommand::Add {
                    vendor,
                    header: InvoiceHeader {
                        invoice: InvoiceDraft {
                            number: number.to_owned(),
                            ..InvoiceDraft::default()
                        },
                        shipping_fund: None,
                    },
                },
            )
            .unwrap()
        else {
            panic!("expected an invoice")
        };
        id
    };
    let first = add("NF 100");
    let second = add("NF 200");
    let index = KeptIndex::default();
    index.catch_up(&store);
    let kept = index.kept(first).unwrap();
    assert_eq!(
        (kept.number.as_str(), kept.vendor_name.as_str()),
        ("NF 100", "Agência Alfa")
    );
    assert!(kept.records.is_empty() && kept.isbns.is_empty());

    // A copy received on the first brings its record's title, publisher and ISBN.
    received(&store, clerk, first);
    index.catch_up(&store);
    let kept = index.kept(first).unwrap();
    assert_eq!(kept.records, ["Rios do interior", "Editora Serra"]);
    assert_eq!(kept.isbns, ["857232040X"]);
    assert!(index.kept(second).unwrap().records.is_empty());

    // Renaming the vendor reindexes its invoices; deleting one removes it.
    let stored = Vendors::vendor(&store, vendor).unwrap().unwrap();
    Vendors::change(
        &store,
        keeper,
        VendorCommand::Edit {
            id: vendor,
            row_version: stored.row_version,
            vendor: Vendor {
                name: "Agência Alfa Ltda".to_owned(),
                ..stored.vendor
            },
        },
    )
    .unwrap();
    store
        .change_invoices(
            clerk,
            InvoiceCommand::Delete {
                id: second,
                row_version: 1,
            },
        )
        .unwrap();
    index.catch_up(&store);
    assert_eq!(index.kept(first).unwrap().vendor_name, "Agência Alfa Ltda");
    assert_eq!(index.kept(second), None);
}

/// A new invoice of `vendor` with `number`.
fn invoice(store: &ElzevirStore, clerk: StaffId, vendor: VendorId, number: &str) -> InvoiceId {
    let InvoiceOutput::Saved { id, .. } = store
        .change_invoices(
            clerk,
            InvoiceCommand::Add {
                vendor,
                header: header(number),
            },
        )
        .unwrap()
    else {
        panic!("expected an invoice")
    };
    id
}

fn header(number: &str) -> InvoiceHeader {
    InvoiceHeader {
        invoice: InvoiceDraft {
            number: number.to_owned(),
            ..InvoiceDraft::default()
        },
        shipping_fund: None,
    }
}

fn version(store: &ElzevirStore, id: InvoiceId) -> i64 {
    Invoices::invoice(store, id).unwrap().unwrap().row_version
}

/// A new field of invoices named `name`.
fn field(store: &ElzevirStore, clerk: StaffId, name: &str, repeatable: bool) -> PurchaseFieldId {
    let field = PurchaseField {
        place: FieldPlace::Invoice,
        name: name.to_owned(),
        kind: PurchaseFieldKind::Text,
        repeatable,
        searchable: true,
    };
    store
        .change_fields(Some(clerk), PurchaseFieldCommand::Add(field))
        .unwrap();
    let fields = store.purchase_fields().unwrap();
    fields
        .iter()
        .find(|stored| stored.field.name == name)
        .unwrap()
        .id
}

/// Fills the fields of `invoice` with `values`.
fn fill(
    store: &ElzevirStore,
    clerk: StaffId,
    invoice: InvoiceId,
    values: &[(PurchaseFieldId, &str)],
) {
    let command = PurchaseFieldCommand::Fill {
        owner: PurchaseOwner::Invoice(invoice),
        row_version: version(store, invoice),
        values: values
            .iter()
            .map(|(field, text)| FieldValue {
                field: *field,
                value: HeldValue::Text((*text).to_owned()),
            })
            .collect(),
    };
    store.change_fields(Some(clerk), command).unwrap();
}

/// Merging joins what fills the library's own fields, and refuses to drop a value
/// (docs/specs/acquisitions/purchase-fields.md, items 11, 13 and 15).
#[test]
fn a_merge_joins_the_fields_and_drops_no_value() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, clerk, vendor) = library(dir.path());
    let stays = invoice(&store, clerk, vendor, "NF 1");
    let goes = invoice(&store, clerk, vendor, "NF 2");
    let one = field(&store, clerk, "Commitment", false);
    let several = field(&store, clerk, "Notes", true);
    fill(&store, clerk, stays, &[(one, "2026 NE 1"), (several, "a")]);
    fill(&store, clerk, goes, &[(one, "2026 NE 2"), (several, "b")]);
    let index = KeptIndex::default();
    index.catch_up(&store);
    assert_eq!(
        index.kept(stays).unwrap().own,
        ["2026 NE 1", "2026NE1", "a"]
    );

    let merge = || {
        store.change_invoices(
            clerk,
            InvoiceCommand::Merge {
                id: stays,
                row_version: version(&store, stays),
                header: header("NF 1"),
                others: vec![(goes, version(&store, goes))],
            },
        )
    };
    assert_eq!(
        merge(),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::FieldsDiffer))
    );
    let own = |invoice| store.field_values(PurchaseOwner::Invoice(invoice)).unwrap();
    assert_eq!((own(stays).len(), own(goes).len()), (2, 2), "nothing moved");

    fill(&store, clerk, goes, &[(one, "2026 NE 1"), (several, "b")]);
    merge().unwrap();
    let texts: Vec<_> = own(stays)
        .into_iter()
        .map(|value| match value.value {
            HeldValue::Text(text) => text,
            other => panic!("expected a text, got {other:?}"),
        })
        .collect();
    assert_eq!(texts, ["2026 NE 1", "a", "b"]);
    index.catch_up(&store);
    assert_eq!(
        index.kept(stays).unwrap().own,
        ["2026 NE 1", "2026NE1", "a", "b"]
    );
    assert_eq!(index.kept(goes), None);

    // Out of the search as soon as the library says so; and a field in use is not deleted.
    let stored = store.purchase_fields().unwrap();
    let stored = stored.iter().find(|stored| stored.id == one).unwrap();
    assert_eq!(stored.used, 1, "the merged invoice left no value behind");
    let quiet = PurchaseField {
        searchable: false,
        ..stored.field.clone()
    };
    let edit = PurchaseFieldCommand::Edit {
        id: one,
        row_version: stored.row_version,
        field: quiet,
    };
    store.change_fields(Some(clerk), edit).unwrap();
    index.catch_up(&store);
    assert_eq!(index.kept(stays).unwrap().own, ["a", "b"]);
    let delete = PurchaseFieldCommand::Delete {
        id: one,
        place: FieldPlace::Invoice,
        row_version: stored.row_version + 1,
    };
    assert_eq!(
        store.change_fields(Some(clerk), delete.clone()),
        Err(PurchaseFieldsError::Refused(PurchaseFieldRefusal::InUse(1)))
    );
    // Deleting the invoice deletes its values, and then the field goes.
    store
        .change_invoices(
            clerk,
            InvoiceCommand::Delete {
                id: stays,
                row_version: version(&store, stays),
            },
        )
        .unwrap();
    store.change_fields(Some(clerk), delete).unwrap();
}
