// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving by the invoice of a vendor, through the real store
//! (docs/specs/acquisitions/edifact.md, items 69 to 77). Every code is invented.

use elzevir_app::edi::{
    Edi, EdiCommand, EdiError, EdiKind, EdiMessageId, EdiOutput, EdiRefusal, LineTrouble, Made,
    Picked,
};

use super::edi_orders::for_real;
use super::edi_quotes::{file, lines, receive, refused, terms, trading};
use super::*;

/// Orders `lines`, whose Items `made` says, and closes the basket.
fn ordered(library: &Library, quantity: u16, copies: Vec<LineCopies>) -> LineId {
    let id = saved(add(
        library,
        library.buyer,
        LineOrder {
            items: OrderItems::Each {
                library: ItemsMade::Ordering,
                copies,
            },
            ..order(1, quantity)
        },
    ));
    close(library);
    id
}

fn close(library: &Library) {
    library
        .connection()
        .execute_batch(
            "UPDATE baskets SET closed_on = '2027-03-10';
             UPDATE order_lines SET status = 'ordered' WHERE status = 'new';",
        )
        .unwrap();
}

fn copy(branch: i64) -> LineCopies {
    LineCopies {
        fields: ItemFields {
            barcode: None,
            inventory_number: None,
            home_branch: BranchId(branch),
            holding_branch: BranchId(branch),
            policy: PolicyId(30),
            call_number: None,
            location: None,
            collection: None,
            copy_number: None,
            price: None,
        },
        auto_barcode: AutoBarcode::Off,
        acquired_on: TODAY,
    }
}

fn apply(
    library: &Library,
    actor: StaffId,
    message: EdiMessageId,
    (picked, made): (Picked, ItemsMade),
) -> Result<EdiOutput, EdiError> {
    let command = EdiCommand::ReceiveInvoice {
        message,
        row_version: 1,
        picked,
        received_on: TODAY,
        terms: terms(made),
    };
    library.store.change_edi(actor, command)
}

/// The invoice `number` of its day, with the delivery and these lines.
fn invoice(number: &str, lines: &str) -> Vec<u8> {
    let segments = format!("DTM+137:20270305:102'ALC+C++++DL'MOA+8:12.5'CUX+2:USD:4'{lines}");
    file(("INVOIC", "380"), (number, false), &segments)
}

#[test]
fn an_invoice_receives_the_copies_that_came_and_gives_them_their_barcodes() {
    let (library, clerk) = trading(EdiKind::Invoice, for_real());
    let line = ordered(&library, 3, vec![copy(1), copy(1), copy(2)]);
    let bytes = invoice(
        "F-10",
        &format!(
            "LIN+1++9780000000026:EN'QTY+47:2'\
             GIR+001+NTE:LLO+9001:LAC'GIR+002+Lua:LLO+9002:LAC'\
             MOA+203:20'MOA+124:2'TAX+7+VAT+++:::10+S'RFF+LI:{}'",
            line.0
        ),
    );
    let message = receive(&library, clerk, bytes);
    let settled = terms(ItemsMade::Ordering);
    let seen = (library.store)
        .invoice(message, &lines(&[]), &settled)
        .unwrap()
        .unwrap();
    assert_eq!((seen.day, seen.counts), (Some(date(2027, 3, 5)), true));
    assert_eq!(seen.lines.len(), 1);
    let order = seen.lines[0].order.as_ref().unwrap();
    assert_eq!((order.line, order.waiting), (line, 3));
    assert_eq!(seen.lines[0].trouble, None);
    assert_eq!(seen.lines[0].unknown, ["Lua"]);

    let all = || (lines(&[0]), ItemsMade::Ordering);
    let done = apply(&library, clerk, message, all()).unwrap();
    let EdiOutput::InvoiceMade {
        invoice: made,
        copies,
        items,
        ..
    } = done
    else {
        panic!("{done:?}")
    };
    assert_eq!((copies, items.len()), (2, 2));
    let db = library.connection();
    let found: Vec<(i64, Option<String>, i64)> = db
        .prepare("SELECT home_branch, barcode, not_for_loan FROM items ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        found,
        [
            (1, Some("9002".to_owned()), 0),
            (1, None, ON_ORDER),
            (2, Some("9001".to_owned()), 0),
        ],
        "the copy of the branch said, and the first one of those left"
    );
    let kept = elzevir_app::invoices::Invoices::invoice(&library.store, made)
        .unwrap()
        .unwrap();
    assert_eq!(kept.invoice.number, "F-10");
    assert_eq!(kept.invoice.shipped_on, Some(date(2027, 3, 5)));
    assert_eq!(kept.invoice.billed_on, Some(date(2027, 3, 5)));
    assert_eq!(kept.invoice.shipping, Some(amount("12.5")));
    let (sheet, _) = library.store.message(message).unwrap().unwrap();
    assert_eq!(sheet.made, Some(Made::Invoice(made)));
    assert_eq!(
        apply(&library, clerk, message, all()),
        refused(EdiRefusal::Stale)
    );

    // The third copy comes later, and a barcode that an Item has stays out.
    let bytes = invoice(
        "F-11",
        &format!(
            "LIN+1'QTY+47:1'GIR+001+9001:LAC'PRI+AAA:10'RFF+LI:{}'",
            line.0
        ),
    );
    let message = receive(&library, clerk, bytes);
    let seen = (library.store)
        .invoice(message, &lines(&[]), &settled)
        .unwrap()
        .unwrap();
    assert_eq!(seen.lines[0].taken_barcodes, ["9001"]);
    apply(&library, clerk, message, all()).unwrap();
    let bare: i64 = db
        .query_row(
            "SELECT count(*) FROM items WHERE barcode IS NULL AND not_for_loan = 0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(bare, 1);
    let status = library.store.line(line).unwrap().unwrap().status;
    assert_eq!(status, LineStatus::Complete);
}

#[test]
fn an_invoice_makes_the_items_that_a_basket_makes_on_receiving() {
    let (library, clerk) = trading(EdiKind::Invoice, for_real());
    let line = saved(add(&library, library.buyer, order(1, 2)));
    close(&library);
    let bytes = invoice(
        "F-20",
        &format!(
            "LIN+1'QTY+47:2'GIR+001+NTE:LLO+Disco:LST+9003:LAC'GIR+002+9004:LAC'\
             MOA+203:20'RFF+LI:{}'",
            line.0
        ),
    );
    let message = receive(&library, clerk, bytes);
    let asks = (library.store)
        .invoice(message, &lines(&[]), &terms(ItemsMade::Receiving))
        .unwrap()
        .unwrap()
        .asks;
    assert!(asks.branch && asks.policy && !asks.fund, "{asks:?}");
    assert_eq!(
        apply(
            &library,
            clerk,
            message,
            (lines(&[0]), ItemsMade::Receiving)
        ),
        refused(EdiRefusal::LineInTrouble(
            1,
            LineTrouble::NoBranch(String::new())
        ))
    );
    let picked = Picked {
        branch: Some(BranchId(1)),
        policy: Some(PolicyId(30)),
        ..lines(&[0])
    };
    apply(&library, clerk, message, (picked, ItemsMade::Receiving)).unwrap();
    let found: Vec<(i64, i64, String)> = library
        .connection()
        .prepare("SELECT home_branch, policy_id, barcode FROM items ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        found,
        [(2, 31, "9003".to_owned()), (1, 30, "9004".to_owned())]
    );
}

#[test]
fn an_invoice_that_cannot_be_received_whole_receives_nothing() {
    let (library, clerk) = trading(EdiKind::Invoice, for_real());
    let waits = saved(add(&library, library.buyer, order(1, 1)));
    let gone = saved(add(&library, library.buyer, order(1, 1)));
    close(&library);
    library
        .connection()
        .execute(
            "UPDATE order_lines SET status = 'cancelled' WHERE id = ?1",
            [gone.0],
        )
        .unwrap();
    let open = saved(add_to(
        &library,
        basket(&library.store, library.buyer, vendor(&library), false),
        library.buyer,
        order(1, 1),
    ));
    let mut said = String::new();
    for (line, copies, price) in [
        (waits, 1, "MOA+203:20'"),
        (gone, 1, "MOA+203:20'"),
        (open, 1, "MOA+203:20'"),
        (waits, 1, "MOA+203:20'"),
        (waits, 2, "MOA+203:20'"),
        (LineId(999), 1, "MOA+203:20'"),
    ] {
        said.push_str("LIN+1'QTY+47:");
        said.push_str(&copies.to_string());
        said.push('\'');
        said.push_str(price);
        said.push_str("RFF+LI:");
        said.push_str(&line.0.to_string());
        said.push('\'');
    }
    let message = receive(&library, clerk, invoice("F-30", &said));
    let seen = (library.store)
        .invoice(message, &lines(&[]), &terms(ItemsMade::Ordering))
        .unwrap()
        .unwrap();
    let many = |invoiced, waiting| Some(LineTrouble::TooMany { invoiced, waiting });
    let troubles: Vec<_> = seen.lines.into_iter().map(|line| line.trouble).collect();
    assert_eq!(
        troubles,
        [
            None,
            Some(LineTrouble::Cancelled),
            Some(LineTrouble::NotOrdered),
            many(1, 0),
            many(2, 0),
            Some(LineTrouble::NoOrderLine),
        ]
    );
    let go = |message, picked: &[usize]| {
        apply(
            &library,
            clerk,
            message,
            (lines(picked), ItemsMade::Ordering),
        )
    };
    assert_eq!(
        go(message, &[0, 1]),
        refused(EdiRefusal::LineInTrouble(2, LineTrouble::Cancelled))
    );
    let credit = file(
        ("INVOIC", "381"),
        ("C-1", false),
        &format!("LIN+1'QTY+47:1'MOA+203:20'RFF+LI:{}'", waits.0),
    );
    let credit = receive(&library, clerk, credit);
    assert_eq!(go(credit, &[0]), refused(EdiRefusal::NotAnInvoice));
    assert_eq!(
        apply(
            &library,
            library.buyer,
            message,
            (lines(&[0]), ItemsMade::Ordering)
        ),
        Err(EdiError::Denied)
    );
    let invoices: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM invoices", [], |row| row.get(0))
        .unwrap();
    assert_eq!(invoices, 0);
}

fn vendor(library: &Library) -> VendorId {
    library
        .store
        .basket(library.basket)
        .unwrap()
        .unwrap()
        .vendor
}
