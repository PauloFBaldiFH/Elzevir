// SPDX-License-Identifier: GPL-3.0-or-later
//! Vendors' invoices through the writer (docs/specs/acquisitions/receiving.md, items 1 to
//! 5), merging included.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::budgets::{BudgetChangeRefusal, BudgetCommand, Budgets, BudgetsError};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::invoice_adjustments::{AdjustmentChange, InvoiceAdjustment};
use elzevir_app::invoices::{
    DayRange, InvoiceChangeRefusal, InvoiceCommand, InvoiceFilter, InvoiceHeader, InvoiceId,
    InvoiceOutput, Invoices, InvoicesError,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{
    VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::adjustment::Adjustment;
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::{
    InvoiceDraft, InvoiceRefusal, InvoiceState, InvoiceStateRefusal,
};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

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
    dir: tempfile::TempDir,
    store: ElzevirStore,
    keeper: StaffId,
    clerk: StaffId,
    vendor: VendorId,
}

fn vendor(store: &ElzevirStore, keeper: StaffId, name: &str, active: bool) -> VendorId {
    let added = Vendors::change(
        store,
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

/// A store with a vendor, a keeper of vendors and funds, a clerk with `invoices`, and four
/// funds: open, owner-only, in a locked budget and in an inactive one.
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
        "fornecedores",
        &[Permission::Vendors, Permission::AllFunds],
    );
    let clerk = account(&store, "notas", &[Permission::Invoices]);
    let owner = account(&store, "dona", &[Permission::Invoices]);
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 1),
                        (3, 'Livros 2025', '2025-01-01', '2025-12-31', 0, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
                 VALUES (1, 1, 'FRE', 'fre', 'Frete', 0, 'anyone', NULL),
                        (2, 1, 'RAR', 'rar', 'Raros', 0, 'owner', {}),
                        (3, 2, 'FRE', 'fre', 'Frete', 0, 'anyone', NULL),
                        (4, 3, 'FRE', 'fre', 'Frete', 0, 'anyone', NULL);",
            owner.0
        ))
        .unwrap();
    let vendor = vendor(&store, keeper, "Livraria Fictícia", true);
    Library {
        dir,
        store,
        keeper,
        clerk,
        vendor,
    }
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

fn add(library: &Library, vendor: VendorId, header: InvoiceHeader) -> InvoiceId {
    let saved = library
        .store
        .change_invoices(library.clerk, InvoiceCommand::Add { vendor, header })
        .unwrap();
    let InvoiceOutput::Saved { id, row_version: 1 } = saved else {
        panic!("expected a new invoice, got {saved:?}")
    };
    id
}

fn refusal(result: Result<InvoiceOutput, InvoicesError>) -> InvoiceChangeRefusal {
    match result {
        Err(InvoicesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

#[test]
fn an_invoice_is_kept_with_its_dates_shipping_cost_and_fund() {
    let library = library();
    let mut typed = header("  NF 0001 ");
    typed.invoice.shipped_on = Some(date(2027, 3, 1));
    typed.invoice.billed_on = Some(date(2027, 3, 2));
    typed.invoice.shipping = Some(amount("12.345678"));
    typed.shipping_fund = Some(FundId(1));
    let id = add(&library, library.vendor, typed);
    let stored = library.store.invoice(id).unwrap().unwrap();
    assert_eq!(stored.vendor, library.vendor);
    assert_eq!(stored.invoice.number, "NF 0001");
    assert_eq!(stored.invoice.shipped_on, Some(date(2027, 3, 1)));
    assert_eq!(stored.invoice.billed_on, Some(date(2027, 3, 2)));
    assert_eq!(stored.invoice.shipping, Some(amount("12.345678")));
    assert_eq!(stored.shipping_fund, Some(FundId(1)));
    assert_eq!(stored.state, InvoiceState::Open);
    assert_eq!(stored.row_version, 1);
    // A vendor that does not exist, and a number left empty, are refused.
    assert_eq!(
        refusal(library.store.change_invoices(
            library.clerk,
            InvoiceCommand::Add {
                vendor: VendorId(99),
                header: header("NF 2"),
            },
        )),
        InvoiceChangeRefusal::UnknownVendor(VendorId(99))
    );
    assert_eq!(
        refusal(library.store.change_invoices(
            library.clerk,
            InvoiceCommand::Add {
                vendor: library.vendor,
                header: header("   "),
            },
        )),
        InvoiceChangeRefusal::Invalid(InvoiceRefusal::NumberMissing)
    );
}

#[test]
fn an_inactive_vendor_takes_an_invoice_too() {
    // Koha's `parcels.pl` creates one for any vendor (receiving.md, item 1).
    let library = library();
    let away = vendor(&library.store, library.keeper, "Editora Parada", false);
    let id = add(&library, away, header("NF 9"));
    assert_eq!(library.store.invoice(id).unwrap().unwrap().vendor, away);
}

#[test]
fn the_shipping_fund_must_be_open_and_usable_unless_already_named() {
    let library = library();
    let with = |fund: i64| InvoiceHeader {
        shipping_fund: Some(FundId(fund)),
        ..header("NF 3")
    };
    let try_add = |fund: i64| {
        library.store.change_invoices(
            library.clerk,
            InvoiceCommand::Add {
                vendor: library.vendor,
                header: with(fund),
            },
        )
    };
    assert_eq!(
        refusal(try_add(99)),
        InvoiceChangeRefusal::UnknownFund(FundId(99))
    );
    assert_eq!(refusal(try_add(3)), InvoiceChangeRefusal::FundClosed);
    assert_eq!(refusal(try_add(4)), InvoiceChangeRefusal::FundClosed);
    assert_eq!(refusal(try_add(2)), InvoiceChangeRefusal::FundNotYours);
    // A fund locked after the invoice named it stays on it.
    let id = add(&library, library.vendor, with(1));
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE budgets SET locked = 1 WHERE id = 1", [])
        .unwrap();
    let mut changed = with(1);
    changed.invoice.billed_on = Some(TODAY);
    assert_eq!(
        library.store.change_invoices(
            library.clerk,
            InvoiceCommand::Edit {
                id,
                row_version: 1,
                header: changed,
            },
        ),
        Ok(InvoiceOutput::Saved { id, row_version: 2 })
    );
}

#[test]
fn an_invoice_closes_reopens_and_refuses_a_stale_form() {
    let library = library();
    let reopener = account(
        &library.store,
        "reabrir",
        &[Permission::Invoices, Permission::ReopenInvoices],
    );
    let id = add(&library, library.vendor, header("NF 4"));
    let close = |row_version| InvoiceCommand::Close {
        id,
        row_version,
        today: TODAY,
    };
    assert_eq!(
        library.store.change_invoices(library.clerk, close(1)),
        Ok(InvoiceOutput::Saved { id, row_version: 2 })
    );
    assert_eq!(
        library.store.invoice(id).unwrap().unwrap().state,
        InvoiceState::Closed(TODAY)
    );
    assert_eq!(
        refusal(library.store.change_invoices(library.clerk, close(1))),
        InvoiceChangeRefusal::Stale
    );
    assert_eq!(
        refusal(library.store.change_invoices(library.clerk, close(2))),
        InvoiceChangeRefusal::State(InvoiceStateRefusal::AlreadyClosed)
    );
    // A closed invoice's header still changes, as on Koha's page (item 4).
    let mut renamed = header("NF 4-A");
    renamed.invoice.shipping = Some(amount("5"));
    assert_eq!(
        library.store.change_invoices(
            library.clerk,
            InvoiceCommand::Edit {
                id,
                row_version: 2,
                header: renamed,
            },
        ),
        Ok(InvoiceOutput::Saved { id, row_version: 3 })
    );
    let reopen = |row_version| InvoiceCommand::Reopen { id, row_version };
    assert_eq!(
        library.store.change_invoices(reopener, reopen(3)),
        Ok(InvoiceOutput::Saved { id, row_version: 4 })
    );
    assert_eq!(
        refusal(library.store.change_invoices(reopener, reopen(4))),
        InvoiceChangeRefusal::State(InvoiceStateRefusal::NotClosed)
    );
    let stored = library.store.invoice(id).unwrap().unwrap();
    assert_eq!(stored.state, InvoiceState::Open);
    assert_eq!(stored.invoice.number, "NF 4-A");
}

#[test]
fn a_repeated_number_is_found_without_case_and_spaces() {
    let library = library();
    let other = vendor(&library.store, library.keeper, "Editora Fictícia", true);
    let first = add(&library, library.vendor, header("NF-Ä10"));
    let second = add(&library, library.vendor, header(" nf-ä10 "));
    add(&library, library.vendor, header("NF-Ä100"));
    add(&library, other, header("NF-Ä10"));
    let found = |except| {
        library
            .store
            .same_number(library.vendor, "nf-Ä10", except)
            .unwrap()
            .into_iter()
            .map(|invoice| invoice.id)
            .collect::<Vec<_>>()
    };
    // Koha's `LIKE '%NF-Ä10%'` would also list NF-Ä100; here only the same number.
    assert_eq!(found(None).len(), 2);
    assert!(found(None).contains(&first) && found(None).contains(&second));
    assert_eq!(found(Some(first)), [second]);
}

#[test]
fn a_vendors_invoices_list_open_ones_first_and_newest_shipment_first() {
    let library = library();
    let shipped = |number: &str, day: Option<Date>| InvoiceHeader {
        invoice: InvoiceDraft {
            number: number.to_owned(),
            shipped_on: day,
            ..InvoiceDraft::default()
        },
        shipping_fund: None,
    };
    let old = add(
        &library,
        library.vendor,
        shipped("A", Some(date(2027, 1, 5))),
    );
    let new = add(
        &library,
        library.vendor,
        shipped("B", Some(date(2027, 3, 5))),
    );
    let none = add(&library, library.vendor, shipped("C", None));
    let closed = add(
        &library,
        library.vendor,
        shipped("D", Some(date(2027, 3, 9))),
    );
    library
        .store
        .change_invoices(
            library.clerk,
            InvoiceCommand::Close {
                id: closed,
                row_version: 1,
                today: TODAY,
            },
        )
        .unwrap();
    let order: Vec<_> = library
        .store
        .vendor_invoices(library.vendor)
        .unwrap()
        .into_iter()
        .map(|invoice| invoice.id)
        .collect();
    assert_eq!(order, [new, old, none, closed]);
}

#[test]
fn deleting_an_invoice_removes_it_and_frees_its_vendor_and_fund() {
    let library = library();
    let deleter = account(&library.store, "apagar", &[Permission::DeleteInvoices]);
    let id = add(
        &library,
        library.vendor,
        InvoiceHeader {
            shipping_fund: Some(FundId(1)),
            ..header("NF 5")
        },
    );
    // A vendor or fund an invoice names is not deleted (item 5).
    assert_eq!(
        Vendors::change(
            &library.store,
            library.keeper,
            VendorCommand::Delete {
                id: library.vendor,
                row_version: 1,
            },
        ),
        Err(VendorsError::Refused(VendorChangeRefusal::HasInvoices {
            invoices: 1
        }))
    );
    let delete_fund = || {
        library.store.change_budgets(
            library.keeper,
            BudgetCommand::DeleteFund {
                id: FundId(1),
                desk: None,
            },
        )
    };
    assert!(
        matches!(
            delete_fund(),
            Err(BudgetsError::Refused(
                BudgetChangeRefusal::FundHasInvoices { invoices: 1 }
            ))
        ),
        "{:?}",
        delete_fund()
    );
    assert_eq!(
        refusal(
            library
                .store
                .change_invoices(deleter, InvoiceCommand::Delete { id, row_version: 9 },)
        ),
        InvoiceChangeRefusal::Stale
    );
    assert_eq!(
        library
            .store
            .change_invoices(deleter, InvoiceCommand::Delete { id, row_version: 1 }),
        Ok(InvoiceOutput::Deleted(id))
    );
    assert_eq!(library.store.invoice(id).unwrap(), None);
    assert!(delete_fund().is_ok());
    assert!(
        Vendors::change(
            &library.store,
            library.keeper,
            VendorCommand::Delete {
                id: library.vendor,
                row_version: 1,
            },
        )
        .is_ok()
    );
}

/// Twenty-one open invoices of the library's vendor, shipped on 1 to 21 January, and a
/// closed one of `other`, shipped on 1 February and billed on 20 February.
fn seed_list(library: &Library, other: VendorId) {
    let dated = |number: &str, shipped: Date, billed: Option<Date>| InvoiceHeader {
        invoice: InvoiceDraft {
            number: number.to_owned(),
            shipped_on: Some(shipped),
            billed_on: billed,
            ..InvoiceDraft::default()
        },
        shipping_fund: None,
    };
    for day in 1..=21 {
        add(
            library,
            library.vendor,
            dated(&format!("NF-{day}"), date(2027, 1, day), None),
        );
    }
    let billed = add(
        library,
        other,
        dated("Ab-77", date(2027, 2, 1), Some(date(2027, 2, 20))),
    );
    library
        .store
        .change_invoices(
            library.clerk,
            InvoiceCommand::Close {
                id: billed,
                row_version: 1,
                today: TODAY,
            },
        )
        .unwrap();
}

#[test]
fn the_list_filters_by_vendor_number_days_and_state_twenty_to_a_page() {
    let library = library();
    let other = vendor(
        &library.store,
        library.keeper,
        "Distribuidora Fictícia",
        true,
    );
    seed_list(&library, other);
    let found = |filter: InvoiceFilter, page: usize| {
        let found = library.store.find_invoices(&filter, page).unwrap();
        let numbers: Vec<_> = found
            .invoices
            .into_iter()
            .map(|stored| stored.invoice.number)
            .collect();
        (numbers, found.total)
    };

    let (first, total) = found(InvoiceFilter::default(), 0);
    assert_eq!((first.len(), total), (20, 22));
    assert_eq!(first[0], "NF-21", "open ones first, newest shipment first");
    let (second, _) = found(InvoiceFilter::default(), 1);
    assert_eq!(second, ["NF-1", "Ab-77"], "the closed one comes last");

    let by_vendor = InvoiceFilter {
        vendor: Some(other),
        ..InvoiceFilter::default()
    };
    assert_eq!(found(by_vendor, 0), (vec!["Ab-77".to_owned()], 1));
    let by_number = InvoiceFilter {
        number: " aB-7 ".to_owned(),
        ..InvoiceFilter::default()
    };
    assert_eq!(
        found(by_number, 0).1,
        1,
        "contained, without case or spaces"
    );
    let shipped = InvoiceFilter {
        shipped: DayRange {
            from: Some(date(2027, 1, 20)),
            to: Some(date(2027, 1, 21)),
        },
        ..InvoiceFilter::default()
    };
    assert_eq!(
        found(shipped, 0).0,
        ["NF-21", "NF-20"],
        "both ends are included"
    );
    let billed_from = InvoiceFilter {
        billed: DayRange {
            from: Some(date(2027, 2, 1)),
            to: None,
        },
        ..InvoiceFilter::default()
    };
    assert_eq!(
        found(billed_from, 0).1,
        1,
        "an invoice without a billing day is left out"
    );
    let open = InvoiceFilter {
        open: Some(true),
        ..InvoiceFilter::default()
    };
    assert_eq!(found(open, 0).1, 21);
    let closed = InvoiceFilter {
        open: Some(false),
        ..InvoiceFilter::default()
    };
    assert_eq!(found(closed, 0).0, ["Ab-77"]);
    // The invoices the index found for the words typed (receiving item 10).
    let indexed = |ids: Vec<i64>| InvoiceFilter {
        found: Some(ids.into_iter().map(InvoiceId).collect()),
        ..InvoiceFilter::default()
    };
    assert_eq!(found(indexed(vec![1, 2, 999]), 0).1, 2);
    assert_eq!(found(indexed(Vec::new()), 0).1, 0);
}

#[test]
fn the_shipping_funds_offered_are_open_and_usable_or_already_named() {
    let library = library();
    let offered = |staff: StaffId, kept: Option<FundId>| -> Vec<i64> {
        library
            .store
            .fund_choices(staff, kept)
            .unwrap()
            .into_iter()
            .map(|choice| choice.id.0)
            .collect()
    };
    assert_eq!(
        offered(library.clerk, None),
        [1],
        "not the owner's fund, nor a locked or inactive budget's"
    );
    assert_eq!(
        offered(library.keeper, None),
        [1, 2],
        "all_funds uses them all"
    );
    assert_eq!(
        offered(library.clerk, Some(FundId(3))),
        [1, 3],
        "the fund already named stays"
    );
}

fn merge(
    library: &Library,
    staff: StaffId,
    kept: InvoiceId,
    header: InvoiceHeader,
    others: Vec<(InvoiceId, i64)>,
) -> Result<InvoiceOutput, InvoicesError> {
    library.store.change_invoices(
        staff,
        InvoiceCommand::Merge {
            id: kept,
            row_version: 1,
            header,
            others,
        },
    )
}

/// receiving.md, item 5: the chosen invoice takes the typed header and the others'
/// adjustments, and the others are gone; Koha's `MergeInvoices` drops the adjustments.
#[test]
fn a_merge_keeps_one_invoice_with_the_others_adjustments() {
    let library = library();
    let merger = account(
        &library.store,
        "juntar",
        &[Permission::Invoices, Permission::MergeInvoices],
    );
    let mut first = header("NF 1");
    first.invoice.shipping = Some(amount("10"));
    first.shipping_fund = Some(FundId(1));
    let kept = add(&library, library.vendor, first);
    let second = add(&library, library.vendor, header("NF 2"));
    let third = add(&library, library.vendor, header("NF 3"));
    library
        .store
        .change_invoices(
            library.clerk,
            InvoiceCommand::Adjustment(AdjustmentChange::Add {
                send: None,
                invoice: second,
                adjustment: InvoiceAdjustment {
                    adjustment: Adjustment {
                        amount: 5_000_000,
                        reason: None,
                        note: String::new(),
                        encumber_while_open: true,
                    },
                    fund: Some(FundId(1)),
                },
            }),
        )
        .unwrap();

    let mut typed = header("NF 1 a 3");
    typed.invoice.shipping = Some(amount("12.5"));
    typed.shipping_fund = Some(FundId(1));
    // The kept invoice named among the others, and one named twice, count once.
    let output = merge(
        &library,
        merger,
        kept,
        typed,
        vec![(second, 1), (third, 1), (kept, 1), (third, 1)],
    );
    assert_eq!(
        output,
        Ok(InvoiceOutput::Saved {
            id: kept,
            row_version: 2
        })
    );
    let stored = library.store.invoice(kept).unwrap().unwrap();
    assert_eq!(stored.invoice.number, "NF 1 a 3");
    assert_eq!(stored.invoice.shipping, Some(amount("12.5")));
    assert_eq!(library.store.invoice(second).unwrap(), None);
    assert_eq!(library.store.invoice(third).unwrap(), None);
    let moved = library.store.adjustments(kept).unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].adjustment.adjustment.amount, 5_000_000);
}

#[test]
fn a_merge_needs_another_invoice_of_the_vendor_in_the_same_state() {
    let library = library();
    let merger = account(&library.store, "juntar", &[Permission::MergeInvoices]);
    let kept = add(&library, library.vendor, header("NF 1"));
    let other = add(&library, library.vendor, header("NF 2"));
    let elsewhere = vendor(
        &library.store,
        library.keeper,
        "Distribuidora Fictícia",
        true,
    );
    let foreign = add(&library, elsewhere, header("NF 3"));
    let closed = add(&library, library.vendor, header("NF 4"));
    library
        .store
        .change_invoices(
            library.clerk,
            InvoiceCommand::Close {
                id: closed,
                row_version: 1,
                today: TODAY,
            },
        )
        .unwrap();
    let typed = || header("NF 1");
    for (others, refused) in [
        (vec![], InvoiceChangeRefusal::MergeAlone),
        (vec![(kept, 1)], InvoiceChangeRefusal::MergeAlone),
        (
            vec![(other, 1), (foreign, 1)],
            InvoiceChangeRefusal::MergeVendors,
        ),
        (
            vec![(other, 1), (closed, 2)],
            InvoiceChangeRefusal::MergeStates,
        ),
        (vec![(other, 2)], InvoiceChangeRefusal::Stale),
        (
            vec![(InvoiceId(99), 1)],
            InvoiceChangeRefusal::Unknown(InvoiceId(99)),
        ),
        (
            (1..=101).map(|id| (InvoiceId(id + 100), 1)).collect(),
            InvoiceChangeRefusal::MergeTooMany,
        ),
    ] {
        assert_eq!(
            refusal(merge(&library, merger, kept, typed(), others)),
            refused
        );
    }
    // Nothing changed: every invoice is still there.
    for id in [kept, other, foreign, closed] {
        assert!(library.store.invoice(id).unwrap().is_some(), "{id:?}");
    }
    // Merging needs `merge_invoices`; the writer refuses before reading anything.
    let refused = merge(&library, library.clerk, kept, typed(), vec![(other, 1)]);
    assert!(
        matches!(refused, Err(InvoicesError::Unavailable(_))),
        "{refused:?}"
    );
    assert!(library.store.invoice(other).unwrap().is_some());
}
