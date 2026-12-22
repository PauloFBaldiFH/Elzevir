// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans overdue at the active branch (docs/specs/circulation/overdue-list.md): the
//! home's number, the hub's and the list's total are the same, and no patron is named.

use std::net::SocketAddr;

use super::{assert_status, csrf, library, request, sign_in, start, stock};

const LIST: &str = "/equipe/circulacao/atrasados";

/// Lends 51 Items at branch 1 and three at branch 2, due on 2026-03-09, with one lost Item
/// and one loan due years from now at branch 1, which are not overdue work.
fn seed(data: &std::path::Path, patron: i64) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<56)
         INSERT INTO items(id,barcode,instance_id,home_branch,holding_branch,policy_id,lost)
         SELECT n, CASE WHEN n<>7 THEN 'B'||n END, instance_id, home_branch, holding_branch,
                policy_id, n=55
         FROM seq, items WHERE id=1;",
    )
    .unwrap();
    db.execute(
        "INSERT INTO loans(id,item_id,patron_id,branch_id,issued_at,due,on_site)
         SELECT id, id, ?1, CASE WHEN id BETWEEN 52 AND 54 THEN 2 ELSE 1 END,
                '2026-03-02T10:00:00-03:00[America/Sao_Paulo]',
                CASE WHEN id=56 THEN '2126-03-09T23:59:00-03:00[America/Sao_Paulo]'
                     WHEN id=9 THEN '2026-03-05T14:30:00-03:00[America/Sao_Paulo]'
                     ELSE '2026-03-09T23:59:00-03:00[America/Sao_Paulo]' END, 0
         FROM items",
        [patron],
    )
    .unwrap();
}

fn main_of(page: &str) -> &str {
    page.split_once("<main").unwrap().1
}

/// Moves the session to a branch, as the header's menu does.
fn work_at(address: SocketAddr, session: &str, branch: i64) {
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", session, "");
    let moved = request(
        address,
        "POST",
        "/equipe/unidade",
        &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&unidade={branch}&volta=/equipe", csrf(&desk)),
    );
    assert_status(&moved, 303);
}

#[test]
fn the_overdue_count_opens_the_list_it_counted() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    stock(data.path());
    seed(data.path(), patron);
    let (server, address): (_, SocketAddr) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &cir, "");
    for (branch, name, total) in [(1, "Biblioteca Central", 51), (2, "Anexo", 3)] {
        work_at(address, &cir, branch);
        let entry = format!("href=\"{LIST}\">{total} loans overdue</a>");
        let home = get("/equipe");
        assert!(home.contains(&entry), "{name}: {home}");
        let hub = get("/equipe/modulo/circulacao");
        assert!(hub.contains(&entry), "{name}: {hub}");
        let list = get(LIST);
        assert_status(&list, 200);
        let main = main_of(&list);
        assert!(main.contains(&format!("Loans made at {name} ")), "{main}");
        assert!(
            main.contains(&format!("Loans 1 to {} of {total}.", total.min(50))),
            "{main}"
        );
        assert_eq!(main.matches("<td>Dom Casmurro</td>").count(), total.min(50));
        // The Item, and never who has it (item 4).
        for patron in ["Silva", "000123", "ana@example.org", "/equipe/leitores/"] {
            assert!(!main.contains(patron), "{patron}: {main}");
        }
    }
    drop(server);
}

#[test]
fn the_list_has_an_order_pages_and_a_refusal() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    stock(data.path());
    seed(data.path(), patron);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &cir, "");
    work_at(address, &cir, 1);
    let first = get(LIST);
    let main = main_of(&first);
    // The first due is first, with its time, because it was not due at the day's end.
    let row = main.split_once("<tbody>").unwrap().1;
    assert!(
        row.trim_start()
            .starts_with("<tr><td>2026-03-05 14:30</td>"),
        "{row}"
    );
    assert!(main.contains("<td>2026-03-09</td>"), "{main}");
    assert!(main.contains("No barcode"), "{main}");
    assert!(!main.contains("B55") && !main.contains("B56"), "{main}");
    assert!(main.contains(&format!("href=\"{LIST}?pagina=2\" rel=\"next\"")));
    assert!(main.contains(&format!("href=\"{LIST}?ordem=titulo\"")));
    let second = get(&format!("{LIST}?pagina=2"));
    assert!(
        main_of(&second).contains("Loans 51 to 51 of 51."),
        "{second}"
    );
    let past = get(&format!("{LIST}?ordem=titulo&pagina=9"));
    assert_status(&past, 303);
    assert!(
        past.contains(&format!("location: {LIST}?ordem=titulo&pagina=2")),
        "{past}"
    );
    // A cataloguer does not operate the desk; nobody else gets in without signing in.
    assert_status(
        &request(address, "GET", LIST, &sign_in(address, "cat"), ""),
        403,
    );
    assert_status(&request(address, "GET", LIST, "", ""), 303);
    drop(server);
}
