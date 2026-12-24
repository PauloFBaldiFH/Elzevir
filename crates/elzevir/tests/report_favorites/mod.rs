// SPDX-License-Identifier: GPL-3.0-or-later
//! A favorite follows its private definition independently of revisions.

use super::{
    Permission, StaffCommand, WriteCommand, assert_status, csrf, hash_password, library, open,
    request, sign_in, start, submit,
};

/// A report of the catalog, saved as the page of its blocks saves it. The arguments are the
/// name and, for the next revision of a report, its number and the revision it had.
pub(super) fn keep(addr: std::net::SocketAddr, who: &str, token: &str, args: &str) -> String {
    const ITEMS: &str = r#"{"version":2,"entity":"item","show":{"rows":{"columns":[{"field":"id"},{"field":"instance.id"}]}}}"#;
    let id = args.split('&').find_map(|part| part.strip_prefix("id="));
    let (place, first) = match id {
        Some(id) => (format!("{id}/montar"), ""),
        None => ("montar".to_owned(), "&revision=0"),
    };
    request(
        addr,
        "POST",
        &format!("/equipe/relatorios/estudio/{place}"),
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&definition={ITEMS}{first}&{args}"),
    )
}

#[test]
fn only_the_owner_can_mark_a_visible_report_without_creating_a_revision() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    for login in ["owner", "peer"] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.into(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, Permission::ReportStudio]
                    .into_iter()
                    .collect(),
            }),
        );
    }
    store.shutdown().unwrap();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let owner = sign_in(addr, "owner");
    let peer = sign_in(addr, "peer");
    let get = |who: &str, query: &str| request(addr, "GET", &format!("{path}?{query}"), who, "");
    let post = |who: &str, suffix: &str, body: &str| {
        request(
            addr,
            "POST",
            &format!("{path}{suffix}"),
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            body,
        )
    };
    let page = get(&owner, "");
    let token = csrf(&page);
    let save = |args: &str| keep(addr, &owner, token, args);
    assert_status(&save("name=Stacks"), 303);
    let marker = |who: &str, csrf: &str, state: bool| {
        post(
            who,
            "/favorito",
            &format!("csrf={csrf}&report_id=1&favorite={state}"),
        )
    };
    let filter = "favorites=true&method=blocks&page_size=10&order=recent";
    assert!(!get(&owner, filter).contains(">Stacks</a>"));
    assert_status(&marker(&owner, "invalid", true), 403);
    assert_status(&marker(&peer, csrf(&get(&peer, "")), true), 404);
    for _ in 0..2 {
        assert_status(&marker(&owner, token, true), 303);
    }
    assert!(get(&owner, filter).contains(">Stacks</a>"));
    assert!(!get(&peer, filter).contains("Stacks"));
    check_categories(&owner, &peer, get, post);
    assert_status(&save("name=Renamed&id=1&revision=1"), 303);
    assert_status(&save("name=Copy"), 303);
    let filtered = get(&owner, &format!("{filter}&category=Rare%20books"));
    assert!(!get(&owner, "category=Rare%20books").contains(">Copy</a>"));
    assert!(filtered.contains(">Renamed</a>") && !filtered.contains(">Copy</a>"));
    assert!(!get(&owner, &format!("{filter}&q=Copy")).contains(">Renamed</a>"));
    assert_status(
        &post(
            &owner,
            "/categoria",
            &format!("csrf={token}&report_id=1&category=+"),
        ),
        303,
    );
    assert!(!get(&owner, "category=Rare%20books").contains(">Renamed</a>"));
    assert!(get(&owner, filter).contains(">Renamed</a>"));
    assert_status(&marker(&owner, token, false), 303);
    let empty = get(&owner, filter);
    assert!(empty.contains("No saved report matches this search."));
    assert!(get(&owner, "").contains(">Renamed</a>"));
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(
        count("SELECT count(*) FROM report_revisions WHERE report_id=1"),
        2
    );
    assert_eq!(count("SELECT count(*) FROM report_favorites"), 0);
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE kind='reports.category' AND command NOT LIKE '%Rare%' AND json_extract(command,'$.report_id')=1"
        ),
        2
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE kind='reports.favorite' AND json_extract(command,'$.report_id')=1 AND command NOT LIKE '%Stacks%'"
        ),
        3
    );
}

pub(super) fn check_revoked_sql(addr: std::net::SocketAddr, path: &str, form: &str, token: &str) {
    for (action, change) in [
        ("favorito", "favorite=true"),
        ("categoria", "category=Rare"),
    ] {
        let response = request(
            addr,
            "POST",
            &format!("{path}/{action}"),
            form,
            &format!("csrf={token}&report_id=3&{change}"),
        );
        assert_status(&response, 404);
    }
}

pub(super) fn check_page_clamping(db: &rusqlite::Connection, library: impl Fn(&str) -> String) {
    db.execute(
        "INSERT INTO report_favorites (report_id, staff_id) SELECT id, owner FROM report_definitions WHERE name='Shelf-10'",
        [],
    )
    .unwrap();
    let second = library("q=Shelf-&page_size=10&page=2");
    assert!(second.contains("11 reports found. Page 2 of 2."));
    let only = library("q=Shelf-&favorites=true&page_size=10&page=2");
    assert_status(&only, 200);
    assert!(only.contains("1 report found. Page 1 of 1."));
    assert!(only.contains(">Shelf-10</a>") && !only.contains(">Shelf-00</a>"));
    assert!(!only.contains(r#"name="page""#));
}

fn check_categories(
    owner: &str,
    peer: &str,
    get: impl Fn(&str, &str) -> String,
    post: impl Fn(&str, &str, &str) -> String,
) {
    let filter = "category=Rare%20books&favorites=true";
    assert!(!get(owner, filter).contains(">Stacks</a>"));
    let assign = |who: &str, token: &str, name: &str| {
        post(
            who,
            "/categoria",
            &format!("csrf={token}&report_id=1&category={name}"),
        )
    };
    let page = get(owner, "");
    let token = csrf(&page);
    assert_status(&assign(owner, "bad", "Rare"), 403);
    assert_status(&assign(peer, csrf(&get(peer, "")), "Rare"), 404);
    assert_status(&assign(owner, token, &"x".repeat(61)), 400);
    assert_status(&assign(owner, token, "A%0AB"), 400);
    assert_status(&assign(owner, token, "+Rare+books+"), 303);
    assert!(get(owner, filter).contains(">Stacks</a>"));
    assert!(!get(owner, "category=rare%20books").contains(">Stacks</a>"));
    assert!(!get(peer, "").contains("Rare books"));
}

pub(super) fn sharing_accounts() -> tempfile::TempDir {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    for login in ["sender", "recipient", "other"] {
        let mut permissions = std::collections::BTreeSet::from([
            Permission::StaffInterface,
            Permission::ReportStudio,
        ]);
        if login == "sender" {
            permissions.insert(Permission::ReportExport);
        }
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.into(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions,
            }),
        );
    }
    store.shutdown().unwrap();
    data
}

#[test]
fn shared_definitions_are_revocable_and_bound_to_one_recipient_and_revision() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let sender = sign_in(addr, "sender");
    let recipient = sign_in(addr, "recipient");
    let other = sign_in(addr, "other");
    let get = |who: &str, suffix: &str| request(addr, "GET", &format!("{path}{suffix}"), who, "");
    let post = |who: &str, suffix: &str, body: &str| {
        request(
            addr,
            "POST",
            &format!("{path}{suffix}"),
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            body,
        )
    };
    let start = get(&sender, "");
    let token = csrf(&start);
    let save = |args: &str| keep(addr, &sender, token, args);
    assert_status(&save("name=SharedStacks"), 303);
    let share = |who: &str, key: &str, args: &str| {
        post(
            who,
            "/1/compartilhar",
            &format!("csrf={key}&revision=1&{args}"),
        )
    };
    let grant = || share(&sender, token, "login=recipient");
    let open_copy = "/recebido/1/1";
    assert_status(&get(&recipient, open_copy), 404);
    assert_status(&share(&sender, "bad", "login=recipient"), 403);
    assert_status(&share(&sender, token, "login=sender"), 404);
    assert_status(&share(&sender, token, "login=unknown"), 404);
    assert_status(
        &share(&other, csrf(&get(&other, "")), "login=recipient"),
        403,
    );
    assert_status(&grant(), 303);
    assert!(get(&recipient, "").contains("SharedStacks"));
    assert!(!get(&other, "").contains("SharedStacks"));
    assert_status(&get(&other, open_copy), 404);
    assert_status(&get(&recipient, "?id=1"), 404);
    assert_status(&get(&recipient, "/1/historico"), 404);
    let draft = get(&recipient, open_copy);
    assert_status(&draft, 200);
    assert!(draft.contains("SharedStacks") && draft.contains("Make a copy</a>"));
    let copy = get(&recipient, "/recebido/1/1?copy=true");
    assert!(copy.contains(r#"name="revision" value="0""#) && copy.contains("SharedStacks"));
    let own = r#"{"version":2,"entity":"item","show":{"rows":{"columns":[{"field":"id"}]}}}"#;
    let sent = format!(
        "csrf={}&revision=0&name=Independent&definition={own}",
        csrf(&copy)
    );
    assert_status(&post(&recipient, "/montar", &sent), 303);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let id: i64 = db
        .query_row(
            "SELECT id FROM staff_accounts WHERE login='recipient'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let revoke = || share(&sender, token, &format!("revoke={id}"));
    assert!(get(&sender, "/1/historico").contains("recipient"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&get(&recipient, open_copy), 404);
    assert!(!get(&recipient, "").contains("SharedStacks"));
    assert_status(&grant(), 403);
    assert_status(&revoke(), 303);
    db.execute("INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='sender'",[]).unwrap();
    assert_status(&get(&recipient, open_copy), 404);
    assert_status(&grant(), 303);
    assert_status(&save("id=1&revision=1&name=PrivateRevision"), 303);
    assert_status(&grant(), 404);
    assert_status(&get(&recipient, open_copy), 404);
    assert!(!get(&recipient, "").contains("PrivateRevision"));
    assert!(get(&recipient, "").contains("Independent"));
    assert_eq!(
        db.query_row("SELECT count(*) FROM report_shares", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(db.query_row("SELECT count(*) FROM audit_log WHERE kind='reports.share' AND json_extract(command,'$.recipient')=?1 AND command NOT LIKE '%SharedStacks%'",[id],|r|r.get::<_,i64>(0)).unwrap(),3);
}

#[test]
fn an_incoming_sql_definition_needs_the_recipients_own_live_sql_grant() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let allow = |login: &str| {
        db.execute(
        "INSERT INTO staff_permissions SELECT id,'report_sql' FROM staff_accounts WHERE login=?1", [login]
    ).unwrap()
    };
    allow("sender");
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let sender = sign_in(addr, "sender");
    let recipient = sign_in(addr, "recipient");
    let page = request(addr, "GET", path, &sender, "");
    let token = csrf(&page);
    let post = |suffix: &str, args: &str| {
        request(
            addr,
            "POST",
            &format!("{path}{suffix}"),
            &format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&{args}"),
        )
    };
    assert_status(
        &post(
            "",
            "format=save&name=PrivateSQL&mode=sql&sql=SELECT+item_id+FROM+inventory_v1+ORDER+BY+item_id",
        ),
        303,
    );
    let grant = || post("/1/compartilhar", "revision=1&login=recipient");
    assert_status(&grant(), 404);
    allow("recipient");
    assert_status(&grant(), 303);
    let open = || request(addr, "GET", &format!("{path}/recebido/1/1"), &recipient, "");
    assert!(open().contains("SELECT item_id FROM inventory_v1"));
    db.execute("DELETE FROM staff_permissions WHERE permission='report_sql' AND staff_id=(SELECT id FROM staff_accounts WHERE login='recipient')",[]).unwrap();
    assert_status(&open(), 404);
    assert!(!request(addr, "GET", path, &recipient, "").contains("PrivateSQL"));
}

#[test]
fn studio_runs_are_private_and_only_verified_revisions_are_attributed() {
    const SQL: &str = "SELECT+item_id+FROM+inventory_v1+ORDER+BY+item_id";
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO staff_permissions SELECT id,'report_sql' FROM staff_accounts WHERE login IN ('sender','recipient')",
        [],
    ).unwrap();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let sender = sign_in(addr, "sender");
    let recipient = sign_in(addr, "recipient");
    let get = |who: &str| request(addr, "GET", path, who, "");
    let query = |who: &str, token: &str, sql: &str, args: &str| {
        request(
            addr,
            "POST",
            path,
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&value=654321&name=SensitiveTitle&mode=sql&sql={sql}&{args}"),
        )
    };
    let run = |who: &str, token: &str, args: &str| query(who, token, SQL, args);
    let page = get(&sender);
    let token = csrf(&page);
    let post = |args: &str| run(&sender, token, args);
    assert_status(&post("format=save"), 303);
    assert_status(&run(&sender, "wrong", "format=html"), 403);
    assert_status(&query(&sender, token, "broken", "format=html"), 422);
    assert!(!get(&sender).contains("id=\"studio-runs\""));
    assert_status(&post("format=html&id=1&revision=1"), 200);
    let history = get(&sender);
    assert!(history.contains("id=\"studio-runs\""));
    assert!(history.contains("#1 · Revision 1"));
    let foreign = get(&recipient);
    assert!(!foreign.contains("id=\"studio-runs\""));
    assert_status(&run(&recipient, csrf(&foreign), "format=csv"), 403);
    assert_status(
        &run(&recipient, csrf(&foreign), "format=html&id=1&revision=1"),
        200,
    );
    assert!(!get(&recipient).contains("#1 · Revision 1"));
    assert_status(&post("format=json&id=1&revision=77"), 200);
    let changed = "SELECT+instance_id+FROM+inventory_v1";
    assert_status(
        &query(&sender, token, changed, "format=html&id=1&revision=1"),
        200,
    );
    for action in ["html", "csv", "tsv"] {
        assert_status(&post(&format!("format={action}")), 200);
    }
    // A report of blocks is noted by its own page.
    assert_status(&keep(addr, &sender, token, "name=SensitiveBlocks"), 303);
    let blocks = request(
        addr,
        "POST",
        &format!("{path}/2/rodar"),
        &format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}"),
    );
    assert_status(&blocks, 200);
    let events = db
        .prepare("SELECT command FROM audit_log WHERE kind='reports.run' ORDER BY seq")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(events.len(), 8);
    assert!(events[6].contains("\"sql\":true"));
    assert!(events[7].contains("\"sql\":false") && events[7].contains("\"report_id\":2"));
    assert_eq!(
        events
            .iter()
            .filter(|s| s.contains("\"report_id\":1"))
            .count(),
        1
    );
    for event in &events {
        for secret in [
            "SELECT",
            "inventory_v1",
            "Sensitive",
            "654321",
            "item_id",
            "columns",
            "withdrawn",
        ] {
            assert!(!event.contains(secret));
        }
    }
    for _ in 0..20 {
        assert_status(&post("format=html"), 200);
    }
    let latest = get(&sender);
    assert_eq!(latest.matches("data-studio-run").count(), 20);
    assert!(!latest.contains("#2 · Revision 1"));
    assert!(!latest.contains("#1 · Revision 1"));
}

#[test]
fn studio_run_links_keep_the_exact_revision_and_follow_live_permissions() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO staff_permissions SELECT id,'report_sql' FROM staff_accounts WHERE login='sender'",
        [],
    ).unwrap();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let sender = sign_in(addr, "sender");
    let recipient = sign_in(addr, "recipient");
    let get = |url: &str| request(addr, "GET", url, &sender, "");
    let page = get(path);
    let token = csrf(&page);
    let post = |args: &str| {
        request(
            addr,
            "POST",
            path,
            &format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&name=Test&{args}"),
        )
    };
    let sql = "mode=sql&sql=SELECT+item_id+FROM+inventory_v1+ORDER+BY+item_id";
    assert_status(&post(&format!("format=save&{sql}")), 303);
    assert_status(&post(&format!("format=html&id=1&revision=1&{sql}")), 200);
    assert_status(
        &keep(addr, &sender, token, "name=Test&id=1&revision=1"),
        303,
    );
    let link = "/equipe/relatorios/estudio/1/historico?revision=1";
    assert!(get(path).contains(&format!("href=\"{link}\"")));
    let old = get(link);
    assert_status(&old, 200);
    assert!(old.contains("SELECT item_id FROM inventory_v1"));
    assert_status(&request(addr, "GET", link, &recipient, ""), 404);
    assert_eq!(get(path).matches("data-studio-run").count(), 1);
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_sql' AND staff_id=(SELECT id FROM staff_accounts WHERE login='sender')",
        [],
    ).unwrap();
    let revoked = get(path);
    assert!(revoked.contains("#1 · Revision 1"));
    assert!(!revoked.contains(link));
    assert_status(&get(link), 404);
}

#[test]
fn studio_title_search_folds_accents_and_counts_only_visible_matches() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let sender = sign_in(addr, "sender");
    let recipient = sign_in(addr, "recipient");
    let get = |who: &str, q: &str| request(addr, "GET", &format!("{path}?q={q}"), who, "");
    let page = get(&sender, "");
    for name in ["Circula%C3%A7%C3%A3o+anual", "Circulacao+mensal"] {
        assert_status(
            &keep(addr, &sender, csrf(&page), &format!("name={name}")),
            303,
        );
    }
    let found = get(&sender, "CULACAO+++an");
    assert!(found.contains(">Circulação anual</a>"));
    assert!(found.contains("1 report found. Page 1 of 1."));
    assert!(!found.contains(">Circulacao mensal</a>"));
    let both = get(&sender, "circulac%CC%A7a%CC%83o");
    assert!(both.contains("2 reports found. Page 1 of 1."));
    for query in ["%CC%81", "%25", "circulacao."] {
        assert!(get(&sender, query).contains("No saved report matches"));
    }
    let foreign = get(&recipient, "circulacao");
    assert!(!foreign.contains("reports found") && !foreign.contains(">Circulação anual</a>"));
}
