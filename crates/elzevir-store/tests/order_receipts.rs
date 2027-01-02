// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving order lines into an invoice through the writer
//! (docs/specs/acquisitions/receiving.md, items 5, 11 to 18 and 20). The lines and the values
//! expected are those Koha stored for the same receipts on the oracle
//! (`koha-receiving-prices-oracle.tsv`, vendor with invoice prices without tax, exact
//! rounding: inputs 2, 3, 6 and 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::board::{BoardCommand, NoticeBoard};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices,
    InvoicesError,
};
use elzevir_app::item_deletion::DeleteRefusal;
use elzevir_app::items::ItemFields;
use elzevir_app::order_line_items::{ItemsRefusal, LineCopies, OrderItems};
use elzevir_app::order_lines::LineId;
use elzevir_app::order_receipts::{
    LineReceipt, ReceiptCount, ReceiptPrice, ReceiptUndo, Received, SuggestionReceived, Undone,
    invoice_line_totals,
};
use elzevir_app::quality_rules::{QualityRulesStore, TITLES_PER_PAGE};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::{ItemStatusChange, ReceiptRefusal};
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::EntityKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

#[path = "order_receipts/among_branches.rs"]
mod among_branches;
#[path = "order_receipts/on_the_way.rs"]
mod on_the_way;
#[path = "order_receipts/received_stay.rs"]
mod received_stay;

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

fn rate(ten_thousandths: i64) -> TaxRate {
    TaxRate::from_ten_thousandths(ten_thousandths).unwrap()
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

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    receiver: StaffId,
    clerk: StaffId,
    alfa: VendorId,
}

impl Library {
    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// A line of `copies` in basket `basket` priced as Koha stored inputs 2 and 3 (an
    /// estimated cost of 29.997 without tax, a unit price of 29.99, tax 0.12), or, with
    /// `hundred`, input 6 (100.00).
    fn line(&self, id: i64, basket: i64, copies: u16, hundred: bool) {
        let (estimated, estimated_with, unit, unit_with) = if hundred {
            ("100", "112", "100", "112")
        } else {
            ("29.997", "33.59664", "29.99", "33.5888")
        };
        self.connection()
            .execute(
                "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, rate,
                     list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                     estimated, unit, retail_tax_included, retail_tax_excluded,
                     estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                     unit_tax_excluded, tax_value, status, created_on)
                 VALUES (?1, ?2, 10, 1, ?3, 100000, 0, ?4, 0, 1200, ?4, ?4, ?4, ?5, ?6, ?4,
                     ?6, ?4, ?7, ?5, 0, 'ordered', '2027-01-02')",
                rusqlite::params![
                    id,
                    basket,
                    copies,
                    amount(estimated).millionths(),
                    amount(unit).millionths(),
                    amount(estimated_with).millionths(),
                    amount(unit_with).millionths(),
                ],
            )
            .unwrap();
    }

    fn receive(&self, receipt: LineReceipt) -> Result<InvoiceOutput, InvoicesError> {
        self.store
            .change_invoices(self.receiver, InvoiceCommand::Receive(Box::new(receipt)))
    }

    fn received(&self, receipt: LineReceipt) -> Received {
        match self.receive(receipt).unwrap() {
            InvoiceOutput::Received(received) => received,
            other => panic!("expected a receipt, got {other:?}"),
        }
    }

    /// Line `id` as Koha's columns name it: quantity, received, status, fund, unit price,
    /// with tax, without, tax rate and value on receiving, tax value on ordering,
    /// invoice price and currency, parent, invoice.
    fn stored(&self, id: LineId) -> Vec<String> {
        self.connection()
            .query_row(
                "SELECT l.quantity, l.received, l.status, l.fund_id, l.unit,
                     l.unit_tax_included, l.unit_tax_excluded, r.tax_rate, r.tax_value,
                     l.tax_value, r.invoice_price, r.invoice_currency, r.parent_id,
                     r.invoice_id
                 FROM order_lines l LEFT JOIN order_line_receipts r ON r.line_id = l.id
                 WHERE l.id = ?1",
                [id.0],
                |row| {
                    (0..14)
                        .map(|at| {
                            Ok(match row.get_ref(at)? {
                                rusqlite::types::ValueRef::Null => "-".to_owned(),
                                rusqlite::types::ValueRef::Text(text) => {
                                    String::from_utf8_lossy(text).into_owned()
                                }
                                value => value.as_i64()?.to_string(),
                            })
                        })
                        .collect()
                },
            )
            .unwrap()
    }

    fn version(&self, id: i64) -> i64 {
        self.connection()
            .query_row(
                "SELECT row_version FROM order_lines WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    }
}

/// Alfa's invoice prices leave tax out, as the oracle's first vendor; Beta is another
/// vendor. Alfa has an ordered basket (1) and a standing one (2), Beta one basket (3).
/// Funds: 1 and 2 anyone's, 3 its owner's only, 4 in a locked budget. Invoices: 1 and 2
/// Alfa's (2 closed), 3 Beta's.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    let receiver = account(&store, "recebimento", &[Permission::ReceiveOrders]);
    let owner = account(&store, "dona", &[Permission::Funds]);
    let clerk = account(
        &store,
        "notas",
        &[Permission::DeleteInvoices, Permission::MergeInvoices],
    );
    let vendor = |name: &str| {
        let added = Vendors::change(
            &store,
            keeper,
            VendorCommand::Add(Vendor {
                name: name.to_owned(),
                active: true,
                notes: String::new(),
                contacts: Vec::new(),
                purchasing: Purchasing {
                    list_includes_tax: false,
                    invoice_includes_tax: false,
                    ..Purchasing::new_vendor()
                },
            }),
        )
        .unwrap();
        let VendorOutput::Saved { id, .. } = added else {
            panic!("expected a vendor, got {added:?}")
        };
        id
    };
    let alfa = vendor("Agência Alfa");
    let beta = vendor("Livraria Beta");
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO currencies VALUES ('USD', 'US$', 1, 0, 512345, 'offered');
             INSERT INTO currencies VALUES ('EUR', '€', 1, 0, 600000, 'archived');
             INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 1);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access,
                 owner_id)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone', NULL),
                        (2, 1, 'REV', 'rev', 'Revistas', 0, 'anyone', NULL),
                        (3, 1, 'RES', 'res', 'Reserva', 0, 'owner', {owner}),
                        (4, 2, 'ANT', 'ant', 'Antigo', 0, 'anyone', NULL);
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing)
                 VALUES (1, {alfa}, 'Cesta 1', '2027-01-02', '2027-01-03', 0),
                        (2, {alfa}, 'Cesta permanente', '2027-01-02', NULL, 1),
                        (3, {beta}, 'Cesta 3', '2027-01-02', '2027-01-03', 0);
             INSERT INTO invoices (id, vendor_id, number, number_key, closed_on)
                 VALUES (1, {alfa}, 'NF 1', 'nf 1', NULL),
                        (2, {alfa}, 'NF 2', 'nf 2', '2027-01-04'),
                        (3, {beta}, 'NF 3', 'nf 3', NULL);",
            owner = owner.0,
            alfa = alfa.0,
            beta = beta.0,
        ))
        .unwrap();
    Library {
        dir,
        store,
        receiver,
        clerk,
        alfa,
    }
}

fn receipt(line: i64, line_version: i64, copies: u16, price: &str) -> LineReceipt {
    LineReceipt {
        branches: None,
        line: LineId(line),
        line_version,
        invoice: InvoiceId(1),
        invoice_version: 1,
        copies,
        received_on: date(2027, 1, 5),
        today: None,
        early: false,
        fund: FundId(1),
        price: ReceiptPrice::Local(amount(price)),
        tax_rate: rate(1_200),
        replacement: amount("33.33"),
        note: String::new(),
        rounding: PriceRounding::Exact,
        items: Vec::new(),
        item_status: ItemStatusChange::Available,
        made: OrderItems::Unchecked,
        suggestion: None,
    }
}

fn millionths(text: &str) -> String {
    amount(text).millionths().to_string()
}

#[test]
fn receiving_two_copies_then_three_splits_the_line_then_receives_it() {
    let library = library();
    library.line(1, 1, 5, false);
    // Koha's input 2, receipt 1: 2 of 5 at the offered 29.99.
    let first = library.received(receipt(1, 1, 2, "29.99"));
    let split = first.split.unwrap();
    assert_eq!(first.line, (LineId(1), 2));
    assert_eq!(
        library.stored(LineId(1)),
        [
            "3".to_owned(),
            "0".to_owned(),
            "partial".to_owned(),
            "1".to_owned(),
            millionths("29.99"),
            millionths("33.5888"),
            millionths("29.99"),
            "-".to_owned(),
            "-".to_owned(),
            millionths("10.79892"),
            millionths("29.99"),
            "-".to_owned(),
            "-".to_owned(),
            "-".to_owned(),
        ]
    );
    assert_eq!(
        library.stored(split),
        [
            "2".to_owned(),
            "2".to_owned(),
            "complete".to_owned(),
            "1".to_owned(),
            millionths("29.99"),
            millionths("33.5888"),
            millionths("29.99"),
            "1200".to_owned(),
            millionths("7.1976"),
            millionths("7.19928"),
            millionths("29.99"),
            "-".to_owned(),
            "1".to_owned(),
            "1".to_owned(),
        ]
    );
    // Receipt 2: the 3 left, so the line itself is received.
    let second = library.received(receipt(1, 2, 3, "29.99"));
    assert_eq!(second.split, None);
    let stored = library.stored(LineId(1));
    assert_eq!(stored[..4], ["3", "3", "complete", "1"]);
    assert_eq!(
        stored[7..10],
        ["1200", &millionths("10.7964"), &millionths("10.79892")]
    );
    assert_eq!(stored[13], "1");
}

#[test]
fn the_invoice_lists_its_received_lines_and_counts_them() {
    let library = library();
    library.line(1, 1, 5, false);
    let split = library.received(receipt(1, 1, 2, "29.99")).split.unwrap();
    library.received(receipt(1, 2, 3, "29.99"));

    // The invoice lists both lines and counts one record with five copies.
    let lines = library.store.invoice_lines(InvoiceId(1)).unwrap();
    let listed: Vec<_> = lines
        .iter()
        .map(|line| {
            (
                line.line,
                line.parent,
                line.basket_name.as_str(),
                line.title.as_str(),
                line.quantity,
                line.received_on,
                line.unit.included,
                line.tax_value,
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (
                LineId(1),
                None,
                "Cesta 1",
                "Romance fictício",
                3,
                date(2027, 1, 5),
                amount("33.5888"),
                amount("10.7964"),
            ),
            (
                split,
                Some(LineId(1)),
                "Cesta 1",
                "Romance fictício",
                2,
                date(2027, 1, 5),
                amount("33.5888"),
                amount("7.1976"),
            ),
        ]
    );
    let totals = invoice_line_totals(&lines, PriceRounding::Exact);
    assert_eq!(totals.all.quantity, 5);
    assert_eq!(totals.all.tax_included, Balance::from(amount("167.944")));
    assert_eq!(totals.all.tax_value, Balance::from(amount("17.994")));
    let counts = library
        .store
        .receipt_counts(&[InvoiceId(1), InvoiceId(2)])
        .unwrap();
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [(
            InvoiceId(1),
            ReceiptCount {
                records: 1,
                copies: 5
            }
        )]
    );
}

#[test]
fn another_price_fund_and_rate_go_to_the_copies_received() {
    let library = library();
    library.line(1, 1, 4, false);
    // Koha's input 3: 1 copy at 31.07, tax 0.05, on another fund; then 3 at 30.01, 0.2.
    let first = library.received(LineReceipt {
        fund: FundId(2),
        tax_rate: rate(500),
        ..receipt(1, 1, 1, "31.07")
    });
    let split = library.stored(first.split.unwrap());
    assert_eq!(
        split[..7],
        [
            "1",
            "1",
            "complete",
            "2",
            &millionths("31.07"),
            &millionths("32.6235"),
            &millionths("31.07")
        ]
    );
    assert_eq!(
        split[7..10],
        ["500", &millionths("1.5535"), &millionths("3.59964")]
    );
    // The copies still awaited stay on the line's fund.
    assert_eq!(library.stored(LineId(1))[3], "1");
    library.received(LineReceipt {
        tax_rate: rate(2_000),
        ..receipt(1, 2, 3, "30.01")
    });
    let stored = library.stored(LineId(1));
    assert_eq!(
        stored[4..9],
        [
            millionths("30.01"),
            millionths("36.012"),
            millionths("30.01"),
            "2000".to_owned(),
            millionths("18.006")
        ]
    );
}

#[test]
fn a_price_in_another_currency_is_converted_and_kept() {
    let library = library();
    library.line(1, 1, 2, true);
    let usd = CurrencyCode::parse("USD").unwrap();
    // Koha's input 6: 20 at 5.12345 is 102.47.
    let first = library.received(LineReceipt {
        price: ReceiptPrice::Foreign {
            amount: amount("20"),
            currency: usd,
        },
        ..receipt(1, 1, 1, "0")
    });
    let split = library.stored(first.split.unwrap());
    assert_eq!(
        split[4..12],
        [
            millionths("102.47"),
            millionths("114.7664"),
            millionths("102.47"),
            "1200".to_owned(),
            millionths("12.2964"),
            millionths("12"),
            millionths("20"),
            "USD".to_owned()
        ]
    );
    // The line awaiting its copy keeps the invoice price too, as Koha's does.
    assert_eq!(
        library.stored(LineId(1))[10..12],
        [millionths("20"), "USD".to_owned()]
    );
    // The active currency, an archived one and an unknown one are not another currency.
    for code in ["BRL", "EUR", "JPY"] {
        let refused = library.receive(LineReceipt {
            price: ReceiptPrice::Foreign {
                amount: amount("19.5"),
                currency: CurrencyCode::parse(code).unwrap(),
            },
            ..receipt(1, 2, 1, "0")
        });
        assert!(matches!(
            refused,
            Err(InvoicesError::Refused(InvoiceChangeRefusal::NotForeign))
        ));
    }
}

#[test]
fn a_standing_line_is_split_on_every_receipt() {
    let library = library();
    library.line(1, 2, 1, false);
    library
        .connection()
        .execute("UPDATE order_lines SET status = 'new', estimated_tax_excluded = 23957500, tax_rate = 1234 WHERE id = 1", [])
        .unwrap();
    let first = library.received(LineReceipt {
        tax_rate: rate(1_234),
        ..receipt(1, 1, 2, "23.95")
    });
    let line = library.stored(LineId(1));
    assert_eq!(line[..3], ["1", "0", "partial"]);
    // Koha's input 10: the line's tax value on ordering for its one copy.
    assert_eq!(line[9], millionths("2.956356"));
    let split = library.stored(first.split.unwrap());
    // Quantity 1, as every line of a standing basket; the copies in the received count.
    assert_eq!(split[..3], ["1", "2", "complete"]);
    assert_eq!(
        split[8..10],
        [millionths("5.91086"), millionths("5.912711")]
    );
    let second = library.received(LineReceipt {
        tax_rate: rate(1_234),
        ..receipt(1, 2, 5, "24.99")
    });
    assert_ne!(second.split, first.split);
    assert_eq!(library.stored(second.split.unwrap())[..2], ["1", "5"]);
}

#[test]
fn a_receipt_is_refused_before_anything_is_written() {
    let library = library();
    library.line(1, 1, 3, false);
    library.line(2, 3, 3, false);
    let refused = |receipt: LineReceipt| match library.receive(receipt) {
        Err(InvoicesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert_eq!(
        refused(receipt(1, 1, 4, "29.99")),
        InvoiceChangeRefusal::Receipt(ReceiptRefusal::TooMany { most: 3 })
    );
    assert_eq!(
        refused(receipt(1, 1, 0, "29.99")),
        InvoiceChangeRefusal::Receipt(ReceiptRefusal::NoCopies)
    );
    assert_eq!(
        refused(receipt(1, 7, 1, "29.99")),
        InvoiceChangeRefusal::LineStale
    );
    assert_eq!(
        refused(receipt(9, 1, 1, "29.99")),
        InvoiceChangeRefusal::UnknownLine(LineId(9))
    );
    // Beta's line into Alfa's invoice.
    assert_eq!(
        refused(receipt(2, 1, 1, "29.99")),
        InvoiceChangeRefusal::OtherVendor
    );
    // A closed invoice, and one closed since it was read.
    assert_eq!(
        refused(LineReceipt {
            invoice: InvoiceId(2),
            ..receipt(1, 1, 1, "29.99")
        }),
        InvoiceChangeRefusal::InvoiceClosed
    );
    assert_eq!(
        refused(LineReceipt {
            invoice_version: 3,
            ..receipt(1, 1, 1, "29.99")
        }),
        InvoiceChangeRefusal::Stale
    );
    // Funds the receiver may not use, or in a locked budget.
    assert_eq!(
        refused(LineReceipt {
            fund: FundId(3),
            ..receipt(1, 1, 1, "29.99")
        }),
        InvoiceChangeRefusal::FundNotYours
    );
    assert_eq!(
        refused(LineReceipt {
            fund: FundId(4),
            ..receipt(1, 1, 1, "29.99")
        }),
        InvoiceChangeRefusal::FundClosed
    );
    assert_eq!(
        refused(LineReceipt {
            note: "n".repeat(2_001),
            ..receipt(1, 1, 1, "29.99")
        }),
        InvoiceChangeRefusal::NoteTooLong
    );
    assert_eq!(library.version(1), 1);
    // A new line of a basket that is not standing does not wait.
    library
        .connection()
        .execute("UPDATE order_lines SET status = 'new' WHERE id = 1", [])
        .unwrap();
    assert_eq!(
        refused(receipt(1, 1, 1, "29.99")),
        InvoiceChangeRefusal::Receipt(ReceiptRefusal::NotAwaited)
    );
}

#[test]
fn an_invoice_with_received_lines_stays_and_a_merge_takes_them() {
    let library = library();
    library.line(1, 1, 3, false);
    library.received(receipt(1, 1, 3, "29.99"));
    let change = |command| library.store.change_invoices(library.clerk, command);
    let deleted = change(InvoiceCommand::Delete {
        id: InvoiceId(1),
        row_version: 1,
    });
    assert!(
        matches!(
            deleted,
            Err(InvoicesError::Refused(InvoiceChangeRefusal::HasLines(1)))
        ),
        "{deleted:?}"
    );
    library
        .connection()
        .execute(
            "INSERT INTO invoices (id, vendor_id, number, number_key) VALUES (4, ?1, 'NF 4', 'nf 4')",
            [library.alfa.0],
        )
        .unwrap();
    let merged = change(InvoiceCommand::Merge {
        id: InvoiceId(4),
        row_version: 1,
        header: InvoiceHeader {
            invoice: elzevir_domain::acquisitions::invoice::InvoiceDraft {
                number: "NF 4".to_owned(),
                ..Default::default()
            },
            shipping_fund: None,
        },
        others: vec![(InvoiceId(1), 1)],
    });
    assert!(merged.is_ok(), "{merged:?}");
    assert_eq!(library.stored(LineId(1))[13], "4");
}

#[test]
fn the_receiving_page_lists_the_vendors_lines_that_wait() {
    let library = library();
    library.line(1, 1, 5, false);
    library.line(2, 2, 1, false);
    library.line(3, 1, 2, false);
    library.line(4, 3, 2, false);
    library.line(5, 1, 2, false);
    library
        .connection()
        .execute_batch(
            "UPDATE order_lines SET status = 'new' WHERE id = 2;
             UPDATE order_lines SET status = 'cancelled' WHERE id = 3;
             UPDATE order_lines SET status = 'complete', received = 2 WHERE id = 5;",
        )
        .unwrap();
    library.received(receipt(1, 1, 2, "29.99"));
    let awaiting = library.store.awaiting_lines(library.alfa).unwrap();
    let listed: Vec<_> = awaiting
        .iter()
        .map(|line| (line.line, line.quantity, line.received, line.standing))
        .collect();
    // Line 1 keeps 3 copies awaited; the standing basket's new line waits; the cancelled,
    // the complete and the other vendor's lines do not.
    assert_eq!(listed, [(LineId(1), 3, 0, false), (LineId(2), 1, 0, true)]);
}

impl Library {
    /// Items 21 to 24 of record 10, on order on line `line`, but for Item 24, which is
    /// not for loan as 5.
    fn items_on_order(&self, line: i64) {
        self.connection()
            .execute_batch(&format!(
                "INSERT INTO branches (id, name) VALUES (1, 'Central');
                 INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
                 INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id,
                     barcode, not_for_loan, acquired_on)
                     VALUES (21, 10, 1, 1, 1, 'A21', -1, '2027-01-02'),
                            (22, 10, 1, 1, 1, 'A22', -1, '2027-01-02'),
                            (23, 10, 1, 1, 1, 'A23', -1, '2027-01-02'),
                            (24, 10, 1, 1, 1, 'A24', 5, '2027-01-02');
                 INSERT INTO order_line_items (item_id, line_id)
                     VALUES (21, {line}), (22, {line}), (23, {line}), (24, {line});"
            ))
            .unwrap();
    }

    /// Item `id`'s line, price and replacement price in cents, acquisition and last seen
    /// days, and not-for-loan number.
    fn item(&self, id: i64) -> (i64, Option<i64>, Option<i64>, String, Option<String>, i64) {
        self.connection()
            .query_row(
                "SELECT o.line_id, i.price_cents, i.replacement_price_cents, i.acquired_on,
                     i.last_seen, i.not_for_loan
                 FROM items i JOIN order_line_items o ON o.item_id = i.id WHERE i.id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .unwrap()
    }
}

#[test]
fn the_items_ticked_move_with_the_copies_received_and_take_the_prices() {
    let library = library();
    library.line(1, 1, 5, false);
    library.items_on_order(1);
    let listed = library.store.items_on_order(LineId(1)).unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|item| (item.id, item.barcode.as_deref(), item.library.as_str()))
            .collect::<Vec<_>>(),
        [
            (ItemId(21), Some("A21"), "Central"),
            (ItemId(22), Some("A22"), "Central"),
            (ItemId(23), Some("A23"), "Central"),
            (ItemId(24), Some("A24"), "Central"),
        ]
    );
    // Two copies came, but one Item is ticked: refused, and so is an Item of no line.
    let two = |items: Vec<ItemId>| LineReceipt {
        items,
        ..receipt(1, 1, 2, "29.995")
    };
    assert_eq!(
        library.receive(two(vec![ItemId(22)])),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::ItemsTicked {
            ticked: 1,
            wanted: 2
        }))
    );
    assert_eq!(
        library.receive(two(vec![ItemId(22), ItemId(99)])),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::ItemNotOnLine(
            ItemId(99)
        )))
    );
    // Items 22 and 24 came: they move to the line split off, take the price typed and
    // the replacement price rounded to the cent (29.995 -> 30.00, as MariaDB keeps
    // `items.price`) and the day received; 22 was on order and becomes available, 24
    // keeps its number.
    let received = library.received(two(vec![ItemId(24), ItemId(22)]));
    let split = received.split.unwrap().0;
    let came = |not_for_loan| {
        (
            split,
            Some(3_000),
            Some(3_333),
            "2027-01-05".to_owned(),
            Some("2027-01-05".to_owned()),
            not_for_loan,
        )
    };
    assert_eq!(library.item(22), came(0));
    // And who it came from, with the day of the replacement price (items.md, item 50).
    let origin: (Option<String>, Option<String>) = library
        .connection()
        .query_row(
            "SELECT came_from = (SELECT name FROM vendors WHERE id = ?1), replacement_price_on
             FROM items WHERE id = 22",
            [library.alfa.0],
            |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?.map(|same| same.to_string()),
                    row.get(1)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        origin,
        (Some("1".to_owned()), Some("2027-01-05".to_owned()))
    );
    assert_eq!(library.item(24), came(5));
    // The Items still awaited stay on order on the line, untouched.
    let waits = (1, None, None, "2027-01-02".to_owned(), None, -1);
    assert_eq!(library.item(21), waits);
    assert_eq!(library.item(23), waits);
    assert_eq!(
        library
            .store
            .items_on_order(LineId(1))
            .unwrap()
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        [ItemId(21), ItemId(23)]
    );
    // The library leaves them on order: the other three copies come, with the two Items
    // left, and the line, received in full, keeps them, unchanged in status.
    library.received(LineReceipt {
        items: vec![ItemId(21), ItemId(23)],
        item_status: ItemStatusChange::Unchanged,
        ..receipt(1, library.version(1), 3, "10")
    });
    let kept = (
        1,
        Some(1_000),
        Some(3_333),
        "2027-01-05".to_owned(),
        Some("2027-01-05".to_owned()),
        -1,
    );
    assert_eq!(library.item(21), kept);
    assert_eq!(library.item(23), kept);
}

fn copies(barcode: Option<&str>) -> LineCopies {
    LineCopies {
        fields: ItemFields {
            barcode: barcode.map(str::to_owned),
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: Some("869.3 R".to_owned()),
            location: None,
            collection: None,
            copy_number: None,
            price: None,
        },
        auto_barcode: AutoBarcode::Off,
        acquired_on: date(2027, 1, 5),
    }
}

#[test]
fn a_basket_that_makes_items_on_receiving_makes_one_per_copy_received() {
    let library = library();
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing,
                 items_made)
                 VALUES (4, {alfa}, 'Cesta no recebimento', '2027-01-02', '2027-01-03', 0,
                     'receiving');",
            alfa = library.alfa.0
        ))
        .unwrap();
    library.line(1, 4, 3, false);
    library.line(2, 1, 3, false);
    let made = |library_moment, fields| OrderItems::Checked {
        library: library_moment,
        copies: fields,
    };
    let refusal = |line, version, items| {
        library.receive(LineReceipt {
            made: items,
            ..receipt(line, version, 2, "29.99")
        })
    };
    let items = |refusal| Err(InvoicesError::Refused(InvoiceChangeRefusal::Items(refusal)));
    // The basket makes them on receiving: the fields are needed.
    assert_eq!(
        refusal(1, 1, made(ItemsMade::Ordering, None)),
        items(ItemsRefusal::Missing)
    );
    // Basket 1 follows the library, which makes them on ordering: no fields then.
    assert_eq!(
        refusal(2, 1, made(ItemsMade::Ordering, Some(copies(None)))),
        items(ItemsRefusal::NotNow)
    );
    let received = library.received(LineReceipt {
        made: made(ItemsMade::Ordering, Some(copies(Some("R100")))),
        ..receipt(1, 1, 2, "29.99")
    });
    let split = received.split.unwrap().0;
    let found: Vec<(String, i64, i64, Option<i64>, String, String)> = library
        .connection()
        .prepare(
            "SELECT i.barcode, o.line_id, i.not_for_loan, i.price_cents, i.acquired_on,
                 i.call_number
             FROM items i JOIN order_line_items o ON o.item_id = i.id ORDER BY i.id",
        )
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let item = |barcode: &str| {
        (
            barcode.to_owned(),
            split,
            0,
            Some(2_999),
            "2027-01-05".to_owned(),
            "869.3 R".to_owned(),
        )
    };
    assert_eq!(found, [item("R100"), item("R101")]);
    // A barcode another Item has refuses the receipt, and nothing is written.
    assert_eq!(
        library.receive(LineReceipt {
            made: made(ItemsMade::Ordering, Some(copies(Some("R101")))),
            ..receipt(1, library.version(1), 1, "29.99")
        }),
        items(ItemsRefusal::BarcodeTaken)
    );
    assert_eq!(library.stored(LineId(1))[..3], ["1", "0", "partial"]);
}

#[test]
fn a_subscription_line_makes_no_items_on_receiving() {
    let library = library();
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing,
                 items_made)
                 VALUES (4, {alfa}, 'Cesta no recebimento', '2027-01-02', '2027-01-03', 0,
                     'receiving');
             INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
                 VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15');",
            alfa = library.alfa.0
        ))
        .unwrap();
    library.line(1, 4, 1, false);
    library
        .connection()
        .execute(
            "INSERT INTO order_line_subscriptions (line_id, subscription_id) VALUES (1, 1)",
            [],
        )
        .unwrap();
    let made = |fields| OrderItems::Checked {
        library: ItemsMade::Ordering,
        copies: fields,
    };
    // The subscription's issues make its Items: fields typed for the receipt are refused.
    assert_eq!(
        library.receive(LineReceipt {
            made: made(Some(copies(Some("R100")))),
            ..receipt(1, 1, 1, "29.99")
        }),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::Items(
            ItemsRefusal::NotNow
        )))
    );
    library.received(LineReceipt {
        made: made(None),
        ..receipt(1, 1, 1, "29.99")
    });
    let items: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(items, 0);
    assert_eq!(library.stored(LineId(1))[..3], ["1", "1", "complete"]);
    // Nor does its record wait for the cataloger (quality-rules.md, item 24).
    assert_eq!(library.to_catalog(), []);
}

#[test]
fn receiving_a_suggested_line_makes_the_suggestion_available_once() {
    let library = library();
    library
        .connection()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                 enrolled, expires, email)
                 VALUES (1, 'FIC0001', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2028-01-01',
                     'lia@example.org');
             INSERT INTO due_notice_preferences (patron_id, kind, digest, email)
                 VALUES (1, 'SUGGESTION', 0, 1);
             INSERT INTO suggestions (id, patron_id, title, status, suggested_on)
                 VALUES (7, 1, 'Romance fictício', 'ordered', '2026-12-01');",
        )
        .unwrap();
    library.line(1, 1, 3, false);
    library
        .connection()
        .execute(
            "INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (1, 7)",
            [],
        )
        .unwrap();
    let at: jiff::Zoned = "2027-01-05T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    let suggested = library.store.line_suggestion(LineId(1)).unwrap().unwrap();
    assert_eq!(suggested.id.0, 7);
    assert_eq!(suggested.title, "Romance fictício");
    assert_eq!(suggested.reader.unwrap().card, "FIC0001");
    let with = |reason: &str| {
        Some(SuggestionReceived {
            reason: Some(reason.to_owned()),
            at: at.clone(),
        })
    };
    assert_eq!(
        library.receive(LineReceipt {
            suggestion: with(&"x".repeat(101)),
            ..receipt(1, 1, 1, "29.99")
        }),
        Err(InvoicesError::Refused(
            InvoiceChangeRefusal::SuggestionReasonTooLong
        ))
    );
    // One copy of three: the suggestion is available, with the reason, and Lia's
    // notice is queued.
    let first = library.received(LineReceipt {
        suggestion: with("Chegou para você"),
        ..receipt(1, 1, 1, "29.99")
    });
    let state = || -> (String, Option<String>, i64) {
        let connection = library.connection();
        let (status, reason) = connection
            .query_row(
                "SELECT status, staff_reason FROM suggestions WHERE id = 7",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let notices = connection
            .query_row(
                "SELECT count(*) FROM notices WHERE kind = 'SUGGESTION_AVAILABLE'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        (status, reason, notices)
    };
    assert_eq!(
        state(),
        (
            "available".to_owned(),
            Some("Chegou para você".to_owned()),
            1
        )
    );
    // The split line names it through its parent; the rest comes: no second notice.
    assert_eq!(
        library
            .store
            .line_suggestion(first.split.unwrap())
            .unwrap()
            .unwrap()
            .id
            .0,
        7
    );
    library.received(LineReceipt {
        suggestion: with(""),
        ..receipt(1, library.version(1), 2, "29.99")
    });
    assert_eq!(
        state(),
        (
            "available".to_owned(),
            Some("Chegou para você".to_owned()),
            1
        )
    );
}

impl Library {
    fn undo(
        &self,
        line: LineId,
        library: ItemsMade,
        item_status: ItemStatusChange,
    ) -> Result<InvoiceOutput, InvoicesError> {
        self.store.change_invoices(
            self.receiver,
            InvoiceCommand::UndoReceipt(ReceiptUndo {
                line,
                // A line deleted since has no version: any number is refused alike.
                line_version: self
                    .connection()
                    .query_row(
                        "SELECT row_version FROM order_lines WHERE id = ?1",
                        [line.0],
                        |row| row.get(0),
                    )
                    .unwrap_or(1),
                library,
                item_status,
                rounding: PriceRounding::Exact,
            }),
        )
    }

    fn undone(&self, line: LineId, item_status: ItemStatusChange) -> Undone {
        match self.undo(line, ItemsMade::Ordering, item_status).unwrap() {
            InvoiceOutput::ReceiptUndone(undone) => undone,
            other => panic!("expected an undone receipt, got {other:?}"),
        }
    }
}

fn undo_refused(refusal: InvoiceChangeRefusal) -> Result<InvoiceOutput, InvoicesError> {
    Err(InvoicesError::Refused(refusal))
}

#[test]
fn undoing_a_split_receipt_gives_its_copies_back_and_a_full_one_orders_the_line_again() {
    let library = library();
    library.line(1, 1, 5, false);
    library.items_on_order(1);
    let split = library
        .received(LineReceipt {
            items: vec![ItemId(21), ItemId(22)],
            ..receipt(1, 1, 2, "29.99")
        })
        .split
        .unwrap();
    assert_eq!(library.item(21).0, split.0);
    // The copies go back to line 1, ordered again with its tax value for 5 copies, and
    // its Items come back with the status the library sets on undoing.
    assert_eq!(
        library.undone(split, ItemStatusChange::NotForLoan(-1)),
        Undone {
            awaiting: LineId(1),
            merged: true,
        }
    );
    let stored = library.stored(LineId(1));
    assert_eq!(stored[..4], ["5", "0", "ordered", "1"]);
    assert_eq!(stored[9], millionths("17.9982"));
    for item in [21, 22] {
        assert_eq!((library.item(item).0, library.item(item).5), (1, -1));
    }
    assert_eq!(
        library.undo(split, ItemsMade::Ordering, ItemStatusChange::Unchanged),
        undo_refused(InvoiceChangeRefusal::UnknownLine(split))
    );

    // Received in full on another fund, then undone: ordered again, with nothing
    // received and no day or invoice; the fund and prices stay as received.
    library.received(LineReceipt {
        items: vec![ItemId(21), ItemId(22), ItemId(23), ItemId(24)],
        fund: FundId(2),
        ..receipt(1, library.version(1), 5, "30")
    });
    let received = library.stored(LineId(1));
    assert_eq!(
        library.undone(LineId(1), ItemStatusChange::Unchanged),
        Undone {
            awaiting: LineId(1),
            merged: false,
        }
    );
    let stored = library.stored(LineId(1));
    assert_eq!(stored[..4], ["5", "0", "ordered", "2"]);
    assert_eq!(stored[4..12], received[4..12], "prices and tax values stay");
    assert_eq!((stored[12].as_str(), stored[13].as_str()), ("-", "-"));
    let received_on: Option<String> = library
        .connection()
        .query_row(
            "SELECT received_on FROM order_line_receipts WHERE line_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(received_on, None);
    // Unchanged: the Items keep the status they took on receiving.
    assert_eq!((library.item(21).5, library.item(24).5), (0, 5));
    assert_eq!(
        library.undo(LineId(1), ItemsMade::Ordering, ItemStatusChange::Unchanged),
        undo_refused(InvoiceChangeRefusal::NotReceived)
    );
}

#[test]
fn an_undo_is_refused_while_the_parent_is_received_or_the_invoice_closed() {
    let library = library();
    library.line(1, 1, 3, false);
    let split = library.received(receipt(1, 1, 1, "29.99")).split.unwrap();
    library.received(receipt(1, library.version(1), 2, "29.99"));
    assert_eq!(
        library.undo(split, ItemsMade::Ordering, ItemStatusChange::Unchanged),
        undo_refused(InvoiceChangeRefusal::ParentReceived(LineId(1)))
    );
    // Undoing the parent's receipt first lets the split one go back to it.
    library.undone(LineId(1), ItemStatusChange::Unchanged);
    library.undone(split, ItemStatusChange::Unchanged);
    assert_eq!(library.stored(LineId(1))[..3], ["3", "0", "ordered"]);

    // A stale page is refused, and so is a receipt on a closed invoice.
    library.received(receipt(1, library.version(1), 3, "29.99"));
    let stale = library.store.change_invoices(
        library.receiver,
        InvoiceCommand::UndoReceipt(ReceiptUndo {
            line: LineId(1),
            line_version: 1,
            library: ItemsMade::Ordering,
            item_status: ItemStatusChange::Unchanged,
            rounding: PriceRounding::Exact,
        }),
    );
    assert_eq!(stale, undo_refused(InvoiceChangeRefusal::LineStale));
    library
        .connection()
        .execute(
            "UPDATE invoices SET closed_on = '2027-01-06' WHERE id = 1",
            [],
        )
        .unwrap();
    assert_eq!(
        library.undo(LineId(1), ItemsMade::Ordering, ItemStatusChange::Unchanged),
        undo_refused(InvoiceChangeRefusal::UndoOnClosedInvoice)
    );
    assert_eq!(library.stored(LineId(1))[..3], ["3", "3", "complete"]);
}

#[test]
fn a_standing_line_keeps_its_quantity_when_a_receipt_is_undone() {
    let library = library();
    library.line(1, 2, 1, false);
    let split = library.received(receipt(1, 1, 4, "29.99")).split.unwrap();
    let before = library.stored(LineId(1));
    library.undone(split, ItemStatusChange::Unchanged);
    // Koha leaves a standing line's parent as it is.
    assert_eq!(library.stored(LineId(1)), before);
    assert_eq!(before[..2], ["1", "0"]);
}

#[test]
fn the_items_made_on_receiving_are_deleted_unless_the_catalog_keeps_one() {
    let library = library();
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing,
                 items_made)
                 VALUES (4, {alfa}, 'Cesta no recebimento', '2027-01-02', '2027-01-03', 0,
                     'receiving');",
            alfa = library.alfa.0
        ))
        .unwrap();
    library.line(1, 4, 3, false);
    let split = library
        .received(LineReceipt {
            made: OrderItems::Checked {
                library: ItemsMade::Ordering,
                copies: Some(copies(Some("R100"))),
            },
            ..receipt(1, 1, 2, "29.99")
        })
        .split
        .unwrap();
    let made: Vec<i64> = library
        .connection()
        .prepare("SELECT item_id FROM order_line_items WHERE line_id = ?1 ORDER BY item_id")
        .unwrap()
        .query_map([split.0], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(made.len(), 2);
    // An Item in transit is kept by the catalog, so the whole undo is refused.
    library
        .connection()
        .execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (?1, 1, 1, 'manual', '2027-01-06T10:00:00Z')",
            [made[1]],
        )
        .unwrap();
    assert_eq!(
        library.undo(split, ItemsMade::Ordering, ItemStatusChange::Unchanged),
        undo_refused(InvoiceChangeRefusal::ItemKept {
            item: ItemId(made[1]),
            reason: DeleteRefusal::InTransit,
        })
    );
    library
        .connection()
        .execute(
            "UPDATE transfers SET arrived_at = '2027-01-06T11:00:00Z'",
            [],
        )
        .unwrap();
    library.undone(split, ItemStatusChange::Unchanged);
    let left: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    let gone: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM deleted_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!((left, gone), (0, 2));
    assert_eq!(library.stored(LineId(1))[..3], ["3", "0", "ordered"]);
}

/// The Pass 2 probe of the repeated confirmation, with the answer asserted (item 23): a
/// partial receipt whose confirmation is sent three times writes its copies, its split
/// line, its Items and its audit entry once, and the repetitions are told that the
/// receipt is already recorded, not that someone changed the line.
#[test]
fn a_receipt_confirmed_again_is_already_recorded_and_writes_once() {
    let library = library();
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing,
                 items_made)
                 VALUES (4, {alfa}, 'Cesta no recebimento', '2027-01-02', '2027-01-03', 0,
                     'receiving');",
            alfa = library.alfa.0
        ))
        .unwrap();
    library.line(1, 4, 3, false);
    let confirmation = LineReceipt {
        made: OrderItems::Checked {
            library: ItemsMade::Ordering,
            copies: Some(copies(Some("R100"))),
        },
        ..receipt(1, 1, 2, "29.99")
    };
    let counts = || -> Vec<i64> {
        [
            "SELECT count(*) FROM items",
            "SELECT count(*) FROM order_lines",
            "SELECT count(*) FROM order_line_items",
            "SELECT coalesce(sum(received), 0) FROM order_lines",
            "SELECT coalesce(sum(quantity), 0) FROM order_lines",
            "SELECT count(*) FROM audit_log",
        ]
        .iter()
        .map(|sql| {
            library
                .connection()
                .query_row(sql, [], |row| row.get(0))
                .unwrap()
        })
        .collect()
    };
    let refusal = |result: Result<InvoiceOutput, InvoicesError>| match result {
        Err(InvoicesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    };
    library.received(confirmation.clone());
    let written = counts();
    for _ in 0..2 {
        assert_eq!(
            refusal(library.receive(confirmation.clone())),
            InvoiceChangeRefusal::AlreadyReceived
        );
        assert_eq!(counts(), written);
    }
    assert_eq!(
        InvoiceChangeRefusal::AlreadyReceived.message_key(),
        "receipt-already-saved"
    );

    // The same form from another account is not a repetition: someone else changed the line.
    let other = account(&library.store, "outra", &[Permission::ReceiveOrders]);
    let theirs = library.store.change_invoices(
        other,
        InvoiceCommand::Receive(Box::new(confirmation.clone())),
    );
    assert_eq!(refusal(theirs), InvoiceChangeRefusal::LineStale);
    // Nor is a different receipt read at the same stale version.
    let different = LineReceipt {
        copies: 1,
        ..confirmation.clone()
    };
    assert_eq!(
        refusal(library.receive(different)),
        InvoiceChangeRefusal::LineStale
    );

    // The first form sent again after a second receipt is still that first receipt.
    library.received(receipt(1, 2, 1, "29.99"));
    let written = counts();
    assert_eq!(
        refusal(library.receive(confirmation)),
        InvoiceChangeRefusal::AlreadyReceived
    );
    assert_eq!(counts(), written);
}

/// Undoing a receipt twice with the version read once: the second is told the receipt was
/// already undone (item 23).
#[test]
fn a_receipt_undone_again_is_already_undone() {
    let library = library();
    library.line(1, 1, 3, false);
    library.received(receipt(1, 1, 3, "29.99"));
    let undo = InvoiceCommand::UndoReceipt(ReceiptUndo {
        line: LineId(1),
        line_version: 2,
        library: ItemsMade::Ordering,
        item_status: ItemStatusChange::Unchanged,
        rounding: PriceRounding::Exact,
    });
    let send = |who| library.store.change_invoices(who, undo.clone());
    assert!(matches!(
        send(library.receiver),
        Ok(InvoiceOutput::ReceiptUndone(_))
    ));
    let audit = || -> i64 {
        library
            .connection()
            .query_row("SELECT count(*) FROM audit_log", [], |row| row.get(0))
            .unwrap()
    };
    let written = audit();
    assert!(matches!(
        send(library.receiver),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::AlreadyUndone))
    ));
    assert_eq!(audit(), written);
    let other = account(&library.store, "outra", &[Permission::ReceiveOrders]);
    assert!(matches!(
        send(other),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::LineStale))
    ));
}

impl Library {
    /// The titles that wait for cataloging, with how many expected properties each misses.
    fn to_catalog(&self) -> Vec<(i64, String, usize)> {
        let page = self.store.titles_to_catalog(1).unwrap();
        assert_eq!(page.total, u64::try_from(page.titles.len()).unwrap());
        page.titles
            .into_iter()
            .map(|title| {
                (
                    title.instance.0,
                    title.received_on.to_string(),
                    title.missing.len(),
                )
            })
            .collect()
    }

    fn expect(&self, staff: StaffId, rules: Vec<QualityRule>) {
        let version = self.store.quality_rules().unwrap().row_version;
        self.store
            .save_quality_rules(staff, rules, version)
            .unwrap();
    }
}

/// docs/specs/catalog/quality-rules.md, items 24, 26 and 27.
#[test]
fn the_first_copy_received_puts_the_title_before_who_catalogs_it() {
    let library = library();
    library.line(1, 1, 5, false);
    library.line(2, 1, 1, false);
    library.items_on_order(1);
    assert_eq!(library.to_catalog(), []);
    // Two of the five: the title waits from the day they came.
    let split = library
        .received(LineReceipt {
            items: vec![ItemId(21), ItemId(22)],
            ..receipt(1, 1, 2, "29.99")
        })
        .split
        .unwrap();
    let waiting = [(10, "2027-01-05".to_owned(), 0)];
    assert_eq!(library.to_catalog(), waiting);

    // Another line of the title, received later, neither adds it again nor holds its day.
    library.received(LineReceipt {
        received_on: date(2027, 1, 9),
        today: None,
        early: false,
        ..receipt(2, 1, 1, "29.99")
    });
    assert_eq!(library.to_catalog(), waiting);
    // Undoing one receipt leaves the other, and undoing both takes the title off.
    library.undone(split, ItemStatusChange::Unchanged);
    assert_eq!(library.to_catalog(), waiting);
    library.undone(LineId(2), ItemStatusChange::Unchanged);
    assert_eq!(library.to_catalog(), []);
}

/// Items 24 and 26: a gift of the title and an order of it, whichever came first.
#[test]
fn a_gift_of_the_title_counts_beside_its_orders() {
    let library = library();
    library.line(1, 1, 5, false);
    library.items_on_order(1);
    let accepted = "INSERT INTO gift_entries (id, kind, branch_id, received_on)
                        SELECT 1, 'gift', min(id), '2027-01-02' FROM branches;
                    INSERT INTO gift_titles (id, entry_id, title, copies, decision, decided_on,
                        instance_id)
                        VALUES (1, 1, 'Romance fictício', 1, 'accepted', '2027-01-02', 10);";
    let split = library
        .received(LineReceipt {
            items: vec![ItemId(21)],
            ..receipt(1, 1, 1, "29.99")
        })
        .split
        .unwrap();
    let waiting = [(10, "2027-01-05".to_owned(), 0)];
    assert_eq!(library.to_catalog(), waiting);
    // The gift accepted since keeps the title on the list when the receipt is undone.
    library.connection().execute_batch(accepted).unwrap();
    library.undone(split, ItemStatusChange::Unchanged);
    assert_eq!(library.to_catalog(), waiting);
    // And once the title was cataloged as a gift, the order does not bring it back.
    library
        .connection()
        .execute("DELETE FROM instances_to_catalog", [])
        .unwrap();
    library.received(LineReceipt {
        items: vec![ItemId(21)],
        ..receipt(1, 3, 1, "29.99")
    });
    assert_eq!(library.to_catalog(), []);
}

/// Item 24: what the library already had, and what its serials work uses, do not wait.
#[test]
fn a_title_the_library_already_had_does_not_wait_for_cataloging() {
    let library = library();
    library.line(1, 1, 1, false);
    library
        .connection()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Livros');
             INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id,
                 acquired_on)
                 VALUES (90, 10, 1, 1, 1, '2020-01-02');",
        )
        .unwrap();
    library.received(receipt(1, 1, 1, "29.99"));
    assert_eq!(library.to_catalog(), []);
}

/// Items 26 and 28.
#[test]
fn a_title_leaves_when_it_is_complete_or_when_someone_says_it_is_done() {
    let library = library();
    library.line(1, 1, 1, false);
    let head = account(&library.store, "chefe", &[Permission::CatalogPolicy]);
    let cataloger = account(&library.store, "catalogo", &[Permission::Cataloguing]);
    let extent = QualityRule::new(EntityKind::Instance, "extent").unwrap();
    let subject = QualityRule::new(EntityKind::Work, "subject").unwrap();
    library.expect(head, vec![extent.clone(), subject.clone()]);
    library.received(receipt(1, 1, 1, "29.99"));
    assert_eq!(library.to_catalog(), [(10, "2027-01-05".to_owned(), 2)]);

    // With nothing expected any more, only a person takes it off; with a rule it meets, it
    // leaves by itself, and there is nothing left to finish.
    library.expect(head, vec![]);
    assert_eq!(library.to_catalog(), [(10, "2027-01-05".to_owned(), 0)]);
    let title = QualityRule::new(EntityKind::Instance, "extent").unwrap();
    library
        .connection()
        .execute("UPDATE instances SET extent = '200 p.' WHERE id = 10", [])
        .unwrap();
    library.expect(head, vec![title]);
    assert_eq!(library.to_catalog(), []);
    let finish = |staff| {
        library
            .store
            .apply(staff, Edit::FinishCataloging(InstanceId(10)))
    };
    assert_eq!(
        finish(cataloger),
        Err(EditFailed::Refused(
            CatalogRefusal::NotWaitingForCataloging(InstanceId(10))
        ))
    );
    // A rule turned on later brings it back.
    library.expect(head, vec![extent, subject]);
    assert_eq!(library.to_catalog(), [(10, "2027-01-05".to_owned(), 1)]);

    assert!(finish(head).is_err(), "the head may not catalog");
    assert_eq!(library.to_catalog().len(), 1);
    assert_eq!(
        finish(cataloger),
        Ok(CatalogOutput::CatalogingFinished(InstanceId(10)))
    );
    assert_eq!(library.to_catalog(), []);
    assert!(finish(cataloger).is_err());
    // Said once: the record's History has one line of it.
    let lines: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE a.kind = 'catalog.finish_cataloging' AND e.entity_id = 10",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(lines, 1);
}

/// Item 25.
#[test]
fn the_list_of_titles_received_has_pages_and_starts_with_the_one_that_waits_longest() {
    let library = library();
    let titles = TITLES_PER_PAGE + 1;
    library
        .connection()
        .execute_batch(&format!(
            "WITH RECURSIVE n (id) AS (SELECT 101 UNION ALL SELECT id + 1 FROM n
                 WHERE id < 100 + {titles})
             INSERT INTO instances (id, work_id, title) SELECT id, 1, 'Livro ' || id FROM n;
             INSERT INTO instances_to_catalog (instance_id, origin, since)
                 SELECT id, 'order', CASE id WHEN 130 THEN '2026-12-01' ELSE '2027-01-05' END
                 FROM instances WHERE id > 100;"
        ))
        .unwrap();
    let page = |page| library.store.titles_to_catalog(page).unwrap();
    let first = page(1);
    assert_eq!(first.titles.len(), TITLES_PER_PAGE);
    assert_eq!(first.total, u64::try_from(titles).unwrap());
    assert_eq!(first.titles.first().unwrap().instance, InstanceId(130));
    let last = page(2);
    assert_eq!((last.page, last.titles.len()), (2, 1));
    // A page past the end, as after finishing the last title of it, is the last one.
    assert_eq!(page(9), last);
}

/// What the staff home of `staff` tells: the lines with their copies, and how many in all.
fn told(library: &Library, staff: StaffId, limit: usize) -> (Vec<(i64, u16)>, usize) {
    let arrivals = library.store.arrivals(staff, limit).unwrap();
    let newest = arrivals
        .newest
        .iter()
        .map(|arrival| (arrival.line.0, arrival.copies))
        .collect();
    (newest, arrivals.total)
}

#[test]
fn whoever_created_the_line_is_told_what_arrived_until_they_say_they_saw_it() {
    let library = library();
    let (clerk, receiver) = (library.clerk, library.receiver);
    library.line(1, 1, 5, false);
    library.line(2, 1, 1, false);
    library.line(3, 1, 1, false);
    library
        .connection()
        .execute_batch(&format!(
            "UPDATE order_lines SET creator_id = {} WHERE id = 1;
             UPDATE order_lines SET creator_id = {} WHERE id = 2;",
            clerk.0, receiver.0
        ))
        .unwrap();
    let split = library.received(receipt(1, 1, 2, "29.99")).split.unwrap();
    assert_eq!(told(&library, clerk, 5), (vec![(split.0, 2)], 1));
    let first = library.store.arrivals(clerk, 5).unwrap().newest.remove(0);
    assert_eq!(first.title, "Romance fictício");
    assert_eq!(first.on, date(2027, 1, 5));
    library.received(LineReceipt {
        received_on: date(2027, 1, 6),
        today: None,
        early: false,
        ..receipt(1, 2, 3, "29.99")
    });
    assert_eq!(told(&library, clerk, 5), (vec![(1, 3), (split.0, 2)], 2));
    assert_eq!(told(&library, clerk, 1), (vec![(1, 3)], 2));
    // Who received their own order knows it, and a line without a creator tells no one.
    library.received(receipt(2, 1, 1, "29.99"));
    library.received(receipt(3, 1, 1, "29.99"));
    assert_eq!(told(&library, receiver, 5), (vec![], 0));

    // Another person's button takes nothing from this home.
    let seen = |staff: StaffId, line: i64| {
        let command = BoardCommand::ArrivalsSeen(vec![LineId(line)]);
        NoticeBoard::change(&library.store, staff, command).unwrap();
    };
    seen(receiver, 1);
    assert_eq!(told(&library, clerk, 5).1, 2);
    seen(clerk, 1);
    seen(clerk, 1);
    assert_eq!(told(&library, clerk, 5), (vec![(split.0, 2)], 1));

    // Undoing the first receipt gives its copies to line 1 and takes the note away.
    library.undone(LineId(1), ItemStatusChange::Unchanged);
    library.undone(split, ItemStatusChange::Unchanged);
    assert_eq!(told(&library, clerk, 5), (vec![], 0));
    // Received in full again, it is told again, and undoing takes it away.
    library.received(receipt(1, library.version(1), 5, "29.99"));
    assert_eq!(told(&library, clerk, 5), (vec![(1, 5)], 1));
    library.undone(LineId(1), ItemStatusChange::Unchanged);
    assert_eq!(told(&library, clerk, 5), (vec![], 0));
}
