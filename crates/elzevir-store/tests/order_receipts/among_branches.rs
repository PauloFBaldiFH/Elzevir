// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of a line shared out among the branches of a network, received
//! (docs/specs/acquisitions/orders.md, item 18a; receiving.md, items 17a and 20).

use elzevir_app::order_lines::OrderLines;
use elzevir_domain::acquisitions::distribution::{BranchCopies, DistributionRefusal};

use super::*;

fn shares(list: &[(i64, u16)]) -> Vec<BranchCopies> {
    list.iter()
        .map(|&(branch, copies)| BranchCopies {
            branch: BranchId(branch),
            copies,
        })
        .collect()
}

/// Line 1 of 5 copies, 2 to the central library, 2 to the annex and 1 to the third branch,
/// in a basket that makes its Items on receiving when `made`.
fn network(made: bool) -> Library {
    let library = library();
    library.line(1, 1, 5, false);
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo'), (3, 'Zona Sul');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             INSERT INTO sublocations (id, branch_id, name)
                 VALUES (11, 1, 'Estante A'), (12, 2, 'Estante A');
             UPDATE baskets SET items_made = '{}' WHERE id = 1;
             INSERT INTO order_line_branches (line_id, branch_id, copies)
                 VALUES (1, 1, 2), (1, 2, 2), (1, 3, 1);",
            if made { "receiving" } else { "cataloguing" },
        ))
        .unwrap();
    library
}

fn to_come(library: &Library, line: LineId) -> Vec<(i64, u16)> {
    let line = library.store.line(line).unwrap().unwrap();
    line.branches
        .iter()
        .map(|share| (share.branch.0, share.copies))
        .collect()
}

/// The branch, shelving place and barcode of each Item of `line`.
fn places(library: &Library, line: LineId) -> Vec<(i64, i64, Option<i64>, Option<String>)> {
    library
        .connection()
        .prepare(
            "SELECT i.home_branch, i.holding_branch, i.sublocation_id, i.barcode
             FROM order_line_items o JOIN items i ON i.id = o.item_id
             WHERE o.line_id = ?1 ORDER BY i.id",
        )
        .unwrap()
        .query_map([line.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn making(fields: LineCopies) -> OrderItems {
    OrderItems::Checked {
        library: ItemsMade::Receiving,
        copies: Some(fields),
    }
}

#[test]
fn an_order_for_three_branches_makes_items_in_each_when_it_arrives() {
    let library = network(true);
    let mut fields = copies(Some("R100"));
    fields.fields.location = Some(elzevir_domain::catalog::SublocationId(11));
    library.received(LineReceipt {
        branches: Some(shares(&[(1, 2), (2, 2), (3, 1)])),
        made: making(fields),
        ..receipt(1, 1, 5, "29.99")
    });
    let barcode = |number: u16| Some(format!("R{number}"));
    // The annex has a shelving place of the same name; the third branch has none.
    let third = library
        .connection()
        .query_row(
            "SELECT i.sublocation_id FROM items i WHERE i.barcode = 'R104'",
            [],
            |row| row.get::<_, Option<i64>>(0),
        )
        .unwrap();
    assert!(third != Some(11) && third != Some(12));
    assert_eq!(
        places(&library, LineId(1)),
        [
            (1, 1, Some(11), barcode(100)),
            (1, 1, Some(11), barcode(101)),
            (2, 2, Some(12), barcode(102)),
            (2, 2, Some(12), barcode(103)),
            (3, 3, third, barcode(104)),
        ]
    );
}

#[test]
fn a_part_that_arrives_leaves_each_branch_what_is_still_to_come_and_undoing_gives_it_back() {
    let library = network(true);
    // Two came: one is the annex's, the other goes to the branch of the fields.
    let split = library
        .received(LineReceipt {
            branches: Some(shares(&[(2, 1)])),
            made: making(copies(Some("R200"))),
            ..receipt(1, 1, 2, "29.99")
        })
        .split
        .unwrap();
    assert_eq!(to_come(&library, LineId(1)), [(2, 1), (1, 1), (3, 1)]);
    assert_eq!(to_come(&library, split), [(2, 1), (1, 1)]);
    assert_eq!(places(&library, split).len(), 2);

    library
        .undo(split, ItemsMade::Receiving, ItemStatusChange::Unchanged)
        .unwrap();
    assert_eq!(to_come(&library, LineId(1)), [(2, 2), (1, 2), (3, 1)]);
}

#[test]
fn more_copies_for_the_branches_than_arrived_are_refused() {
    let library = network(true);
    assert_eq!(
        library.receive(LineReceipt {
            branches: Some(shares(&[(1, 2), (2, 2), (3, 1)])),
            made: making(copies(None)),
            ..receipt(1, 1, 2, "29.99")
        }),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::Items(
            ItemsRefusal::Shares(DistributionRefusal::TooMany {
                shared: 5,
                copies: 2
            })
        )))
    );
    assert_eq!(library.version(1), 1, "nothing was received");
}

#[test]
fn copies_that_make_no_items_take_the_branches_said_or_else_the_first() {
    let library = network(false);
    let split = library.received(receipt(1, 1, 3, "29.99")).split.unwrap();
    assert_eq!(to_come(&library, split), [(2, 2), (1, 1)]);
    assert_eq!(to_come(&library, LineId(1)), [(1, 1), (3, 1)]);
    let split = library
        .received(LineReceipt {
            branches: Some(shares(&[(3, 1)])),
            ..receipt(1, library.version(1), 1, "29.99")
        })
        .split
        .unwrap();
    assert_eq!(to_come(&library, split), [(3, 1)]);
    assert_eq!(to_come(&library, LineId(1)), [(1, 1)]);
}

#[test]
fn a_line_never_shared_out_stays_so() {
    let library = network(true);
    library
        .connection()
        .execute("DELETE FROM order_line_branches", [])
        .unwrap();
    let split = library
        .received(LineReceipt {
            made: making(copies(None)),
            ..receipt(1, 1, 2, "29.99")
        })
        .split
        .unwrap();
    assert_eq!(to_come(&library, split), []);
    assert_eq!(to_come(&library, LineId(1)), []);
    assert!(places(&library, split).iter().all(|item| item.0 == 1));
}
