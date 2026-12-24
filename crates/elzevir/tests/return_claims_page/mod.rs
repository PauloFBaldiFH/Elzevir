// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of what a patron says they already returned, through the running server
//! (docs/specs/circulation/return-claims.md, items 22 to 26; evolution roadmap item W3-19).

use std::net::SocketAddr;
use std::path::Path;

use super::{assert_status, csrf, library, request, sign_in, start, stock};
use crate::store_access::{lend_first_item, open};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// The browser of somebody at the desk.
struct Desk {
    address: SocketAddr,
    who: String,
    page: String,
}

impl Desk {
    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.who, "")
    }

    fn post(&self, path: &str, body: &str) -> String {
        let token = csrf(&self.get(&self.page)).to_owned();
        let body = format!("csrf={token}&{body}");
        request(
            self.address,
            "POST",
            path,
            &format!("{}{FORM}", self.who),
            &body,
        )
    }

    /// Sends a form that goes through, and reads the page it leads to.
    fn done(&self, path: &str, body: &str) -> String {
        let answer = self.post(path, body);
        assert_status(&answer, 303);
        assert!(
            answer.contains(&format!("location: {}", self.page)),
            "{answer}"
        );
        self.get(&self.page)
    }
}

/// The number of the newest claim on the page.
fn newest(page: &str) -> &str {
    let from = page.split_once("<li id=\"claim-").unwrap().1;
    from.split_once('"').unwrap().0
}

fn contains(page: &str, wanted: &[&str]) {
    for text in wanted {
        assert!(page.contains(text), "{text}: {page}");
    }
}

/// A patron with Item `0001` on loan, which costs 40.00 to replace.
fn lent(data: &Path) -> (i64, i64) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    lend_first_item(&store, ana, "2026-12-01T10:00:00-03:00");
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute("UPDATE items SET replacement_price_cents = 4000", [])
        .unwrap();
    let item = db
        .query_row("SELECT id FROM items", [], |row| row.get(0))
        .unwrap();
    (ana, item)
}

/// The list of the books to look for.
const LOOKED_FOR: &str = "/equipe/circulacao/alegacoes";

/// The hub and the list have the one book looked for, at its branch, and never say whose it is.
fn looked_for(desk: &Desk) {
    // The session starts at the first branch by name, where nothing is looked for.
    contains(&desk.get(LOOKED_FOR), &["No book to look for."]);
    assert_status(&desk.post("/equipe/unidade", "unidade=1"), 303);
    // The hub counts the book to look for, and the list says where, and never whose it is.
    let entry = "1 book to look for that a patron says was returned";
    contains(
        &desk.get("/equipe/modulo/circulacao"),
        &[&format!("href=\"{LOOKED_FOR}\">{entry}</a>")],
    );
    let looked = desk.get(LOOKED_FOR);
    assert_status(&looked, 200);
    contains(
        &looked,
        &[
            "Books 1 to 1 of 1.",
            "that should be at Biblioteca Central",
            "<td>Dom Casmurro</td>",
            "0001",
            "No location",
        ],
    );
    let main = looked.split_once("<main").unwrap().1;
    for private in ["Silva", "/equipe/leitores/", "segunda"] {
        assert!(!main.contains(private), "{private}: {main}");
    }
    let past = desk.get(&format!("{LOOKED_FOR}?pagina=9"));
    assert_status(&past, 303);
    assert!(
        past.contains(&format!("location: {LOOKED_FOR}\r")),
        "{past}"
    );
}

#[test]
fn a_claim_is_recorded_withdrawn_and_settled_when_the_book_turns_up() {
    let data = tempfile::tempdir().unwrap();
    let (ana, item) = lent(data.path());
    let (_server, address) = start(data.path());
    let record = format!("/equipe/leitores/{ana}");
    let page = format!("{record}/alegacoes");
    let desk = Desk {
        address,
        who: sign_in(address, "cir"),
        page: page.clone(),
    };

    // The loan on the record leads to the page, with its book chosen.
    contains(
        &desk.get(&record),
        &[&format!(
            "href=\"{page}?exemplar={item}\">Says they returned it</a>"
        )],
    );
    let empty = desk.get(&format!("{page}?exemplar={item}"));
    assert_status(&empty, 200);
    contains(
        &empty,
        &[
            "Silva",
            "This patron never said a book was already returned.",
            &format!("<option value=\"{item}\" selected>Dom Casmurro · 0001 · "),
            "Charge the patron now for the loss",
            "data-warn-unsaved>",
        ],
    );
    assert!(!empty.contains("Give back what was"), "{empty}");

    // A note too long is refused, and what was typed stays.
    let long = "a".repeat(1_001);
    let refused = desk.post(&page, &format!("item={item}&charge=1&note={long}"));
    assert_status(&refused, 422);
    contains(
        &refused,
        &[
            "A note has at most 1,000 characters.",
            &format!(">{long}</textarea>"),
            "data-warn-unsaved=\"typed\"",
            "name=\"charge\" value=\"1\" checked",
        ],
    );

    // Recorded, with the charge the desk asked for; a reload says it no more.
    let made = desk.done(&page, &format!("item={item}&charge=1&note=Na+segunda"));
    contains(
        &made,
        &[
            "Claim recorded. Look for the book on the shelf.",
            "40.00",
            "1 claim, 1 open",
            "Note: Na segunda",
            "The patron was charged for the loss.",
            "No loan of this patron can be claimed",
        ],
    );
    assert!(!desk.get(&page).contains("Claim recorded."));
    let twice = desk.post(&page, &format!("item={item}"));
    assert_status(&twice, 422);
    contains(&twice, &["This loan already has a claim"]);

    looked_for(&desk);

    // The record says so, on the loan and beside the data.
    contains(
        &desk.get(&record),
        &[
            &format!("href=\"{page}\">Claimed returned</a>"),
            "Returns the patron claims: 1 claim, 1 open",
            // Koha's number is empty, which warns at the first.
            "This patron said once that a book was already returned.",
        ],
    );

    // A mistake: withdrawn, the charge undone, and it no longer counts.
    let settle = format!("{page}/{}", newest(&made));
    let withdrawn = desk.done(&settle, &format!("item={item}&how=withdrawn"));
    contains(
        &withdrawn,
        &[
            "Claim withdrawn. The loan goes on as before.",
            "Recorded by mistake and withdrawn on ",
        ],
    );
    assert!(!withdrawn.contains("1 claim"), "{withdrawn}");
    let stale = desk.post(&settle, &format!("item={item}&how=lost&status=1"));
    assert_status(&stale, 422);
    contains(&stale, &["This claim was already settled meanwhile."]);

    // Claimed again and checked in: settled by itself, and the patron brought it.
    let again = desk.done(&page, &format!("item={item}"));
    let settle = format!("{page}/{}", newest(&again));
    let checkin = desk.post("/equipe/circulacao/devolucao", "barcode=0001&desk=1");
    assert!(!checkin.starts_with("HTTP/1.0 4"), "{checkin}");
    let found = desk.get(&page);
    contains(
        &found,
        &["Found on ", "1 claim, 0 open", "The patron brought it"],
    );
    contains(&desk.get(LOOKED_FOR), &["No book to look for."]);
    let brought = desk.done(&settle, &format!("item={item}&how=brought"));
    contains(
        &brought,
        &[
            "Recorded that the patron brought the book.",
            "Brought by the patron on ",
        ],
    );
    assert!(!brought.contains("value=\"brought\""), "{brought}");
}

#[test]
fn a_book_given_up_ends_the_loan_and_charges_and_odd_requests_do_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (ana, item) = lent(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE circulation_settings
             SET claim_returned_term_days = 30, claim_returned_warning_threshold = 2",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let page = format!("/equipe/leitores/{ana}/alegacoes");
    let desk = Desk {
        address,
        who: sign_in(address, "cir"),
        page: page.clone(),
    };
    let made = desk.done(&page, &format!("item={item}"));
    assert!(!made.contains("40.00"), "{made}");
    contains(
        &made,
        &["A claim still open after 30 days is given up as lost by itself."],
    );
    // The library warns above two claims, so one says nothing.
    let record = desk.get(&format!("/equipe/leitores/{ana}"));
    assert!(!record.contains("This patron said"), "{record}");
    let settle = format!("{page}/{}", newest(&made));

    // Without a way to settle it, an Item or a claim the page never showed: nothing changes.
    assert_status(&desk.post(&page, "item=x"), 400);
    assert_status(&desk.post(&settle, &format!("item={item}&how=lost")), 400);
    assert_status(&desk.post(&settle, &format!("item={item}&how=eaten")), 400);
    assert_status(&desk.post(&page, "item=999"), 422);
    let other = desk.post(
        &format!("{page}/999"),
        &format!("item={item}&how=withdrawn"),
    );
    assert_status(&other, 422);
    contains(&other, &["This patron has no such claim."]);
    let forged = request(
        address,
        "POST",
        &settle,
        &format!("{}{FORM}", desk.who),
        &format!("csrf=wrong&item={item}&how=withdrawn"),
    );
    assert_status(&forged, 403);
    assert_status(&desk.get("/equipe/leitores/999/alegacoes"), 404);
    contains(&desk.get(&page), &["1 claim, 1 open"]);

    let lost = desk.done(&settle, &format!("item={item}&how=lost&status=1"));
    contains(
        &lost,
        &[
            "The book was given up as lost.",
            "40.00",
            "Given up as lost on ",
            "1 claim, 0 open",
        ],
    );
    assert!(!lost.contains("name=\"how\""), "{lost}");

    // Who edits patrons without working at the desk does not get in.
    let lei = sign_in(address, "lei");
    assert_status(&request(address, "GET", &page, &lei, ""), 403);
    assert_status(&request(address, "GET", LOOKED_FOR, &lei, ""), 403);
}

#[test]
fn a_library_that_does_not_charge_for_losses_says_so_and_what_it_forgave() {
    let data = tempfile::tempdir().unwrap();
    let (ana, item) = lent(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE circulation_settings SET claim_returned_charge_fee = 'charge',
                charge_lost_items = 0, forgive_lost_item_fine = 1",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO account_lines (patron_id, item_id, loan_id, debit_type, amount, outstanding,
                                    status, created_at, updated_at)
         SELECT patron_id, item_id, id, 'OVERDUE', 300, 300, 'UNRETURNED',
                '2026-12-20T10:00:00-03:00', '2026-12-20T10:00:00-03:00' FROM loans",
        [],
    )
    .unwrap();
    drop(db);
    let (_server, address) = start(data.path());
    let page = format!("/equipe/leitores/{ana}/alegacoes");
    let desk = Desk {
        address,
        who: sign_in(address, "cir"),
        page: page.clone(),
    };
    let form = desk.get(&page);
    contains(&form, &["The library chose not to charge for lost items"]);
    assert!(!form.contains("name=\"charge\""), "{form}");
    assert!(!form.contains("to charge for the loss at each"), "{form}");
    let made = desk.done(&page, &format!("item={item}"));
    contains(
        &made,
        &[
            "Claim recorded.",
            "The overdue fine still owed was forgiven: ",
            "3.00",
        ],
    );
    assert!(!made.contains("40.00"), "{made}");
}
