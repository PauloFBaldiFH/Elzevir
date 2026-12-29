// SPDX-License-Identifier: GPL-3.0-or-later
//! The order lines' documents in the acquisitions' search index, kept by the effect outbox
//! (docs/specs/acquisitions/orders.md, item 23).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Mutex;

use elzevir_app::acquisition_search::{
    AcquisitionBatch, AcquisitionIndex, LineDocument, LineDocuments, LineQuery,
    index_acquisitions_until,
};
use elzevir_app::baskets::{BasketCommand, BasketHeader, BasketId, BasketOutput, Baskets};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::order_line_items::OrderItems;
use elzevir_app::order_lines::{FundCheck, LineCommand, LineId, LineOrder, LineOutput, OrderLines};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::SearchError;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::basket::BasketDraft;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{LineDraft, LineStatus};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

const TODAY: Date = date(2027, 3, 10);
const NOVEL: InstanceId = InstanceId(10);

/// An acquisitions index that keeps the lines' documents in memory.
#[derive(Default)]
struct KeptIndex {
    cursor: Mutex<i64>,
    lines: Mutex<BTreeMap<i64, LineDocument>>,
}

impl AcquisitionIndex for KeptIndex {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(*self.cursor.lock().unwrap())
    }

    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
        let mut lines = self.lines.lock().unwrap();
        for id in batch.gone_lines {
            lines.remove(&id.0);
        }
        for document in batch.lines {
            lines.insert(document.id.0, document);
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
    /// Indexes what the outbox holds; how many lines were indexed or removed.
    fn catch_up(&self, store: &ElzevirStore) -> u64 {
        let report =
            index_acquisitions_until(store, store, self, NonZeroUsize::MIN, || false).unwrap();
        report.indexed + report.removed
    }

    fn kept(&self, line: LineId) -> Option<LineDocument> {
        self.lines.lock().unwrap().get(&line.0).cloned()
    }
}

struct Library {
    store: ElzevirStore,
    keeper: StaffId,
    buyer: StaffId,
    vendor: VendorId,
    basket: BasketId,
}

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
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn vendor(name: &str) -> Vendor {
    Vendor {
        name: name.to_owned(),
        active: true,
        notes: String::new(),
        contacts: Vec::new(),
        purchasing: Purchasing::new_vendor(),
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

/// A vendor, a basket of the buyer's made on [`TODAY`], a record with two ISBNs and a
/// fund.
fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", Permission::Vendors);
    let buyer = account(&store, "compras", Permission::Orders);
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');",
        )
        .unwrap();
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO instance_identifiers (instance_id, position, kind, value)
             VALUES (10, 1, ?1, '85-7232-040-x'), (10, 2, ?1, '978-0-306-40615-7')",
            [i64::from(IdentifierKind::Isbn.code())],
        )
        .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = store
        .change(keeper, VendorCommand::Add(vendor("Livraria Fictícia")))
        .unwrap()
    else {
        panic!("expected a vendor")
    };
    let added = store
        .change_baskets(
            buyer,
            BasketCommand::Add {
                send: None,
                vendor,
                header: header("Livros 2027"),
                today: TODAY,
            },
        )
        .unwrap();
    let BasketOutput::Saved { id: basket, .. } = added else {
        panic!("expected a basket, got {added:?}")
    };
    Library {
        store,
        keeper,
        buyer,
        vendor,
        basket,
    }
}

fn order() -> LineOrder {
    LineOrder {
        branches: None,
        fund: FundId(1),
        currency: None,
        fund_check: FundCheck::Confirmed,
        items: OrderItems::Unchecked,
        terms: LineDraft {
            quantity: 1,
            list_price: Amount::parse("20", DecimalMark::Point).unwrap(),
            discount: Discount::from_ten_thousandths(0).unwrap(),
            tax_rate: TaxRate::from_ten_thousandths(0).unwrap(),
            replacement: None,
            unit: None,
            uncertain: false,
            note: String::new(),
            vendor_note: String::new(),
            delivery_on: None,
        },
    }
}

fn add_line(library: &Library) -> LineId {
    let added = library
        .store
        .change_lines(
            library.buyer,
            LineCommand::Add {
                send: None,
                basket: library.basket,
                instance: NOVEL,
                order: order(),
                rounding: PriceRounding::Exact,
                today: TODAY,
                suggestion: None,
                subscription: None,
            },
        )
        .unwrap();
    let LineOutput::Saved { id, .. } = added else {
        panic!("expected a line, got {added:?}")
    };
    id
}

#[test]
fn a_line_reaches_the_index_with_its_record_basket_and_vendor() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let index = KeptIndex::default();
    index.catch_up(&library.store);
    let line = add_line(&library);
    assert_eq!(index.catch_up(&library.store), 1);
    assert_eq!(
        index.kept(line),
        Some(LineDocument {
            id: line,
            title: "Romance fictício".to_owned(),
            isbns: vec!["857232040X".to_owned(), "9780306406157".to_owned()],
            basket: library.basket,
            basket_name: "Livros 2027".to_owned(),
            vendor_name: "Livraria Fictícia".to_owned(),
            fund: FundId(1),
            status: LineStatus::New,
            ordered_on: TODAY,
            own: Vec::new(),
        })
    );
    // A record changed in the catalog reaches the lines that buy it.
    assert_eq!(library.store.lines_of_records(&[NOVEL]).unwrap(), [line]);
    assert_eq!(
        library.store.lines_of_records(&[InstanceId(99)]).unwrap(),
        []
    );
}

#[test]
fn a_basket_or_vendor_change_reindexes_its_lines_and_a_removed_line_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let index = KeptIndex::default();
    let line = add_line(&library);
    index.catch_up(&library.store);
    let version = || {
        library
            .store
            .basket(library.basket)
            .unwrap()
            .unwrap()
            .row_version
    };
    library
        .store
        .change_baskets(
            library.buyer,
            BasketCommand::Edit {
                id: library.basket,
                row_version: version(),
                header: header("Doações"),
                today: TODAY,
            },
        )
        .unwrap();
    assert_eq!(index.catch_up(&library.store), 1);
    assert_eq!(index.kept(line).unwrap().basket_name, "Doações");
    // Closing orders the line.
    library
        .store
        .change_baskets(
            library.buyer,
            BasketCommand::Close {
                id: library.basket,
                row_version: version(),
                today: TODAY,
                group: false,
            },
        )
        .unwrap();
    assert_eq!(index.catch_up(&library.store), 1);
    assert_eq!(index.kept(line).unwrap().status, LineStatus::Ordered);
    let stored = Vendors::vendor(&library.store, library.vendor)
        .unwrap()
        .unwrap();
    library
        .store
        .change(
            library.keeper,
            VendorCommand::Edit {
                id: library.vendor,
                row_version: stored.row_version,
                vendor: vendor("Livraria Exemplo"),
            },
        )
        .unwrap();
    assert_eq!(index.catch_up(&library.store), 2, "the vendor and its line");
    assert_eq!(index.kept(line).unwrap().vendor_name, "Livraria Exemplo");
    // Nothing a line is searched by changed, so nothing is indexed again.
    assert_eq!(index.catch_up(&library.store), 0);
    library
        .store
        .change_baskets(
            library.buyer,
            BasketCommand::Reopen {
                id: library.basket,
                row_version: version(),
            },
        )
        .unwrap();
    index.catch_up(&library.store);
    let read = library.store.line(line).unwrap().unwrap();
    library
        .store
        .change_lines(
            library.buyer,
            LineCommand::Remove {
                id: line,
                row_version: read.row_version,
                at: TODAY.at(12, 0, 0, 0).in_tz("America/Sao_Paulo").unwrap(),
            },
        )
        .unwrap();
    assert_eq!(index.catch_up(&library.store), 1);
    assert_eq!(index.kept(line), None);
}

#[test]
fn a_record_counts_and_lists_the_lines_that_buy_it_by_vendor() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let VendorOutput::Saved { id: other, .. } = library
        .store
        .change(
            library.keeper,
            VendorCommand::Add(vendor("Editora Exemplo")),
        )
        .unwrap()
    else {
        panic!("expected a vendor")
    };
    let BasketOutput::Saved { id: second, .. } = library
        .store
        .change_baskets(
            library.buyer,
            BasketCommand::Add {
                send: None,
                vendor: other,
                header: header("Assinaturas"),
                today: TODAY,
            },
        )
        .unwrap()
    else {
        panic!("expected a basket")
    };
    let first = add_line(&library);
    let LineOutput::Saved { id: from_other, .. } = library
        .store
        .change_lines(
            library.buyer,
            LineCommand::Add {
                send: None,
                basket: second,
                instance: NOVEL,
                order: order(),
                rounding: PriceRounding::Exact,
                today: TODAY,
                suggestion: None,
                subscription: None,
            },
        )
        .unwrap()
    else {
        panic!("expected a line")
    };
    assert_eq!(
        library
            .store
            .record_line_counts(&[NOVEL, InstanceId(99)])
            .unwrap(),
        BTreeMap::from([(NOVEL, 2)])
    );
    // "Editora Exemplo" comes before "Livraria Fictícia", though its line is newer.
    let lines = library.store.record_lines(NOVEL).unwrap();
    let ids: Vec<LineId> = lines.iter().map(|line| line.id).collect();
    assert_eq!(ids, [from_other, first]);
    assert_eq!(lines[0].vendor_name, "Editora Exemplo");
    assert!(
        library
            .store
            .record_lines(InstanceId(99))
            .unwrap()
            .is_empty()
    );
}
