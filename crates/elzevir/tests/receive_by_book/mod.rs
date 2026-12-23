// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving with the book in hand, on the invoice's receiving page
//! (docs/specs/acquisitions/receiving.md, items 24 to 27; evolution roadmap item W3-22).

use super::*;

const RECEIVING: &str = "/equipe/aquisicao/notas-fiscais/1/receber";

/// The library of the other tests: line 1 waits for 3 copies of record 10, whose second
/// ISBN is 85-359-0277-5, and 2 were received. Records 20 and 30 are in the catalog and
/// on no line. `compra` may receive, order and catalog; `recebe` only receives.
fn shelf(data: &Path) -> VendorId {
    let vendor = library(data);
    received_line(data, vendor);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "compra".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::ReceiveOrders,
                Permission::AllOrders,
                Permission::Orders,
                Permission::Cataloguing,
                Permission::StaffInterface,
            ]
            .into_iter()
            .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    drop(store);
    sql(
        data,
        "INSERT INTO instance_identifiers (instance_id, position, kind, value)
             VALUES (10, 0, 1, '978-0-00-000000-2'), (10, 1, 1, '85-359-0277-5');
         INSERT INTO works (id, title) VALUES (2, 'Atlas'), (3, 'Contos');
         INSERT INTO instances (id, work_id, title) VALUES (20, 2, 'Atlas'), (30, 3, 'Contos');
         INSERT INTO instance_identifiers (instance_id, position, kind, value)
             VALUES (20, 0, 1, '9780000000019'), (30, 0, 1, '9780000000033');
         INSERT INTO match_keys (rule, key, instance_id)
             VALUES (1, '9780000000019', 20), (1, '9780000000033', 30);
         INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central');
         INSERT OR IGNORE INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');",
    );
    vendor
}

fn sql(data: &Path, batch: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(batch)
        .unwrap();
}

/// The page after the code `read`, or where it led.
fn reading(address: SocketAddr, session: &str, read: &str) -> String {
    get(address, session, &format!("{RECEIVING}?leitura={read}"))
}

/// Posts the form at `path` as it was shown, with `changes` over it.
fn sent(address: SocketAddr, session: &str, path: &str, changes: &[(&str, &str)]) -> String {
    let form = get(address, session, path);
    assert_status(&form, 200);
    let shown = body(&form);
    let mut fields: Vec<(String, String)> = vec![("csrf".to_owned(), csrf(shown))];
    for name in [
        "versao_linha",
        "versao_nota",
        "exemplares",
        "dia",
        "preco",
        "imposto",
        "reposicao",
    ] {
        let (_, rest) = shown
            .split_once(&format!("name=\"{name}\" value=\""))
            .unwrap();
        fields.push((name.to_owned(), rest.split_once('"').unwrap().0.to_owned()));
    }
    fields.push(("fundo".to_owned(), "1".to_owned()));
    for (name, value) in changes {
        fields.retain(|(kept, _)| kept != name);
        fields.push(((*name).to_owned(), (*value).to_owned()));
    }
    let borrowed: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    post(address, session, path, &borrowed)
}

#[test]
fn reading_the_book_opens_its_line_ready_to_receive() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let page = get(address, &receiver, RECEIVING);
    assert!(
        body(&page).contains("name=\"leitura\" maxlength=\"64\" autocomplete=\"off\" autofocus"),
        "{page}"
    );

    // Any ISBN of the record, in any form it is printed: the line it waits on.
    for read in ["9780000000002", "978-0-00-000000-2", "8535902775"] {
        let found = reading(address, &receiver, read);
        assert_status(&found, 303);
        assert_eq!(location(&found), format!("{RECEIVING}/1"), "{read}");
    }
    let form = format!("{RECEIVING}/1");
    let shown = get(address, &receiver, &form);
    assert!(
        body(&shown)
            .contains("name=\"exemplares\" value=\"3\" min=\"1\" max=\"3\" required autofocus"),
        "{shown}"
    );

    // The form sent as it came receives the three copies, and the page says so.
    let done = sent(address, &receiver, &form, &[]);
    assert_status(&done, 303);
    let after = get(address, &receiver, &location(&done));
    assert!(
        body(&after).contains("“Romance fictício”: 3 copies received."),
        "{after}"
    );

    // Read again, nothing waits: how many this invoice already received is said.
    let again = reading(address, &receiver, "9780000000002");
    assert_status(&again, 200);
    assert!(
        body(&again).contains("No line of this vendor waits for the book 9780000000002."),
        "{again}"
    );

    // More copies than the line waits for is the form's own refusal.
    sql(
        data.path(),
        "UPDATE order_lines SET received = 0, status = 'ordered', row_version = 9 WHERE id = 1;
         DELETE FROM order_line_receipts WHERE line_id = 1;",
    );
    let many = sent(address, &receiver, &form, &[("exemplares", "4")]);
    assert_status(&many, 422);
    assert!(
        body(&many).contains("More copies than the line still awaits"),
        "{many}"
    );
    // A second code read into the copies field is no number of copies.
    let read_twice = sent(
        address,
        &receiver,
        &form,
        &[("exemplares", "9780000000002")],
    );
    assert_status(&read_twice, 422);
}

#[test]
fn a_book_that_waits_on_two_lines_asks_which_and_an_item_names_its_record() {
    let data = tempfile::tempdir().unwrap();
    let vendor = shelf(data.path());
    sql(
        data.path(),
        &format!(
            "INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing)
                 VALUES (2, {}, 'Cesta de março', '2027-03-02', '2027-03-03', 0);
             CREATE TEMP TABLE copy AS SELECT * FROM order_lines WHERE id = 1;
             UPDATE copy SET id = 50, basket_id = 2;
             INSERT INTO order_lines SELECT * FROM copy;
             UPDATE copy SET id = 51, instance_id = 20;
             INSERT INTO order_lines SELECT * FROM copy;
             INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id,
                 barcode, not_for_loan) VALUES (21, 20, 1, 1, 1, 'A21', -1);",
            vendor.0
        ),
    );
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let several = reading(address, &receiver, "9780000000002");
    assert_status(&several, 200);
    let shown = body(&several);
    for fact in [
        "2 lines of this vendor wait for this book.",
        "/receber/1\"",
        "/receber/50\"",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    assert!(!shown.contains("/receber/51\""), "{shown}");
    // The barcode of an Item, already labelled by the vendor, names its record's line.
    let item = reading(address, &receiver, "A21");
    assert_eq!(location(&item), format!("{RECEIVING}/51"));
}

#[test]
fn a_book_that_was_not_ordered_says_what_is_known_and_the_ways_on() {
    let data = tempfile::tempdir().unwrap();
    let vendor = shelf(data.path());
    sql(
        data.path(),
        &format!(
            "INSERT INTO baskets (id, vendor_id, name, created_on, standing)
                 VALUES (2, {}, 'Cesta de março', '2027-03-02', 0);
             CREATE TEMP TABLE copy AS SELECT * FROM order_lines WHERE id = 1;
             UPDATE copy SET id = 50, basket_id = 2, instance_id = 20, status = 'new';
             INSERT INTO order_lines SELECT * FROM copy;",
            vendor.0
        ),
    );
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compra");
    // Ordered in a basket still open: it is closed first.
    let open = reading(address, &buyer, "9780000000019");
    assert_status(&open, 200);
    let shown = body(&open);
    for fact in [
        "No line of this vendor waits for “Atlas” (9780000000019).",
        "Close the basket Cesta de março, which has it and is still open",
        "Copies already on order",
        "3 (Livraria Fictícia)",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    // In the catalog and on no order; then unknown to it.
    let known = reading(address, &buyer, "9780000000033");
    for way in [
        "href=\"/equipe/aquisicao/cestas/2/linhas/nova?registro=30\"",
        "/cestas/nova\">Order it in a new basket",
        "href=\"/equipe/acervo?q=9780000000033\">Add copies in the catalog",
    ] {
        assert!(body(&known).contains(way), "{way}: {known}");
    }
    let unknown = reading(address, &buyer, "9780000000026");
    for way in [
        "No line of this vendor waits for the book 9780000000026.",
        "href=\"/equipe/aquisicao/cestas/2/linhas/nova?busca=9780000000026\"",
        "href=\"/equipe/acervo?q=9780000000026\">Catalog it, without an order",
    ] {
        assert!(body(&unknown).contains(way), "{way}: {unknown}");
    }
    // Who only receives sees what is known, and no way that would be refused.
    let receiver = sign_in(address, "recebe");
    let only = reading(address, &receiver, "9780000000033");
    assert!(body(&only).contains("No line of this vendor waits for “Contos”"));
    assert!(!body(&only).contains("Order it in"), "{only}");
    assert!(!body(&only).contains("without an order"), "{only}");
    // Neither a book nor an Item.
    let text = reading(address, &receiver, "%3Cb%3Ex");
    assert!(
        body(&text).contains("“&#60;b&#62;x” is not an ISBN nor the barcode of an Item."),
        "{text}"
    );
    // A closed invoice reads nothing.
    sql(
        data.path(),
        "UPDATE invoices SET closed_on = '2027-03-05' WHERE id = 1;",
    );
    let closed = reading(address, &receiver, "9780000000002");
    assert_status(&closed, 200);
    assert!(body(&closed).contains("This invoice is closed"));
    assert!(!body(&closed).contains("name=\"leitura\""), "{closed}");
}

#[test]
fn the_items_of_the_last_receipt_give_the_next_its_fields_and_go_to_the_labels() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    sql(
        data.path(),
        "UPDATE baskets SET items_made = 'receiving' WHERE id = 1;
         INSERT INTO branches (id, name) VALUES (7, 'Bairro');
         INSERT INTO circulation_policies (id, name) VALUES (7, 'Referência');",
    );
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compra");
    let form = format!("{RECEIVING}/1");
    // Nothing received with Items yet: the library is not guessed.
    let first = get(address, &buyer, &form);
    assert!(!body(&first).contains("value=\"7\" selected"), "{first}");
    assert!(!body(&get(address, &buyer, RECEIVING)).contains("label batch"));
    let done = sent(
        address,
        &buyer,
        &form,
        &[
            ("exemplares", "1"),
            ("item_branch", "7"),
            ("item_policy", "7"),
            ("item_call_number", "869.3 R"),
            ("item_barcode", "R100"),
        ],
    );
    assert_status(&done, 303);
    let next = get(address, &buyer, &form);
    let shown = body(&next);
    assert_eq!(shown.matches("value=\"7\" selected").count(), 2, "{shown}");
    assert!(
        !shown.contains("869.3 R") && !shown.contains("R100"),
        "the call number and the barcode are each book's own: {shown}"
    );
    let page = get(address, &buyer, RECEIVING);
    assert!(body(&page).contains("name=\"item\" value=\"1\""), "{page}");
    assert!(body(&page).contains("Put the Items of this invoice in a label batch"));
}
