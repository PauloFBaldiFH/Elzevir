// SPDX-License-Identifier: GPL-3.0-or-later
//! The service in progress (interface §24.4, item 5; docs/specs/circulation/lgpd.md, items
//! 40 to 42; evolution roadmap item W2-05): the way back to the patron being served, over
//! HTTP, and the privacy conditions it was approved under. The time without activity is
//! tested with the clock in `session/mod.rs`.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{header, request, sign_in, start};
use rusqlite::Connection;

const PASSWORD: &str = "synthetic-password";
/// What identifies the two fictitious patrons on a page.
const PATRONS: [&str; 4] = ["Quintanilha", "Z000123", "Sampaio", "Z000456"];
const BACK: &str = "/equipe/atendimento";

/// Two patrons, an account at the desk and one that only catalogs.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("desk", Permission::OperateDesk),
        ("cataloger", Permission::Cataloguing),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             VALUES (71, 'Z000123', 'Quintanilha', 1, 1, '2026-01-31', '2099-12-31'),
                    (72, 'Z000456', 'Sampaio', 1, 1, '2026-01-31', '2099-12-31');",
        )
        .unwrap();
}

/// A signed-in browser.
struct Browser {
    address: SocketAddr,
    cookie: String,
    csrf: String,
}

impl Browser {
    fn new(address: SocketAddr, login: &str) -> Self {
        let (cookie, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            cookie,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        let headers = format!("{}Accept: text/html\r\n", self.cookie);
        request(self.address, "GET", path, &headers, "")
    }

    fn post(&self, path: &str, fields: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.cookie
        );
        request(
            self.address,
            "POST",
            path,
            &headers,
            &format!("csrf={}{fields}", self.csrf),
        )
    }

    /// Where the way back leads.
    fn back(&self) -> String {
        header(&self.get(BACK), "location").unwrap().to_owned()
    }

    fn offers_the_way_back(&self, path: &str) -> bool {
        self.get(path).contains("class=\"tool-btn service-back\"")
    }
}

const NONE: &str = "/equipe/leitores?atendimento=nenhum";

/// Conditions 1 and 2: the catalog learns only that there is a service, and the way back
/// leads to the record from there, after any number of searches.
#[test]
fn the_catalog_leads_back_to_the_patron_and_shows_nothing_of_them() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    assert!(!desk.offers_the_way_back("/equipe/acervo"));
    assert_eq!(desk.back(), NONE);
    assert!(
        desk.get("/equipe/acervo")
            .contains("data-shortcut=\"u\" data-hint")
    );

    let record = desk.get("/equipe/leitores/71");
    assert!(record.contains("Quintanilha"));
    assert!(
        !record.contains("service-back"),
        "the record is the service"
    );
    assert!(record.contains("action=\"/equipe/atendimento/encerrar\""));

    for path in ["/equipe/acervo", "/equipe/acervo?q=000101", "/equipe"] {
        let page = desk.get(path);
        assert!(page.contains("class=\"tool-btn service-back\""), "{path}");
        assert!(page.contains("aria-keyshortcuts=\"Alt+U\""), "{path}");
        // One Alt+U on the page: the scope gives its letter up.
        assert!(!page.contains("data-shortcut=\"u\" data-hint"), "{path}");
        for shown in PATRONS {
            assert!(!page.contains(shown), "{path} shows {shown}");
        }
        assert!(
            !page.contains("leitores/71"),
            "{path} carries the patron's number"
        );
    }
    assert_eq!(desk.back(), "/equipe/leitores/71");

    // The next patron takes the place of the one before.
    desk.get("/equipe/leitores/72");
    assert_eq!(desk.back(), "/equipe/leitores/72");
}

/// Conditions 4 and 5, and the permission: each return is an opening of the record in the
/// log, another browser of the same account has no service, and an account without the desk
/// gets neither the button nor the way.
#[test]
fn each_return_is_logged_and_the_pointer_belongs_to_one_browser() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    for _ in 0..2 {
        let to = desk.back();
        assert!(desk.get(&to).contains("Quintanilha"));
    }
    let elsewhere = Browser::new(address, "desk");
    assert!(!elsewhere.offers_the_way_back("/equipe/acervo"));
    assert_eq!(elsewhere.back(), NONE);
    let cataloger = Browser::new(address, "cataloger");
    assert!(cataloger.get(BACK).starts_with("HTTP/1.0 403 "));
    assert!(
        cataloger
            .get("/equipe/leitores/71")
            .starts_with("HTTP/1.0 403 ")
    );
    assert!(!cataloger.offers_the_way_back("/equipe/acervo"));
    drop(server);

    let (openings, accounts): (i64, i64) = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*), count(DISTINCT actor) FROM audit_log WHERE kind = 'patrons.view'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    // The first opening and the two returns, by the same account.
    assert_eq!((openings, accounts), (3, 1));
}

/// Ending the service leaves nothing of the patron, and asks for the form's token.
#[test]
fn ending_the_service_leaves_nothing_behind() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    let forged = request(
        address,
        "POST",
        "/equipe/atendimento/encerrar",
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            desk.cookie
        ),
        "csrf=forged",
    );
    assert!(forged.starts_with("HTTP/1.0 403 "), "{forged}");
    assert_eq!(desk.back(), "/equipe/leitores/71");

    let ended = desk.post("/equipe/atendimento/encerrar", "");
    let to = header(&ended, "location").unwrap();
    assert_eq!(to, "/equipe/leitores?atendimento=encerrado");
    let next = desk.get(to);
    assert!(
        next.contains("Service ended. Read the next card."),
        "{next}"
    );
    assert!(!next.contains("service-back"));
    for shown in PATRONS {
        assert!(!next.contains(shown), "{shown} stays after the end");
    }
    assert_eq!(logged(data.path(), "patrons.end_service"), 1);
    // A page left open still has the button; it says there is no service.
    assert_eq!(desk.back(), NONE);
    assert!(desk.get(NONE).contains("No service in progress"));
}

/// A patron anonymized while being served is not a place to go back to.
#[test]
fn an_anonymized_patron_ends_the_service() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE patrons SET anonymized_at = '2026-12-01' WHERE id = 71",
            [],
        )
        .unwrap();
    assert_eq!(desk.back(), NONE);
    assert!(!desk.offers_the_way_back("/equipe/acervo"));
}

/// Neither is a record deleted as made by mistake while it was being served.
#[test]
fn a_deleted_patron_ends_the_service() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    let deleted = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("DELETE FROM patrons WHERE id = 71", [])
        .unwrap();
    assert_eq!(deleted, 1);
    assert_eq!(desk.back(), NONE);
    assert!(!desk.offers_the_way_back("/equipe/acervo"));
}

/// One record with one Item, and rules that lend it. Answers the Instance and the Item.
fn stock(data: &Path) -> (i64, i64) {
    let database = Connection::open(data.join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
             INSERT INTO circulation_rules (kind, value)
             VALUES ('maxissueqty', '5'), ('issuelength', '7'), ('lengthunit', 'days');
             INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro');
             INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             VALUES (9, 1, '000101', 1, 1, 1);",
        )
        .unwrap();
    (1, 9)
}

fn borrower(data: &Path) -> Option<i64> {
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT max(patron_id) FROM loans", [], |row| row.get(0))
        .unwrap()
}

/// Checkout from the catalog: the name comes from the patron side, in an answer of its own
/// that is logged as an opening, and the loan goes to the patron it named even when another
/// tab opened a different record meanwhile.
#[test]
fn the_catalog_lends_to_the_patron_that_was_named() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (instance, item) = stock(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    let question = format!("/equipe/atendimento/emprestar?instance={instance}&item={item}");
    assert!(!desk.get("/equipe/acervo").contains("lend-served"));
    let nobody = desk.get(&question);
    assert!(nobody.contains("No service in progress"), "{nobody}");
    assert!(!nobody.contains("<form"), "{nobody}");

    desk.get("/equipe/leitores/71");
    let catalog = desk.get("/equipe/acervo");
    assert!(catalog.contains("lend-served"), "{catalog}");
    for shown in PATRONS {
        assert!(!catalog.contains(shown), "the catalog shows {shown}");
    }
    // The staff ask for the person by the name they use.
    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE patrons SET first_name = 'Registrada', preferred_name = 'Lia' WHERE id = 71",
            [],
        )
        .unwrap();
    let before = openings(data.path());
    let asked = desk.get(&question);
    assert!(
        asked.contains("Lia") && !asked.contains("Registrada"),
        "{asked}"
    );
    assert!(
        asked.contains("Quintanilha") && asked.contains("value=\"Z000123\""),
        "{asked}"
    );
    assert!(asked.contains("cache-control: no-store"), "{asked}");
    assert_eq!(openings(data.path()), before + 1);

    desk.get("/equipe/leitores/72");
    let lent = desk.post(
        "/equipe/acervo/emprestar",
        &format!("&instance={instance}&item={item}&cardnumber=Z000123"),
    );
    assert!(lent.contains("pill-due"), "{lent}");
    for shown in PATRONS {
        assert!(!lent.contains(shown), "the pill shows {shown}");
    }
    assert_eq!(borrower(data.path()), Some(71));

    let cataloger = Browser::new(address, "cataloger");
    assert!(cataloger.get(&question).starts_with("HTTP/1.0 403 "));
}

/// The next patron's card, read in the checkout field, ends this service and opens theirs;
/// an Item with the same code comes first, and a code of nobody is refused as before.
#[test]
fn the_next_card_changes_the_service() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    let read = |record: i64, code: &str| {
        desk.post(
            &format!("/equipe/leitores/{record}/circulacao"),
            &format!("&desk=1&op=lend&barcode={code}"),
        )
    };
    let nobody = read(71, "999999");
    assert!(nobody.starts_with("HTTP/1.0 422 "), "{nobody}");
    let again = read(71, "Z000123");
    assert!(
        again.contains("This is the card of the patron being served."),
        "{again}"
    );
    assert_eq!(logged(data.path(), "patrons.end_service"), 0);

    let before = openings(data.path());
    let changed = read(71, "Z000456");
    let to = header(&changed, "location").unwrap();
    assert_eq!(to, "/equipe/leitores/72?atendimento=trocado");
    assert!(!changed.contains("Quintanilha"));
    let next = desk.get(to);
    assert!(next.contains("Previous service ended.") && next.contains("Sampaio"));
    assert!(!next.contains("Quintanilha") && !next.contains("Z000123"));
    assert_eq!(desk.back(), "/equipe/leitores/72");
    // Two entries: the end of one service and the opening of the other.
    assert_eq!(logged(data.path(), "patrons.end_service"), 1);
    assert_eq!(openings(data.path()), before + 1);
    let trail = desk.get("/equipe/leitores/71/historico");
    assert!(trail.contains("Service ended"), "{trail}");

    // The Item and Quintanilha's card now have the same code.
    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE items SET barcode = 'Z000123' WHERE id = 9", [])
        .unwrap();
    let lent = read(72, "Z000123");
    assert!(lent.starts_with("HTTP/1.0 200 "), "{lent}");
    assert_eq!(borrower(data.path()), Some(72));
}

fn openings(data: &Path) -> i64 {
    logged(data, "patrons.view")
}

fn logged(data: &Path, kind: &str) -> i64 {
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = ?1",
            [kind],
            |row| row.get(0),
        )
        .unwrap()
}

/// Lends the Item to patron `record` in their own record.
fn lend(desk: &Browser, record: i64) -> String {
    desk.post(
        &format!("/equipe/leitores/{record}/circulacao"),
        "&desk=1&op=lend&barcode=000101",
    )
}

/// Posts to the undo of patron `record`: `ask` or `undo`, with a note.
fn undo(desk: &Browser, record: i64, op: &str, note: &str) -> String {
    desk.post(
        &format!("/equipe/leitores/{record}/desfazer"),
        &format!("&desk=1&op={op}%3A000101&exception_reason=&exception_note={note}"),
    )
}

const LENT_NOW: &str = "id=\"lent-now-title\"";

/// An account taken off the branch that lent does not undo there (staff-profiles.md,
/// item 42a), and the loan stays.
#[test]
fn an_account_limited_to_another_branch_undoes_nothing() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    assert!(lend(&desk, 71).contains(LENT_NOW));
    let database = Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (9, 'Anexo');
             INSERT INTO staff_reach SELECT id FROM staff_accounts WHERE login = 'desk';
             INSERT INTO staff_reach_branches SELECT staff_id, 9 FROM staff_reach;",
        )
        .unwrap();
    let refused = undo(&desk, 71, "undo", "x");
    assert!(
        refused.starts_with("HTTP/1.0 403 ") && refused.contains("Anexo"),
        "{refused}"
    );
    assert_eq!(borrower(data.path()), Some(71));
    assert_eq!(logged(data.path(), "circ.undo_checkout"), 0);
}

/// What a list of codes lent is part of the service too, and is undone like a code read
/// alone (checkout.md, item 44).
#[test]
fn a_checkout_of_a_list_is_undone_too() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    desk.get("/equipe/leitores/71");
    let lent = desk.post(
        "/equipe/leitores/71/circulacao",
        "&desk=1&op=lend-list&codes=000101%0D%0A999999",
    );
    assert!(lent.contains("Lent in this service (1)"), "{lent}");
    assert_eq!(borrower(data.path()), Some(71));
    let undone = undo(&desk, 71, "undo", "Wrong+book");
    assert!(undone.contains("Checkout of 000101 undone."), "{undone}");
    assert_eq!(borrower(data.path()), None);
}

/// Roadmap item W2-34: a checkout of this service is undone from the record, asking why
/// first, and the patron's hold is back; both operations are in the History.
#[test]
fn a_checkout_of_this_service_is_undone_with_a_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let database = Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
             VALUES (71, 1, 1, 1, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]')",
            [],
        )
        .unwrap();
    let count = |table: &str| -> i64 {
        database
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    assert!(!desk.get("/equipe/leitores/71").contains(LENT_NOW));
    let lent = lend(&desk, 71);
    assert!(lent.contains("Lent in this service (1)"), "{lent}");
    assert!(
        lent.contains("aria-label=\"Undo the checkout of 000101\""),
        "{lent}"
    );
    assert_eq!((count("loans"), count("holds")), (1, 0));

    // It asks why, and undoes nothing until told.
    let asked = undo(&desk, 71, "ask", "");
    assert!(asked.starts_with("HTTP/1.0 200 "), "{asked}");
    assert!(
        asked.contains("Why undo this checkout?") && asked.contains("value=\"undo:000101\""),
        "{asked}"
    );
    // The reason has the focus, and the barcode field gives it up.
    assert!(
        asked.contains("rows=\"2\" autofocus>")
            && !asked.contains("autocomplete=\"off\" autofocus data-scan"),
        "{asked}"
    );
    assert_eq!(count("loans"), 1);
    let silent = undo(&desk, 71, "undo", "+");
    assert!(silent.starts_with("HTTP/1.0 422 "), "{silent}");
    assert!(
        silent.contains("Write why the checkout is undone.")
            && silent.contains("value=\"undo:000101\""),
        "{silent}"
    );
    // With the library's reasons, a note alone is not one, and it is not lost.
    database
        .execute(
            "INSERT INTO desk_exception_reasons (id, name) VALUES (1, 'Mistake')",
            [],
        )
        .unwrap();
    let unpicked = undo(&desk, 71, "undo", "Second+copy");
    assert!(unpicked.starts_with("HTTP/1.0 422 "), "{unpicked}");
    assert!(
        unpicked.contains("rows=\"2\">Second copy</textarea>"),
        "{unpicked}"
    );
    database
        .execute("DELETE FROM desk_exception_reasons", [])
        .unwrap();
    let undone = undo(&desk, 71, "undo", "Wrong+book");
    assert!(
        undone.contains("Checkout of 000101 undone.")
            && undone.contains("hold is back in its place"),
        "{undone}"
    );
    assert!(!undone.contains(LENT_NOW), "{undone}");
    assert_eq!(
        (count("loans"), count("returned_loans"), count("holds")),
        (0, 0, 1)
    );
    // Sent twice, the second finds nothing to undo.
    let twice = undo(&desk, 71, "undo", "Wrong+book");
    assert!(
        twice.contains("it was returned or already undone"),
        "{twice}"
    );

    for path in [
        "/equipe/leitores/71/historico",
        "/equipe/circulacao/exemplar/9/historico",
        "/equipe/leitores/71/reservas/1/historico",
    ] {
        let trail = desk.get(path);
        assert!(
            trail.contains("undone because: Wrong book."),
            "{path}: {trail}"
        );
    }
}

/// The patron had the Item on an on-site loan, which the checkout ended: undone, it is open again
/// and the desk reads so. Of a late one the checkout is not undone, and the desk reads why.
#[test]
fn undoing_a_checkout_brings_the_on_site_loan_back_unless_it_was_late() {
    for (due, says) in [
        ("2999-01-02", "on-site loan of the item is open again"),
        ("2026-01-02", "on an on-site loan that was late"),
    ] {
        let data = tempfile::tempdir().unwrap();
        library(data.path());
        stock(data.path());
        let database = Connection::open(data.path().join("elzevir.db")).unwrap();
        database
            .execute("UPDATE circulation_settings SET switch_on_site = 1", [])
            .unwrap();
        database
            .execute(
                "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 VALUES (9, 71, 1, '2026-01-01T10:00:00-03:00[America/Sao_Paulo]',
                         ?1 || 'T23:59:00-03:00[America/Sao_Paulo]', 1)",
                [due],
            )
            .unwrap();
        let (_server, address) = start(data.path());
        let desk = Browser::new(address, "desk");
        desk.get("/equipe/leitores/71");
        let lent = lend(&desk, 71);
        assert!(lent.contains("Lent in this service (1)"), "{lent}");
        let undone = undo(&desk, 71, "undo", "Wrong+book");
        assert!(undone.contains(says), "{undone}");
        let on_site: bool = database
            .query_row("SELECT on_site FROM loans", [], |row| row.get(0))
            .unwrap();
        assert_eq!(on_site, due == "2999-01-02");
    }
}

/// Only the service that lent undoes: the next patron ends it, and a renewal leaves the
/// check-in as the way back.
#[test]
fn a_checkout_is_undone_only_in_its_service_and_while_nothing_else_happened() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    lend(&desk, 71);
    assert!(desk.get("/equipe/leitores/71").contains(LENT_NOW));
    // The same account in another browser has not lent it in its service.
    let elsewhere = Browser::new(address, "desk");
    assert!(!elsewhere.get("/equipe/leitores/71").contains(LENT_NOW));
    let refused = "is not of the service in progress, so it cannot be undone.";
    assert!(undo(&elsewhere, 71, "undo", "x").contains(refused));

    let cataloger = Browser::new(address, "cataloger");
    assert!(undo(&cataloger, 71, "undo", "x").starts_with("HTTP/1.0 403 "));
    let forged = request(
        address,
        "POST",
        "/equipe/leitores/71/desfazer",
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            desk.cookie
        ),
        "csrf=forged&desk=1&op=undo%3A000101&exception_note=x",
    );
    assert!(forged.starts_with("HTTP/1.0 403 "), "{forged}");

    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE loans SET renewals = 1", [])
        .unwrap();
    let renewed = desk.get("/equipe/leitores/71");
    assert!(
        renewed.contains("It can no longer be undone; return it instead.")
            && !renewed.contains("value=\"ask:000101\""),
        "{renewed}"
    );
    let late = undo(&desk, 71, "undo", "x");
    assert!(
        late.contains("The loan was renewed after the checkout"),
        "{late}"
    );

    desk.get("/equipe/leitores/72");
    assert!(!desk.get("/equipe/leitores/71").contains(LENT_NOW));
    let ended = undo(&desk, 71, "undo", "x");
    assert!(
        ended.starts_with("HTTP/1.0 422 ") && ended.contains(refused),
        "{ended}"
    );
    assert_eq!(borrower(data.path()), Some(71));
}

/// Lent from the catalog to the patron being served, it is in the list of the service; to
/// anyone else, it is not, and that record says nothing of it.
#[test]
fn a_checkout_from_the_catalog_joins_the_service_it_was_for() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (instance, item) = stock(data.path());
    let (_server, address) = start(data.path());
    let desk = Browser::new(address, "desk");
    let from_catalog = |card: &str| {
        desk.post(
            "/equipe/acervo/emprestar",
            &format!("&instance={instance}&item={item}&cardnumber={card}"),
        )
    };
    desk.get("/equipe/leitores/71");
    from_catalog("Z000123");
    assert!(desk.get("/equipe/leitores/71").contains(LENT_NOW));
    assert!(undo(&desk, 71, "undo", "Wrong+book").contains("undone."));

    from_catalog("Z000456");
    assert_eq!(borrower(data.path()), Some(72));
    assert_eq!(desk.back(), "/equipe/leitores/71");
    assert!(!desk.get("/equipe/leitores/72").contains(LENT_NOW));
}
