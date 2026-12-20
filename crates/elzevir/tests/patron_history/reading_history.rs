// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own reading history on the OPAC account
//! (docs/specs/opac/patron-account.md, items 54 to 58; evolution roadmap item W1-13):
//! with consent the list shows, a page at a time and never stored; without consent the
//! address answers as one the OPAC does not have; with consent withdrawn the list is gone.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::WriteCommand;
use elzevir_app::patrons::{PatronCommand, ReadingHistory};
use elzevir_domain::patron::PatronId;

use super::super::{
    assert_status, csrf, late_return, library, open, patron_sign_in, request, start_with_password,
    stock, submit,
};

/// Ana agrees to keep her reading history, before the server starts.
fn consents(data: &Path, ana: i64) {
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
fn more_returns(data: &Path) {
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

fn no_store(response: &str) -> bool {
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
