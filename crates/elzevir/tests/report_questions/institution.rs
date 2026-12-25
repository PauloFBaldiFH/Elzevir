// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of the institution, at their screens (docs/specs/operations/reports.md,
//! "Reports of the institution").

use std::net::SocketAddr;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::{STUDIO, by_barcodes, keep, run, stacks};

const LIST: &str = "/equipe/relatorios/instituicao";

pub(super) struct Who {
    pub(super) addr: SocketAddr,
    pub(super) cookie: String,
}

impl Who {
    pub(super) fn new(addr: SocketAddr, login: &str) -> Self {
        let cookie = sign_in(addr, login);
        Self { addr, cookie }
    }

    pub(super) fn get(&self, path: &str) -> String {
        request(self.addr, "GET", path, &self.cookie, "")
    }

    /// Sends a form with the token of the session.
    pub(super) fn post(&self, path: &str, fields: &str) -> String {
        self.post_from(STUDIO, path, fields)
    }

    /// Sends a form with the token of a page the account may open.
    pub(super) fn post_from(&self, page: &str, path: &str, fields: &str) -> String {
        let token = csrf(&self.get(page)).to_owned();
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.cookie
        );
        let body = format!("csrf={token}&{fields}");
        request(self.addr, "POST", path, &headers, &body)
    }

    pub(super) fn keep(&self, name: &str) {
        let answer = keep(self.addr, &self.cookie, name, &by_barcodes());
        assert_status(&answer, 303);
    }

    /// Gives one's own report to the institution.
    pub(super) fn give(&self, id: i64, name: &str, place: &str) -> String {
        let path = format!("{STUDIO}/{id}/instituicao");
        self.post(&path, &format!("revision=1&name={name}&{place}"))
    }
}

pub(super) fn refuses(page: &str, words: &str) {
    assert_status(page, 422);
    assert!(page.contains("codes-refused"), "{page}");
    assert!(page.contains(words), "{page}");
}

#[test]
fn a_report_given_to_the_institution_is_opened_changed_and_deleted_by_everyone() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let other = Who::new(addr, "other");
    assert!(
        sender
            .get(LIST)
            .contains("The institution has no report yet")
    );

    sender.keep("Shelf count");
    let history = sender.get(&format!("{STUDIO}/1/historico"));
    assert!(history.contains(&format!(r#"href="{STUDIO}/1/instituicao""#)));
    assert_status(&other.get(&format!("{STUDIO}/1/instituicao")), 404);
    assert_status(&other.get(&format!("{STUDIO}/1/rodar")), 404);
    let offer = sender.get(&format!("{STUDIO}/1/instituicao"));
    assert!(offer.contains(r#"value="Shelf count""#), "{offer}");

    // What was typed is still there after a refusal.
    let wrong = sender.give(1, "Counts", "grupo=&subgrupo=Weekly");
    refuses(&wrong, "a subgroup needs a group");
    assert!(wrong.contains(r#"value="Counts""#) && wrong.contains(r#"value="Weekly""#));
    assert!(wrong.contains(r#"data-unsaved="true""#), "{wrong}");
    refuses(&sender.give(1, "", "grupo=&subgrupo="), "Write a title");

    let given = sender.give(1, "Shelf+count", "grupo=Stacks&subgrupo=Weekly");
    assert_status(&given, 303);
    assert!(given.contains(&format!("location: {LIST}/1")), "{given}");
    assert_status(&sender.get(&format!("{STUDIO}/1/instituicao")), 404);

    let list = other.get(LIST);
    assert!(list.contains("Stacks › Weekly"), "{list}");
    assert!(list.contains(&format!(r#"href="{STUDIO}/1/rodar">Shelf count"#)));
    let ran = run(
        addr,
        &other.cookie,
        &format!("{STUDIO}/1/rodar"),
        "q.codes=C0001&q.branch=71&q.since=2026-02-01&q.price=0",
    );
    assert_status(&ran, 200);
    assert!(ran.contains("C0001"), "{ran}");

    // The mark is of each account.
    let marked = other.post(LIST, "report_id=1&favorite=true&volta=%2Fequipe%2Fsair");
    assert!(
        marked.contains(&format!("location: {LIST}#relatorio-1")),
        "{marked}"
    );
    assert!(
        other
            .get(&format!("{LIST}?q=&grupo=&favoritos=true"))
            .contains("Shelf count")
    );
    assert!(
        !sender
            .get(&format!("{LIST}?favoritos=true"))
            .contains("Shelf count")
    );

    let moved = other.post(&format!("{LIST}/1"), "acao=guardar&grupo=Stacks&subgrupo=");
    assert_status(&moved, 303);
    let page = sender.get(&format!("{LIST}/1"));
    assert!(page.contains("Revision 1, saved by sender at"), "{page}");
    let trail = sender.get(&format!("{STUDIO}/1/alteracoes"));
    assert_status(&trail, 200);
    assert!(
        trail.contains("sender") && trail.contains("other"),
        "{trail}"
    );

    let gone = other.post(
        &format!("{LIST}/1"),
        "acao=apagar&revision=1&name=Shelf+count",
    );
    assert_status(&gone, 303);
    assert_status(&sender.get(&format!("{LIST}/1")), 404);
    assert!(!sender.get(LIST).contains("Shelf count"));
    let trail = sender.get(&format!("{STUDIO}/1/alteracoes"));
    assert!(trail.contains("Shelf count"), "{trail}");
}

#[test]
fn the_groups_of_the_reports_are_renamed_joined_and_deleted() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    for (id, name, shelf) in [
        (1, "One", "grupo=Stacks&subgrupo="),
        (2, "Two", "grupo=Shelves&subgrupo=Weekly"),
        (3, "Three", "grupo=&subgrupo="),
    ] {
        sender.keep(name);
        assert_status(&sender.give(id, name, shelf), 303);
    }
    let page = sender.get(&format!("{LIST}/grupos"));
    assert!(page.contains("Stacks") && page.contains("Weekly"), "{page}");
    let id = |name: &str| -> i64 {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        let sql = "SELECT id FROM report_groups WHERE name = ?1";
        db.query_row(sql, [name], |row| row.get(0)).unwrap()
    };
    let (stacks, shelves) = (id("Stacks"), id("Shelves"));
    let groups = format!("{LIST}/grupos");

    let wrong = sender.post(&groups, &format!("acao=guardar&group={stacks}&name="));
    refuses(&wrong, "up to 60 characters");
    let list = sender.get(&format!("{LIST}?grupo={shelves}"));
    assert!(list.contains(">Two") && !list.contains(">One") && !list.contains(">Three"));

    let joined = sender.post(
        &groups,
        &format!("acao=guardar&group={shelves}&name=stacks"),
    );
    assert_status(&joined, 303);
    let list = sender.get(&format!("{LIST}?grupo={stacks}"));
    assert!(list.contains(">One") && list.contains(">Two") && !list.contains(">Three"));
    // A group that is no more shows the whole list, not an error.
    assert_status(&sender.get(&format!("{LIST}?grupo={shelves}")), 303);

    let deleted = sender.post(&groups, &format!("acao=apagar&group={stacks}"));
    assert_status(&deleted, 303);
    let list = sender.get(LIST);
    assert!(list.contains(">One") && list.contains(">Two"), "{list}");
    assert!(sender.get(&groups).contains("There is no group yet"));
}

#[test]
fn a_change_made_over_a_newer_revision_is_refused_with_who_saved_it() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let other = Who::new(addr, "other");
    sender.keep("One");
    sender.keep("Two");
    assert_status(&sender.give(1, "One", "grupo=&subgrupo="), 303);
    refuses(
        &sender.give(2, "One", "grupo=&subgrupo="),
        "another report has this title",
    );

    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO report_revisions (report_id, revision, mode, body, saved_by)
         SELECT report_id, 2, mode, body, saved_by FROM report_revisions WHERE report_id = 1;
         UPDATE report_definitions SET revision = 2 WHERE id = 1;",
    )
    .unwrap();
    let late = other.post(&format!("{LIST}/1"), "acao=apagar&revision=1&name=One");
    refuses(&late, "sender saved a newer revision");
    assert_status(&other.get(&format!("{LIST}/1")), 200);
}

#[test]
fn the_list_has_pages_and_a_sort_order_in_its_address() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO report_groups (id, parent, name) VALUES (1, NULL, 'Last shelf');
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60)
         INSERT INTO report_definitions (id, owner, revision, name, group_id)
         SELECT i, NULL, 1, printf('Report %02d', i), iif(i = 1, 1, NULL) FROM n;
         INSERT INTO report_revisions (report_id, revision, mode, body, saved_at)
         SELECT id, 1, 'blocks', '{}', printf('2026-01-01 10:%02d:00', id - 1)
         FROM report_definitions;",
    )
    .unwrap();
    // The first row, and how many there are.
    let seen = |query: &str| {
        let page = sender.get(&format!("{LIST}?{query}"));
        assert_status(&page, 200);
        let first = page.split_once(r#"<tr id="relatorio-"#).unwrap().1;
        let first = first.split_once('"').unwrap().0.to_owned();
        (first, page.matches(r#"<tr id="relatorio-"#).count(), page)
    };
    let (first, rows, page) = seen("");
    assert_eq!((first.as_str(), rows), ("2", 50));
    assert!(
        page.contains("60 reports") && page.contains("ordem=grupo&#38;pagina=2"),
        "{page}"
    );
    let (first, rows, _) = seen("pagina=2");
    assert_eq!((first.as_str(), rows), ("52", 10));
    assert_eq!(seen("ordem=titulo").0, "1");
    let (first, _, page) = seen("ordem=recentes");
    assert_eq!(first, "60");
    assert!(page.contains("ordem=recentes&#38;pagina=2"), "{page}");
    // A page past the end is the last one.
    assert_eq!(seen("ordem=recentes&pagina=9").1, 10);
}

#[test]
fn the_reports_of_the_institution_need_the_studio_and_the_token_of_the_session() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("One");
    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        sender.cookie
    );
    for (path, fields) in [
        (LIST.to_owned(), "report_id=1&favorite=true"),
        (format!("{LIST}/1"), "acao=apagar"),
        (format!("{LIST}/grupos"), "acao=apagar&group=1"),
        (
            format!("{STUDIO}/1/instituicao"),
            "revision=1&name=One&grupo=&subgrupo=",
        ),
    ] {
        let body = format!("csrf=wrong&{fields}");
        assert_status(&request(addr, "POST", &path, &headers, &body), 403);
        assert_status(&request(addr, "GET", &path, "", ""), 303);
    }
}

/// Leaves an account with the permission to run in place of the Studio.
pub(super) fn only_runs(db: &rusqlite::Connection, login: &str, also: &[&str]) {
    db.execute(
        "DELETE FROM staff_permissions WHERE permission LIKE 'report%'
         AND staff_id = (SELECT id FROM staff_accounts WHERE login = ?1)",
        [login],
    )
    .unwrap();
    for permission in ["run_reports"].iter().chain(also) {
        db.execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
            [login, permission],
        )
        .unwrap();
    }
}

#[test]
fn an_account_that_only_runs_reports_runs_those_of_the_institution_and_writes_none() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    only_runs(&db, "other", &["report_export"]);
    only_runs(&db, "recipient", &[]);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("Mine");
    sender.keep("Shelf count");
    assert_status(
        &sender.give(2, "Shelf+count", "grupo=Stacks&subgrupo="),
        303,
    );
    // One in SQL, as an account with that permission would give.
    db.execute_batch(
        "INSERT INTO report_definitions (id, owner, revision, name) VALUES (9, NULL, 1, 'By query');
         INSERT INTO report_revisions (report_id, revision, mode, body)
         VALUES (9, 1, 'sql', 'SELECT item_id FROM inventory_v1');",
    )
    .unwrap();
    let send = |who: &Who, path: &str, fields: &str| {
        let token = csrf(&who.get(LIST)).to_owned();
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            who.cookie
        );
        let body = format!("csrf={token}&{fields}");
        request(addr, "POST", path, &headers, &body)
    };

    let runner = Who::new(addr, "other");
    assert!(
        runner
            .get("/equipe/relatorios")
            .contains(&format!(r#"href="{LIST}""#))
    );
    let list = runner.get(LIST);
    assert_status(&list, 200);
    assert!(
        list.contains("Shelf count") && !list.contains("By query"),
        "{list}"
    );
    assert!(!list.contains(&format!(r#"href="{STUDIO}""#)), "{list}");
    assert!(!list.contains(&format!(r#"href="{LIST}/2""#)), "{list}");

    let path = format!("{STUDIO}/2/rodar");
    let answers = "q.codes=C0001&q.branch=71&q.since=2026-02-01&q.price=0";
    let ran = run(addr, &runner.cookie, &path, answers);
    assert_status(&ran, 200);
    assert!(ran.contains("C0001") && ran.contains("format"), "{ran}");
    assert!(!ran.contains("/historico"), "{ran}");
    let file = run(
        addr,
        &runner.cookie,
        &path,
        &format!("{answers}&format=csv"),
    );
    assert_status(&file, 200);
    let marked = send(&runner, LIST, "report_id=2&favorite=true");
    assert_status(&marked, 303);

    // Without the permission to export, the page and no file.
    let reader = Who::new(addr, "recipient");
    assert_status(&run(addr, &reader.cookie, &path, answers), 200);
    let file = run(
        addr,
        &reader.cookie,
        &path,
        &format!("{answers}&format=csv"),
    );
    assert!(!file.starts_with("HTTP/1.1 200"), "{file}");

    // Another person's, one that only the editor opens, and every page that writes.
    for (path, status) in [
        (format!("{STUDIO}/1/rodar"), 404),
        (format!("{STUDIO}/9/rodar"), 404),
        (STUDIO.to_owned(), 403),
        (format!("{STUDIO}?id=2"), 403),
        (format!("{STUDIO}/2/historico"), 403),
        (format!("{STUDIO}/2/alteracoes"), 403),
        (format!("{STUDIO}/modelos"), 403),
        (format!("{LIST}/2"), 403),
        (format!("{LIST}/grupos"), 403),
    ] {
        assert_status(&runner.get(&path), status);
    }
    let headers = format!("{}Accept: text/html\r\n", runner.cookie);
    let refusal = request(addr, "GET", STUDIO, &headers, "");
    assert!(refusal.contains("Report studio"), "{refusal}");
    for fields in [
        "acao=apagar&revision=1&name=Shelf+count",
        "acao=guardar&grupo=X",
    ] {
        assert_status(&send(&runner, &format!("{LIST}/2"), fields), 403);
    }
    assert_status(&send(&runner, LIST, "report_id=1&favorite=true"), 404);
    // Nor the blocks of a report that nobody saved, as those of the rows behind a number.
    let definition = "definition=%7B%22version%22%3A2%7D";
    for unsaved in ["montar/rodar", "lista"] {
        let path = format!("{STUDIO}/{unsaved}");
        assert_status(&send(&runner, &path, definition), 403);
        assert_status(
            &send(&runner, &path, &format!("{definition}&cell=0.1")),
            403,
        );
    }
}

#[test]
fn a_report_with_patrons_asks_whoever_runs_it_for_the_permission() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    only_runs(&db, "other", &[]);
    only_runs(&db, "recipient", &["see_patrons"]);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let names = serde_json::json!({
        "version": 2, "entity": "patron",
        "show": {"rows": {"columns": [{"field": "name"}]}}
    });
    assert_status(&keep(addr, &sender.cookie, "Names", &names), 303);
    assert_status(&sender.give(1, "Names", "grupo=&subgrupo="), 303);
    let path = format!("{STUDIO}/1/rodar");
    let noted = || -> i64 {
        let sql = "SELECT count(*) FROM audit_log WHERE kind = 'reports.run'";
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    };
    let refused = run(addr, &sign_in(addr, "other"), &path, "");
    assert!(!refused.starts_with("HTTP/1.1 200"), "{refused}");
    assert_eq!(noted(), 0);
    assert_status(&run(addr, &sign_in(addr, "recipient"), &path, ""), 200);
    assert_eq!(noted(), 1);
}
