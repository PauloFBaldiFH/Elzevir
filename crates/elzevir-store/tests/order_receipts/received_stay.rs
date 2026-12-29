// SPDX-License-Identifier: GPL-3.0-or-later
//! What was received is not cancelled, nor deleted with its basket
//! (docs/specs/acquisitions/orders.md, items 7 and 19; audit of rules, ACQ-1 and ACQ-2).

use elzevir_app::baskets::{
    BasketChangeRefusal, BasketCommand, BasketDeletion, BasketId, BasketOutput, Baskets,
    BasketsError,
};
use elzevir_app::budgets::Budgets;
use elzevir_app::order_cancellations::LineCancel;
use elzevir_app::order_lines::{
    LineChangeRefusal, LineCommand, LineOutput, LinesError, OrderLines,
};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundNode;
use elzevir_domain::acquisitions::totals::{FundValues, fund_totals};

use super::*;

/// A buyer who may delete baskets.
fn buyer(library: &Library) -> StaffId {
    account(
        &library.store,
        "compras",
        &[Permission::AllOrders, Permission::DeleteBaskets],
    )
}

fn cancel(library: &Library, buyer: StaffId, line: i64) -> Result<LineOutput, LinesError> {
    library.store.change_lines(
        buyer,
        LineCommand::Cancel(LineCancel {
            id: LineId(line),
            row_version: library.version(line),
            reason: None,
            delete_record: false,
            at: date(2027, 1, 6).at(12, 0, 0, 0).in_tz("UTC").unwrap(),
        }),
    )
}

fn delete(library: &Library, buyer: StaffId) -> Result<BasketOutput, BasketsError> {
    library.store.change_baskets(
        buyer,
        BasketCommand::Delete(BasketDeletion {
            id: BasketId(1),
            row_version: 1,
            delete_records: false,
            at: date(2027, 1, 6).at(12, 0, 0, 0).in_tz("UTC").unwrap(),
        }),
    )
}

/// The lines of basket 1: number, copies, received and status.
fn lines(library: &Library) -> Vec<String> {
    let connection = library.connection();
    let mut statement = connection
        .prepare(
            "SELECT id || ' ' || quantity || ' ' || received || ' ' || status
             FROM order_lines WHERE basket_id = 1 ORDER BY id",
        )
        .unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

#[test]
fn a_received_line_is_not_cancelled_with_its_invoice_open_or_closed() {
    let library = library();
    library.line(1, 1, 2, true);
    let buyer = buyer(&library);
    library.received(receipt(1, 1, 2, "100"));
    for close in [false, true] {
        if close {
            library
                .connection()
                .execute_batch("UPDATE invoices SET closed_on = '2027-01-05' WHERE id = 1;")
                .unwrap();
        }
        assert_eq!(
            cancel(&library, buyer, 1),
            Err(LinesError::Refused(LineChangeRefusal::CancelReceived))
        );
        assert_eq!(lines(&library), ["1 2 2 complete"]);
    }
}

#[test]
fn what_is_still_awaited_of_a_line_is_cancelled_and_what_arrived_stays() {
    let library = library();
    library.line(1, 1, 5, true);
    let buyer = buyer(&library);
    let split = library.received(receipt(1, 1, 2, "100")).split.unwrap();
    cancel(&library, buyer, 1).unwrap();
    assert_eq!(
        lines(&library),
        [
            "1 3 0 cancelled".to_owned(),
            format!("{} 2 2 complete", split.0)
        ]
    );
}

#[test]
fn a_basket_with_a_received_line_is_not_deleted() {
    let library = library();
    library.line(1, 1, 5, true);
    library.line(2, 1, 1, true);
    let buyer = buyer(&library);
    library.received(receipt(1, 1, 2, "100"));
    let before = lines(&library);
    assert_eq!(
        delete(&library, buyer),
        Err(BasketsError::Refused(BasketChangeRefusal::HasReceived(1)))
    );
    assert_eq!(lines(&library), before);
}

/// What fund 1 has ordered and spent, in whole currency units.
fn fund(library: &Library) -> (i64, i64) {
    let budget = BudgetId(1);
    let nodes: Vec<FundNode> = library
        .store
        .funds(budget)
        .unwrap()
        .iter()
        .map(|fund| FundNode {
            id: fund.id,
            parent: fund.draft.fund.parent,
            allocated: fund.draft.fund.allocated,
        })
        .collect();
    let lines = library.store.budget_lines(budget).unwrap();
    let lines: Vec<_> = lines.into_iter().map(|line| line.cost).collect();
    let values = FundValues {
        include_tax: true,
        rounding: PriceRounding::Exact,
    };
    let totals = fund_totals(&nodes, &lines, &[], values);
    let totals = totals.get(&FundId(1)).unwrap().own;
    let units = |balance: Balance| i64::try_from(balance.millionths() / 1_000_000).unwrap();
    (units(totals.ordered), units(totals.spent))
}

#[test]
fn undoing_a_receipt_leaves_cancelled_what_was_cancelled() {
    let library = library();
    library.line(1, 1, 5, true);
    let buyer = buyer(&library);
    let split = library.received(receipt(1, 1, 2, "100")).split.unwrap();
    cancel(&library, buyer, 1).unwrap();
    let nothing_ordered = fund(&library);
    // The receipt of the two is undone, to correct its price: they wait on their own line,
    // and the three cancelled stay so.
    assert_eq!(
        library.undone(split, ItemStatusChange::Unchanged),
        Undone {
            awaiting: split,
            merged: false,
        }
    );
    assert_eq!(
        lines(&library),
        [
            "1 3 0 cancelled".to_owned(),
            format!("{} 2 0 ordered", split.0)
        ]
    );
    let awaiting = library.store.awaiting_lines(library.alfa).unwrap();
    let waiting: Vec<_> = awaiting
        .iter()
        .map(|line| (line.line, line.quantity))
        .collect();
    assert_eq!(waiting, [(split, 2)]);
    assert_eq!(nothing_ordered, (0, 224));
    assert_eq!(fund(&library), (224, 0));
    // They are received again, at the right price, on the same line.
    library.received(receipt(split.0, library.version(split.0), 2, "90"));
    assert_eq!(fund(&library), (0, 201));
}

/// The basket is opened again after part of its line arrived (audit of rules, ACQ-13).
#[test]
fn a_line_received_in_part_is_not_removed_from_its_reopened_basket() {
    let library = library();
    library.line(1, 1, 5, true);
    let buyer = buyer(&library);
    library.received(receipt(1, 1, 2, "100"));
    library
        .connection()
        .execute_batch(
            "UPDATE baskets SET closed_on = NULL WHERE id = 1;
             UPDATE order_lines SET status = 'new' WHERE id = 1;",
        )
        .unwrap();
    let removed = library.store.change_lines(
        buyer,
        LineCommand::Remove {
            id: LineId(1),
            row_version: library.version(1),
            at: date(2027, 1, 6).at(12, 0, 0, 0).in_tz("UTC").unwrap(),
        },
    );
    assert_eq!(
        removed,
        Err(LinesError::Refused(LineChangeRefusal::RemovePartlyReceived))
    );
}

/// The day typed becomes the Items' acquisition day (audit of rules, ACQ-9).
#[test]
fn a_day_to_come_is_refused_and_one_before_the_order_is_confirmed() {
    let library = library();
    library.line(1, 1, 2, true);
    let entered: String = library
        .connection()
        .query_row("SELECT created_on FROM order_lines", [], |row| row.get(0))
        .unwrap();
    let entered = entered.parse().unwrap();
    let today = date(2027, 1, 6);
    let on = |day, early| {
        let receipt = LineReceipt {
            received_on: day,
            today: Some(today),
            early,
            ..receipt(1, 1, 2, "100")
        };
        library
            .store
            .change_invoices(library.receiver, InvoiceCommand::Receive(Box::new(receipt)))
    };
    let refused = |refusal: ReceiptRefusal| {
        Err(InvoicesError::Refused(InvoiceChangeRefusal::Receipt(
            refusal,
        )))
    };
    for early in [false, true] {
        assert_eq!(on(date(2027, 1, 7), early), refused(ReceiptRefusal::NotYet));
    }
    // A year with a digit missing, and the year before.
    let before = ReceiptRefusal::BeforeOrder { entered };
    assert_eq!(on(date(26, 1, 5), false), refused(before));
    assert_eq!(on(date(2026, 12, 30), false), refused(before));
    // The book was here before its order was written.
    assert!(on(date(2026, 12, 30), true).is_ok());
}
