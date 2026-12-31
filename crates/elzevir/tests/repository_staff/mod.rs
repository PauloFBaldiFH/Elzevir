// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    ElzevirHandler, ElzevirStore, StoreConfig, WriteCommand, institution, run, start_http,
    upload_as,
};
use elzevir_app::{
    commands::StaffCommand,
    staff::{Permission, hash_password},
};
use std::{fmt::Write as _, path::Path};

pub(super) type Response = ureq::http::Response<String>;
const ROOT: &str = "/equipe/repositorio";
const URLENCODED: &str = "application/x-www-form-urlencoded";
pub(super) struct Browser {
    host: String,
    agent: ureq::Agent,
    pub(super) session: String,
}
impl Browser {
    pub(super) fn new(host: String) -> Self {
        Self {
            host,
            agent: ureq::Agent::new_with_config(
                ureq::Agent::config_builder()
                    .proxy(None)
                    .http_status_as_error(false)
                    .max_redirects(0)
                    .build(),
            ),
            session: String::new(),
        }
    }
    pub(super) fn request(&self, path: &str, post: Option<(&str, &str)>) -> Response {
        let url = format!("{}{path}", self.host);
        let response = if let Some((kind, body)) = post {
            self.agent
                .post(url)
                .header("Cookie", &self.session)
                .header("Content-Type", kind)
                .send(body)
        } else {
            self.agent.get(url).header("Cookie", &self.session).call()
        }
        .unwrap();
        let (head, mut body) = response.into_parts();
        Response::from_parts(head, body.read_to_string().unwrap())
    }
    /// `path` as a browser opens it, asking for HTML by name.
    fn opened(&self, path: &str) -> Response {
        let response = (self.agent.get(format!("{}{path}", self.host)))
            .header("Cookie", &self.session)
            .header("Accept", "text/html,*/*;q=0.8")
            .call()
            .unwrap();
        let (head, mut body) = response.into_parts();
        Response::from_parts(head, body.read_to_string().unwrap())
    }
    /// The header fragment as the page at `page` asks for it: htmx names the page, whose
    /// keys the keyboard help lists (interface §13).
    fn bar_for(&self, path: &str, page: &str) -> String {
        self.agent
            .get(format!("{}{path}", self.host))
            .header("Cookie", &self.session)
            .header("HX-Current-URL", format!("{}{page}", self.host))
            .call()
            .unwrap()
            .into_body()
            .read_to_string()
            .unwrap()
    }
    pub(super) fn sign_in(&mut self, login: &str) {
        self.session.clear();
        let page = self.request("/equipe/login", None);
        self.session = cookie(&page, "elzevir_login_csrf=");
        let body = format!(
            "login={login}&password=synthetic-password&csrf={}",
            input(page.body(), "csrf")
        );
        let response = self.request("/equipe/login", Some((URLENCODED, &body)));
        status(&response, 303);
        self.session = cookie(&response, "elzevir_session=");
    }
    pub(super) fn change(&self, path: &str, csrf: &str, form: &str) -> Response {
        self.request(path, Some((URLENCODED, &format!("csrf={csrf}&{form}"))))
    }
}
pub(super) fn status(r: &Response, n: u16) {
    assert_eq!(r.status().as_u16(), n, "{}", r.body());
}
fn cookie(response: &Response, prefix: &str) -> String {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap())
        .find(|v| v.starts_with(prefix))
        .unwrap()
        .into()
}
pub(super) fn input<'a>(page: &'a str, key: &str) -> &'a str {
    page.split_once(&format!("name=\"{key}\" value=\""))
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}
pub(super) fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}
pub(super) fn accounts(path: &Path) {
    let store = open(path);
    for (login, permission) in [
        ("cataloguer", Permission::Cataloguing),
        ("reader", Permission::EditPatrons),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.into(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
}
fn multipart(csrf: &str, operation: &str, expected: &str, data: &str, closing: &str) -> String {
    let mut body = String::new();
    for (k, v) in [
        ("csrf", csrf),
        ("operation", operation),
        ("expected", expected),
    ] {
        write!(
            body,
            "--test\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n"
        )
        .unwrap();
    }
    write!(body, "--test\r\nContent-Disposition: form-data; name=\"file\"; filename=\"thesis.pdf\"\r\nContent-Type: application/pdf\r\n\r\n{data}{closing}").unwrap();
    body
}
fn prepare_files_and_collections(browser: &Browser, path: &str, csrf: &str) {
    status(
        &browser.change(path, csrf, "action=collection&name=Theses"),
        303,
    );
    let page = browser.request(&format!("{path}?filter=Theses"), None);
    let collection = page
        .body()
        .split_once("\">Theses</option>")
        .unwrap()
        .0
        .rsplit_once("value=\"")
        .unwrap()
        .1;
    status(
        &browser.change(path, csrf, &format!("action=join&collection={collection}")),
        303,
    );
    status(
        &browser.change(
            path,
            csrf,
            "action=file&name=Consent&role=administrative&access=public",
        ),
        409,
    );
    status(
        &browser.change(
            path,
            csrf,
            "action=file&name=PDF&role=primary&access=public",
        ),
        303,
    );
}
/// Reaches the deposit screen from the Instance (deposit.md, stage 5, item 16) and starts
/// its draft, twice; answers the deposit's address and the session's form token.
fn start_deposit(browser: &Browser) -> (String, String) {
    let lookup = "/equipe/acervo/instancia/1/deposito";
    let moved = browser.request(&format!("{ROOT}?instance=1"), None);
    status(&moved, 308);
    assert_eq!(moved.headers()["location"], lookup);
    let form = browser.request(lookup, None);
    assert!(form.body().contains("Digital thesis"));
    assert!(!form.body().contains("name=\"instance\""));
    let csrf = input(form.body(), "csrf");
    status(&browser.change(lookup, "bad", ""), 403);
    let draft = browser.change(lookup, csrf, "");
    status(&draft, 303);
    let path = draft.headers()["location"].to_str().unwrap();
    assert_eq!(browser.request(lookup, None).headers()["location"], path);
    // Starting it again opens the same deposit.
    assert_eq!(browser.change(lookup, csrf, "").headers()["location"], path);
    (path.to_owned(), csrf.to_owned())
}

#[test]
fn staff_manage_versions_while_the_server_holds_the_institution() {
    let fixture = institution();
    accounts(fixture.path());
    let (server, host, _) = start_http(fixture.path());
    let mut browser = Browser::new(host);
    browser.sign_in("reader");
    status(&browser.request(ROOT, None), 403);
    browser.sign_in("cataloguer");
    let (path, csrf) = start_deposit(&browser);
    let (path, csrf) = (path.as_str(), csrf.as_str());
    let (_, deposit) = path.rsplit_once('/').unwrap();
    let public = format!("/repository/{deposit}");
    status(&browser.request(&public, None), 404);
    prepare_files_and_collections(&browser, path, csrf);
    let page = browser.request(path, None);
    assert!(page.body().contains("<li class=\"desk-pill\">Theses</li>"));
    assert!(page.body().contains("No version uploaded yet."));
    let file = page
        .body()
        .split_once("/upload\"")
        .unwrap()
        .0
        .rsplit_once("/files/")
        .unwrap()
        .1;
    let endpoint = format!("{path}/files/{file}/upload");
    let operation = input(page.body(), "operation");
    let send = |token, op, expected, bytes, ending| {
        browser.request(
            &endpoint,
            Some((
                "multipart/form-data; boundary=test",
                &multipart(token, op, expected, bytes, ending),
            )),
        )
    };
    let end = "\r\n--test--\r\n";
    status(&send("bad", operation, "0", "broken", end), 403);
    status(&send(csrf, operation, "0", "broken", ""), 400);
    status(
        &send(
            csrf,
            operation,
            "0",
            "extra",
            "\r\n--test\r\nContent-Disposition: form-data; name=\"extra\"\r\n\r\nignored\r\n--test--\r\n",
        ),
        400,
    );
    status(&browser.change(path, csrf, "action=publish"), 409);
    status(&send(csrf, operation, "0", "first", end), 303);
    status(&send(csrf, operation, "0", "first", end), 303);
    status(&send(csrf, operation, "0", "different", end), 409);
    let page = browser.request(path, None);
    let next = input(page.body(), "operation");
    status(&send(csrf, next, "0", "revised", end), 409);
    status(&send(csrf, next, "1", "revised", end), 303);
    status(&browser.change(path, csrf, "action=publish"), 303);
    history(
        &browser,
        path,
        file,
        &[("2", "current", true), ("1", "older", false)],
    );
    status(&browser.request(&public, None), 200);
    status(
        &browser.request(&format!("{public}/files/{file}/versions/1"), None),
        404,
    );
    let download = format!("{path}/files/{file}/download?seq=1");
    let historic = browser.request(&download, None);
    status(&historic, 200);
    assert_eq!(historic.body(), "first");
    assert_eq!(historic.headers()["cache-control"], "no-store");
    let retire = format!("action=retire&file={file}&seq=2");
    status(&browser.change(path, csrf, &retire), 409);
    status(
        &browser.change(path, csrf, &format!("{retire}&together=yes")),
        303,
    );
    status(&browser.request(&public, None), 410);
    history(
        &browser,
        path,
        file,
        &[("2", "withdrawn", false), ("1", "older", false)],
    );
    assert_eq!(
        browser
            .request(&format!("{path}/files/{file}/download?seq=2"), None)
            .body(),
        "revised"
    );
    browser.sign_in("reader");
    status(&browser.request(&download, None), 403);
    refusals_in_the_frame(&mut browser, path);
    drop(server);
    verify_audit(fixture.path());
}

/// The deposit screens refuse in the staff frame, and say what it takes to pass.
fn refusals_in_the_frame(browser: &mut Browser, path: &str) {
    for screen in [path, "/equipe/acervo/instancia/1/deposito"] {
        let refused = browser.opened(screen);
        status(&refused, 403);
        assert!(refused.body().contains("id=\"staff-bar\""), "{screen}");
        assert!(
            (refused.body()).contains("The account reader does not have the permission"),
            "{screen}"
        );
        assert!((refused.body()).contains("asks for"), "{screen}");
    }
    browser.sign_in("cataloguer");
    let nothing = browser.opened(&format!("{ROOT}/{:032x}", 7));
    status(&nothing, 404);
    assert!(nothing.body().contains("id=\"staff-bar\""));
}

#[test]
fn staff_order_files_and_see_that_a_print_instance_gets_a_digital_copy() {
    // deposit.md, stage 5, items 18 and 19.
    let fixture = institution();
    accounts(fixture.path());
    let db = rusqlite::Connection::open(fixture.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT OR IGNORE INTO ontology_names (name) VALUES ('Print');
         INSERT INTO entity_classes (subject_kind, subject_id, position, class)
             SELECT 3, 1, 0, id FROM ontology_names WHERE name = 'Print';",
    )
    .unwrap();
    drop(db);
    let (server, host, _) = start_http(fixture.path());
    let mut browser = Browser::new(host);
    browser.sign_in("cataloguer");
    let (path, csrf) = start_deposit(&browser);
    let (path, csrf) = (path.as_str(), csrf.as_str());
    let page = browser.request(path, None);
    assert!(page.body().contains("its files are a digital copy of it"));
    for name in ["Data", "Appendix"] {
        let form = format!("action=file&name={name}&role=supplement&access=public");
        status(&browser.change(path, csrf, &form), 303);
    }
    // A new file goes last among its role, whatever its label.
    assert_eq!(labels(&browser, path), ["Data", "Appendix"]);
    let body = browser.request(path, None).into_body();
    let appendix = body
        .split_once("<h3>Appendix</h3>")
        .unwrap()
        .1
        .split_once("name=\"file\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    status(
        &browser.change(path, csrf, &format!("action=later&file={appendix}")),
        409,
    );
    status(
        &browser.change(path, csrf, &format!("action=earlier&file={appendix}")),
        303,
    );
    assert_eq!(labels(&browser, path), ["Appendix", "Data"]);
    drop(server);
    let moves: i64 = open(fixture.path())
        .readers()
        .read(|conn| {
            conn.query_row(
                "SELECT count(*) FROM audit_log WHERE kind='repository.move'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(moves, 1);
}

/// The file labels of the deposit screen, in order.
fn labels(browser: &Browser, path: &str) -> Vec<String> {
    browser
        .request(path, None)
        .body()
        .split("<h3>")
        .skip(1)
        .filter_map(|part| part.split_once("</h3>"))
        .map(|(label, _)| label.to_owned())
        .filter(|label| label != "Add logical file")
        .collect()
}

/// The file's version table on the deposit screen (deposit.md, stage 5, item 19): newest
/// first, each row with its status, uploader and its own download, and a withdrawal only
/// for versions still in force, asking to withdraw the deposit too on the current public
/// primary file of a published deposit. No form asks for a typed version number.
fn history(browser: &Browser, path: &str, file: &str, expected: &[(&str, &str, bool)]) {
    let page = browser.request(path, None);
    let body = page.body();
    assert!(!body.contains("type=\"number\""), "{body}");
    let rows: Vec<&str> = body
        .split("<tr class=\"desk-version ")
        .skip(1)
        .map(|row| row.split_once("</tr>").unwrap().0)
        .collect();
    assert_eq!(rows.len(), expected.len(), "{body}");
    for (row, (seq, status, together)) in rows.iter().zip(expected) {
        assert!(row.starts_with(&format!("desk-status-{status}\"")), "{row}");
        assert!(row.contains(&format!(">{seq}</th>")), "{row}");
        assert!(row.contains(">cataloguer</td>"), "{row}");
        assert!(
            row.contains(&format!("{path}/files/{file}/download?seq={seq}\"")),
            "{row}"
        );
        let withdrawable = *status != "withdrawn";
        assert_eq!(row.contains("value=\"retire\""), withdrawable, "{row}");
        assert_eq!(row.contains("name=\"together\""), *together, "{row}");
    }
}

fn verify_audit(path: &Path) {
    let store = open(path);
    let (uploads, reads): (i64, i64) = store
        .readers()
        .read(|conn| {
            conn.query_row(
                "SELECT count(*) FILTER(WHERE kind='repository.version'),
                    count(*) FILTER(WHERE kind='repository.download')
             FROM audit_log WHERE actor=(SELECT id FROM staff_accounts WHERE login='cataloguer')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!((uploads, reads), (2, 2));
    store.shutdown().unwrap();
}

#[test]
fn disconnected_upload_releases_the_slot_and_preserves_the_restricted_version() {
    use std::{
        io::{Read as _, Write as _},
        net::TcpStream,
        time::{Duration, Instant},
    };
    let fixture = institution();
    let data = fixture.path();
    accounts(data);
    let deposit = run(data, &["draft", "1"]);
    let file = run(
        data,
        &["add-file", &deposit, "Consent", "administrative", "staff"],
    );
    super::upload(data, &deposit, &file, 1, None, b"original");
    let (_server, host, _) = start_http(data);
    let mut browser = Browser::new(host);
    browser.sign_in("cataloguer");
    let path = format!("{ROOT}/{deposit}");
    let endpoint = format!("{path}/files/{file}/upload");
    let page = browser.request(&path, None);
    let csrf = input(page.body(), "csrf");
    let operation = input(page.body(), "operation");
    let partial = multipart(csrf, operation, "1", &"x".repeat(16 * 1024), "");
    let addr = browser.host.strip_prefix("http://").unwrap();
    let mut socket = TcpStream::connect(addr).unwrap();
    write!(socket,"POST {endpoint} HTTP/1.1\r\nHost: {addr}\r\nCookie: {}\r\nContent-Type: multipart/form-data; boundary=test\r\nContent-Length: {}\r\n\r\n{partial}",browser.session,partial.len()+1000).unwrap();
    let staging = data.join("repository/staging");
    let deadline = Instant::now() + Duration::from_secs(30);
    while staging.read_dir().unwrap().next().is_none() {
        assert!(
            Instant::now() < deadline,
            "the upload did not enter staging"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let complete = multipart(csrf, operation, "1", "replacement", "\r\n--test--\r\n");
    let retry = || {
        browser.request(
            &endpoint,
            Some(("multipart/form-data; boundary=test", &complete)),
        )
    };
    status(&retry(), 503);
    // A busy refusal still reads the short body that follows its headers, so the
    // answer is not lost to a reset (Windows clients dropped it) and the
    // connection stays usable.
    let mut kept = TcpStream::connect(addr).unwrap();
    kept.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let head = format!(
        "POST {endpoint} HTTP/1.1\r\nHost: {addr}\r\nCookie: {}\r\nContent-Type: multipart/form-data; boundary=test\r\nContent-Length: {}\r\n\r\n",
        browser.session,
        complete.len()
    );
    let mut answers = String::new();
    for _ in 0..2 {
        kept.write_all(head.as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        kept.write_all(complete.as_bytes()).unwrap();
        let mut buffer = [0; 4096];
        let read = kept.read(&mut buffer).unwrap();
        answers.push_str(&String::from_utf8_lossy(buffer.get(..read).unwrap()));
    }
    assert_eq!(answers.matches("HTTP/1.1 503").count(), 2, "{answers}");
    assert_eq!(
        browser
            .request(&format!("{path}/files/{file}/download?seq=1"), None)
            .body(),
        "original"
    );
    drop(socket);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let result = retry();
        if result.status() != 503 {
            status(&result, 303);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the cancelled upload still owns the slot"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(staging.read_dir().unwrap().next().is_none());
    assert_eq!(
        browser
            .request(&format!("{path}/files/{file}/download?seq=2"), None)
            .body(),
        "replacement"
    );
    status(
        &browser.request(
            &format!("/repository/{deposit}/files/{file}/versions/2"),
            None,
        ),
        404,
    );
}

#[test]
fn the_repository_scope_is_the_catalog_listing_with_a_deposit_filter() {
    let fixture = institution();
    accounts(fixture.path());
    let (server, host, _) = start_http(fixture.path());
    let mut browser = Browser::new(host);
    let location = |response: &Response| {
        status(response, 303);
        response.headers()["location"].to_str().unwrap().to_owned()
    };
    browser.sign_in("reader");
    status(
        &browser.request("/equipe/busca?escopo=repositorios&q=thesis", None),
        403,
    );
    browser.sign_in("cataloguer");
    // The bar's search gains `deposit:any`, keeps a state it names, and the Catalog scope
    // drops it (deposit.md, stage 5, item 15).
    let sent = location(&browser.request("/equipe/busca?escopo=repositorios&q=thesis", None));
    assert_eq!(sent, "/equipe/acervo?q=thesis&f=deposit%3Aany");
    assert_eq!(
        location(&browser.request("/equipe/busca?escopo=repositorios&q=", None)),
        "/equipe/acervo?q=&f=deposit%3Aany"
    );
    assert_eq!(
        location(&browser.request(
            "/equipe/busca?escopo=repositorios&q=thesis&f=deposit%3Adraft",
            None
        )),
        "/equipe/acervo?q=thesis&f=deposit%3Adraft"
    );
    assert_eq!(
        location(&browser.request(
            "/equipe/busca?escopo=acervo&q=thesis&f=deposit%3Adraft",
            None
        )),
        "/equipe/acervo?q=thesis"
    );
    // The listing arrives in the Repository scope, with the states as segmented buttons
    // and no chip for the deposit filter.
    let page = browser.request(&sent, None);
    status(&page, 200);
    let body = page.body();
    // The page carries the header of its scope and search (interface §22 item 15).
    let bar = browser.bar_for(
        "/equipe/barra?escopo=repositorios&q=thesis&f=deposit%3Aany",
        &sent,
    );
    assert!(body.contains(&bar));
    let states = body
        .split_once("class=\"work-lists deposit-states\"")
        .unwrap()
        .1
        .split_once("</nav>")
        .unwrap()
        .0;
    assert!(states.contains(
        "href=\"/equipe/acervo?q=thesis&#38;f=deposit%3Aany\" aria-current=\"page\">Any state</a>"
    ));
    for (value, name) in [
        ("draft", "Draft"),
        ("published", "Published"),
        ("withdrawn", "Withdrawn"),
    ] {
        assert!(
            states.contains(&format!(
                "href=\"/equipe/acervo?q=thesis&#38;f=deposit%3A{value}\">{name}</a>"
            )),
            "{states}"
        );
    }
    assert!(
        !body
            .split("class=\"chip chip-filter\"")
            .skip(1)
            .any(|chip| chip
                .split_once("</a>")
                .unwrap()
                .0
                .contains("Digital deposit"))
    );
    // The panel holds the state as its group, chosen, rather than as a hidden field
    // (item 22).
    assert!(
        body.contains("<input type=\"radio\" name=\"f\" value=\"deposit:any\" checked> Any state")
    );
    let panel = body.split_once("id=\"advanced-panel\"").unwrap().1;
    let panel = panel.split_once("</section>").unwrap().0;
    assert!(!panel.contains("type=\"hidden\" name=\"f\" value=\"deposit:any\""));
    // The plain listing stays in the Catalog scope.
    let catalog = browser.request("/equipe/acervo?q=thesis", None);
    let bar = browser.bar_for(
        "/equipe/barra?escopo=acervo&q=thesis",
        "/equipe/acervo?q=thesis",
    );
    assert!(catalog.body().contains(&bar));
    assert!(!catalog.body().contains("deposit-states"));
    bar_in_the_repository_scope(&browser);
    drop(server);
}

/// The bar shows the Repository scope chosen and ready, with the advanced search button,
/// and the Repositories module leads to it.
fn bar_in_the_repository_scope(browser: &Browser) {
    // The bar shows the scope chosen and ready, with the advanced search button.
    let bar = browser.request(
        "/equipe/barra?escopo=repositorios&q=thesis&f=deposit%3Aany",
        None,
    );
    let bar = bar.body();
    let scope = bar
        .split_once("value=\"repositorios\"")
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .0;
    assert!(
        scope.contains(" checked") && !scope.contains("disabled"),
        "{scope}"
    );
    assert!(bar.contains("value=\"thesis\""));
    assert!(bar.contains("name=\"f\" value=\"deposit:any\""));
    let filter = bar
        .split_once("class=\"search-filter\"")
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .0;
    assert!(!filter.contains("hidden"), "{filter}");
    assert!(bar.contains("href=\"/equipe/modulo/repositorio\""));
}

#[test]
fn the_canvas_offers_a_deposit_and_draws_its_digital_files_card() {
    let fixture = institution();
    accounts(fixture.path());
    let (server, host, _) = start_http(fixture.path());
    let mut browser = Browser::new(host);
    browser.sign_in("cataloguer");
    let listing = "/equipe/acervo?q=";
    let offer = "action=\"/equipe/acervo/instancia/1/deposito\"";
    let page = browser.request(listing, None);
    assert!(page.body().contains(offer));
    assert!(!page.body().contains("class=\"digital-card\""));
    let moved = browser.request(ROOT, None);
    status(&moved, 308);
    assert_eq!(
        moved.headers()["location"],
        "/equipe/acervo?f=deposit%3Aany"
    );
    status(
        &browser.request("/equipe/acervo/instancia/1/deposito/arquivos", None),
        404,
    );
    // "+ Digital files" starts the draft; the card replaces the offer.
    let csrf = input(page.body(), "csrf");
    let draft = browser.change("/equipe/acervo/instancia/1/deposito", csrf, "");
    let path = draft.headers()["location"].to_str().unwrap().to_owned();
    let page = browser.request(listing, None);
    let body = page.body();
    assert!(!body.contains(offer));
    let card = body
        .split_once(
            "<li class=\"digital-card\" data-parent=\"i1\" data-cord-label=\"digital copy\">",
        )
        .unwrap()
        .1
        .split_once("</li>")
        .unwrap()
        .0;
    assert!(card.contains("Digital files</strong> <span class=\"digital-state\">Draft</span>"));
    assert!(card.contains("hx-get=\"/equipe/acervo/instancia/1/deposito/arquivos\""));
    let files = browser.request("/equipe/acervo/instancia/1/deposito/arquivos", None);
    assert!(files.body().contains("No files yet"));
    // A file with a current version shows its format, size and download address.
    status(
        &browser.change(
            &path,
            csrf,
            "action=file&name=Full text&role=primary&access=staff",
        ),
        303,
    );
    let screen = browser.request(&path, None);
    let file = screen
        .body()
        .split_once("/upload\"")
        .unwrap()
        .0
        .rsplit_once("/files/")
        .unwrap()
        .1
        .to_owned();
    let upload = browser.request(
        &format!("{path}/files/{file}/upload"),
        Some((
            "multipart/form-data; boundary=test",
            &multipart(
                csrf,
                input(screen.body(), "operation"),
                "0",
                "first",
                "\r\n--test--\r\n",
            ),
        )),
    );
    status(&upload, 303);
    let files = browser.request("/equipe/acervo/instancia/1/deposito/arquivos", None);
    let files = files.body();
    assert!(files.contains("<span class=\"digital-file-label\">Full text</span>"));
    assert!(files.contains("Primary · <span class=\"digital-file-staff\">Staff only</span>"));
    assert!(files.contains("PDF · 5 B"), "{files}");
    assert!(files.contains(&format!("href=\"{path}/files/{file}/download?seq=1\"")));
    assert!(files.contains("href=\"/equipe/acervo/instancia/1/deposito\""));
    staff_view(&browser, &path, &file, files);
    // "New → Digital deposit" opens the catalog with a notice.
    let bar = browser.request("/equipe/barra?escopo=acervo", None);
    assert!(bar.body().contains("href=\"/equipe/acervo?novo=deposito\""));
    let notice = browser.request("/equipe/acervo?novo=deposito", None);
    assert!(
        notice
            .body()
            .contains("<p class=\"catalog-notice\" role=\"status\">To start a digital deposit")
    );
    // A reader sees neither the offer nor the card.
    browser.sign_in("reader");
    let page = browser.request(listing, None);
    assert!(!page.body().contains("digital-card") && !page.body().contains(offer));
    drop(server);
}

/// "View" in the card asks the staff route for the file inline, which only the record page's
/// own origin may frame, with one range honoured (deposit.md, stage 5, items 13, 14 and 16).
fn staff_view(browser: &Browser, path: &str, file: &str, card: &str) {
    let view = format!("{path}/files/{file}/download?seq=1&view=1");
    assert!(card.contains(&format!(
        "href=\"{}\" data-card-viewer=\"document\" data-label=\"Full text\"",
        view.replace('&', "&#38;")
    )));
    assert!(card.contains("<div class=\"digital-viewer\" hidden>"));
    let shown = browser.request(&view, None);
    status(&shown, 200);
    let header = |name: &str| shown.headers()[name].to_str().unwrap().to_owned();
    assert_eq!(header("content-type"), "application/pdf");
    assert!(header("content-disposition").starts_with("inline;"));
    assert_eq!(header("x-frame-options"), "SAMEORIGIN");
    assert!(header("content-security-policy").contains("frame-ancestors 'self'"));
    assert_eq!(shown.body(), "first");
    let saved = browser.request(&format!("{path}/files/{file}/download?seq=1"), None);
    assert!(
        saved.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    assert_eq!(saved.headers()["x-frame-options"], "DENY");
    let url = format!("{}{view}", browser.host);
    let part = browser
        .agent
        .get(url)
        .header("Cookie", &browser.session)
        .header("Range", "bytes=1-3")
        .call()
        .unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(part.into_body().read_to_string().unwrap(), "irs");
}

#[test]
fn the_repository_scope_panel_offers_the_state_the_collection_and_the_format() {
    // deposit.md, stage 5, item 22.
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let pdf = run(d, &["add-file", &deposit, "PDF", "primary", "public"]);
    upload_as(d, &deposit, &pdf, (1, None), b"%PDF-1.7", "application/pdf");
    let collection = run(d, &["collection", "Herbarium sheets"]);
    run(d, &["join", &deposit, &collection]);
    run(d, &["publish", &deposit]);
    accounts(d);
    let (server, host, _) = start_http(d);
    let mut browser = Browser::new(host);
    browser.sign_in("cataloguer");
    let panel_of = |path: &str| -> String {
        let page = browser.request(path, None);
        status(&page, 200);
        let body = page.body();
        let panel = body.split_once("id=\"advanced-panel\"").unwrap().1;
        panel.split_once("</section>").unwrap().0.to_owned()
    };
    let scope = "/equipe/acervo?q=&f=deposit%3Apublished&advanced=1";
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let panel = loop {
        let panel = panel_of(scope);
        if panel.contains("digital_collection:") {
            break panel;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "deposit did not reach the index"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    // The state: one choice among every state, the current one chosen, without counts.
    for (value, name, checked) in [
        ("any", "Any state", ""),
        ("draft", "Draft", ""),
        ("published", "Published", " checked"),
        ("withdrawn", "Withdrawn", ""),
    ] {
        assert!(
            panel.contains(&format!(
                "<input type=\"radio\" name=\"f\" value=\"deposit:{value}\"{checked}> {name}</label>"
            )),
            "{panel}"
        );
    }
    assert!(panel.contains("Deposit state"));
    // The digital collection by its name, and the format, with their counts.
    assert!(panel.contains(&format!(
        "value=\"digital_collection:{collection}\" data-label=\"Digital collection: Herbarium sheets\"> Herbarium sheets <span class=\"facet-count\">1</span>"
    )), "{panel}");
    assert!(panel.contains(
        "value=\"file_format:pdf\" data-label=\"File format: PDF\"> PDF <span class=\"facet-count\">1</span>"
    ), "{panel}");
    // Clearing keeps the Repository scope.
    assert!(
        panel.contains("href=\"/equipe/acervo?q=&#38;f=deposit%3Apublished&#38;advanced=1\""),
        "{panel}"
    );
    // A chosen collection's chip names it.
    let chosen = browser.request(
        &format!("/equipe/acervo?q=&f=deposit%3Aany&f=digital_collection%3A{collection}"),
        None,
    );
    let chip = chosen
        .body()
        .split_once("class=\"chip chip-filter\"")
        .unwrap()
        .1
        .split_once("</a>")
        .unwrap()
        .0;
    assert!(chip.contains("Herbarium sheets"), "{chip}");
    // The Catalog scope has no Repository group.
    let catalog = panel_of("/equipe/acervo?q=thesis&advanced=1");
    assert!(!catalog.contains("deposit:") && !catalog.contains("digital_collection:"));
    assert!(!catalog.contains("file_format:"));
    drop(server);
}
