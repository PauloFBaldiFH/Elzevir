// SPDX-License-Identifier: GPL-3.0-or-later
//! Collecting past holds by reading barcodes, with the keyboard only
//! (docs/specs/circulation/holds.md, items 37 to 40; task W2-22, PR 2).

use super::{add_item, assert_status, csrf, library, request, sign_in, start, today};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan;
use std::net::SocketAddr;
use std::path::Path;

const PATH: &str = "/equipe/circulacao/aguardando";

/// The Items on Central's hold shelf past their day: `0002` of Central, `0003` of Norte,
/// `0004` with another hold to pick up at Central, `0005` with another at Norte, and
/// `0006` marked lost. `0007` has no hold.
fn shelf(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let instance: i64 = db
        .query_row("SELECT instance_id FROM items", [], |row| row.get(0))
        .unwrap();
    for (barcode, home) in [
        ("0002", "B1"),
        ("0003", "B2"),
        ("0004", "B1"),
        ("0005", "B1"),
        ("0006", "B2"),
        ("0007", "B1"),
    ] {
        add_item(
            &store,
            elzevir_domain::catalog::InstanceId(instance),
            barcode,
            home,
        );
    }
    store.shutdown().unwrap();
    // The fixture's one past hold has no Item: it goes, and five with Items take its place.
    db.execute(
        "DELETE FROM holds WHERE expires_on < ?1",
        [today().to_string()],
    )
    .unwrap();
    // The daily run, which starts with the server, takes who keeps no reading history off the
    // log of an ended hold: this test reads that log.
    db.execute("UPDATE patrons SET reading_history = 1", [])
        .unwrap();
    let past = (today() - 2.days()).to_string();
    for barcode in ["0002", "0003", "0004", "0005", "0006"] {
        let changed = db
            .execute(
                "UPDATE holds SET expires_on = ?1,
                                  item_id = (SELECT id FROM items WHERE barcode = ?2)
                 WHERE id = (SELECT max(id) FROM holds WHERE item_id IS NULL)",
                [&past, barcode],
            )
            .unwrap();
        assert_eq!(changed, 1);
    }
    // A waiting hold always has its Item; one without would answer for any Item read.
    db.execute(
        "UPDATE holds SET item_id = (SELECT id FROM items WHERE barcode = '0001')
         WHERE item_id IS NULL",
        [],
    )
    .unwrap();
    for (barcode, pickup) in [("0004", "min"), ("0005", "max")] {
        db.execute(
            &format!(
                "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority,
                                    placed_on, created_at)
                 SELECT (SELECT min(id) FROM patrons), instance_id, id,
                        (SELECT {pickup}(id) FROM branches), 1, '2026-12-02',
                        '2026-12-02T10:00:00-03:00'
                 FROM items WHERE barcode = ?1"
            ),
            [barcode],
        )
        .unwrap();
    }
    db.execute("UPDATE items SET lost = 1 WHERE barcode = '0006'", [])
        .unwrap();
}

/// The value of the page's hidden field `name`.
fn hidden<'a>(page: &'a str, name: &str) -> &'a str {
    super::after(page, &format!("name=\"{name}\" value=\""))
}

/// Reads `barcode` in the field of `page`, as a scanner does: the code, then Enter.
fn scan(address: SocketAddr, account: &str, page: &str, barcode: &str) -> String {
    let form = format!("{account}Content-Type: application/x-www-form-urlencoded\r\n");
    let answer = request(
        address,
        "POST",
        PATH,
        &form,
        &format!(
            "csrf={}&acao=recolher&pagina={}&recolhido={}&codigo={barcode}",
            csrf(page),
            hidden(page, "pagina"),
            hidden(page, "recolhido"),
        ),
    );
    assert_status(&answer, 200);
    // The next reading finds the field empty and focused.
    assert!(
        answer.contains(
            "name=\"codigo\" maxlength=\"64\" autocomplete=\"off\" \
             aria-describedby=\"collect-hint\" autofocus data-scan>"
        ),
        "{answer}"
    );
    answer
}

#[test]
fn reading_each_past_item_empties_the_group_and_says_where_it_goes() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    shelf(data.path());
    let (server, address) = start(data.path());
    let res = sign_in(address, "res");
    let mut page = request(address, "GET", PATH, &res, "");
    assert!(page.contains("Past the pickup day: 5."), "{page}");

    for (barcode, line, left) in [
        (
            "0002",
            "0002: hold cancelled. Next: put the Item back on the shelf.",
            4,
        ),
        ("0002", "0002: already collected a moment ago.", 4),
        (
            "0003",
            "0003: hold cancelled. Next: send the Item to Norte,",
            3,
        ),
        ("0004", "Another hold waits for this Item at Central.", 2),
        ("0005", "Another hold asks for this Item at Norte.", 1),
        ("0006", "The Item is marked lost.", 0),
        ("0001", "0001 waits for its patron until", 0),
        ("0007", "0007 has no hold waiting for pickup", 0),
        ("0002", "0002 has no hold waiting for pickup", 0),
        ("9999", "No Item has the barcode 9999.", 0),
        ("", "Read or type a barcode first.", 0),
    ] {
        page = scan(address, &res, &page, barcode);
        assert!(page.contains(line), "{line} not in\n{page}");
        let count = format!("Past the pickup day: {left}.");
        assert!(page.contains(&count), "{count} not in\n{page}");
    }
    drop(server);
    assert_written(data.path());
}

/// Only the past holds ended; one transfer home; each reading in the patron's History.
fn assert_written(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let count = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(
        count("SELECT count(*) FROM ended_holds WHERE outcome = 'CANCELLED'"),
        5
    );
    assert_eq!(count("SELECT count(*) FROM holds WHERE found IS NULL"), 2);
    let transfers: Vec<(String, String)> = db
        .prepare("SELECT i.barcode, t.reason FROM transfers t JOIN items i ON i.id = t.item_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(transfers, [("0003".to_owned(), "CancelReserve".to_owned())]);
    for kind in [AuditEntity::Hold, AuditEntity::Patron, AuditEntity::Item] {
        let entries: i64 = db
            .query_row(
                "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                 WHERE l.kind = 'circ.collect_waiting_hold' AND e.entity_kind = ?1",
                [kind.number()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(entries, 5, "{kind:?}");
    }
}

#[test]
fn collecting_needs_the_holds_permission_and_the_token() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    shelf(data.path());
    let (server, address) = start(data.path());
    for login in ["cir", "res"] {
        let account = sign_in(address, login);
        let form = format!("{account}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = "csrf=forged&acao=recolher&codigo=0002";
        assert_status(&request(address, "POST", PATH, &form, body), 403);
    }
    drop(server);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let ended: i64 = db
        .query_row("SELECT count(*) FROM ended_holds", [], |row| row.get(0))
        .unwrap();
    assert_eq!(ended, 0);
}
