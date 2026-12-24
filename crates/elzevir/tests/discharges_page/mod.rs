// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the statement that a patron owes nothing, through the running server
//! (docs/specs/circulation/discharge.md, items 1 to 19; evolution roadmap item Q-01).

use super::{assert_status, csrf, library, request, request_bytes, sign_in, start, stock};
use crate::store_access::{lend_first_item, open};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

fn contains(page: &str, wanted: &[&str]) {
    for text in wanted {
        assert!(page.contains(text), "{text}: {page}");
    }
}

#[test]
fn a_statement_is_refused_with_the_title_still_out_and_issued_after_the_return() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-12-01T10:00:00-03:00");
    store.shutdown().unwrap();
    let sql = |sql: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute(sql, [])
            .unwrap()
    };
    let (_server, address) = start(data.path());
    let (record, page) = (
        format!("/equipe/leitores/{ana}"),
        format!("/equipe/leitores/{ana}/quitacao"),
    );
    // The desk without the permission gets the page that explains.
    let html = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    let locked = request(address, "GET", &page, &html, "");
    assert_status(&locked, 403);
    contains(&locked, &["Issue the discharge of a patron"]);
    sql("INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'issue_discharges' FROM staff_accounts WHERE login = 'cir'");

    let who = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &who, "");
    let post = |path: &str, body: &str| {
        let token = csrf(&get(&record)).to_owned();
        let body = format!("csrf={token}&{body}");
        request(address, "POST", path, &format!("{who}{FORM}"), &body)
    };

    // Off, as in a new Koha: no link, and the page says who turns it on.
    let link = format!("href=\"{page}\"");
    assert!(!get(&record).contains(&link));
    let off = get(&page);
    contains(
        &off,
        &[
            "This library does not issue discharges.",
            "No statement was issued to this patron.",
        ],
    );
    assert!(!off.contains("Issue the statement on the date"), "{off}");
    assert_status(&post(&page, ""), 422);
    sql("UPDATE circulation_settings SET use_discharge = 1");
    contains(&get(&record), &[&link]);

    // On loan: the title is told, there is no button, and a form sent anyway is refused.
    let stopped = get(&page);
    contains(
        &stopped,
        &[
            "1 item on loan",
            "Dom Casmurro · 0001",
            "?secao=emprestimos",
        ],
    );
    assert!(!stopped.contains("<button type=\"submit\" autofocus>Issue"));
    let refused = post(&page, "");
    assert_status(&refused, 422);
    contains(&refused, &["The statement was not issued", "Dom Casmurro"]);

    // Returned late, with the fine still owed; then paid.
    let back = post("/equipe/circulacao/devolucao", "barcode=0001&desk=1");
    assert!(!back.starts_with("HTTP/1.0 4"), "{back}");
    sql("UPDATE account_lines SET outstanding = 0");
    let ready = get(&page);
    contains(
        &ready,
        &["autofocus>Issue the statement on the date</button>"],
    );
    assert_status(&post(&page, ""), 303);
    let issued = get(&page);
    contains(
        &issued,
        &["Statement issued. Print it below.", "On the date", "Code: "],
    );
    assert!(!get(&page).contains("Statement issued. Print it below."));

    // The paper, only on the record of its patron.
    let from = issued.split_once("<li id=\"discharge-").unwrap().1;
    let number = from.split_once('"').unwrap().0;
    let paper = request_bytes(address, &format!("{page}/{number}/declaracao"), &who);
    assert!(String::from_utf8_lossy(&paper).starts_with("HTTP/1.0 200"));
    assert!(paper.windows(5).any(|bytes| bytes == b"%PDF-"));
    let other = format!("/equipe/leitores/999/quitacao/{number}/declaracao");
    assert_status(&get(&other), 404);

    // The History says it, and the patron goes on borrowing.
    contains(
        &get(&format!("{record}/historico")),
        &["Discharge issued, on the date"],
    );
    let lent = post(
        &format!("{record}/circulacao"),
        "op=lend&barcode=0001&desk=1",
    );
    assert!(!lent.starts_with("HTTP/1.0 4"), "{lent}");
    contains(&get(&page), &["1 item on loan", "Code: "]);
}

/// The number of the newest statement on `page`.
fn newest(page: &str) -> &str {
    let from = page.split_once("<li id=\"discharge-").unwrap().1;
    from.split_once('"').unwrap().0
}

/// What no page of this test writes, straight to the file.
fn write(data: &std::path::Path, sql: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(sql, [])
        .unwrap();
}

/// A patron with a hold, in a library that issues statements, at a desk that issues them and
/// lifts restrictions but reverses nothing.
fn with_a_hold(data: &std::path::Path) -> i64 {
    let ana = library(data);
    stock(data);
    let sql = |text: &str| write(data, text);
    sql("UPDATE circulation_settings SET use_discharge = 1");
    sql("INSERT INTO staff_permissions (staff_id, permission)
         SELECT s.id, p.permission FROM staff_accounts s, (SELECT 'issue_discharges' AS permission
             UNION SELECT 'manage_restrictions') p
         WHERE s.login = 'cir'
           AND NOT EXISTS (SELECT 1 FROM staff_permissions h
                           WHERE h.staff_id = s.id AND h.permission = p.permission)");
    sql(&format!(
        "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
         SELECT {ana}, max(i.id), 1, 1, '2026-12-01',
                '2026-12-01T10:00:00-03:00[America/Sao_Paulo]' FROM instances i"
    ));
    ana
}

#[test]
fn a_record_is_closed_with_its_holds_and_opened_again_by_the_reversal() {
    let data = tempfile::tempdir().unwrap();
    let ana = with_a_hold(data.path());
    let (_server, address) = start(data.path());
    let (record, page) = (
        format!("/equipe/leitores/{ana}"),
        format!("/equipe/leitores/{ana}/quitacao"),
    );
    let mut who = sign_in(address, "cir");
    let get = |who: &str, path: &str| request(address, "GET", path, who, "");
    let post = |who: &str, path: &str, body: &str| {
        let token = csrf(&get(who, &record)).to_owned();
        let body = format!("csrf={token}&{body}");
        request(address, "POST", path, &format!("{who}{FORM}"), &body)
    };

    // The page says before what the closing changes, and asks to confirm it.
    contains(
        &get(&who, &page),
        &[
            "The hold is cancelled, without a notice.",
            "The patron no longer borrows or places holds",
            "ends today.",
        ],
    );
    let unsaid = post(&who, &format!("{page}/encerramento"), "");
    assert_status(&unsaid, 422);
    contains(&unsaid, &["Nothing changed. To close the record"]);
    assert_status(
        &post(&who, &format!("{page}/encerramento"), "leaving=1"),
        303,
    );
    let closed = get(&who, &page);
    contains(
        &closed,
        &[
            "Record closed and statement issued. Print it below.",
            "The record is closed.",
            "Closed by cir on",
            "/declaracao\"",
        ],
    );
    for gone in ["Issue the statement on the date", "Reverse the statement"] {
        assert!(!closed.contains(gone), "{gone}: {closed}");
    }
    let number = newest(&closed).to_owned();
    // The second desk is told what the first did.
    let twice = post(&who, &format!("{page}/encerramento"), "leaving=1");
    assert_status(&twice, 422);
    contains(&twice, &["the record is already closed. Closed by cir on"]);

    // The patron does not borrow, and "Lift" leads to the reversal.
    let there = format!("{page}#discharge-{number}");
    contains(
        &get(&who, &record),
        &["Record closed with a discharge", &there],
    );
    contains(
        &get(&who, &format!("{record}/restricoes")),
        &["reverse the closing", &there],
    );
    let lent = post(
        &who,
        &format!("{record}/circulacao"),
        "op=lend&barcode=0001&desk=1",
    );
    contains(&lent, &["Record closed with a discharge"]);

    // Reversing is a permission of its own, and asks for a reason.
    let reversal = format!("{page}/{number}/estorno");
    assert_status(&post(&who, &reversal, "reason=Engano"), 403);
    write(
        data.path(),
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'reverse_discharges' FROM staff_accounts WHERE login = 'cir'",
    );
    who = sign_in(address, "cir");
    contains(
        &get(&who, &page),
        &[
            "The cancelled holds do not come back.",
            "Reverse the statement",
        ],
    );
    let bare = post(&who, &reversal, "reason=+");
    assert_status(&bare, 422);
    contains(&bare, &["Write the reason", "autofocus"]);
    assert_status(&post(&who, &reversal, "reason=Voltou+ao+curso"), 303);
    contains(
        &get(&who, &page),
        &[
            "Statement reversed.",
            "Reversed by cir on",
            "Reason: Voltou ao curso",
            "autofocus>Issue the statement on the date</button>",
        ],
    );
    let again = post(&who, &reversal, "reason=Engano");
    assert_status(&again, 422);
    contains(&again, &["It was already reversed", "Reversed by cir on"]);

    // Its paper is no longer printed, and the History says both.
    assert_status(&get(&who, &format!("{page}/{number}/declaracao")), 404);
    contains(
        &get(&who, &format!("{record}/historico")),
        &["Discharge issued and record closed", "Discharge reversed"],
    );
    assert!(!get(&who, &record).contains("Record closed with a discharge"));
}
