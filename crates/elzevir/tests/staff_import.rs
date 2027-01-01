// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff import route uses the running institution and its existing writer.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod after_post;
#[path = "staff_import/damaged.rs"]
mod damaged;
#[path = "staff_import/dump_tables.rs"]
mod dump_tables;
#[path = "staff_import/left_in_source.rs"]
mod left_in_source;
#[path = "staff_import/movements.rs"]
mod movements;
#[path = "staff_import/postgres_archive.rs"]
mod postgres_archive;
#[path = "staff_import/recipe_columns.rs"]
mod recipe_columns;
#[path = "staff_import/recipe_items.rs"]
mod recipe_items;
#[path = "staff_import/recipe_links.rs"]
mod recipe_links;
#[path = "staff_import/recipe_own.rs"]
mod recipe_own;
#[path = "staff_import/recipe_patrons.rs"]
mod recipe_patrons;
#[path = "staff_import/recipe_propose.rs"]
mod recipe_propose;
#[path = "staff_import/recipe_whole.rs"]
mod recipe_whole;
#[path = "staff_import/registration.rs"]
mod registration;
#[path = "staff_import/same_file.rs"]
mod same_file;
#[path = "staff_import/selection.rs"]
mod selection;
#[path = "staff_import/set_volumes.rs"]
mod set_volumes;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const IMPORT: &str = "/equipe/acervo/importar";

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Sends the request and reads the answer, going on to the page of an operation done.
fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let response = send(address, method, path, headers, body);
    if method != "POST" {
        return response;
    }
    after_post::shown(path, response, |page| {
        send(address, "GET", page, headers, "")
    })
}

/// Sends one request and reads its answer.
fn send(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    // Full-size registration and dependency reviews scan the staged SQL fixture.
    let seconds = if path.ends_with("/cadastros") || path.ends_with("/dependencias") {
        180
    } else {
        10
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(seconds)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn staff_import_requires_a_session() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = start(data.path());
    let page = request(address, "GET", IMPORT, "", "");
    assert!(page.starts_with("HTTP/1.0 303"), "{page}");
    assert!(page.contains("location: /equipe/login"), "{page}");
}

fn account(data: &Path) -> elzevir_app::staff::StaffId {
    use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
    use elzevir_app::staff::{Permission, hash_password};
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut users = Vec::new();
    for (login, can_catalogue) in [("ana", true), ("bia", true), ("leo", false)] {
        let mut permissions = std::collections::BTreeSet::from([Permission::StaffInterface]);
        if login == "bia" {
            permissions.extend([Permission::EditPatrons, Permission::OperateDesk]);
        }
        if login == "leo" {
            permissions.insert(Permission::EditPatrons);
        }
        if can_catalogue {
            permissions.insert(Permission::Cataloguing);
        }
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions,
            }))
            .unwrap()
            .wait()
            .unwrap();
        if let WriteOutput::StaffCreated(user) = created {
            users.push(user);
        }
    }
    store.shutdown().unwrap();
    assert_eq!(users.len(), 3);
    *users.first().unwrap()
}

fn header<'a>(response: &'a str, name: &str) -> &'a str {
    response
        .split_once("\r\n\r\n")
        .unwrap()
        .0
        .lines()
        .filter_map(|line| line.split_once(": "))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .unwrap()
        .1
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = header(&page, "set-cookie").split_once(';').unwrap().0;
    let headers =
        format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
    let login = request(
        address,
        "POST",
        "/equipe/login",
        &headers,
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert_status(&login, 303);
    let header = login
        .lines()
        .find(|line| line.starts_with("set-cookie: elzevir_session="))
        .unwrap();
    header
        .split_once(": ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
        .to_owned()
}

#[track_caller]
fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn snapshot(response: &str, token: &str, id: &str, name: &str, expected: &str) {
    let mut html = response
        .split_once("\r\n\r\n")
        .unwrap()
        .1
        .replace(token, "SESSION-CSRF");
    if !id.is_empty() {
        html = html.replace(id, "BATCH-ID");
    }
    html = mask_removal(&html);
    html = html
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    html.push('\n');
    if std::env::var_os("UPDATE_STAFF_IMPORT_SNAPSHOTS").is_some() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(name);
        std::fs::write(path, html).unwrap();
    } else {
        assert_eq!(html, expected, "{name}");
    }
}

/// Replaces the daily removal's ten-character date, which moves with the clock.
fn mask_removal(html: &str) -> String {
    let mut masked = html.to_owned();
    for marker in ["Deleted on ", "Será apagado em "] {
        let mut parts = masked.split(marker);
        let mut next = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            next.push_str(marker);
            next.push_str("YYYY-MM-DD");
            next.extend(part.chars().skip(10));
        }
        masked = next;
    }
    masked
}

/// The removal notice a page shows for this retention, allowing a day either way
/// for the library's time zone.
fn removal_notices(days: i64) -> Vec<String> {
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    (days - 1..=days + 1)
        .map(|day| {
            let date = today.checked_add(jiff::Span::new().days(day)).unwrap();
            format!("Deleted on {date} if nobody works on it before then")
        })
        .collect()
}

#[test]
fn each_batch_page_shows_the_day_the_daily_removal_deletes_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = account(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[import]\nbatch_retention_days = 7\nsource_set_retention_days = 3\n",
    )
    .unwrap();
    // Source sets are shown only with the source inventory permission.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    for permission in ["edit_patrons", "operate_desk"] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (?1, ?2)",
            rusqlite::params![ana.0, permission],
        )
        .unwrap();
    }
    drop(db);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples-import-tool/02-folio/datasets/cornell/instances.tsv");
    let staged = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data.path())
        .args(["--operator", &ana.0.to_string(), "--origin", "retention"])
        .arg(fixture)
        .output()
        .unwrap();
    assert!(staged.status.success(), "{staged:?}");
    // The command line runs no daily removal, so it promises no date.
    let staged = String::from_utf8(staged.stdout).unwrap();
    assert!(!staged.contains("Deleted on"), "{staged}");
    let set = staged.split_whitespace().nth(1).unwrap().to_owned();
    let (_server, address) = start(data.path());
    let cookie = sign_in(address, "ana");
    let get = |url: &str| request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "");
    let marc = "=LDR  00000nam a2200000 a 4500\n=245  10$aRetained synthetic record\n";
    let created = upload(address, &cookie, csrf(&get(IMPORT)), marc, false);
    assert_status(&created, 303);
    let draft = header(&created, "location").to_owned();
    let shows = |page: &str, days| removal_notices(days).iter().any(|n| page.contains(n));

    let page = get(&draft);
    assert_status(&page, 200);
    assert!(shows(&page, 7), "{page}");
    let page = get(&format!("{IMPORT}/{set}"));
    assert_status(&page, 200);
    assert!(shows(&page, 3) && !shows(&page, 7), "{page}");
    let home = get(IMPORT);
    assert!(shows(&home, 7) && shows(&home, 3), "{home}");
}

#[test]
fn source_inventory_staff_list_every_operators_batches_and_audit_a_removal() {
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[import]\nbatch_retention_days = 7\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let ana = sign_in(address, "ana");
    let bia = sign_in(address, "bia");
    let leo = sign_in(address, "leo");
    let get = |cookie: &str, url: &str| {
        request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "")
    };
    let marc = "=LDR  00000nam a2200000 a 4500\n=245  10$aStaged by another operator\n";
    let created = upload(address, &ana, csrf(&get(&ana, IMPORT)), marc, false);
    assert_status(&created, 303);
    let draft = header(&created, "location").to_owned();
    let id = draft.rsplit('/').next().unwrap().to_owned();
    let all = format!("{IMPORT}/todos");

    // Cataloguing alone does not reveal other operators' batches; without cataloguing
    // the whole import workspace is closed.
    assert_status(&get(&ana, &all), 404);
    assert_status(&get(&leo, &all), 403);
    assert!(!get(&ana, IMPORT).contains(&all));
    assert!(get(&bia, IMPORT).contains(&all));
    // The Catalog hub counts the same list, for the same staff (interface §22 item 19).
    let hub = "/equipe/modulo/catalogo";
    let staged = format!(r#"<a href="{all}">1 import batch staged</a>"#);
    assert!(get(&bia, hub).contains(&staged));
    assert!(!get(&ana, hub).contains("import batch staged"));
    let page = get(&bia, &all);
    assert_status(&page, 200);
    let row = page
        .split("<tr>")
        .find(|row| row.contains(&id))
        .expect("the list shows ana's batch");
    assert!(row.contains("<td>ana</td>"), "{row}");
    assert!(removal_notices(7).iter().any(|n| row.contains(n)), "{row}");
    let token = csrf(&page).to_owned();
    let cancel = format!("{all}/{id}/cancelar");
    let refused = form(
        address,
        &cancel,
        &ana,
        &format!("csrf={}&revision=1", csrf(&get(&ana, IMPORT))),
    );
    assert_status(&refused, 404);
    // A revision other than the one shown keeps the batch.
    let stale = form(address, &cancel, &bia, &format!("csrf={token}&revision=99"));
    assert!(!stale.starts_with("HTTP/1.1 303"), "{stale}");
    assert_status(&get(&ana, &draft), 200);
    let revision = row
        .split("name=\"revision\" value=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    let removed = form(
        address,
        &cancel,
        &bia,
        &format!("csrf={token}&revision={revision}"),
    );
    assert_status(&removed, 303);
    assert_eq!(header(&removed, "location"), all);
    assert!(!get(&bia, &all).contains(&id));
    assert!(!get(&bia, hub).contains("import batch staged"));
    assert!(!get(&ana, IMPORT).contains(&id));
    assert_ne!(get(&ana, &draft).split_whitespace().nth(1), Some("200"));

    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let (actor, payload): (i64, String) = db
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'import.batch_cancelled'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let bia_id: i64 = db
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = 'bia'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(actor, bia_id);
    assert!(
        payload.contains(&id) && !payload.contains("Staged by"),
        "{payload}"
    );
}

fn upload(address: SocketAddr, cookie: &str, token: &str, marc: &str, duplicate: bool) -> String {
    upload_to(address, cookie, token, marc, duplicate, IMPORT)
}

fn upload_to(
    address: SocketAddr,
    cookie: &str,
    token: &str,
    marc: &str,
    duplicate: bool,
    route: &str,
) -> String {
    let headers = format!(
        "Cookie: {cookie}\r\nContent-Type: multipart/form-data; boundary=elzevir-test-boundary\r\n",
    );
    let part = format!(
        "--elzevir-test-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"../../catalog.mrk\"\r\nContent-Type: text/plain\r\n\r\n{marc}\r\n",
    );
    request(
        address,
        "POST",
        route,
        &headers,
        &format!(
            "--elzevir-test-boundary\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n{part}{}--elzevir-test-boundary--\r\n",
            if duplicate { &part } else { "" },
        ),
    )
}

#[test]
fn selecting_a_marc_reader_does_not_override_container_evidence() {
    use elzevir_app::import_detection::{ImportFormat, detect_format, select_marc};

    for prefix in [b"PK\x03\x04".as_slice(), b"\x1f\x8b\x08".as_slice()] {
        let detected = detect_format(prefix);
        assert!(select_marc(detected, Some(ImportFormat::MarcText)).is_none());
    }
}

#[test]
fn staff_catalog_upload_refuses_sql_with_patron_tables_without_mixed_access() {
    // Fictional values; Ana catalogues but has no patron or circulation permission.
    const MIXED: &str = "INSERT INTO borrower_attributes (note) VALUES ('SYNTHETIC_PRIVATE');\n\
                         INSERT INTO biblio_metadata (metadata,biblionumber) VALUES ('<record/>',1);";
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (_server, address) = start(data.path());
    let get = |cookie: &str| request(address, "GET", IMPORT, &format!("Cookie: {cookie}\r\n"), "");
    let ana = sign_in(address, "ana");
    let refused = upload(address, &ana, csrf(&get(&ana)), MIXED, false);
    assert_status(&refused, 422);
    assert!(!refused.contains("SYNTHETIC_PRIVATE"));
    let staged = || {
        std::fs::read_dir(data.path().join("imports")).map_or(0, |entries| {
            entries
                .filter_map(Result::ok)
                .filter(|e| e.path().is_dir())
                .count()
        })
    };
    assert_eq!(staged(), 0);
    // Bia holds every permission Staff asks for mixed sources.
    let bia = sign_in(address, "bia");
    assert_status(&upload(address, &bia, csrf(&get(&bia)), MIXED, false), 303);
    assert_eq!(staged(), 1);
}

fn form(address: SocketAddr, url: &str, cookie: &str, data: &str) -> String {
    request(
        address,
        "POST",
        url,
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        data,
    )
}

fn records(data: &Path) -> Vec<Option<i64>> {
    let store = elzevir_store::ElzevirStore::open(
        &data.join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let actors = store
        .readers()
        .read(|connection| {
            let mut query = connection
                .prepare("SELECT actor FROM audit_log WHERE kind = 'catalog.add_record'")?;
            query
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()
        })
        .unwrap();
    store.shutdown().unwrap();
    actors
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one batch crosses the full authenticated workflow"
)]
fn staff_import_reviews_private_revisions_and_commits_with_the_session_actor() {
    const SOURCE: &str = concat!(
        "=LDR  00000nam a2200000 a 4500\n=245  10$aBefore <script>fictitious()</script>\n\n",
        "=LDR  00000nam a2200000 a 4500\n=245  10$aSecond synthetic record\n\n",
        "=LDR  00000nam a2200000 a 4500\n=245  10$aThird synthetic record\n\n",
        "=LDR  00000nam a2200000 a 4500\n=245  10$aFourth synthetic record\n",
    );
    let data = tempfile::tempdir().unwrap();
    let operator = account(data.path());
    let (server, address) = start(data.path());
    let (ana, bia, leo) = (
        sign_in(address, "ana"),
        sign_in(address, "bia"),
        sign_in(address, "leo"),
    );
    let get = |url: &str, cookie: &str| {
        request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "")
    };
    assert_status(&get(IMPORT, &leo), 403);
    let page = request(
        address,
        "GET",
        IMPORT,
        &format!("Cookie: {ana}\r\nAccept-Language: pt-BR,pt;q=0.9\r\n"),
        "",
    );
    assert_status(&page, 200);
    assert!(page.contains("lang=\"pt-BR\"") && page.contains("Arquivo de origem"));
    assert_eq!(header(&page, "cache-control"), "no-store");
    let token = csrf(&page);
    snapshot(
        &page,
        token,
        "",
        "staff-import-home-pt-br.html",
        include_str!("snapshots/staff-import-home-pt-br.html"),
    );

    assert_status(&upload(address, &leo, token, SOURCE, false), 403);
    assert_status(&upload(address, &ana, "invalid", SOURCE, false), 403);
    assert_status(&upload(address, &ana, token, SOURCE, true), 422);
    assert_eq!(
        std::fs::read_dir(data.path().join("imports"))
            .unwrap()
            .count(),
        1
    );
    let created = upload(address, &ana, token, SOURCE, false);
    assert_status(&created, 303);
    let url = header(&created, "location");
    let id = url.rsplit('/').next().unwrap();
    assert!(get(IMPORT, &ana).contains(id));
    assert!(!get(IMPORT, &bia).contains(id));
    assert_status(&get(url, &bia), 404);
    let cancel_other = format!("csrf={}&revision=1", csrf(&get(IMPORT, &bia)));
    assert_status(
        &form(address, &format!("{url}/cancelar"), &bia, &cancel_other),
        404,
    );
    assert_status(
        &form(
            address,
            &format!("{url}/confirmar"),
            &ana,
            "csrf=invalid&revision=1",
        ),
        403,
    );
    let one = format!("csrf={token}&revision=1");
    assert_status(&form(address, &format!("{url}/confirmar"), &ana, &one), 409);
    let original = data.path().join("imports").join(id).join("original");
    assert_eq!(std::fs::read_to_string(&original).unwrap(), SOURCE);

    let recipe = r#"{"edits":[{"record":1,"tag":"245","change":{"op":"replace_subfield","code":"a","value":"Revised title"}}]}"#;
    let invalid = form(
        address,
        &format!("{url}/editar"),
        &ana,
        &format!("{one}&recipe=bad-syntax"),
    );
    assert_status(&invalid, 422);
    assert!(invalid.contains(">bad-syntax</textarea>"));
    let wrong_format = format!("{one}&format=xml&recipe=%7B%7D");
    assert_status(
        &form(address, &format!("{url}/editar"), &ana, &wrong_format),
        303,
    );
    let two = format!("csrf={token}&revision=2");
    assert_status(&form(address, &format!("{url}/prever"), &ana, &two), 422);
    let edit = format!(
        "{two}&format=mrk&recipe={}",
        elzevir_web_templates::url_encode(recipe)
    );
    assert_status(&form(address, &format!("{url}/editar"), &ana, &edit), 303);
    assert!(!get("/equipe/acervo", &ana).contains("Revised title"));

    let cli = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "preview", "--data-dir"])
        .arg(data.path())
        .args(["--operator", &operator.0.to_string(), id])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{cli:?}");
    let cli = String::from_utf8(cli.stdout).unwrap();
    assert!(cli.contains("Revised title") && cli.contains("4 original records"));
    assert_status(&form(address, &format!("{url}/confirmar"), &ana, &one), 409);

    let current = format!("csrf={token}&revision=3");
    let preview = form(address, &format!("{url}/prever"), &ana, &current);
    assert_status(&preview, 200);
    assert!(preview.contains("1 edited") && preview.contains("Revised title"));
    assert!(!preview.contains("<script>fictitious()") && preview.contains("fictitious()"));
    assert!(preview.contains("Next page") && !preview.contains("Fourth synthetic record"));
    snapshot(
        &preview,
        token,
        id,
        "staff-import-review-en.html",
        include_str!("snapshots/staff-import-review-en.html"),
    );
    let later = get(&format!("{url}?from=3"), &ana);
    assert_status(&later, 200);
    assert!(later.contains("Fourth synthetic record"));
    assert!(!get("/equipe/acervo", &ana).contains("Revised title"));

    let confirmed = form(address, &format!("{url}/confirmar"), &ana, &current);
    assert_status(&confirmed, 303);
    let result = header(&confirmed, "location");
    for _ in 0..2 {
        let page = get(result, &ana);
        assert_status(&page, 200);
        assert!(page.contains("saved edits were deleted"));
        assert!(page.contains("This is import 1."), "{page}");
    }
    assert_status(&get(result, &bia), 404);
    let download = get(&format!("{result}?download=true"), &ana);
    assert_status(&download, 200);
    let report: serde_json::Value =
        serde_json::from_str(download.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(report["receipt"]["stored"], 4);
    assert_eq!(report["removed"], true);
    assert_eq!(report["import"], 1);
    assert!(!download.contains("Revised title"));
    assert!(!original.exists());
    let again = form(address, &format!("{url}/confirmar"), &ana, &current);
    assert_status(&again, 409);
    assert!(again.contains("It is import 1,"), "{again}");
    drop(server);
    assert_eq!(records(data.path()), vec![Some(operator.0); 4]);
}

#[test]
fn staff_import_rules_form_edits_the_saved_recipe() {
    const SOURCE: &str = concat!(
        "=LDR  00000nam a2200000 a 4500\n=245  10$aFirst synthetic record\n\n",
        "=LDR  00000nam a2200000 a 4500\n=245  10$aSecond synthetic record\n",
    );
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (server, address) = start(data.path());
    let (ana, bia) = (sign_in(address, "ana"), sign_in(address, "bia"));
    let get = |url: &str, cookie: &str| {
        request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "")
    };
    let token = csrf(&get(IMPORT, &ana)).to_owned();
    let created = upload(address, &ana, &token, SOURCE, false);
    assert_status(&created, 303);
    let url = header(&created, "location").to_owned();
    let rule = format!("{url}/regra");
    let post = |cookie: &str, body: &str| form(address, &rule, cookie, body);

    let add =
        "action=add&record=&tag=500&op=add_field&indicators=%23%23&subfields=%24aDonated+copy";
    assert_status(&post(&ana, &format!("csrf=invalid&revision=1&{add}")), 403);
    let other = csrf(&get(IMPORT, &bia)).to_owned();
    assert_status(&post(&bia, &format!("csrf={other}&revision=1&{add}")), 404);
    let refused = post(
        &ana,
        &format!("csrf={token}&revision=1&action=add&tag=24&op=remove_field"),
    );
    assert_status(&refused, 422);
    assert!(refused.contains("three digits"));

    assert_status(&post(&ana, &format!("csrf={token}&revision=1&{add}")), 303);
    let page = get(&url, &ana);
    assert!(page.contains("Every record") && page.contains("$aDonated copy"));
    assert_status(&post(&ana, &format!("csrf={token}&revision=1&{add}")), 409);

    let exclude = format!("csrf={token}&revision=2&action=exclude&record=2");
    assert_status(&post(&ana, &exclude), 303);
    let matching = format!(
        "csrf={token}&revision=3&action=matching&rule=isbn&on_match=replace&on_no_match=create&items=new"
    );
    assert_status(&post(&ana, &matching), 303);
    let page = get(&url, &ana);
    assert!(page.contains("Include again"));
    assert!(page.contains(r#"<option value="isbn" selected>"#));

    let remove = format!("csrf={token}&revision=4&action=remove&index=0");
    assert_status(&post(&ana, &remove), 303);
    let page = get(&url, &ana);
    assert!(page.contains("No edit rules yet") && !page.contains("$aDonated copy"));
    let preview = form(
        address,
        &format!("{url}/prever"),
        &ana,
        &format!("csrf={token}&revision=5"),
    );
    assert_status(&preview, 200);
    assert!(preview.contains("First synthetic record"));
    assert!(!preview.contains("Second synthetic record"));
    drop(server);
}

#[test]
fn staff_import_maps_custom_spreadsheet_columns_by_form() {
    const SOURCE: &str = "Título;Edição;Observação\nPrimeiro livro fictício;1. ed.;sem uso\nSegundo livro fictício;2. ed. revista;sem uso\n";
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (server, address) = start(data.path());
    let ana = sign_in(address, "ana");
    let get = |url: &str| request(address, "GET", url, &format!("Cookie: {ana}\r\n"), "");
    let token = csrf(&get(IMPORT)).to_owned();
    let created = upload(address, &ana, &token, SOURCE, false);
    assert_status(&created, 303);
    let url = header(&created, "location").to_owned();
    let page = get(&url);
    assert!(page.contains("Spreadsheet columns"));
    assert!(page.contains(r#"name="target-1" list="import-targets" value="Work.title""#));
    assert!(
        page.contains(r#"name="target-2" list="import-targets" value="Instance.editionStatement""#)
    );
    assert!(page.contains(r#"name="target-3" list="import-targets" value="""#));
    assert!(!page.contains("New rule"));

    let unmapped = form(
        address,
        &format!("{url}/prever"),
        &ana,
        &format!("csrf={token}&revision=1"),
    );
    assert_status(&unmapped, 422);
    assert!(
        unmapped.contains("Choose a destination for each spreadsheet column"),
        "{unmapped}"
    );
    assert!(!unmapped.contains("select a versioned column mapping"));
    let sheet = format!("{url}/planilha");
    let base = format!(
        "csrf={token}&revision=1&action=columns&target-1=Work.title&target-2=Instance.editionStatement"
    );
    let refused = form(
        address,
        &sheet,
        &ana,
        &format!("{base}&target-3=Item.catalog.item_type"),
    );
    assert_status(&refused, 422);
    assert!(refused.contains("Choose a destination from the list for every column."));
    assert_status(
        &form(
            address,
            &sheet,
            &ana,
            &format!("{base}&target-3=ignore&trim-1=on"),
        ),
        303,
    );
    let page = get(&url);
    assert!(page.contains(r#"name="trim-1" aria-label="Trim spaces Título" checked"#));
    let preview = form(
        address,
        &format!("{url}/prever"),
        &ana,
        &format!("csrf={token}&revision=2"),
    );
    assert_status(&preview, 200);
    assert!(preview.contains("Primeiro livro fictício") && preview.contains("2. ed. revista"));

    assert_status(
        &form(
            address,
            &sheet,
            &ana,
            &format!(
                "csrf={token}&revision=2&action=columns&target-1=Work.title&target-2=Instance.editionStatement&target-3=Item.catalog.home_branch"
            ),
        ),
        303,
    );
    let cell = form(
        address,
        &format!("{url}/prever"),
        &ana,
        &format!("csrf={token}&revision=3"),
    );
    assert_status(&cell, 422);
    assert!(
        cell.contains("Row 2, column 3: there is no home branch named &#34;sem uso&#34;."),
        "{cell}"
    );
    drop(server);
}

#[test]
fn staff_can_select_native_registries_and_confirm_the_biblivre_profile() {
    use elzevir_app::catalog::CatalogCommand;
    use elzevir_app::commands::WriteCommand;
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for command in [
        CatalogCommand::CreateBranch {
            name: "School library".into(),
        },
        CatalogCommand::CreatePolicy {
            name: "Local lending".into(),
        },
    ] {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let user = sign_in(address, "ana");
    let home = request(address, "GET", IMPORT, &format!("Cookie: {user}\r\n"), "");
    let token = csrf(&home);
    let source = include_str!(
        "../../elzevir-store/tests/data/import-samples/biblivre_simulacao_10_registros_com_exemplares_sinteticos.mrk"
    );
    let uploaded = upload(address, &user, token, source, false);
    assert_status(&uploaded, 303);
    let url = header(&uploaded, "location");
    let post = |endpoint: &str, rev, extra: &str| {
        form(
            address,
            &format!("{url}/{endpoint}"),
            &user,
            &format!("csrf={token}&revision={rev}{extra}"),
        )
    };
    let unprofiled = post("prever", 1, "");
    assert_status(&unprofiled, 200);
    assert!(
        unprofiled.contains("Biblivre holdings (949)")
            && unprofiled.contains("School library (#1)")
            && unprofiled.contains("Local lending (#1)")
    );
    assert_status(
        &post(
            "regra",
            1,
            "&action=biblivre&origin=escola&date=acquisition&home_branch=1&holding_branch=1",
        ),
        422,
    );
    assert_status(
        &post(
            "regra",
            1,
            "&action=biblivre&origin=escola&date=acquisition&home_branch=1&holding_branch=1&policy=1",
        ),
        303,
    );
    assert_status(&post("confirmar", 2, ""), 409);
    let review = post("prever", 2, "");
    assert_status(&review, 200);
    assert!(
        review.contains("16764") && review.contains("2025-03-24") && review.contains("18 items"),
        "{}",
        review
            .lines()
            .filter(|s| s.contains("items") || s.contains("2025"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_status(&post("confirmar", 2, ""), 303);
}

#[test]
fn postgres_inventory_agrees_with_cli_and_cannot_confirm_a_stale_report() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples-import-tool/BKP_BIBLIOTECA (2).backup");
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "inventory"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success());
    let tables: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(tables["public.acervo"]["rows"], 11561);
    assert_eq!(tables["public.ocorrencias"]["rows"], 5);

    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (server, address) = start(data.path());
    let route = "/equipe/acervo/importar/inventario/postgresql";
    let log_in = |login| {
        let cookie = sign_in(address, login);
        let page = request(address, "GET", IMPORT, &format!("Cookie: {cookie}\r\n"), "");
        let token = csrf(&page).to_owned();
        (cookie, token, page)
    };
    let (ana, ana_token, home) = log_in("ana");
    assert!(!home.contains(route));
    assert_status(&upload_to(address, &ana, &ana_token, "", false, route), 403);
    let (bia, token, home) = log_in("bia");
    assert!(home.contains(route));
    assert_status(&upload_to(address, &bia, "stale", "", false, route), 403);
    let page = upload_to(
        address,
        &bia,
        &token,
        &std::fs::read_to_string(file).unwrap(),
        false,
        route,
    );
    assert_status(&page, 200);
    assert_eq!(header(&page, "cache-control"), "no-store");
    for (name, table) in tables.as_object().unwrap() {
        let columns = table["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<Vec<_>>()
            .join(", ");
        let (rows, nulls, empty) = (&table["rows"], &table["nulls"], &table["empty"]);
        assert!(page.contains(&format!(
            ">{name}</th><td>{columns}</td><td>{rows}</td><td>{nulls}</td><td>{empty}</td>"
        )));
    }
    assert!(!page.contains("/confirmar"));
    let refused = upload_to(
        address,
        &bia,
        &token,
        "COPY t (a) FROM stdin;\nprivate value\n",
        false,
        route,
    );
    assert_status(&refused, 422);
    assert!(!refused.contains("private value"));
    let stale = form(
        address,
        &format!("{IMPORT}/inventario/confirmar"),
        &bia,
        &format!("csrf={token}&revision=1"),
    );
    assert_status(&stale, 404);
    drop(server);
    assert!(records(data.path()).is_empty());
}

#[test]
fn staff_source_sets_require_current_permissions_and_complete_uploads() {
    let data = tempfile::tempdir().unwrap();
    let ana_id = account(data.path());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples-import-tool");
    // A pre-existing batch owned by an operator who now only has cataloguing:
    // the CLI applies the same rule as Staff, so stage it while Ana still has
    // patrons and circulation, then take them away.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let grant = |sql: &str| {
        for permission in ["edit_patrons", "operate_desk"] {
            db.execute(sql, rusqlite::params![ana_id.0, permission])
                .unwrap();
        }
    };
    grant("INSERT INTO staff_permissions VALUES (?1, ?2)");
    let staged = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data.path())
        .args(["--operator", &ana_id.0.to_string(), "--origin", "limited"])
        .arg(fixture.join("02-folio/datasets/cornell/instances.tsv"))
        .output()
        .unwrap();
    assert!(staged.status.success(), "{staged:?}");
    grant("DELETE FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2");
    drop(db);
    let staged = String::from_utf8(staged.stdout).unwrap();
    let private_id = staged.split_whitespace().nth(1).unwrap();
    let (server, address) = start(data.path());
    let ana = sign_in(address, "ana");
    let bia = sign_in(address, "bia");
    let get = |cookie, url| request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "");
    let home = get(&ana, IMPORT);
    assert!(!home.contains("/conjuntos") && !home.contains(private_id));
    let hidden = format!("{IMPORT}/{private_id}");
    assert_status(&get(&ana, &hidden), 404);
    assert_status(
        &form(
            address,
            &format!("{hidden}/cancelar"),
            &ana,
            &format!("csrf={}&revision=1", csrf(&home)),
        ),
        404,
    );
    assert_status(&get(&bia, &hidden), 404);

    let page = get(&bia, IMPORT);
    let token = csrf(&page);
    let upload = |cookie: &str, token: &str, tail: &str| {
        let body = format!(
            "--B\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n--B\r\nContent-Disposition: form-data; name=\"origin\"\r\n\r\nlocal-A\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"instance.tsv\"\r\n\r\nprivate-first\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"item.tsv\"\r\n\r\nprivate-last\r\n{tail}"
        );
        request(
            address,
            "POST",
            &format!("{IMPORT}/conjuntos"),
            &format!("Cookie: {cookie}\r\nContent-Type: multipart/form-data; boundary=B\r\n"),
            &body,
        )
    };
    assert_status(&upload(&ana, csrf(&home), "--B--\r\n"), 403);
    assert_status(&upload(&bia, "wrong", "--B--\r\n"), 403);
    let count_batches = || {
        std::fs::read_dir(data.path().join("imports"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .count()
    };
    let count = count_batches();
    for tail in [
        "",
        "--B\r\nContent-Disposition: form-data; name=\"extra\"\r\n\r\nx\r\n--B--\r\n",
    ] {
        assert_status(&upload(&bia, token, tail), 422);
        assert_eq!(count_batches(), count);
    }
    let staged = upload(&bia, token, "--B--\r\n");
    assert_status(&staged, 303);
    let url = header(&staged, "location");
    let inventory = get(&bia, url);
    assert_status(&inventory, 200);
    assert_eq!(header(&inventory, "cache-control"), "no-store");
    for name in ["instance.tsv", "item.tsv", "local-A", "SHA-256"] {
        assert!(inventory.contains(name));
    }
    assert!(!inventory.contains("private-first") && !inventory.contains("/confirmar"));
    let action = |verb, rev| {
        form(
            address,
            &format!("{url}/{verb}"),
            &bia,
            &format!("csrf={token}&revision={rev}"),
        )
    };
    assert_status(&action("prever", 2), 409);
    assert_status(&action("prever", 1), 200);
    assert_status(&action("confirmar", 1), 409);
    assert_status(&action("cancelar", 1), 303);
    assert_eq!(count_batches(), count);
    drop(server);
    assert!(records(data.path()).is_empty());
}

#[test]
fn staff_groups_archive_members_in_the_order_selected() {
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples-import-tool/evergreen-sample.zip");
    let stage = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage", "--operator", "2", "--data-dir"])
        .arg(data.path())
        .arg(fixture)
        .output()
        .unwrap();
    assert!(stage.status.success());
    let response = String::from_utf8(stage.stdout).unwrap();
    let id = response.split_whitespace().nth(1).unwrap();
    let (_server, address) = start(data.path());
    let bia = sign_in(address, "bia");
    let get = |url| request(address, "GET", url, &format!("Cookie: {bia}\r\n"), "");
    let parent = format!("{IMPORT}/{id}");
    let page = get(&parent);
    assert_status(&page, 200);
    let token = csrf(&page);
    let route = format!("{parent}/conjunto");
    assert!(page.contains(&route));
    let select = |token, revision, picks| {
        form(
            address,
            &route,
            &bia,
            &format!("csrf={token}&revision={revision}&origin=evergreen&{picks}"),
        )
    };
    assert_status(&select("bad", 1, "member=1"), 403);
    assert_status(&select(token, 2, "member=1"), 409);
    assert_status(&select(token, 1, "member=1&member=1"), 422);
    let created = select(token, 1, "member=3&member=1");
    assert_status(&created, 303);
    let inventory = get(header(&created, "location"));
    assert_status(&inventory, 200);
    let first = inventory.find("01-evergreen/marc/auth-1066.mrc").unwrap();
    assert!(first < inventory.find("01-evergreen/marc/oss.marc").unwrap());
    assert!(inventory.contains("88f7c89842e444e8680e185cc27ab1236eb531fa9b5a501f9af1b65768a6daea"));
    assert!(!inventory.contains("/confirmar"));
}

#[test]
fn staff_private_relation_review_checks_permission_revision_and_source_bytes() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let samples = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples-import-tool/02-folio/datasets/cornell");
    let staged = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--operator", "2", "--data-dir"])
        .arg(dir.path())
        .args(["--origin", "cornell"])
        .args(["items.tsv", "instances.tsv", "recordholdings.tsv"].map(|name| samples.join(name)))
        .output()
        .unwrap();
    assert!(staged.status.success());
    let output = String::from_utf8(staged.stdout).unwrap();
    let id = output.split_whitespace().nth(1).unwrap();
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let ana = sign_in(address, "ana");
    let get = |cookie: &str, url: &str| {
        request(address, "GET", url, &format!("Cookie: {cookie}\r\n"), "")
    };
    let url = format!("{IMPORT}/{id}");
    let route = format!("{url}/relacoes");
    let batch = get(&bia, &url);
    assert!(batch.contains(&route));
    let token = csrf(&batch);
    let post = |cookie, token, rev| {
        form(
            address,
            &route,
            cookie,
            &format!("csrf={token}&revision={rev}&method=folio-v1&from=100"),
        )
    };
    let ana_home = get(&ana, IMPORT);
    assert_status(&post(&ana, csrf(&ana_home), 1), 403);
    assert_status(&post(&bia, "stale", 1), 403);
    assert_status(&post(&bia, token, 2), 409);
    let review = post(&bia, token, 1);
    assert_status(&review, 200);
    assert_eq!(header(&review, "cache-control"), "no-store");
    assert!(
        review.contains("107")
            && review.contains("536")
            && review.contains("holdingsRecordId")
            && review.contains("54370")
    );
    assert!(!review.contains("/confirmar"));

    let (new_id, plan) = reorder_cli_sources(dir.path(), &samples, id);
    let replay = form(
        address,
        &format!("{IMPORT}/{new_id}/relacoes"),
        &bia,
        &format!(
            "csrf={token}&revision=1&method=explicit&from=100&plan={}",
            elzevir_web_templates::url_encode(&plan)
        ),
    );
    assert_status(&replay, 200);
    for evidence in [
        "explicit-v2",
        "107",
        "536",
        "100 @ 54370",
        "5 @ 1044",
        "instance (2 @ 1298)",
    ] {
        assert!(replay.contains(evidence), "{evidence}");
    }

    std::fs::write(
        dir.path().join("imports").join(id).join("original"),
        b"broken",
    )
    .unwrap();
    assert_status(&post(&bia, token, 1), 422);
}

fn reorder_cli_sources(data: &Path, samples: &Path, id: &str) -> (String, String) {
    let import = |step| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        command
            .args(["import", step, "--operator", "2", "--data-dir"])
            .arg(data);
        command
    };
    let cli = import("relations")
        .args([id, "1", "--profile", "folio-v1"])
        .output()
        .unwrap();
    assert!(cli.status.success());
    let json: serde_json::Value = serde_json::from_slice(&cli.stdout).unwrap();
    let plan = json.pointer("/report/plan").unwrap().to_string();
    let restaged = import("stage-set")
        .args(["--origin", "cornell"])
        .args(
            [
                ("recordholdings.tsv", "x"),
                ("items.tsv", "y"),
                ("instances.tsv", "z"),
            ]
            .map(|(file, alias)| {
                let dest = data.join(alias);
                std::fs::copy(samples.join(file), &dest).unwrap();
                dest
            }),
        )
        .output()
        .unwrap();
    assert!(restaged.status.success());
    let output = String::from_utf8(restaged.stdout).unwrap();
    let id = output.split_whitespace().nth(1).unwrap().to_owned();
    (id, plan)
}

fn inspection_plan(page: &str, id: &str) -> String {
    let element = page.split_once(&format!("id=\"{id}\"")).unwrap().1;
    element
        .split_once('>')
        .unwrap()
        .1
        .split_once("</textarea>")
        .unwrap()
        .0
        .replace("&#34;", "\"")
}

fn inspection_json(page: &str) -> serde_json::Value {
    let raw = page
        .split_once("<pre>")
        .unwrap()
        .1
        .split_once("</pre>")
        .unwrap()
        .0;
    serde_json::from_str(&raw.replace("&#34;", "\"")).unwrap()
}

fn check_junction_plan(
    page: &str,
    report: &serde_json::Value,
    mut inspect: Command,
    path: &Path,
    submit: impl Fn(&str) -> String,
) {
    let raw = inspection_plan(page, "junction-plan");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&raw).unwrap(),
        *report.pointer("/mapping/plan").unwrap()
    );
    assert_eq!(report.pointer("/mapping/status").unwrap(), "proposed");
    std::fs::write(path, &raw).unwrap();
    let output = inspect
        .args(["--reader", "roles-csv", "--plan"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let cli: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(cli.pointer("/report/mapping/status").unwrap(), "compatible");
    let replay = submit(&elzevir_web_templates::url_encode(&raw));
    assert_status(&replay, 200);
    assert_inspection_page(&replay, &cli);
    let invalid = submit("secret-invalid");
    assert_status(&invalid, 422);
    assert!(!invalid.contains("secret-invalid"));
    std::fs::write(path, "secret-invalid").unwrap();
    let rejected = inspect.output().unwrap();
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&rejected.stderr).contains("secret-invalid"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one staged set crosses every key reader in the CLI and staff"
)]
fn key_evidence_in_cli_and_staff_uses_every_verified_member() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let run = |step| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cmd.args(["import", step, "--data-dir"])
            .arg(dir.path())
            .args(["--operator", "2"]);
        cmd
    };
    let mut stage = run("stage-set");
    stage.args(["--origin", "test-library"]);
    for (name, data) in [
        (
            "a",
            "x,j,k,l\nsecret1,A,X,U1\nsecret2,A,Y,U2\nsecret3,B,X,U3\nother,B,Y,U1\n",
        ),
        (
            "b",
            "y,i,h,j\nsecret1,X,A,R1\nsecret1,X,A,R2\nsecret2,Y,A,R2\nsecret3,X,B,R3\nsecret3,Y,B,R1\n",
        ),
        ("c", "z,q,v\nsecret2,U3,R2\nsecret3,U1,R3\nsecret1,U2,R1\n"),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, data).unwrap();
        stage.arg(file);
    }
    let output = stage.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let digest = manifest["members"][1]["sha256"].as_str().unwrap();
    let inspect = |reader: &str| {
        run("inspect")
            .args([id, "1", "--sha256", digest, "--reader", reader])
            .output()
            .unwrap()
    };
    let (_server, address) = start(dir.path());
    let cookie = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &url, &format!("Cookie: {cookie}\r\n"), "");
    assert!(page.contains("value=\"keys-csv\""));
    let token = csrf(&page);
    let submit = |rev, reader: &str| {
        form(
            address,
            &format!("{url}/inspecionar"),
            &cookie,
            &format!("csrf={token}&revision={rev}&digest={digest}&reader={reader}"),
        )
    };
    let t = elzevir_web_templates::I18n::english().unwrap();
    assert!(page.contains("value=\"composite-csv\""));
    assert!(page.contains("value=\"roles-csv\""));
    assert!(page.contains("id=\"inspect-plan\""));
    let readers = ["keys-csv", "composite-csv", "roles-csv"];
    for reader in readers {
        let output = inspect(reader);
        assert!(output.status.success(), "{output:?}");
        let cli: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let report = &cli["report"];
        assert_eq!(report["pairs"][0]["competing"], true);
        assert_eq!(report["pairs"][4]["assessment"], "ambiguous");
        assert_status(&submit(2, reader), 409);
        let page = submit(1, reader);
        assert_status(&page, 200);
        assert_eq!(header(&page, "cache-control"), "no-store");
        if reader == "roles-csv" {
            assert_eq!(report["junctions"][0]["rows"], serde_json::json!([2, 2, 4]));
            assert_eq!(report["junctions"][0]["assessment"], "structural");
            assert!(page.contains(&t.get("import-roles-structural")));
            let mut command = run("inspect");
            command.args([id, "1", "--sha256", digest]);
            check_junction_plan(
                &page,
                report,
                command,
                &dir.path().join("plan.json"),
                |plan| submit(1, &format!("roles-csv&plan={plan}")),
            );
        } else {
            assert!(page.contains(&t.get("import-keys-competing")));
        }
        if reader == "composite-csv" {
            assert_eq!(report["version"], 3);
            assert_eq!(report["complete"], true);
            assert_eq!(report["paths"][0]["rows"], serde_json::json!([2, 2, 3]));
            assert!(page.contains(&t.get("import-composite-paths")));
            assert!(page.contains("2 · 2, 3"));
        }
        assert_inspection_page(&page, &cli);
    }
    let original = dir.path().join("imports").join(id).join("original");
    assert!(!original.with_file_name("key-scratch").exists());
    let mut bytes = std::fs::read(&original).unwrap();
    *bytes.last_mut().unwrap() = b'X';
    std::fs::write(original, bytes).unwrap();
    for reader in readers {
        assert!(!inspect(reader).status.success());
        assert_status(&submit(1, reader), 422);
    }
}

#[test]
fn field_review_rechecks_staff_decisions_in_the_cli_and_rejects_ambiguous_forms() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let run = |step| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cmd.args(["import", step, "--data-dir"])
            .arg(dir.path())
            .args(["--operator", "2"]);
        cmd
    };
    let file = dir.path().join("opaque");
    let peer = dir.path().join("peer");
    let data = "Titre,opaque,secret,serial\n\
        Book,9780306406157,0001,0317-8471\n\
        Other,9780140328721,0002,2049-3630\n";
    std::fs::write(&file, data).unwrap();
    std::fs::write(&peer, "another").unwrap();
    let output = run("stage-set")
        .args(["--origin", "library"])
        .args([&file, &peer])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let sha = manifest["members"][0]["sha256"].as_str().unwrap();
    let (_server, address) = start(dir.path());
    let cookie = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let home = request(address, "GET", &url, &format!("Cookie: {cookie}\r\n"), "");
    let token = csrf(&home);
    let submit = |revision, extra: &str| {
        form(
            address,
            &format!("{url}/inspecionar"),
            &cookie,
            &format!("csrf={token}&revision={revision}&digest={sha}&reader=columns-csv{extra}"),
        )
    };
    let draft = submit(1, "");
    assert_status(&draft, 200);
    assert!(draft.contains("name=\"target-1\""));
    let binding = draft
        .split_once("name=\"binding\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let picks = format!(
        "&binding={binding}&target-2=Instance.catalog.isbn&target-1=Work.title&target-3=preserve\
         &target-4=Instance.catalog.issn"
    );
    assert_status(&submit(2, &picks), 409);
    for bad in [
        format!("{picks}&target-1=secret"),
        format!("{picks}&plan=secret"),
        picks.replace("target-2", "target-5"),
        picks.replace("Work.title", "secret"),
    ] {
        let rejected = submit(1, &bad);
        assert_status(&rejected, 422);
        assert!(!rejected.contains("secret"));
    }
    let page = submit(1, &picks);
    assert_status(&page, 200);
    assert_eq!(header(&page, "cache-control"), "no-store");
    for hidden in ["secret", "9780306406157", "0317-8471", "Titre"] {
        assert!(!page.contains(hidden));
    }
    let raw = inspection_plan(&page, "field-plan");
    let plan = dir.path().join("review.json");
    std::fs::write(&plan, &raw).unwrap();
    let output = run("inspect")
        .args([id, "1", "--sha256", sha])
        .args(["--reader", "columns-csv", "--plan"])
        .arg(plan)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let cli: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(cli["report"]["fields"]["status"], "checked");
    assert_eq!(cli["report"]["fields"]["preserved_cells"], 2);
    let replay = submit(
        1,
        &format!(
            "&plan={}",
            elzevir_web_templates::url_encode(&format!("{raw}{}", " ".repeat(5000)))
        ),
    );
    assert_status(&replay, 200);
    assert_eq!(inspection_json(&page), cli);
    assert_eq!(inspection_json(&replay), cli);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("imports").join(id).join("original")).unwrap(),
        format!("{data}another")
    );
}

#[test]
fn inspected_source_is_private_scoped_and_identical_in_cli_and_staff() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let hybrid =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples-import-tool/MARCXML-sample.sql");
    let first = dir.path().join("a");
    let second = dir.path().join("b");
    let table = dir.path().join("opaque");
    std::fs::write(
        &table,
        br#"secret,q,issn,doi
9780306406157,"=LDR  00000nam a2200000 a 4500
=245  10$asecret",0317-8471,10.1000/182
9780140328721,"=LDR  00000nz  a2200000n  4500
=100  1\$asecret",2049-3630,10.1038/nphys1170
9780321496942,<secret,1050-124X,10.1016/j.cell.2009.01.002
"#,
    )
    .unwrap();
    std::fs::write(&first, b"INSERT INTO same VALUES (NULL);").unwrap();
    std::fs::write(&second, b"INSERT INTO same VALUES ('secret'),('001');").unwrap();
    let import = |step| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cmd.args(["import", step, "--data-dir"])
            .arg(dir.path())
            .args(["--operator", "2"]);
        cmd
    };
    let out = import("stage-set")
        .args(["--origin", "test-library"])
        .args([&second, &hybrid, &first, &first])
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../elzevir-store/tests/data/import-v4/authorities.xml"),
        )
        .arg(table)
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let ana = sign_in(address, "ana");
    let url = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    assert!(page.contains("id=\"inspect-source\""));
    let token = csrf(&page);
    for (i, reader) in [
        (0, "sql-values"),
        (1, "marcxml-report"),
        (4, "authority-marcxml"),
        (5, "columns-csv"),
    ] {
        let digest = manifest["members"][i]["sha256"].as_str().unwrap();
        let output = import("inspect")
            .args([id, "1", "--sha256", digest, "--reader", reader])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let cli: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(cli["sources"]["origin"], "test-library");
        assert_eq!(cli["report"]["member"], i + 1);
        assert_eq!(cli["report"]["member_sha256"], digest);
        assert_inspection_counts(&cli, i, reader);
        let submit = |cookie: &str, csrf: &str, rev: u64| {
            form(
                address,
                &format!("{url}/inspecionar"),
                cookie,
                &format!("csrf={csrf}&revision={rev}&digest={digest}&reader={reader}"),
            )
        };
        assert_status(&submit(&ana, token, 1), 403);
        assert_status(&submit(&bia, "bad", 1), 403);
        assert_status(&submit(&bia, token, 2), 409);
        let page = submit(&bia, token, 1);
        assert_status(&page, 200);
        assert_eq!(header(&page, "cache-control"), "no-store");
        assert_inspection_page(&page, &cli);
    }
    let dup = manifest["members"][2]["sha256"].as_str().unwrap();
    let run = |digest: &str| {
        import("inspect")
            .args([id, "1", "--sha256", digest, "--reader", "sql-values"])
            .output()
            .unwrap()
    };
    assert!(!run(dup).status.success());
    assert!(!run("absent").status.success());
    std::fs::write(
        dir.path().join("imports").join(id).join("original"),
        b"changed",
    )
    .unwrap();
    assert!(
        !run(manifest["members"][0]["sha256"].as_str().unwrap())
            .status
            .success()
    );
}

fn assert_inspection_page(page: &str, cli: &serde_json::Value) {
    if cli
        .pointer("/report/reader")
        .and_then(serde_json::Value::as_str)
        == Some("columns")
    {
        for raw in ["9780306406157", "0317-8471", "10.1000/182"] {
            assert!(!page.contains(raw));
        }
        assert!(page.contains("Instance.catalog.isbn"));
        assert!(page.contains("Instance.catalog.issn"));
        assert!(page.contains("Instance.catalog.doi"));
        let t = elzevir_web_templates::I18n::english().unwrap();
        assert!(page.contains(&t.get("import-evidence-issn")));
        assert!(page.contains(&t.get("import-evidence-doi")));
        assert!(page.contains(&t.get("import-evidence-likely")));
        assert!(page.contains(&t.get("import-evidence-mixed")));
        assert!(page.contains(&t.get("import-evidence-review-records")));
        assert_eq!(
            cli.pointer("/report/records/classification")
                .and_then(serde_json::Value::as_str),
            Some("mixed")
        );
        assert_eq!(
            cli.pointer("/report/records/rows/unresolved")
                .and_then(serde_json::Value::as_u64),
            Some(1)
        );
        for (pointer, count) in [
            ("/report/columns/2/valid_issns", 3),
            ("/report/columns/2/hyphenated_issns", 3),
            ("/report/columns/3/doi_patterns", 3),
            ("/report/columns/0/valid_issns", 0),
            ("/report/columns/2/valid_isbns", 0),
        ] {
            assert_eq!(
                cli.pointer(pointer).and_then(serde_json::Value::as_u64),
                Some(count),
                "{pointer}"
            );
        }
    }
    assert_eq!(inspection_json(page), *cli);
    assert!(!page.contains("secret"));
}

fn assert_inspection_counts(cli: &serde_json::Value, i: usize, reader: &str) {
    let (expected_reader, pointer, count) = match i {
        0 => (reader, "/report/tables/same/rows", 2),
        1 => (reader, "/report/proposals", 30),
        5 => ("columns", "/report/columns/0/valid_isbns", 3),
        _ => ("marc21-authorities", "/report/resolved", 2),
    };
    assert_eq!(
        cli.pointer("/report/reader")
            .and_then(serde_json::Value::as_str),
        Some(expected_reader)
    );
    assert_eq!(
        cli.pointer(pointer).and_then(serde_json::Value::as_u64),
        Some(count)
    );
    assert!(!cli.to_string().contains("Nome de teste"));
}

#[test]
fn mixed_dependency_review_replays_the_same_private_member_in_cli_and_staff() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../elzevir-store/tests/data/import-v4");
    let import = |step| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        command
            .args(["import", step, "--data-dir"])
            .arg(dir.path())
            .args(["--operator", "2"]);
        command
    };
    let movements = dir.path().join("other.sql");
    std::fs::write(
        &movements,
        "COPY movements (id,registration,unit,returned) FROM stdin;\nM4\t01\t01\t\\N\n\\.\n",
    )
    .unwrap();
    let staged = import("stage-set")
        .args(["--origin", "synthetic"])
        .arg(fixture.join("mixed.sql"))
        .arg(&movements)
        .output()
        .unwrap();
    assert!(staged.status.success());
    let text = String::from_utf8(staged.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let digest = manifest["members"][0]["sha256"].as_str().unwrap();
    let second = manifest["members"][1]["sha256"].as_str().unwrap();
    let mut recipe: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture.join("mixed-plan.json")).unwrap()).unwrap();
    recipe["members"] = serde_json::json!({"movements":second});
    let plan = dir.path().join("bound.json");
    std::fs::write(&plan, recipe.to_string()).unwrap();
    let output = import("mixed-review")
        .args([
            id,
            "1",
            "--sha256",
            digest,
            "--class",
            "catalog",
            "--class",
            "patrons",
            "--class",
            "authorities",
            "--movements",
            "--plan",
        ])
        .arg(&plan)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["report"]["movements"]["ready"], 1);
    assert_eq!(json["report"]["movements"]["pending"], 0);
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let batch = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &batch, &format!("Cookie: {bia}\r\n"), "");
    let route = format!("{batch}/dependencias");
    assert!(page.contains(&route));
    let plan = elzevir_web_templates::url_encode(&std::fs::read_to_string(plan).unwrap());
    let post = |cookie, token, revision| {
        form(
            address,
            &route,
            cookie,
            &format!(
                "csrf={token}&revision={revision}&digest={digest}&catalog=on&patrons=on&authorities=on&movements=on&plan={plan}"
            ),
        )
    };
    let token = csrf(&page);
    assert_status(&post(&bia, "invalid", 1), 403);
    assert_status(&post(&bia, token, 2), 409);
    let ana = sign_in(address, "ana");
    let home = request(address, "GET", IMPORT, &format!("Cookie: {ana}\r\n"), "");
    assert_status(&post(&ana, csrf(&home), 1), 403);
    let report = post(&bia, token, 1);
    assert_status(&report, 200);
    assert_eq!(header(&report, "cache-control"), "no-store");
    assert!(report.contains(digest) && report.contains(second));
    assert!(!report.contains("Nome de teste"));
}

/// Stages one CSV with a repeated key and returns its batch and a recipe for it.
fn recipe_source(data: &Path) -> Result<(String, String), Box<dyn std::error::Error>> {
    use elzevir_app::import::recipe::Engine;
    use sha2::Digest;
    let rows = "id,titulo\n1,Dom Casmurro\n1,Iracema\n";
    let file = data.join("obras.csv");
    std::fs::write(&file, rows)?;
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "2", "--origin", "test-library"])
        .arg(&file)
        .output()?;
    if !output.status.success() {
        return Err(format!("{output:?}").into());
    }
    let text = String::from_utf8(output.stdout)?;
    let id = text
        .split_whitespace()
        .nth(1)
        .ok_or("missing batch id")?
        .to_owned();
    let recipe = format!(
        r#"{{"recipe":"elzevir-import","version":1,"engine":{},
        "source":{{"members":[{{"sha256":"{:x}","reader":"columns-csv",
          "columns":[{{"position":1,"header":"id"}},{{"position":2,"header":"titulo"}}],
          "primary_key":[1]}}]}},
        "mapping":{{"subject":1,"columns":[
          {{"position":1,"target":"preserve"}},{{"position":2,"target":"Work.title"}}]}}}}"#,
        serde_json::to_string(&Engine::current())?,
        sha2::Sha256::digest(rows.as_bytes()),
    );
    Ok((id, recipe))
}

#[test]
fn staff_recipe_rehearsal_checks_permission_and_shows_no_cell_values() {
    use elzevir_app::import::recipe::Recipe;
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (id, recipe) = recipe_source(dir.path()).unwrap();
    let sha256 = Recipe::parse(recipe.as_bytes())
        .unwrap()
        .recipe_sha256()
        .unwrap();

    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let ana = sign_in(address, "ana");
    let url = format!("{IMPORT}/{id}");
    let route = format!("{url}/receita");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    assert!(page.contains(&route));
    let token = csrf(&page);
    let post = |cookie: &str, token: &str, revision: u64, body: &str| {
        form(
            address,
            &route,
            cookie,
            &format!(
                "csrf={token}&revision={revision}&recipe={}",
                elzevir_web_templates::url_encode(body)
            ),
        )
    };
    let ana_home = request(address, "GET", IMPORT, &format!("Cookie: {ana}\r\n"), "");
    assert_status(&post(&ana, csrf(&ana_home), 1, &recipe), 403);
    assert_status(&post(&bia, "stale", 1, &recipe), 403);
    assert_status(&post(&bia, token, 2, &recipe), 409);

    let download =
        |cookie: &str| request(address, "GET", &route, &format!("Cookie: {cookie}\r\n"), "");
    assert_status(&download(&bia), 404);
    let t = elzevir_web_templates::I18n::english().unwrap();
    let review = post(&bia, token, 1, &recipe);
    assert_status(&review, 200);
    assert_eq!(header(&review, "cache-control"), "no-store");
    assert!(review.contains(&sha256));
    assert!(review.contains(&t.get("import-recipe-blocked")));
    assert!(review.contains(&t.get("import-recipe-duplicate-keys")));
    assert!(review.contains("titulo"));
    assert!(!review.contains("Iracema") && !review.contains("Dom Casmurro"));
    let saved = download(&bia);
    assert_status(&saved, 200);
    assert_eq!(header(&saved, "cache-control"), "no-store");
    assert!(header(&saved, "content-disposition").starts_with("attachment"));
    let canonical = String::from_utf8(
        Recipe::parse(recipe.as_bytes())
            .unwrap()
            .canonical()
            .unwrap(),
    )
    .unwrap();
    assert!(saved.ends_with(&canonical));
    assert_status(&download(&ana), 403);

    // Column destinations replace the recipe's own; anything else refuses the form.
    let choose = |extra: &str| {
        form(
            address,
            &route,
            &bia,
            &format!(
                "csrf={token}&revision=1&recipe={}&{extra}",
                elzevir_web_templates::url_encode(&canonical)
            ),
        )
    };
    let draft = choose("target-2=pending");
    assert_status(&draft, 200);
    assert!(draft.contains(&t.get("import-recipe-draft")));
    assert!(draft.contains("name=\"target-2\"") && draft.contains("list=\"recipe-targets\""));
    assert!(download(&bia).contains("\"target\": \"pending\""));
    assert_status(&choose("target-9=pending"), 422);
    assert_status(&choose("target-2=pending&target-2=preserve"), 422);

    let broken = post(&bia, token, 1, "{\"recipe\": \"Iracema\"");
    assert_status(&broken, 422);
    assert!(!broken.contains("Iracema"));
    let other = recipe.replace("\"titulo\"", "\"autor\"");
    assert_status(&post(&bia, token, 1, &other), 422);
}

#[test]
fn staff_recipe_rehearsal_names_a_preserved_column_of_personal_data() {
    use elzevir_app::import::recipe::Engine;
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    // Fictional contacts.
    let rows = "id,titulo,contato\n1,Dom Casmurro,ana@example.org\n2,Iracema,bia@example.org\n";
    let file = dir.path().join("contatos.csv");
    std::fs::write(&file, rows).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(dir.path())
        .args(["--operator", "2", "--origin", "test-library"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap().to_owned();
    let recipe = format!(
        r#"{{"recipe":"elzevir-import","version":1,"engine":{},
        "source":{{"members":[{{"sha256":"{:x}","reader":"columns-csv",
          "columns":[{{"position":1,"header":"id"}},{{"position":2,"header":"titulo"}},
            {{"position":3,"header":"contato"}}],
          "primary_key":[1]}}]}},
        "mapping":{{"subject":1,"columns":[
          {{"position":1,"target":"preserve"}},{{"position":2,"target":"Work.title"}},
          {{"position":3,"target":"preserve"}}]}}}}"#,
        serde_json::to_string(&Engine::current()).unwrap(),
        sha2::Sha256::digest(rows.as_bytes()),
    );

    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let review = form(
        address,
        &format!("{url}/receita"),
        &bia,
        &format!(
            "csrf={}&revision=1&recipe={}",
            csrf(&page),
            elzevir_web_templates::url_encode(&recipe)
        ),
    );
    assert_status(&review, 200);
    let t = elzevir_web_templates::I18n::english().unwrap();
    assert!(review.contains(&t.get("import-recipe-blocked")));
    assert!(review.contains(&t.get("import-recipe-personal")));
    assert!(review.contains("<li>3. contato</li>"));
    assert!(
        !review.contains("receita/gravar"),
        "nothing is offered for writing"
    );
    assert!(!review.contains("ana@example.org") && !review.contains("bia@example.org"));
    assert!(review.contains(r#"<option value="ignore">"#));

    // Ignoring the column keeps nothing of it, so the recipe is offered again.
    let ignored = recipe.replace(
        r#"{"position":3,"target":"preserve"}"#,
        r#"{"position":3,"target":"ignore"}"#,
    );
    assert_ne!(ignored, recipe);
    let revision = review
        .split(r#"name="revision" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    let review = form(
        address,
        &format!("{url}/receita"),
        &bia,
        &format!(
            "csrf={}&revision={revision}&recipe={}",
            csrf(&page),
            elzevir_web_templates::url_encode(&ignored)
        ),
    );
    assert_status(&review, 200);
    assert!(
        !review.contains(&t.get("import-recipe-personal")),
        "{review}"
    );
    assert!(review.contains("receita/gravar"), "{review}");
}

/// Stages one CSV of fictional titles with a unique key and an ISBN column, and
/// returns its batch and a recipe the rehearsal can offer for writing.
fn writable_source(data: &Path) -> Result<(String, String), Box<dyn std::error::Error>> {
    writable_rows(
        data,
        "id,titulo,isbn\n1,Dom Casmurro,9780306406157\n2,Iracema,\n",
    )
}

/// The same with other titles under the same header.
fn writable_rows(data: &Path, rows: &str) -> Result<(String, String), Box<dyn std::error::Error>> {
    use elzevir_app::import::recipe::Engine;
    use sha2::Digest;
    let file = data.join("livros.csv");
    std::fs::write(&file, rows)?;
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "2", "--origin", "test-library"])
        .arg(&file)
        .output()?;
    if !output.status.success() {
        return Err(format!("{output:?}").into());
    }
    let text = String::from_utf8(output.stdout)?;
    let id = text
        .split_whitespace()
        .nth(1)
        .ok_or("missing batch id")?
        .to_owned();
    let recipe = format!(
        r#"{{"recipe":"elzevir-import","version":1,"engine":{},
        "source":{{"members":[{{"sha256":"{:x}","reader":"columns-csv",
          "columns":[{{"position":1,"header":"id"}},{{"position":2,"header":"titulo"}},
            {{"position":3,"header":"isbn"}}],
          "primary_key":[1]}}]}},
        "mapping":{{"subject":1,"columns":[
          {{"position":1,"target":"preserve"}},{{"position":2,"target":"Work.title"}},
          {{"position":3,"target":"Instance.catalog.isbn"}}]}}}}"#,
        serde_json::to_string(&Engine::current())?,
        sha2::Sha256::digest(rows.as_bytes()),
    );
    Ok((id, recipe))
}

/// Actors of the audited recipe pages and the row identities they bound.
fn recipe_imports(data: &Path) -> (Vec<Option<i64>>, i64) {
    let store = elzevir_store::ElzevirStore::open(
        &data.join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let found = store
        .readers()
        .read(|connection| {
            let mut query =
                connection.prepare("SELECT actor FROM audit_log WHERE kind = 'recipe.import'")?;
            let actors: Vec<Option<i64>> = query
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            let bound: i64 = connection.query_row(
                "SELECT count(*) FROM import_identities WHERE system = 'tabular.key'",
                [],
                |row| row.get(0),
            )?;
            Ok::<_, rusqlite::Error>((actors, bound))
        })
        .unwrap();
    store.shutdown().unwrap();
    found
}

/// The stamp the confirm form carries, when the page offers one.
fn approval(page: &str) -> Option<&str> {
    let start = page.find("name=\"approval\" value=\"")? + "name=\"approval\" value=\"".len();
    let rest = page.get(start..)?;
    rest.get(..rest.find('"')?)
}

#[test]
fn staff_reviews_then_writes_a_recipe_page_with_the_session_actor() {
    use elzevir_app::import::recipe::Recipe;
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (id, recipe) = writable_source(dir.path()).unwrap();
    let canonical = String::from_utf8(
        Recipe::parse(recipe.as_bytes())
            .unwrap()
            .canonical()
            .unwrap(),
    )
    .unwrap();
    let encoded = elzevir_web_templates::url_encode(&canonical);

    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let ana = sign_in(address, "ana");
    let url = format!("{IMPORT}/{id}");
    let route = format!("{url}/receita/gravar");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let token = csrf(&page).to_owned();
    let t = elzevir_web_templates::I18n::english().unwrap();

    // The rehearsal of an offerable recipe offers the write form.
    let rehearsal = form(
        address,
        &format!("{url}/receita"),
        &bia,
        &format!("csrf={token}&revision=1&recipe={encoded}"),
    );
    assert_status(&rehearsal, 200);
    assert!(rehearsal.contains(&t.get("import-recipe-offerable")));
    assert!(rehearsal.contains(&route) && rehearsal.contains("name=\"match\""));

    let post = |cookie: &str, token: &str, extra: &str| {
        form(
            address,
            &route,
            cookie,
            &format!("csrf={token}&revision=1&recipe={encoded}{extra}"),
        )
    };
    // Catalogue access alone cannot reach a private source set; nor can a stale token.
    let ana_home = request(address, "GET", IMPORT, &format!("Cookie: {ana}\r\n"), "");
    assert_status(&post(&ana, csrf(&ana_home), ""), 403);
    assert_status(&post(&bia, "stale", ""), 403);
    assert_status(&post(&bia, &token, "&match=title"), 422);
    assert_status(&post(&bia, &token, "&create=yes"), 422);

    let review = post(&bia, &token, "");
    assert_status(&review, 200);
    assert_eq!(header(&review, "cache-control"), "no-store");
    assert!(review.contains(&t.get("import-recipe-page-review")));
    assert!(review.contains(&t.get("import-recipe-match-isbn")));
    assert!(review.contains("Dom Casmurro") && review.contains("Iracema"));
    // The preserved key column is listed with the cells it keeps, never its values.
    assert!(review.contains(&t.get("import-recipe-kept")));
    assert!(review.contains("<th scope=\"row\">id</th><td>2</td>"));
    let stamp = approval(&review).unwrap().to_owned();
    assert_eq!(recipe_imports(dir.path()), (Vec::new(), 0));

    // The stamp covers the matching pick; another stamp or pick is refused.
    assert_status(&post(&bia, &token, "&approval=0000"), 409);
    assert_status(
        &post(&bia, &token, &format!("&match=none&approval={stamp}")),
        409,
    );
    assert_eq!(recipe_imports(dir.path()), (Vec::new(), 0));

    let written = post(&bia, &token, &format!("&match=default&approval={stamp}"));
    assert_status(&written, 200);
    assert!(written.contains(&t.get("import-recipe-written")));
    assert!(approval(&written).is_none());
    assert!(!written.contains(&t.get("import-recipe-next")));
    // One audited page, by the session's staff member, binds both rows.
    assert_eq!(recipe_imports(dir.path()), (vec![Some(2)], 2));

    // The member is done, so there is no page left to review.
    assert!(!post(&bia, &token, "").starts_with("HTTP/1.0 200"));

    // The record's "Import origin" panel shows the source row, for cataloguers only.
    let origin = format!(
        "/equipe/acervo/instancia/{}/origem",
        source_instance(dir.path())
    );
    let panel = request(address, "GET", &origin, &format!("Cookie: {bia}\r\n"), "");
    assert_status(&panel, 200);
    assert_eq!(header(&panel, "cache-control"), "no-store");
    assert!(panel.contains("test-library") && panel.contains(">bia<"));
    assert!(
        panel.contains("<dt>id</dt><dd>"),
        "the preserved cell is shown"
    );
    assert_status(&request(address, "GET", &origin, "", ""), 401);
    let shelf = sign_in(address, "leo");
    assert_status(
        &request(address, "GET", &origin, &format!("Cookie: {shelf}\r\n"), ""),
        403,
    );

    // The record's MARC export carries the preserved cells as 887 for cataloguers only.
    let marc = origin.replace("/origem", "/marc?format=marcxml");
    let export =
        |cookie: &str| request(address, "GET", &marc, &format!("Cookie: {cookie}\r\n"), "");
    let catalogued = export(&bia);
    assert_status(&catalogued, 200);
    assert!(catalogued.contains("tag=\"887\"") && catalogued.contains("elzevir-import"));
    let shelved = export(&shelf);
    assert_status(&shelved, 200);
    assert!(!shelved.contains("elzevir-import"));
}

/// The lowest Instance an import kept a source row for.
fn source_instance(data: &Path) -> i64 {
    let store = elzevir_store::ElzevirStore::open(
        &data.join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let instance = store
        .readers()
        .read(|connection| {
            connection.query_row(
                "SELECT min(instance_id) FROM import_source_rows",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    store.shutdown().unwrap();
    instance
}
