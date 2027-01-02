// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha made of an invented quote and of its invoice, against what Elzevir makes of the
//! same messages (docs/specs/acquisitions/edifact.md, items 58 to 77;
//! `tools/koha-parity/edifact_purchases.pl`).
//!
//! What is left aside is what the specification says is different: the line of a fund that
//! nobody has is not picked here and dropped there (item 62), the price of an Item comes with
//! its receipt (item 63), and a price with all of it in is the unit price here and the expected
//! cost there (item 64).
#![expect(
    clippy::indexing_slicing,
    reason = "integration test: a mismatch fails the test"
)]

use std::collections::BTreeMap;

use elzevir_app::edi::{
    CopyPlace, Edi, EdiCommand, EdiKind, EdiMessageId, EdiOutput, LibraryTerms, LineTrouble,
    OrderNumber, OrdersBy,
};

use super::edi_orders::for_real;
use super::edi_quotes::{file, lines, receive, terms, trading};
use super::*;

const ORACLE: &str = include_str!("../data/koha-edifact-purchases-oracle.tsv");

/// The values of an order line that both sides have, in Koha's names.
const OF_A_LINE: [&str; 15] = [
    "title",
    "budget_code",
    "quantity",
    "quantityreceived",
    "orderstatus",
    "listprice",
    "ecost_tax_included",
    "unitprice_tax_included",
    "unitprice_tax_excluded",
    "tax_rate_on_receiving",
    "datereceived",
    "suppliers_reference_number",
    "line_item_id",
    "order_vendornote",
    "order_internalnote",
];

/// The values of an Item that both sides have.
const OF_AN_ITEM: [&str; 6] = [
    "homebranch",
    "itype",
    "location",
    "ccode",
    "itemcallnumber",
    "barcode",
];

/// A line of each side: whether it is an order line or an Item, and its values.
type Said = (String, BTreeMap<String, String>);

fn recorded(case: &str) -> Vec<Said> {
    (ORACLE.lines())
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|line| line[0] == case && ["line", "item"].contains(&line[1]))
        .map(|line| {
            let wanted = if line[1] == "line" {
                &OF_A_LINE[..]
            } else {
                &OF_AN_ITEM[..]
            };
            let values = (line[3..].iter())
                .map(|value| value.split_once('=').unwrap())
                .filter(|(name, _)| wanted.contains(name))
                // Koha has an empty text where nothing was said, or no value at all.
                .map(|(name, value)| (name.to_owned(), value.replace("NULL", "")))
                .collect();
            (line[1].to_owned(), values)
        })
        .collect()
}

/// The lines and the Items as they are stored now, in Koha's names.
fn stored(library: &Library) -> Vec<Said> {
    const LINES: &str = "
        SELECT l.id, json_object('title', w.title, 'budget_code', f.code,
            'quantity', l.quantity, 'quantityreceived', l.received, 'orderstatus', l.status,
            'listprice', l.list_price / 1e6, 'ecost_tax_included',
            iif(r.received_on IS NULL AND l.typed_unit IS NOT NULL,
                l.unit_tax_included, l.estimated_tax_included) / 1e6,
            'unitprice_tax_included', iif(r.received_on IS NULL, '', l.unit_tax_included / 1e6),
            'unitprice_tax_excluded', iif(r.received_on IS NULL, '', l.unit_tax_excluded / 1e6),
            'tax_rate_on_receiving', iif(r.received_on IS NULL, '', r.tax_rate / 1e4),
            'datereceived', ifnull(r.received_on, ''),
            'suppliers_reference_number', ifnull(v.number, ''),
            'line_item_id', ifnull(v.product, ''),
            'order_vendornote', l.vendor_note, 'order_internalnote', l.note)
        FROM order_lines l JOIN funds f ON f.id = l.fund_id
            JOIN instances i ON i.id = l.instance_id JOIN works w ON w.id = i.work_id
            LEFT JOIN order_line_receipts r ON r.line_id = l.id
            LEFT JOIN order_line_vendor_refs v ON v.line_id = l.id
        ORDER BY l.id";
    const ITEMS: &str = "
        SELECT i.id, json_object('homebranch', b.name, 'itype', p.name,
            'location', ifnull(s.name, ''), 'ccode', ifnull(c.name, ''),
            'itemcallnumber', ifnull(i.call_number, ''), 'barcode', ifnull(i.barcode, ''))
        FROM order_line_items o JOIN items i ON i.id = o.item_id
            JOIN branches b ON b.id = i.home_branch
            JOIN circulation_policies p ON p.id = i.policy_id
            LEFT JOIN sublocations s ON s.id = i.sublocation_id
            LEFT JOIN collections c ON c.id = i.collection_id
        WHERE o.line_id = ?1 ORDER BY i.id";
    let db = library.connection();
    let values = |text: String| -> BTreeMap<String, String> {
        let read: BTreeMap<String, serde_json::Value> = serde_json::from_str(&text).unwrap();
        read.into_iter()
            .map(|(name, value)| {
                let text = match value {
                    serde_json::Value::String(text) => text,
                    number => {
                        let number = number.to_string();
                        number.strip_suffix(".0").unwrap_or(&number).to_owned()
                    }
                };
                (name, text)
            })
            .collect()
    };
    let of = |sql: &str, bound: &[i64]| -> Vec<(i64, String)> {
        let mut query = db.prepare(sql).unwrap();
        query
            .query_map(rusqlite::params_from_iter(bound), |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let mut said = Vec::new();
    for (line, text) in of(LINES, &[]) {
        said.push(("line".to_owned(), values(text)));
        for (_, text) in of(ITEMS, &[line]) {
            said.push(("item".to_owned(), values(text)));
        }
    }
    said
}

fn alike(ours: &[Said], koha: &[Said]) {
    for (at, (ours, koha)) in ours.iter().zip(koha).enumerate() {
        assert_eq!(ours, koha, "line {at}");
    }
    assert_eq!(ours.len(), koha.len());
}

/// The library and the vendor that the recording has.
fn as_recorded(kind: EdiKind) -> (Library, StaffId) {
    let by = OrdersBy {
        number: OrderNumber::Name,
        sublocation: Some(CopyPlace::Collection),
        ..for_real()
    };
    let (library, clerk) = trading(kind, by);
    library
        .connection()
        .execute_batch(
            "UPDATE vendor_purchasing SET list_currency = NULL, invoice_currency = NULL,
                 list_includes_tax = 1, invoice_includes_tax = 1, discount = 100000;
             UPDATE works SET title = 'Romance ficticio';
             UPDATE edi_connections SET invoices = 1;
             INSERT INTO branches (id, name) VALUES (6, 'FICTEDI'), (7, 'FICTNOR');
             INSERT INTO circulation_policies (id, name) VALUES (60, 'FICTEDT');
             INSERT INTO sublocations (id, branch_id, name)
                 VALUES (60, 6, 'FICTEST'), (70, 7, 'FICTEST');
             INSERT INTO collections (id, branch_id, name) VALUES (60, 6, 'FICTCOL');
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
                 VALUES (60, 1, 'FICTLIV', 'fictliv', 'Livros', 0, 'anyone', NULL),
                        (61, 1, 'FICTINF', 'fictinf', 'Infantil', 0, 'anyone', NULL);",
        )
        .unwrap();
    (library, clerk)
}

const QUOTE: &str = "RFF+ON:Compra de janeiro'CUX+2:BRL:9'\
    LIN+1++9780000000026:EN'QTY+1:3'\
    GIR+001+FICTLIV:LFN+FICTNOR:LLO+FICTEDT:LST+FICTEST:LSQ+869.3 I62:LSM'\
    GIR+002+FICTLIV:LFN+FICTNOR:LLO+FICTEDT:LST+FICTEST:LSQ+869.3 I62:LSM'\
    GIR+003+FICTINF:LFN+FICTEDI:LLO+FICTEDT:LST+FICTCOL:LSL'\
    FTX+LIN+++Capa dura'PRI+AAE:20.5'RFF+QLI:77/1'\
    LIN+2++9780000000026:EN'QTY+1:1'GIR+001+FICTLIV:LFN+FICTEDI:LLO+FICTEDT:LST'\
    PRI+AAE:20'PRI+AAF:17'RFF+SLI:S-2'\
    LIN+3++9780000000033:EN'IMD+L+010+:::Inventada'IMD+L+050+:::O livro inventado'\
    IMD+L+120+:::Editora'IMD+L+170+:::2026'\
    QTY+1:2'GIR+001+FICTLIV:LFN+FICTEDI:LLO+FICTEDT:LST'FTX+LNO+++Ver a sala'PRI+AAB:30'\
    LIN+4++9780000000026:EN'QTY+1:1'GIR+001+FICTNAO:LFN+FICTEDI:LLO+FICTEDT:LST'PRI+AAE:10'";

fn make_basket(library: &Library, clerk: StaffId, message: EdiMessageId) -> Vec<LineId> {
    let seen = (library.store)
        .quote(message, clerk, &lines(&[]), &terms(ItemsMade::Ordering))
        .unwrap()
        .unwrap();
    assert_eq!(
        seen.lines[3].orders,
        Err(LineTrouble::NoFund("FICTNAO".to_owned()))
    );
    let command = EdiCommand::MakeBasket {
        message,
        row_version: 1,
        picked: lines(&[0, 1, 2]),
        // Ordered before the day of the invoice.
        terms: LibraryTerms {
            today: date(2027, 2, 1),
            ..terms(ItemsMade::Ordering)
        },
    };
    match library.store.change_edi(clerk, command).unwrap() {
        EdiOutput::BasketMade { lines, .. } => lines,
        other => panic!("{other:?}"),
    }
}

/// Orders the basket and receives the invoice of it, without its line of no order.
fn receive_invoice(library: &Library, clerk: StaffId, orders: &[LineId]) {
    library
        .connection()
        .execute_batch(
            "UPDATE baskets SET closed_on = '2027-02-01';
             UPDATE order_lines SET status = 'ordered';",
        )
        .unwrap();
    let [whole, other_fund, _, two] = orders else {
        panic!("{orders:?}")
    };
    let line = |order: &LineId, rest: &str| format!("LIN+1'{rest}RFF+LI:{}'", order.0);
    let body = [
        "DTM+137:20270305:102'DTM+131:20270307:102'ALC+C++++DL'MOA+8:12.5'CUX+2:BRL:4'".to_owned(),
        line(
            whole,
            "QTY+47:2'GIR+001+FICTNOR:LLO+FICT9001:LAC'GIR+002+FICTNOR:LLO+FICT9002:LAC'\
             MOA+203:36.9'MOA+124:3.69'TAX+7+VAT+++:::10+S'",
        ),
        line(
            two,
            "QTY+47:1'GIR+001+FICTEDI:LLO+FICT9003:LAC'MOA+203:27'MOA+128:27'",
        ),
        line(
            other_fund,
            "QTY+47:1'GIR+001+FICTEDI:LLO+FICT9001:LAC'MOA+203:10'MOA+128:10'",
        ),
        line(&LineId(999_999_999), "QTY+47:1'MOA+203:5'"),
    ]
    .concat();
    let bytes = file(("INVOIC", "380"), ("F-90", false), &body);
    let message = receive(library, clerk, bytes);
    let settled = terms(ItemsMade::Ordering);
    let seen = (library.store)
        .invoice(message, &lines(&[]), &settled)
        .unwrap()
        .unwrap();
    let troubles: Vec<_> = seen.lines.into_iter().map(|line| line.trouble).collect();
    assert_eq!(troubles, [None, None, None, Some(LineTrouble::NoOrderLine)]);
    let command = EdiCommand::ReceiveInvoice {
        message,
        row_version: 1,
        picked: lines(&[0, 1, 2]),
        received_on: date(2027, 3, 5),
        terms: settled,
    };
    library.store.change_edi(clerk, command).unwrap();
}

#[test]
fn a_quote_and_its_invoice_do_what_they_do_in_koha() {
    let (library, clerk) = as_recorded(EdiKind::Quote);
    let bytes = file(("QUOTES", "31C"), ("70", false), QUOTE);
    let message = receive(&library, clerk, bytes);
    let orders = make_basket(&library, clerk, message);
    alike(&stored(&library), &recorded("quote"));

    receive_invoice(&library, clerk, &orders);
    alike(&stored(&library), &recorded("invoice"));
    let invoice: [String; 4] = library
        .connection()
        .query_row(
            "SELECT number, shipped_on, billed_on, CAST(shipping / 1e6 AS TEXT) FROM invoices",
            [],
            |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?]),
        )
        .unwrap();
    let [number, shipped, billed, shipping] = invoice;
    let said = format!(
        "invoice\tinvoice\tinvoicenumber={number}\tshipmentdate={shipped}\tbillingdate={billed}\t\
         shipmentcost={shipping}\tclosedate=NULL"
    );
    assert!(ORACLE.lines().any(|line| line == said), "{said}");
}
