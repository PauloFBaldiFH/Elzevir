// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron import from a Koha spreadsheet on its staff page, through the running server
//! (docs/specs/circulation/patron-sheet.md, item 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{CategoryChange, PatronCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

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

type Response = ureq::http::Response<String>;

fn request(address: SocketAddr, path: &str, cookie: &str, form: Option<&str>) -> Response {
    send(
        address,
        path,
        cookie,
        form.map(|body| ("application/x-www-form-urlencoded", body)),
    )
}

fn send(address: SocketAddr, path: &str, cookie: &str, form: Option<(&str, &str)>) -> Response {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_mins(1)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let method = if form.is_some() { "POST" } else { "GET" };
    let mut request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("http://{address}{path}"))
        .header("Host", "localhost");
    if !cookie.is_empty() {
        request = request.header("Cookie", cookie);
    }
    let response = match form {
        Some((kind, body)) => agent.run(request.header("Content-Type", kind).body(body).unwrap()),
        None => agent.run(request.body(()).unwrap()),
    }
    .unwrap_or_else(|e| panic!("{method} {path}: {e}"));
    let (parts, mut body) = response.into_parts();
    Response::from_parts(
        parts,
        body.read_to_string()
            .unwrap_or_else(|e| panic!("{method} {path}: {e}")),
    )
}

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A staff member who manages patrons and one who only lends; a branch and a category.
fn library(data: &Path) {
    let store = open(data);
    for (login, permission) in [
        ("pat", Permission::EditPatrons),
        ("circ", Permission::OperateDesk),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [
                    Permission::StaffInterface,
                    Permission::OperateDesk,
                    permission,
                ]
                .into(),
            }),
        );
    }
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }),
    );
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    store.shutdown().unwrap();
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn session_cookie(response: &Response, name: &str) -> String {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .find(|cookie| cookie.split_once('=').is_some_and(|(key, _)| key == name))
        .unwrap()
        .to_owned()
}

fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "/equipe/login", "", None);
    let cookie = session_cookie(&page, "elzevir_login_csrf");
    let form = format!(
        "login={login}&password=synthetic-password&csrf={}",
        csrf(page.body())
    );
    let signed = request(address, "/equipe/login", &cookie, Some(&form));
    assert_status(&signed, 303);
    session_cookie(&signed, "elzevir_session")
}

fn assert_status(response: &Response, expected: u16) {
    assert_eq!(response.status().as_u16(), expected, "{}", response.body());
}

const BOUNDARY: &str = "elzevir-sheet-boundary";

/// The form as the browser sends it, with the file last.
fn multipart(token: &str, confirm: &str, file: &str) -> String {
    multipart_with(token, confirm, &[], file)
}

/// The same form with `more` fields before the file.
fn multipart_with(token: &str, confirm: &str, more: &[(&str, &str)], file: &str) -> String {
    let mut body = String::new();
    let fields = [
        ("csrf", token),
        ("matchpoint", "cardnumber"),
        ("defaults", "branchcode=Central"),
        ("expiry", "kept"),
        ("confirm", confirm),
    ];
    for (name, value) in fields.iter().chain(more) {
        body.push_str("--");
        body.push_str(BOUNDARY);
        body.push_str("\r\nContent-Disposition: form-data; name=\"");
        body.push_str(name);
        body.push_str("\"\r\n\r\n");
        body.push_str(value);
        body.push_str("\r\n");
    }
    body.push_str("--");
    body.push_str(BOUNDARY);
    body.push_str(
        "\r\nContent-Disposition: form-data; name=\"file\"; filename=\"p.csv\"\r\nContent-Type: text/csv\r\n\r\n",
    );
    body.push_str(file);
    body.push_str("\r\n--");
    body.push_str(BOUNDARY);
    body.push_str("--\r\n");
    body
}

const SHEET: &str = "cardnumber,surname,firstname,categorycode,sort1\nS1,Lima,Ana,Adulto,x\nS2,,Bruno,Adulto,\nS3,Melo,Caio,Nenhuma,\n";

#[test]
fn the_staff_previews_then_imports_a_sheet() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let pat = sign_in(address, "pat");
    let circ = sign_in(address, "circ");
    assert_status(
        &request(address, "/equipe/leitores/planilha", &circ, None),
        403,
    );
    let page = request(address, "/equipe/leitores/planilha", &pat, None);
    assert_status(&page, 200);
    let token = csrf(page.body()).to_owned();
    let kind = format!("multipart/form-data; boundary={BOUNDARY}");

    let forged = multipart("wrong", "0", SHEET);
    let refused = send(
        address,
        "/equipe/leitores/planilha",
        &pat,
        Some((&kind, &forged)),
    );
    assert_status(&refused, 403);

    let preview = multipart(&token, "0", SHEET);
    let previewed = send(
        address,
        "/equipe/leitores/planilha",
        &pat,
        Some((&kind, &preview)),
    );
    assert_status(&previewed, 200);
    let body = previewed.body();
    assert!(body.contains("Preview: nothing was written"), "{body}");
    assert!(body.contains("<code>missing_criticals</code></td><td><code>surname</code>"));
    assert!(body.contains("<code>missing_criticals</code></td><td><code>categorycode</code>"));
    assert!(body.contains("<code>sort1</code>: 1"));
    // The report names lines and columns, never a value of the file.
    assert!(!body.contains("Lima") && !body.contains("Bruno"));
    let search = request(address, "/equipe/leitores?q=S1", &pat, None);
    assert_status(&search, 200);
    assert!(!search.body().contains("Lima"), "the preview wrote nothing");

    let import = multipart(&token, "1", SHEET);
    let imported = send(
        address,
        "/equipe/leitores/planilha",
        &pat,
        Some((&kind, &import)),
    );
    assert_status(&imported, 200);
    assert!(
        imported
            .body()
            .contains("<h2 id=\"sheet-result\">Imported</h2>")
    );
    // A card number found alone opens the record.
    let search = request(address, "/equipe/leitores?q=S1", &pat, None);
    assert_status(&search, 303);

    // A line that does not parse is refused alone, as Koha's `badparse`.
    let bad_line = multipart(&token, "0", "cardnumber,surname\n\"unclosed\n");
    let refused = send(
        address,
        "/equipe/leitores/planilha",
        &pat,
        Some((&kind, &bad_line)),
    );
    assert_status(&refused, 200);
    assert!(refused.body().contains("<code>badparse</code>"));
    // A header that does not parse leaves nothing to read.
    let broken = multipart(&token, "0", "\"cardnumber,surname\nS9,Lima\n");
    let unreadable = send(
        address,
        "/equipe/leitores/planilha",
        &pat,
        Some((&kind, &broken)),
    );
    assert_status(&unreadable, 422);
    drop(server);
}

/// A file that puts other passwords in place of the ones patrons have ends what those had
/// opened (docs/specs/opac/patron-account.md, item 63); one that keeps them ends nothing.
#[test]
fn a_sheet_that_replaces_passwords_signs_the_patrons_out() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let pat = sign_in(address, "pat");
    let page = request(address, "/equipe/leitores/planilha", &pat, None);
    let token = csrf(page.body()).to_owned();
    let kind = format!("multipart/form-data; boundary={BOUNDARY}");
    let import = |password: &str, more: &[(&str, &str)]| {
        let file = format!("cardnumber,surname,categorycode,password\nS1,Lima,Adulto,{password}\n");
        let form = multipart_with(&token, "1", more, &file);
        let sent = Some((kind.as_str(), form.as_str()));
        assert_status(&send(address, "/equipe/leitores/planilha", &pat, sent), 200);
    };
    import("leitura-antiga", &[]);
    let page = request(address, "/conta/entrar", "", None);
    let form = format!("csrf={}&card=S1&password=leitura-antiga", csrf(page.body()));
    let cookie = session_cookie(&page, "elzevir_patron_csrf");
    let entered = request(address, "/conta/entrar", &cookie, Some(&form));
    let reader = session_cookie(&entered, "elzevir_patron");
    import("leitura-nova-1", &[("overwrite", "1")]);
    assert_status(&request(address, "/conta", &reader, None), 200);
    import(
        "leitura-nova-1",
        &[("overwrite", "1"), ("overwrite_passwords", "1")],
    );
    assert_status(&request(address, "/conta", &reader, None), 303);
}
