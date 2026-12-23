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
