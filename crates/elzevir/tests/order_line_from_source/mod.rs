// SPDX-License-Identifier: GPL-3.0-or-later
//! A new line whose record comes from a draft source, against a local stand-in SRU server
//! (docs/specs/acquisitions/orders.md, items 12a and 13a; evolution roadmap item W3-22).

use std::io::{BufRead, BufReader};
use std::net::TcpListener;

use super::*;

/// Two fictional records; the first has ISBN 9780000000002.
const ANSWER: &str = include_str!("../../../elzevir-sources/tests/data/sru-1.2-two-records.xml");
const ISBN: &str = "9780000000002";

/// A stand-in that answers every request with [`ANSWER`]: its address.
fn sru() -> String {
    sru_with(ANSWER.to_owned())
}

/// A stand-in that answers every request with `answer`: its address.
fn sru_with(answer: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/sru", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && !line.trim_end().is_empty() {
                line.clear();
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
        }
    });
    url
}

/// The library of the other tests with two sources: one that answers and one that does not,
/// with time for Windows, which takes two seconds to say that a port is closed.
fn with_sources(data: &Path) -> BasketId {
    with_answers_of(data, &sru())
}

/// The same, with the address of the source that answers.
fn with_answers_of(data: &Path, url: &str) -> BasketId {
    let (basket, _) = library(data);
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_url = format!("http://{}/sru", closed.local_addr().unwrap());
    drop(closed);
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[[draft_sources]]\nname = \"Local\"\nkind = \"sru\"\nurl = \"{url}\"\nown_network = true\n\
             [draft_sources.fields]\nisbn = \"bath.isbn\"\n\
             [[draft_sources]]\nname = \"Fechada\"\nkind = \"sru\"\nurl = \"{closed_url}\"\nown_network = true\n\
             timeout_seconds = 20\n"
        ),
    )
    .unwrap();
    basket
}

/// The key of the first draft that `page` offers.
fn draft_key(page: &str) -> String {
    let (_, rest) = page.split_once("rascunho=").unwrap();
    rest.split_once('"').unwrap().0.to_owned()
}

fn one<T: rusqlite::types::FromSql>(data: &Path, sql: &str) -> T {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

/// The fields every line of these tests sends, with `more`.
fn line<'a>(token: &'a str, more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut fields = vec![
        ("csrf", token),
        ("fund", "1"),
        ("currency", "BRL"),
        ("quantity", "2"),
        ("list_price", "40"),
    ];
    fields.extend_from_slice(more);
    fields
}

#[test]
fn an_isbn_the_catalog_does_not_have_is_ordered_as_a_source_describes_it() {
    let data = tempfile::tempdir().unwrap();
    let basket = with_sources(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);

    // An ISBN is asked of each source by the page itself; words wait for a click.
    let pick = get(address, &buyer, &format!("{new_line}?busca={ISBN}"));
    assert_status(&pick, 200);
    assert_eq!(pick.matches("hx-trigger=\"load\"").count(), 2, "{pick}");
    let words = get(address, &buyer, &format!("{new_line}?busca=atlas"));
    assert!(!words.contains("hx-trigger=\"load\""), "{words}");
    assert!(
        words.contains(&format!("href=\"{new_line}?busca=atlas&#38;fonte=1\"")),
        "{words}"
    );
    let silent = get(address, &buyer, &format!("{new_line}?busca={ISBN}&fonte=2"));
    assert!(
        silent.contains("No response: nothing answers on the server’s port."),
        "{silent}"
    );
    let found = get(address, &buyer, &format!("{new_line}?busca={ISBN}&fonte=1"));
    assert!(found.contains("O rio das águas claras"), "{found}");
    assert!(found.contains("fonte=1&#38;pagina=2"), "{found}");
    let key = draft_key(&found);

    // The form shows the description and asks only for the line.
    let form = get(address, &buyer, &format!("{new_line}?rascunho={key}"));
    assert_status(&form, 200);
    assert!(form.contains("Record described by Local"), "{form}");
    assert!(form.contains("Lemos, Teodora"), "{form}");
    assert!(!form.contains("name=\"title\""), "{form}");
    let token = csrf(&form);

    // A refused line stores no record, and the description stays on the form.
    let before: i64 = one(data.path(), "SELECT count(*) FROM instances");
    let draft = [("rascunho", key.as_str()), ("title", "Forged")];
    let mut refused = line(&token, &draft);
    refused[1] = ("fund", "3");
    let refused = post(address, &buyer, &new_line, &refused);
    assert_status(&refused, 422);
    assert!(refused.contains("Record described by Local"), "{refused}");
    assert_eq!(
        one::<i64>(data.path(), "SELECT count(*) FROM instances"),
        before
    );

    // The record is the source's: its title, its origin and its MARC, not the browser's.
    let saved = post(address, &buyer, &new_line, &line(&token, &draft));
    assert_status(&saved, 303);
    let id: i64 = one(data.path(), "SELECT max(id) FROM instances");
    for (sql, expected) in [
        (
            "SELECT title FROM instances WHERE id = ?",
            "O rio das águas claras",
        ),
        (
            "SELECT origin FROM instance_origins WHERE instance_id = ?",
            "sru:Local",
        ),
    ] {
        let value: String = one(data.path(), &sql.replace('?', &id.to_string()));
        assert!(value.starts_with(expected), "{sql}: {value}");
    }
    let kept: i64 = one(data.path(), "SELECT count(*) FROM source_records");
    assert_eq!(kept, 1, "the record as received");

    // The same ISBN is now that record at once, with what the library has of it.
    let again = get(address, &buyer, &format!("{new_line}?busca={ISBN}"));
    assert_status(&again, 303);
    assert_eq!(location(&again), format!("{new_line}?registro={id}"));
    let form = get(address, &buyer, &location(&again));
    assert!(form.contains("Copies already on order"), "{form}");
    assert!(form.contains("2 (Livraria Fictícia)"), "{form}");

    // The draft again is a probable duplicate, as with the capture.
    let repeated = post(address, &buyer, &new_line, &line(&token, &draft));
    assert_status(&repeated, 200);
    assert!(
        repeated.contains(&format!("href=\"{new_line}?registro={id}\"")),
        "{repeated}"
    );

    // A draft that is no longer kept says so and leaves the record to be typed.
    let gone = post(
        address,
        &buyer,
        &new_line,
        &line(&token, &[("rascunho", "gone")]),
    );
    assert_status(&gone, 422);
    assert!(gone.contains("The draft expired"), "{gone}");
    assert!(gone.contains("name=\"title\""), "{gone}");
}

#[test]
fn a_suggestion_without_a_record_takes_a_source_s_description() {
    let data = tempfile::tempdir().unwrap();
    let basket = with_sources(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO suggestions (id, title, isbn, quantity, status, suggested_on)
             VALUES (6, 'O rio', ?1, 2, 'accepted', '2027-03-02')",
            [ISBN],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);

    let typed = get(address, &buyer, &format!("{new_line}?sugestao=6"));
    let search = format!("{new_line}?sugestao=6&busca={ISBN}");
    assert!(typed.contains(&search.replace('&', "&#38;")), "{typed}");
    let found = get(address, &buyer, &format!("{search}&fonte=1"));
    assert!(
        found.contains(&format!("{new_line}?sugestao=6&#38;rascunho=")),
        "{found}"
    );
    let key = draft_key(&found);
    let form = get(
        address,
        &buyer,
        &format!("{new_line}?sugestao=6&rascunho={key}"),
    );
    assert!(form.contains("Record described by Local"), "{form}");
    assert!(form.contains("name=\"quantity\" value=\"2\""), "{form}");
    let token = csrf(&form);
    let fields = [("rascunho", key.as_str()), ("suggestion", "6")];
    let saved = post(address, &buyer, &new_line, &line(&token, &fields));
    assert_status(&saved, 303);
    let ordered: i64 = one(
        data.path(),
        "SELECT count(*) FROM suggestions WHERE id = 6 AND status = 'ordered'
         AND instance_id = (SELECT max(id) FROM instances)",
    );
    assert_eq!(ordered, 1);
}

/// docs/specs/catalog/copy-cataloging.md, item 4f.
#[test]
fn the_search_of_a_line_asks_the_servers_this_operator_chose() {
    let data = tempfile::tempdir().unwrap();
    let basket = with_sources(data.path());
    let search = format!(
        "/equipe/aquisicao/cestas/{}/linhas/nova?busca=atlas",
        basket.0
    );
    // The first start brings the servers of the file into the library's list, all asked.
    let (server, address) = start(data.path());
    let whole = get(address, &sign_in(address, "compras"), &search);
    assert!(whole.contains("Search Local"), "{whole}");
    drop(server);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO source_server_marks (staff_id, server_id, asked)
             SELECT staff_accounts.id, source_servers.id, 0 FROM staff_accounts, source_servers
             WHERE login = 'compras' AND source_servers.name = 'Local'",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let chose = get(address, &sign_in(address, "compras"), &search);
    assert!(!chose.contains("Search Local"), "{chose}");
    assert!(chose.contains("Search Fechada"), "{chose}");
    let silent = get(
        address,
        &sign_in(address, "compras"),
        &format!("{search}&fonte=2"),
    );
    assert!(
        silent.contains("No response: nothing answers on the server’s port."),
        "{silent}"
    );
}

/// docs/specs/catalog/copy-cataloging.md, item 16.
#[test]
fn a_repeated_search_shows_the_kept_answer_and_can_ask_again() {
    let data = tempfile::tempdir().unwrap();
    // Every record it has fits the page: a page that did not come whole is not kept.
    let url = sru_with(ANSWER.replace(">37<", ">3<"));
    let basket = with_answers_of(data.path(), &url);
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let search = format!("{new_line}?busca={ISBN}&fonte=1");

    let sent = get(address, &buyer, &search);
    assert!(sent.contains("O rio das águas claras"), "{sent}");
    assert!(!sent.contains("Kept answer"), "{sent}");
    let kept = get(address, &buyer, &search);
    assert!(kept.contains("O rio das águas claras"), "{kept}");
    assert!(
        kept.contains("Kept answer: the server sent it on"),
        "{kept}"
    );
    let again = format!("{search}&denovo=1");
    let link = format!("href=\"{}\"", again.replace('&', "&#38;"));
    assert!(kept.contains(&link), "{kept}");
    let anew = get(address, &buyer, &again);
    assert!(anew.contains("O rio das águas claras"), "{anew}");
    assert!(!anew.contains("Kept answer"), "{anew}");
}
