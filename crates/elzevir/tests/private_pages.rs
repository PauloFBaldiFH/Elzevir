// SPDX-License-Identifier: GPL-3.0-or-later
//! Nothing of a patron stays in the browser: every answer of the private areas says
//! `Cache-Control: no-store`, and signing out clears the cache
//! (docs/specs/circulation/lgpd.md, items 17 and 18; evolution roadmap item W1-17).
//! Through the running server, over every route the web crate declares.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Cpf, Enrolment};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

/// The private-area answers that are files without patron data and set a policy of their
/// own (lgpd.md, item 17). Anything else under a private area must say `no-store`.
const OWN_POLICY: [(&str, &str); 1] = [("/equipe/acervo/relatores", "private, max-age=86400")];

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

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    // A download may not be text; the headers and the pages checked here are.
    String::from_utf8_lossy(&response).into_owned()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// An account with every permission, a branch, a category and the patron Ana Silva.
/// Returns Ana's id.
fn library(data: &Path) -> i64 {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "all".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into(),
        }),
    );
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(ana)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            cpf: Some(Cpf::parse("529.982.247-25").unwrap()),
            date_of_birth: None,
            email: Some("ana@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    store.shutdown().unwrap();
    ana.0
}

fn between<'a>(text: &'a str, before: &str, after: char) -> &'a str {
    text.split_once(before)
        .unwrap()
        .1
        .split_once(after)
        .unwrap()
        .0
}

fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
    response
        .split("\r\n\r\n")
        .next()
        .unwrap()
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(": ")?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
}

/// Signs in and returns the `Cookie:` header line of the session and its form token.
fn sign_in(address: SocketAddr) -> (String, String) {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "login=all&password=synthetic-password&csrf={}",
            between(&page, "name=\"csrf\" value=\"", '"')
        ),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    let session = signed
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .starts_with("set-cookie: elzevir_session=")
                .then(|| between(line, ": ", ';').to_owned())
        })
        .unwrap();
    let session = format!("Cookie: {session}\r\n");
    let home = request(address, "GET", "/equipe/acervo", &session, "");
    let csrf = between(&home, "name=\"csrf\" value=\"", '"').to_owned();
    (session, csrf)
}

/// Every address the web crate routes: the text after `.route(` and each address kept in
/// a constant, with `1` in place of each parameter.
fn routed_addresses() -> BTreeSet<String> {
    fn walk(directory: &Path, found: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for marker in [".route(", ": &str = "] {
                    for rest in source.split(marker).skip(1) {
                        let Some(address) = rest.trim_start().strip_prefix("\"/") else {
                            continue;
                        };
                        let address = address.split('"').next().unwrap();
                        found.insert(filled(&format!("/{address}")));
                    }
                }
            }
        }
    }
    let mut found = BTreeSet::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../elzevir-web/src"),
        &mut found,
    );
    found
}

/// `address` with `1` for each `{parameter}`.
fn filled(address: &str) -> String {
    let mut filled = String::new();
    let mut rest = address;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        filled.push('1');
        rest = after.split_once('}').map_or("", |(_, rest)| rest);
    }
    filled.push_str(rest);
    filled
}

fn is_private(address: &str) -> bool {
    ["/equipe", "/conta", "/api/v1/patron"].iter().any(|area| {
        address
            .strip_prefix(area)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
    })
}

#[test]
fn every_private_route_answers_no_store_signed_in_or_not() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (session, _) = sign_in(address);
    let addresses = routed_addresses();
    let private: Vec<&String> = addresses.iter().filter(|a| is_private(a)).collect();
    // The scan found the routes: the three areas, and the record at the centre of them.
    assert!(private.len() > 300, "{}", private.len());
    for known in [
        "/equipe/leitores/1",
        "/equipe/leitores",
        "/equipe/circulacao/devolucao",
        "/conta",
        "/conta/historico",
        "/api/v1/patron/loans",
    ] {
        assert!(addresses.contains(known), "{known}");
    }
    let mut own_policy = BTreeSet::new();
    for path in private {
        for (who, cookie) in [("signed in", session.as_str()), ("no session", "")] {
            let response = request(address, "GET", path, cookie, "");
            let policy = header(&response, "cache-control").unwrap_or_default();
            if policy.split(',').any(|part| part.trim() == "no-store") {
                continue;
            }
            assert!(
                OWN_POLICY.contains(&(path.as_str(), policy)),
                "GET {path} ({who}) answered Cache-Control {policy:?}"
            );
            own_policy.insert(path.as_str());
        }
    }
    // Each exception is still there: the list names nothing that no longer applies.
    assert_eq!(
        own_policy.into_iter().collect::<Vec<_>>(),
        OWN_POLICY.map(|(path, _)| path)
    );
    drop(server);
}

#[test]
fn the_patron_record_and_its_fragments_are_never_stored() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let (session, csrf) = sign_in(address);
    let form = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    let no_store = |response: &str| {
        assert_eq!(
            header(response, "cache-control"),
            Some("no-store"),
            "{response}"
        );
    };

    let record = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}"),
        &session,
        "",
    );
    assert!(record.starts_with("HTTP/1.0 200 "), "{record}");
    assert!(record.contains("Silva"));
    no_store(&record);
    // The fragments HTMX asks for: the search and the staff bar.
    let htmx = format!("{session}HX-Request: true\r\n");
    let found = request(address, "GET", "/equipe/leitores?q=silva", &htmx, "");
    assert!(found.contains("Silva"), "{found}");
    no_store(&found);
    no_store(&request(address, "GET", "/equipe/barra", &htmx, ""));
    // The route that reveals the CPF keeps the header it already had.
    let revealed = request(
        address,
        "POST",
        &format!("/equipe/leitores/{ana}/cpf"),
        &form,
        &format!("csrf={csrf}"),
    );
    assert!(revealed.contains("529.982.247-25"), "{revealed}");
    no_store(&revealed);
    // The export of the patron's data, a download.
    let export = request(
        address,
        "POST",
        &format!("/equipe/leitores/{ana}/exportar"),
        &form,
        &format!("csrf={csrf}"),
    );
    assert!(export.starts_with("HTTP/1.0 200 "), "{export}");
    assert!(
        header(&export, "cache-control").is_some_and(|policy| policy.contains("no-store")),
        "{export}"
    );
    // Refusals, redirects to the sign-in page and addresses that do not exist.
    no_store(&request(
        address,
        "GET",
        "/equipe/leitores/999999",
        &session,
        "",
    ));
    no_store(&request(
        address,
        "GET",
        "/equipe/nothing-here",
        &session,
        "",
    ));
    let expired = request(address, "GET", &format!("/equipe/leitores/{ana}"), "", "");
    assert!(expired.starts_with("HTTP/1.0 303 "), "{expired}");
    no_store(&expired);
    // An address nobody declared public is private.
    no_store(&request(address, "GET", "/a-new-area", "", ""));

    // The public catalogue and the static files keep their own policies.
    // (The home sets `no-store` itself, for the patron panel.)
    for path in [
        "/search?q=silva",
        "/static/elzevir.css",
        "/api/v1/search?q=silva",
    ] {
        let response = request(address, "GET", path, "", "");
        assert!(
            !header(&response, "cache-control").is_some_and(|policy| policy.contains("no-store")),
            "{path}: {response}"
        );
        assert!(!response.contains("Silva"), "{path}");
    }
    drop(server);
}

#[test]
fn signing_out_clears_the_cache() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (session, csrf) = sign_in(address);
    let form = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    // Only signing out clears: an ordinary page does not.
    let page = request(address, "GET", "/equipe/acervo", &session, "");
    assert_eq!(header(&page, "clear-site-data"), None);
    let out = request(
        address,
        "POST",
        "/equipe/logout",
        &form,
        &format!("csrf={csrf}"),
    );
    assert!(out.starts_with("HTTP/1.0 303 "), "{out}");
    assert_eq!(header(&out, "clear-site-data"), Some("\"cache\""));
    assert_eq!(header(&out, "cache-control"), Some("no-store"));
    // The session is over: the record asks for a sign-in again.
    let after = request(address, "GET", "/equipe/leitores/1", &session, "");
    assert!(after.starts_with("HTTP/1.0 303 "), "{after}");
    // The patron's side answers the same, with or without a session to end.
    let patron = request(
        address,
        "POST",
        "/conta/sair",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        "",
    );
    assert_eq!(
        header(&patron, "clear-site-data"),
        Some("\"cache\""),
        "{patron}"
    );
    drop(server);
}
