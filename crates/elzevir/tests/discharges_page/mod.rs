// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the statement that a patron owes nothing, through the running server
//! (docs/specs/circulation/discharge.md, items 1 to 24d; evolution roadmap item Q-01).

mod class;

use elzevir_app::commands::WriteCommand;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::staff::hash_password;
use elzevir_domain::patron::PatronId;

use super::{
    assert_status, csrf, library, request, request_bytes, session_cookie, sign_in, start, stock,
};
use crate::store_access::{lend_first_item, open, submit};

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
    // The desk without the permission opens the page, and issuing is refused with why.
    let html = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    let token = csrf(&request(address, "GET", &record, &html, "")).to_owned();
    let sent = (format!("{html}{FORM}"), format!("csrf={token}"));
    let locked = request(address, "POST", &page, &sent.0, &sent.1);
    assert_status(&locked, 403);
    let list = "/equipe/leitores/quitacoes";
    let explained = request(address, "GET", list, &html, "");
    assert_status(&explained, 403);
    contains(&explained, &["Issue the discharge of a patron"]);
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

/// Signs `card` in on the OPAC; the session's header.
fn patron_session(address: std::net::SocketAddr, card: &str) -> String {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let form = format!(
        "Cookie: {}\r\n{FORM}",
        session_cookie(&page, "elzevir_patron_csrf")
    );
    let body = format!("csrf={}&card={card}&password=leitura-antiga", csrf(&page));
    let signed = request(address, "POST", "/conta/entrar", &form, &body);
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_patron"))
}

/// The text of `page` between the end of `before` and `after`.
fn between<'a>(page: &'a str, before: &str, after: &str) -> &'a str {
    let from = page.split_once(before).unwrap().1;
    from.split_once(after).unwrap().0
}

/// The patron of [`library`] with a password on the OPAC, in a library that issues
/// statements at a desk that may; the patron and their card.
fn with_an_account(data: &std::path::Path) -> (i64, String) {
    let ana = library(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: PatronId(ana),
            password_hash: Some(hash_password("leitura-antiga").unwrap()),
        }),
    );
    store.shutdown().unwrap();
    write(data, "UPDATE circulation_settings SET use_discharge = 1");
    let card = rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT cardnumber FROM patrons WHERE id = ?1",
            [ana],
            |row| row.get(0),
        )
        .unwrap();
    (ana, card)
}

#[test]
fn a_patron_asks_the_library_answers_and_anyone_confirms_the_code() {
    let data = tempfile::tempdir().unwrap();
    let (ana, card) = with_an_account(data.path());
    let (_server, address) = start(data.path());
    let page = format!("/equipe/leitores/{ana}/quitacao");
    let list = "/equipe/leitores/quitacoes";
    let own = "/conta/nada-consta";
    let get = |who: &str, path: &str| request(address, "GET", path, who, "");
    let post = |who: &str, (from, path): (&str, &str), body: &str| {
        let body = format!("csrf={}&{body}", csrf(&get(who, from)));
        request(address, "POST", path, &format!("{who}{FORM}"), &body)
    };

    // The account leads to the page, and a closing asks to confirm it.
    let me = patron_session(address, &card);
    contains(&get(&me, "/conta"), &["href=\"/conta/nada-consta\""]);
    let unsaid = post(&me, (own, own), "tipo=closing");
    assert_status(&unsaid, 422);
    contains(&unsaid, &["Nothing was asked."]);
    assert_status(&post(&me, (own, own), "tipo=closing&saindo=1"), 303);
    let asked = get(&me, &format!("{own}?aviso=pedido"));
    contains(
        &asked,
        &[
            "Your request was sent to the library.",
            "You asked for the statement",
            "Closing",
        ],
    );
    assert!(!asked.contains("Ask for the statement on the date"));
    let request_id = between(&asked, "/conta/nada-consta/", "/desistir").to_owned();
    assert_status(
        &post(&me, (own, &format!("{own}/{request_id}/desistir")), ""),
        303,
    );
    contains(&get(&me, own), &["Ask for the statement on the date"]);
    assert_status(&post(&me, (own, own), "tipo=on_date"), 303);

    // The desk that issues nothing sees the request, and not the list of all.
    let desk = sign_in(address, "cir");
    contains(
        &get(&desk, &page),
        &["Request that waits", "Asked by the patron on"],
    );
    assert_status(&get(&desk, list), 403);
    write(
        data.path(),
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'issue_discharges' FROM staff_accounts WHERE login = 'cir'",
    );
    let desk = sign_in(address, "cir");
    contains(
        &get(&desk, "/equipe/modulo/leitores"),
        &["1 request for a discharge", list],
    );
    contains(
        &get(&desk, list),
        &["Requests 1 to 1 of 1", &page, &card, "It can be issued."],
    );

    // Declined with a reason, which the patron reads.
    let waiting = get(&desk, &page);
    let refusal = format!("{page}/{}/recusa", newest_request(&waiting));
    let bare = post(&desk, (&page, &refusal), "reason=+");
    assert_status(&bare, 422);
    contains(&bare, &["Write the reason"]);
    assert_status(&post(&desk, (&page, &refusal), "reason=Falta+a+foto"), 303);
    contains(&get(&desk, &page), &["Request declined."]);
    contains(
        &get(&me, own),
        &["the library declined your request", "Falta a foto"],
    );

    // Asked again and issued: the patron prints it, and nobody else's.
    assert_status(&post(&me, (own, own), "tipo=on_date"), 303);
    assert_status(&post(&desk, (&page, &page), ""), 303);
    contains(&get(&desk, list), &["No request waits."]);
    let mine = get(&me, own);
    let code = between(&mine, "Code: ", "<").to_owned();
    let paper = format!(
        "{own}/{}/declaracao",
        between(&mine, "/conta/nada-consta/", "/decl")
    );
    let pdf = request_bytes(address, &paper, &me);
    assert!(pdf.windows(5).any(|bytes| bytes == b"%PDF-"));
    assert_status(&get(&me, &format!("{own}/999/declaracao")), 404);
    contains(
        &get(&desk, &format!("/equipe/leitores/{ana}/historico")),
        &[
            "Discharge requested",
            "Request for a discharge withdrawn by the patron",
            "Request for a discharge declined",
            "Discharge issued, on the date",
        ],
    );

    // Anyone confirms the code, with no sign-in and no name.
    let checked = get("", &format!("/nada-consta?codigo={code}"));
    contains(
        &checked,
        &["Confirmed.", "no loans and no debts", &code, "noindex"],
    );
    let name: String = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT surname FROM patrons WHERE id = ?1", [ana], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(!checked.contains(&name), "{checked}");
    assert!(!checked.contains(&card), "{checked}");
}

/// The number of the request that waits on the staff page.
fn newest_request(page: &str) -> &str {
    let action = between(page, "/quitacao/", "/recusa");
    action.rsplit('/').next().unwrap()
}

#[test]
fn a_code_not_confirmed_has_one_answer_and_many_of_them_wait() {
    let data = tempfile::tempdir().unwrap();
    let (ana, card) = with_an_account(data.path());
    write(
        data.path(),
        "UPDATE circulation_settings SET discharge_on_date_at_once = 1",
    );
    let (_server, address) = start(data.path());
    let check = |code: &str| {
        let path = format!("/nada-consta?codigo={code}");
        request(address, "GET", &path, "", "")
    };
    // Issued at once, with nobody at the desk.
    let me = patron_session(address, &card);
    let own = "/conta/nada-consta";
    let token = csrf(&request(address, "GET", own, &me, "")).to_owned();
    let body = format!("csrf={token}&tipo=on_date");
    assert_status(
        &request(address, "POST", own, &format!("{me}{FORM}"), &body),
        303,
    );
    let mine = request(address, "GET", &format!("{own}?aviso=pedido"), &me, "");
    contains(&mine, &["Your statement was issued. Print it below."]);
    let code = between(&mine, "Code: ", "<").to_owned();
    contains(&check(&code), &["Confirmed."]);

    write(
        data.path(),
        &format!(
            "UPDATE patron_discharges SET reversed_at = issued_at, reversal_reason = 'Engano'
             WHERE patron_id = {ana}"
        ),
    );
    // Reversed, invented and mistyped: the same words, only the code typed differs.
    let said = |code: &str| {
        let page = check(code);
        assert_status(&page, 200);
        between(&page, "role=\"alert\">", "</p>").to_owned()
    };
    let reversed = said(&code);
    assert!(reversed.contains("Not confirmed."), "{reversed}");
    for other in ["0000-0000-0000-0000", "0000", "%3Cb%3E"] {
        assert_eq!(said(other), reversed, "{other}");
    }
    assert!(!check("%3Cb%3E").contains("<b>"));
    // An empty field is not an attempt; the tenth wrong code starts the wait.
    check("");
    for _ in 6..=10 {
        said("0000");
    }
    let waits = check(&code);
    assert_status(&waits, 429);
    contains(&waits, &["Wait 15 minutes", "retry-after: 900"]);
}

#[test]
fn the_desk_records_a_request_in_the_patrons_name() {
    let data = tempfile::tempdir().unwrap();
    let (ana, _) = with_an_account(data.path());
    let (_server, address) = start(data.path());
    let page = format!("/equipe/leitores/{ana}/quitacao");
    let desk = sign_in(address, "cir");
    let get = || request(address, "GET", &page, &desk, "");
    let ready = get();
    contains(&ready, &["Request the discharge", "Record the request"]);
    assert!(!ready.contains("Issue the statement on the date"));
    let send = |body: &str| {
        let body = format!("csrf={}&{body}", csrf(&ready));
        let path = format!("{page}/pedido");
        request(address, "POST", &path, &format!("{desk}{FORM}"), &body)
    };
    assert_status(&send("kind=other"), 400);
    assert_status(&send("kind=closing"), 303);
    contains(
        &get(),
        &[
            "Request recorded.",
            "Closing",
            "Recorded at the desk by cir on",
        ],
    );
    let twice = send("kind=on_date");
    assert_status(&twice, 422);
    contains(&twice, &["The patron already has a request waiting"]);
}
