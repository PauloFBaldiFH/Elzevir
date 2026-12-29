// SPDX-License-Identifier: GPL-3.0-or-later
//! Invoices' adjustments and the reasons for them through the writer
//! (docs/specs/acquisitions/receiving.md, items 5 to 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::accounts::SendId;
use elzevir_app::budgets::{BudgetChangeRefusal, BudgetCommand, Budgets, BudgetsError};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::invoice_adjustments::{
    AdjustmentChange, AdjustmentId, AdjustmentReasonChange, InvoiceAdjustment,
};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices,
    InvoicesError,
};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::catalog::FundOrders;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorOutput, Vendors};
use elzevir_domain::acquisitions::adjustment::{Adjustment, AdjustmentRefusal};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::InvoiceDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::totals::{Balance, FundValues, Totals};
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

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
    keeper: StaffId,
    clerk: StaffId,
    invoice: InvoiceId,
}

/// A clerk with `invoices`, a keeper with every fund and `invoices`; fund 1 anyone may use, fund 2 only
/// its owner, fund 3 in a locked budget; one open invoice.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(
        &store,
        "chefia",
        &[
            Permission::Vendors,
            Permission::AllFunds,
            Permission::Invoices,
        ],
    );
    let clerk = account(&store, "notas", &[Permission::Invoices]);
    let owner = account(&store, "dona", &[Permission::Invoices]);
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 1);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
                 VALUES (1, 1, 'GER', 'ger', 'Geral', 0, 'anyone', NULL),
                        (2, 1, 'RAR', 'rar', 'Raros', 0, 'owner', {}),
                        (3, 2, 'GER', 'ger', 'Geral', 0, 'anyone', NULL);",
            owner.0
        ))
        .unwrap();
    let saved = store
        .change(
            keeper,
            VendorCommand::Add(Vendor {
                name: "Livraria Fictícia".to_owned(),
                active: true,
                notes: String::new(),
                contacts: Vec::new(),
                purchasing: Purchasing::new_vendor(),
            }),
        )
        .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = saved else {
        panic!("expected a vendor")
    };
    let saved = store
        .change_invoices(
            clerk,
            InvoiceCommand::Add {
                vendor,
                header: InvoiceHeader {
                    invoice: InvoiceDraft {
                        number: "NF 1".to_owned(),
                        ..InvoiceDraft::default()
                    },
                    shipping_fund: None,
                },
            },
        )
        .unwrap();
    let InvoiceOutput::Saved { id: invoice, .. } = saved else {
        panic!("expected an invoice")
    };
    Library {
        dir,
        store,
        keeper,
        clerk,
        invoice,
    }
}

fn adjustment(amount: i64, reason: Option<&str>, fund: Option<i64>) -> InvoiceAdjustment {
    InvoiceAdjustment {
        adjustment: Adjustment {
            amount,
            reason: reason.map(str::to_owned),
            note: String::new(),
            encumber_while_open: true,
        },
        fund: fund.map(FundId),
    }
}

fn change(
    library: &Library,
    staff: StaffId,
    change: AdjustmentChange,
) -> Result<InvoiceOutput, InvoicesError> {
    library
        .store
        .change_invoices(staff, InvoiceCommand::Adjustment(change))
}

fn refusal(result: Result<InvoiceOutput, InvoicesError>) -> InvoiceChangeRefusal {
    match result {
        Err(InvoicesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn add(library: &Library, adjustment: InvoiceAdjustment) -> AdjustmentId {
    let saved = change(
        library,
        library.clerk,
        AdjustmentChange::Add {
            send: None,
            invoice: library.invoice,
            adjustment,
        },
    )
    .unwrap();
    let InvoiceOutput::AdjustmentSaved { id, row_version: 1 } = saved else {
        panic!("expected a new adjustment, got {saved:?}")
    };
    id
}

#[test]
fn adjustments_are_kept_changed_and_deleted_with_their_version() {
    let library = library();
    let credit = add(&library, adjustment(-2_500_000, None, Some(1)));
    let noted = add(&library, adjustment(0, Some(" Desconto "), None));
    let stored = library.store.adjustments(library.invoice).unwrap();
    assert_eq!(
        stored.iter().map(|stored| stored.id).collect::<Vec<_>>(),
        [credit, noted]
    );
    assert_eq!(
        stored[1].adjustment.adjustment.reason.as_deref(),
        Some("Desconto")
    );
    assert_eq!(stored[0].adjustment.fund, Some(FundId(1)));

    let edited = change(
        &library,
        library.clerk,
        AdjustmentChange::Edit {
            id: credit,
            row_version: 1,
            adjustment: adjustment(1_000_000, Some("Frete"), None),
        },
    );
    assert_eq!(
        edited,
        Ok(InvoiceOutput::AdjustmentSaved {
            id: credit,
            row_version: 2
        })
    );
    let stale = change(
        &library,
        library.clerk,
        AdjustmentChange::Delete {
            id: credit,
            row_version: 1,
        },
    );
    assert_eq!(refusal(stale), InvoiceChangeRefusal::Stale);
    assert_eq!(
        change(
            &library,
            library.clerk,
            AdjustmentChange::Delete {
                id: credit,
                row_version: 2,
            },
        ),
        Ok(InvoiceOutput::AdjustmentDeleted(credit))
    );
    let gone = change(
        &library,
        library.clerk,
        AdjustmentChange::Delete {
            id: credit,
            row_version: 2,
        },
    );
    assert_eq!(
        refusal(gone),
        InvoiceChangeRefusal::UnknownAdjustment(credit)
    );
}

#[test]
fn an_adjustment_needs_an_amount_or_a_reason_an_invoice_and_a_usable_fund() {
    let library = library();
    let try_add = |adjustment: InvoiceAdjustment, invoice: InvoiceId| {
        refusal(change(
            &library,
            library.clerk,
            AdjustmentChange::Add {
                send: None,
                invoice,
                adjustment,
            },
        ))
    };
    assert_eq!(
        try_add(adjustment(0, None, None), library.invoice),
        InvoiceChangeRefusal::Adjustment(AdjustmentRefusal::Empty)
    );
    assert_eq!(
        try_add(adjustment(1, None, None), InvoiceId(99)),
        InvoiceChangeRefusal::Unknown(InvoiceId(99))
    );
    assert_eq!(
        try_add(adjustment(1, None, Some(2)), library.invoice),
        InvoiceChangeRefusal::FundNotYours
    );
    assert_eq!(
        try_add(adjustment(1, None, Some(3)), library.invoice),
        InvoiceChangeRefusal::FundClosed
    );
    assert_eq!(
        try_add(adjustment(1, None, Some(9)), library.invoice),
        InvoiceChangeRefusal::UnknownFund(FundId(9))
    );
    // A fund the adjustment already names stays when it is no longer offered.
    let kept = change(
        &library,
        library.keeper,
        AdjustmentChange::Add {
            send: None,
            invoice: library.invoice,
            adjustment: adjustment(5, None, Some(2)),
        },
    );
    let Ok(InvoiceOutput::AdjustmentSaved { id, .. }) = kept else {
        panic!("expected a new adjustment, got {kept:?}")
    };
    assert!(
        change(
            &library,
            library.clerk,
            AdjustmentChange::Edit {
                id,
                row_version: 1,
                adjustment: adjustment(7, None, Some(2)),
            },
        )
        .is_ok()
    );
}

#[test]
fn a_fund_an_adjustment_names_is_kept_and_the_invoice_takes_its_adjustments_along() {
    let library = library();
    add(&library, adjustment(3_000_000, None, Some(1)));
    let delete_fund = || {
        library.store.change_budgets(
            library.keeper,
            BudgetCommand::DeleteFund {
                id: FundId(1),
                desk: None,
            },
        )
    };
    assert!(matches!(
        delete_fund(),
        Err(BudgetsError::Refused(
            BudgetChangeRefusal::FundHasInvoices { invoices: 1 }
        ))
    ));
    let deleter = account(&library.store, "apagar", &[Permission::DeleteInvoices]);
    library
        .store
        .change_invoices(
            deleter,
            InvoiceCommand::Delete {
                id: library.invoice,
                row_version: 1,
            },
        )
        .unwrap();
    assert!(
        library
            .store
            .adjustments(library.invoice)
            .unwrap()
            .is_empty()
    );
    assert!(delete_fund().is_ok());
}

#[test]
fn the_reasons_are_unique_without_case_and_renamed_or_removed() {
    let library = library();
    let reason = |change: AdjustmentReasonChange| {
        library
            .store
            .change_invoices(library.clerk, InvoiceCommand::AdjustmentReason(change))
    };
    let names = || -> Vec<String> {
        library
            .store
            .adjustment_reasons()
            .unwrap()
            .into_iter()
            .map(|reason| reason.name)
            .collect()
    };
    for name in ["Frete extra", " Desconto "] {
        assert_eq!(
            reason(AdjustmentReasonChange::Add {
                name: name.to_owned()
            }),
            Ok(InvoiceOutput::ReasonChanged)
        );
    }
    assert_eq!(names(), ["Desconto", "Frete extra"]);
    assert_eq!(
        refusal(reason(AdjustmentReasonChange::Add {
            name: "DESCONTO".to_owned()
        })),
        InvoiceChangeRefusal::ReasonTaken
    );
    assert_eq!(
        refusal(reason(AdjustmentReasonChange::Add {
            name: "  ".to_owned()
        })),
        InvoiceChangeRefusal::BadReasonName
    );
    let first = library.store.adjustment_reasons().unwrap()[0].id;
    assert_eq!(
        refusal(reason(AdjustmentReasonChange::Rename {
            id: first,
            name: "frete EXTRA".to_owned()
        })),
        InvoiceChangeRefusal::ReasonTaken
    );
    assert!(
        reason(AdjustmentReasonChange::Rename {
            id: first,
            name: "Abatimento".to_owned()
        })
        .is_ok()
    );
    assert!(reason(AdjustmentReasonChange::Remove { id: first }).is_ok());
    assert_eq!(names(), ["Frete extra"]);
    assert_eq!(
        refusal(reason(AdjustmentReasonChange::Remove { id: first })),
        InvoiceChangeRefusal::UnknownReason(first)
    );
}

/// Item 8: the budget's page reads the invoices charged to its funds, and the fund
/// report counts them as the page does.
#[test]
fn invoice_charges_reach_the_budget_page_and_the_fund_report() {
    let library = library();
    // The open invoice: 3.00 that encumbers fund 1, and 50.00 that does not.
    add(&library, adjustment(3_000_000, None, Some(1)));
    let mut waiting = adjustment(50_000_000, None, Some(1));
    waiting.adjustment.encumber_while_open = false;
    add(&library, waiting);
    // A closed invoice with 15.00 shipping on fund 1 and a credit of 4.00 on fund 2, and
    // an open one whose shipping goes to the locked budget's fund.
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO invoices (id, vendor_id, number, number_key, shipping,
                                   shipping_fund_id, closed_on)
                 SELECT 2, vendor_id, 'NF 2', 'nf 2', 15000000, 1, '2027-02-01'
                 FROM invoices WHERE id = 1;
             INSERT INTO invoices (id, vendor_id, number, number_key, shipping,
                                   shipping_fund_id)
                 SELECT 3, vendor_id, 'NF 3', 'nf 3', 7000000, 3 FROM invoices WHERE id = 1;
             INSERT INTO invoice_adjustments (invoice_id, amount, fund_id, encumber_while_open)
                 VALUES (2, -4000000, 2, 0);",
        )
        .unwrap();

    let read = library.store.budget_invoices(BudgetId(1)).unwrap();
    let numbers: Vec<_> = read.iter().map(|invoice| invoice.number.as_str()).collect();
    assert_eq!(numbers, ["NF 1", "NF 2"]);
    let first = &read[0].cost;
    assert!(!first.closed);
    assert_eq!(first.shipping, None);
    assert_eq!(first.adjustments.len(), 2);
    let second = &read[1].cost;
    assert!(second.closed);
    assert_eq!(second.shipping, Some((FundId(1), 15_000_000)));
    assert_eq!(second.adjustments[0].amount, -4_000_000);
    let locked = library.store.budget_invoices(BudgetId(2)).unwrap();
    assert_eq!(locked.len(), 1);
    assert_eq!(locked[0].cost.shipping, Some((FundId(3), 7_000_000)));

    let reader = account(
        &library.store,
        "relatorios",
        &[Permission::ReportStudio, Permission::AllFunds],
    );
    let Some(FundOrders::Complete(rows)) = library
        .store
        .fund_orders(reader, BudgetId(1), "", FundValues::default())
        .unwrap()
    else {
        panic!("expected the funds")
    };
    let totals: Vec<_> = rows
        .iter()
        .map(|row| (row.code.as_str(), row.totals))
        .collect();
    assert_eq!(
        totals,
        [
            (
                "GER",
                Totals {
                    ordered: Balance::from_millionths(3_000_000),
                    spent: Balance::from_millionths(15_000_000),
                }
            ),
            (
                "RAR",
                Totals {
                    ordered: Balance::ZERO,
                    spent: Balance::from_millionths(-4_000_000),
                }
            ),
        ]
    );
}

/// A double click on "Save" of a new adjustment (orders.md, item 29; audit of rules, ACQ-6).
#[test]
fn a_new_adjustment_sent_twice_is_one_adjustment() {
    let library = library();
    let send = |word: &str| {
        change(
            &library,
            library.clerk,
            AdjustmentChange::Add {
                send: Some(SendId::of_terminal(&[word])),
                invoice: library.invoice,
                adjustment: adjustment(12_000_000, None, None),
            },
        )
    };
    send("first").unwrap();
    assert_eq!(
        refusal(send("first")),
        InvoiceChangeRefusal::AlreadySent(library.invoice)
    );
    send("second").unwrap();
    assert_eq!(library.store.adjustments(library.invoice).unwrap().len(), 2);
}
