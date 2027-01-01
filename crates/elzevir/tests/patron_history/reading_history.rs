// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own reading history on the OPAC account
//! (docs/specs/opac/patron-account.md, items 54 to 58 and 71 to 77; evolution roadmap
//! items W1-13 and W2-26):
//! with consent the list shows, a page at a time and never stored; without consent the
//! address answers as one the OPAC does not have; with consent withdrawn the list is gone.

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::WriteCommand;
use elzevir_app::patrons::{PatronCommand, ReadingHistory};
use elzevir_domain::patron::PatronId;

use super::super::{
    assert_status, csrf, late_return, library, open, patron_sign_in, request, sign_in, start,
    start_with_password, stock, submit,
};

/// Ana agrees to keep her reading history, before the server starts.
pub(super) fn consents(data: &Path, ana: i64) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetReadingHistory {
            patron: PatronId(ana),
            reading_history: ReadingHistory::Kept,
        }),
    );
    store.shutdown().unwrap();
}

/// Twenty-four more returns of the loan already returned, a day apart in October, as the
/// check-in writes them.
pub(super) fn more_returns(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for day in 1..=24 {
        db.execute(
            "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due, on_site,
                                         returned_at, return_branch_id)
             SELECT item_id, patron_id, branch_id, ?1 || 'T09:00:00-03:00[America/Sao_Paulo]',
                    due, on_site, ?1 || 'T10:00:00-03:00[America/Sao_Paulo]', return_branch_id
             FROM returned_loans ORDER BY id LIMIT 1",
            [format!("2026-10-{day:02}")],
        )
        .unwrap();
    }
}

fn history(address: SocketAddr, patron: &str, query: &str) -> String {
    request(
        address,
        "GET",
        &format!("/conta/historico{query}"),
        patron,
        "",
    )
}

pub(super) fn no_store(response: &str) -> bool {
    response
        .to_ascii_lowercase()
        .contains("cache-control: no-store")
}

#[test]
fn a_patron_who_consented_reads_their_history_until_they_withdraw_consent() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    consents(data.path(), ana);
    late_return(data.path(), ana);
    more_returns(data.path());
    let (_server, address) = start_with_password(data.path(), ana);

    // Without a session the page asks to sign in, like the rest of the account.
    let anonymous = history(address, "", "");
    assert_status(&anonymous, 303);
    assert!(anonymous.contains("location: /conta/entrar"), "{anonymous}");
    assert!(!anonymous.contains("Dom Casmurro"));

    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(
        account.contains(
            r#"<a class="history-open" href="/conta/historico">See my reading history</a>"#
        ),
        "{account}"
    );

    // The list: its total, its page, its order, twenty a page, never stored.
    let first = history(address, &patron, "");
    assert_status(&first, 200);
    assert!(no_store(&first), "{first}");
    assert!(
        first.contains("25 returned loans · Page 1 of 2")
            && first.contains(r#"<strong aria-current="true">Latest return first</strong>"#)
            && first.contains(r#"<a href="/conta/historico?ordem=titulo&#38;pagina=1">Title</a>"#),
        "{first}"
    );
    assert_eq!(first.matches("class=\"history-title\"").count(), 20);
    // The latest return leads: the loan lent and returned at the desk in November.
    let top = first.split("class=\"history-title\"").nth(1).unwrap();
    assert!(
        top.contains(">Dom Casmurro</a>")
            && top.contains("Lent on 2026-11-02, returned on 2026-11-19"),
        "{top}"
    );
    assert!(first.contains(r#"href="/record/"#));
    assert!(
        first.contains(r#"<a href="/conta/historico?ordem=data&#38;pagina=2" rel="next">Next</a>"#)
            && !first.contains("rel=\"prev\""),
        "{first}"
    );
    // The last page holds the rest, and a page past it reads as the last.
    for query in ["?pagina=2", "?pagina=99"] {
        let last = history(address, &patron, query);
        assert_status(&last, 200);
        assert!(
            last.contains("Page 2 of 2") && last.contains("rel=\"prev\""),
            "{last}"
        );
        assert_eq!(last.matches("class=\"history-title\"").count(), 5);
        assert!(last.contains(r#"<ol class="reading-history" start="21">"#));
        assert!(last.contains("returned on 2026-10-01"));
    }
    let by_title = history(address, &patron, "?ordem=titulo&pagina=x");
    assert!(
        by_title.contains(r#"<strong aria-current="true">Title</strong>"#)
            && by_title.contains("Page 1 of 2"),
        "{by_title}"
    );

    // Consent withdrawn: the address answers as one the OPAC does not have, the account
    // no longer links it, and the answer is still never stored.
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let choose = |body: String| request(address, "POST", "/conta/historico", &headers, &body);
    assert_status(&choose(format!("csrf={}", csrf(&account))), 303);
    let gone = history(address, &patron, "");
    assert_status(&gone, 404);
    assert!(no_store(&gone), "{gone}");
    assert!(!gone.contains("Dom Casmurro") && !gone.contains("returned loans"));
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(!account.contains("history-open"), "{account}");

    // Nothing was erased by withdrawing (item 27) and nothing more was kept: agreeing
    // again shows the same list.
    assert_status(&choose(format!("csrf={}&keep=1", csrf(&account))), 303);
    assert!(history(address, &patron, "").contains("25 returned loans"));
}

/// AUT-3 of the audit of 2026-12: whoever stopped read that nothing was kept with their
/// name, while everything from before was.
#[test]
fn stopping_offers_to_forget_and_says_what_stays() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    consents(data.path(), ana);
    late_return(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let open = |path: &str| request(address, "GET", path, &patron, "");
    let choose = |rest: &str| {
        let form = format!("csrf={}{rest}", csrf(&open("/conta")));
        request(address, "POST", "/conta/historico", &headers, &form)
    };
    let box_ticked = r#"<input type="checkbox" name="esquecer" value="1" checked>"#;
    assert!(open("/conta").contains(box_ticked));

    let stopped = choose("");
    assert!(stopped.contains("aviso=historico_nao"), "{stopped}");
    let said = open("/conta?aviso=historico_nao");
    assert!(
        said.contains("What was already kept stays linked to you") && !said.contains(box_ticked),
        "{said}"
    );
    let left = "1 returned loan and 0 ended holds still carry your name";
    let privacy = open("/conta/privacidade");
    assert!(privacy.contains(left), "{privacy}");

    // Agreeing never erases, whatever the form carries.
    let kept = choose("&keep=1&esquecer=1");
    assert!(kept.contains("aviso=historico_sim"), "{kept}");
    assert!(history(address, &patron, "").contains("Dom Casmurro"));

    let forgotten = choose("&esquecer=1");
    assert!(
        forgotten.contains("aviso=historico_esquecido"),
        "{forgotten}"
    );
    let said = open("/conta?aviso=historico_esquecido");
    assert!(said.contains("no longer has your name"), "{said}");
    let privacy = open("/conta/privacidade");
    assert!(!privacy.contains("still carry your name"), "{privacy}");
    assert_status(&choose("&keep=1"), 303);
    assert!(!history(address, &patron, "").contains("Dom Casmurro"));
}

#[test]
fn a_patron_searches_copies_and_forgets_their_history() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    consents(data.path(), ana);
    late_return(data.path(), ana);
    more_returns(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);

    // Item 71: the search ignores capitals, counts every page and keeps itself in the links.
    let found = history(address, &patron, "?busca=CASMURRO");
    assert!(
        found.contains("25 returned loans found · Page 1 of 2")
            && found.contains(r#"value="CASMURRO""#)
            && found.contains("/conta/historico?ordem=data&#38;pagina=2&#38;busca=CASMURRO"),
        "{found}"
    );
    let none = history(address, &patron, "?busca=Machado+de+Assis");
    assert!(
        none.contains("No returned loan holds these words."),
        "{none}"
    );

    // Item 72: the whole history as CSV, never stored.
    let copy = history(address, &patron, "/exportar");
    assert_status(&copy, 200);
    assert!(no_store(&copy), "{copy}");
    assert!(
        copy.contains("attachment; filename=\"historico-de-leitura.csv\""),
        "{copy}"
    );
    let body = copy.split_once("\r\n\r\n").unwrap().1;
    assert!(
        body.starts_with("\u{feff}Title,Author,Lent on,Returned on\r\n"),
        "{body}"
    );
    assert_eq!(body.matches("Dom Casmurro").count(), 25, "{body}");
    assert!(body.contains(",2026-11-02,2026-11-19\r\n"), "{body}");

    // Item 73: without the box nothing is forgotten; with it the loans lose Ana.
    let page = request(address, "GET", "/conta/privacidade", &patron, "");
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let forget = |body: String| {
        request(
            address,
            "POST",
            "/conta/privacidade/esquecer",
            &headers,
            &body,
        )
    };
    // What the staff read of Ana, before and after she forgets.
    let staff = sign_in(address, "cir");
    let as_staff = |path: String| request(address, "GET", &path, &staff, "");
    let staff_history = format!("/equipe/leitores/{ana}/historico");
    let trail = as_staff(staff_history.clone());
    assert!(
        trail.contains("Lent 0001") && trail.contains("Returned 0001"),
        "{trail}"
    );
    let unticked = forget(format!("csrf={}&parte=emprestimos", csrf(&page)));
    assert_status(&unticked, 422);
    assert!(unticked.contains("Tick the box"), "{unticked}");
    assert!(history(address, &patron, "").contains("25 returned loans"));
    let done = forget(format!("csrf={}&parte=emprestimos&confirmo=1", csrf(&page)));
    assert_status(&done, 200);
    assert!(
        done.contains("25 returned loans and 0 ended holds no longer carry your name."),
        "{done}"
    );
    assert!(
        history(address, &patron, "").contains("No returned loan is kept"),
        "the history is empty"
    );
    assert_status(&forget("csrf=forged&parte=tudo&confirmo=1".to_owned()), 403);

    // The staff's log forgets with her (lgpd.md, items 35 to 37): no line of her History
    // names the Item, and the fine stays on her account.
    let trail = as_staff(staff_history);
    assert_status(&trail, 200);
    assert!(
        trail.contains("Reading history forgotten by the patron")
            && !trail.contains("Lent 0001")
            && !trail.contains("Returned 0001"),
        "{trail}"
    );
    let record = as_staff(format!("/equipe/leitores/{ana}"));
    assert!(record.contains("Overdue fine · 0001"), "{record}");

    // Item 74: logged without a staff actor, and the rows stay without anyone.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let (actor, logged): (Option<i64>, String) = db
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'patrons.forget_own_history'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actor, None);
    assert!(!logged.contains("Casmurro"), "{logged}");
    let kept: i64 = db
        .query_row(
            "SELECT count(*) FROM returned_loans WHERE patron_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, 25);
}

/// Two ended holds of the record Ana borrowed, as the end of a hold writes them under
/// consent: one cancelled with a reason, one picked up.
fn ended_holds(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for (placed, outcome, reason) in [
        ("2026-11-20", "CANCELLED", Some("Comprou o livro")),
        ("2026-10-10", "FILLED", None),
    ] {
        db.execute(
            "INSERT INTO ended_holds (patron_id, instance_id, pickup_id, placed_on, ended_at,
                                      outcome, cancellation_reason)
             SELECT t.patron_id, i.instance_id, t.branch_id, ?1,
                    ?1 || 'T18:00:00-03:00[America/Sao_Paulo]', ?2, ?3
             FROM returned_loans t JOIN items i ON i.id = t.item_id ORDER BY t.id LIMIT 1",
            rusqlite::params![placed, outcome, reason],
        )
        .unwrap();
    }
}

#[test]
fn a_patron_who_consented_sees_their_ended_holds() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    consents(data.path(), ana);
    late_return(data.path(), ana);
    ended_holds(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let ended = |patron: &str| request(address, "GET", "/conta/reservas/historico", patron, "");
    let anonymous = ended("");
    assert_status(&anonymous, 303);
    assert!(anonymous.contains("location: /conta/entrar"), "{anonymous}");

    // Items 75 and 76: linked from the account, the latest placed first, never stored.
    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(
        account.contains(r#"href="/conta/reservas/historico">See my ended holds</a>"#),
        "{account}"
    );
    let page = ended(&patron);
    assert_status(&page, 200);
    assert!(no_store(&page), "{page}");
    assert!(page.contains("2 ended holds · Page 1 of 1"), "{page}");
    let first = page.split("class=\"history-title\"").nth(1).unwrap();
    assert!(
        first.contains(">Dom Casmurro</a>")
            && first.contains("Placed on 2026-11-20 for ")
            && first.contains("ended on 2026-11-20 · Cancelled: Comprou o livro"),
        "{first}"
    );
    let second = page.split("class=\"history-title\"").nth(2).unwrap();
    assert!(second.contains("· Picked up"), "{second}");

    // Item 75: consent withdrawn, the page is gone and the account no longer links it.
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let withdrawn = request(
        address,
        "POST",
        "/conta/historico",
        &headers,
        &format!("csrf={}", csrf(&account)),
    );
    assert_status(&withdrawn, 303);
    let gone = ended(&patron);
    assert_status(&gone, 404);
    assert!(no_store(&gone) && !gone.contains("Dom Casmurro"), "{gone}");
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(!account.contains("ended-holds-open"), "{account}");
}

#[test]
fn a_patron_who_never_consented_has_no_history_page() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    // Lent and returned without consent: the check-in keeps no patron.
    late_return(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = history(address, &patron, "");
    assert_status(&page, 404);
    assert!(no_store(&page), "{page}");
    assert!(!page.contains("Dom Casmurro"));
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(!account.contains("history-open"), "{account}");
    // Agreeing now starts an empty history: what was returned before stays without her.
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let kept = request(
        address,
        "POST",
        "/conta/historico",
        &headers,
        &format!("csrf={}&keep=1", csrf(&account)),
    );
    assert_status(&kept, 303);
    let empty = history(address, &patron, "");
    assert_status(&empty, 200);
    assert!(
        empty.contains("No returned loan is kept in your reading history yet.")
            && !empty.contains("Dom Casmurro"),
        "{empty}"
    );
}

/// Whoever keeps no reading history has none in the staff's log either: the server's daily
/// run takes the ended loan off it, with no period set in `[privacy]` (lgpd.md, item 37).
#[test]
fn the_daily_run_takes_ended_loans_off_the_staff_history_without_any_setting() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    let naming = || -> i64 {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT count(*) FROM audit_log
                 WHERE json_extract(command, '$.Circulation.Checkout.patron') = ?1",
                [ana],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(naming(), 1);
    let (_server, address) = start(data.path());
    let deadline = Instant::now() + Duration::from_mins(1);
    while naming() > 0 {
        assert!(Instant::now() < deadline, "the daily run did not come");
        std::thread::sleep(Duration::from_millis(50));
    }
    let staff = sign_in(address, "cir");
    let trail = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}/historico"),
        &staff,
        "",
    );
    assert_status(&trail, 200);
    assert!(
        trail.contains("Enrolled")
            && !trail.contains("Lent 0001")
            && !trail.contains("Returned 0001"),
        "{trail}"
    );
}
