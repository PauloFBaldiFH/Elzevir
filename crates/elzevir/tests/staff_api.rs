// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff API and the page of the accounts of other systems, through the running server
//! (docs/specs/operations/staff-api.md): the test is the other system. Everybody is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use base64::Engine as _;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::modules::{ModuleCommand, ModuleSettings};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileName, StaffProfiles};
use elzevir_data::module::Module;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{Server, between, request, sign_in, start};
use serde_json::{Value, json};

const PASSWORD: &str = "synthetic-password";
const LIST: &str = "/equipe/admin/contas-de-sistema";
const NEW: &str = "/equipe/admin/contas-de-sistema/nova";
const TOKENS: &str = "/api/v1/staff/tokens";
const ACCOUNT: &str = "/api/v1/staff/account";
const CONTRACT: &str = "/api/v1/staff/openapi.json";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// A library where `ana` keeps the staff accounts, with one profile for the other systems, and
/// the module `on` or off.
fn library(data: &Path, on: bool) -> (Server, SocketAddr) {
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let create = StaffCommand::Create {
        login: "ana".to_owned(),
        password_hash: hash_password(PASSWORD).unwrap(),
        permissions: [Permission::StaffAccounts, Permission::StaffInterface].into(),
    };
    let sent = store.submit(WriteCommand::Staff(create));
    sent.unwrap().wait().unwrap();
    let profile = ProfileCommand::Save {
        profile: None,
        name: ProfileName::new("Academic system").unwrap(),
        permissions: [Permission::StaffInterface].into(),
        second_factor: None,
        read: None,
    };
    StaffProfiles::change(&store, StaffId(1), profile).unwrap();
    if on {
        let command = ModuleCommand::Switch {
            module: Module::StaffApi,
            on,
            row_version: 0,
        };
        // The operating system account, as on the panel: `ana` does not have the modules.
        store.change_module(StaffId(0), command).unwrap();
    }
    drop(store);
    start(data)
}

#[track_caller]
fn header<'a>(answer: &'a str, name: &str) -> &'a str {
    running_server::header(answer, name).unwrap_or_else(|| panic!("no {name}: {answer}"))
}

#[track_caller]
fn status(answer: &str, expected: u16) {
    let start = format!("HTTP/1.0 {expected} ");
    assert!(answer.starts_with(&start), "{answer}");
}

fn body(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").unwrap().1
}

#[track_caller]
fn read(answer: &str) -> Value {
    serde_json::from_str(body(answer)).unwrap_or_else(|_| panic!("{answer}"))
}

/// The person at the screen.
struct Ana {
    address: SocketAddr,
    /// The header line of the session.
    cookie: String,
}

impl Ana {
    fn signs_in(address: SocketAddr) -> Self {
        let (cookie, _) = sign_in(address, "ana", PASSWORD);
        Self { address, cookie }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.cookie, "")
    }

    /// Sends the form of the page at `page` with `fields`.
    fn sends(&self, page: &str, fields: &str) -> String {
        let shown = self.get(page);
        let csrf = between(&shown, "name=\"csrf\" value=\"", '"');
        let head = format!("{}{FORM}", self.cookie);
        let fields = format!("csrf={csrf}&{fields}");
        request(self.address, "POST", page, &head, &fields)
    }

    /// The same, and the page it goes on to.
    #[track_caller]
    fn done(&self, page: &str, fields: &str) -> String {
        let answer = self.sends(page, fields);
        status(&answer, 303);
        self.get(header(&answer, "location"))
    }

    /// Creates the account of the academic system; its page.
    fn opens(&self) -> String {
        let fields = "nome=academic&para=Registers+who+enrolled&responsavel=IT+office\
                      &enderecos=&perfil=1&reach=everywhere";
        let answer = self.sends(NEW, fields);
        status(&answer, 303);
        header(&answer, "location").to_owned()
    }

    /// Makes a key: its identifier and its secret, shown once.
    fn makes_key(&self, page: &str) -> (String, String) {
        let shown = self.done(page, "acao=nova-chave&validade=1-year");
        let made = shown.split_once("<dl>").unwrap().1;
        let identifier = between(made, "<code>", '<').to_owned();
        let secret = between(made.split_once("</code>").unwrap().1, "<code>", '<').to_owned();
        assert!(!self.get(page).contains(&secret));
        (identifier, secret)
    }
}

/// Asks for a token as the standard says.
fn token(address: SocketAddr, identifier: &str, secret: &str) -> String {
    let pair = format!("{identifier}:{secret}");
    let pair = base64::engine::general_purpose::STANDARD.encode(pair);
    let head = format!("Authorization: Basic {pair}\r\n{FORM}");
    request(
        address,
        "POST",
        TOKENS,
        &head,
        "grant_type=client_credentials",
    )
}

/// Calls `path` with `token`.
fn calls(address: SocketAddr, method: &str, path: &str, token: &str) -> String {
    let head = format!("Authorization: Bearer {token}\r\n");
    request(address, method, path, &head, "")
}

fn on_record(data: &Path) -> Vec<(String, String, u16, bool)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.prepare("SELECT method, path, status, staff_id IS NOT NULL FROM system_calls ORDER BY id")
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn every_address_asks_who_calls_and_leaves_a_record() {
    let dir = tempfile::tempdir().unwrap();
    let (mut server, mut address) = library(dir.path(), true);
    let contract = request(address, "GET", CONTRACT, "", "");
    status(&contract, 200);
    let contract = read(&contract);
    let mut expected = Vec::new();
    for (path, methods) in contract["paths"].as_object().unwrap() {
        // Another minute, as far as the limit of who is not known goes: 60 calls.
        drop(server);
        (server, address) = start(dir.path());
        let ana = Ana::signs_in(address);
        for (method, described) in methods.as_object().unwrap() {
            let method = method.to_uppercase();
            if described["security"].as_array().unwrap().is_empty() {
                continue;
            }
            // Nobody, a token nobody gave, and a person signed in to the staff interface.
            let unknown = "Authorization: Bearer 0123456789\r\n".to_owned();
            for head in [String::new(), unknown, ana.cookie.clone()] {
                let fields = "grant_type=client_credentials";
                let answer = request(address, &method, path, &format!("{head}{FORM}"), fields);
                status(&answer, 401);
                assert_eq!(header(&answer, "cache-control"), "no-store");
                expected.push((method.clone(), path.clone(), 401, false));
            }
        }
        // Another method is not there, and is on record too.
        status(&request(address, "TRACE", path, "", ""), 405);
        expected.push(("TRACE".to_owned(), path.clone(), 405, false));
    }
    drop(server);
    assert!(expected.len() > 6);
    assert_eq!(on_record(dir.path()), expected);
}

/// It is an account, but nobody signs in with it.
#[track_caller]
fn nobody_signs_in_as_it(address: SocketAddr) {
    let fields = format!("login=academic&password={PASSWORD}");
    let page_in = request(address, "GET", "/equipe/login", "", "");
    let cookie = between(header(&page_in, "set-cookie"), "", ';').to_owned();
    let csrf = between(&page_in, "name=\"csrf\" value=\"", '"');
    let head = format!("Cookie: {cookie}\r\n{FORM}");
    let answer = request(
        address,
        "POST",
        "/equipe/login",
        &head,
        &format!("csrf={csrf}&{fields}"),
    );
    assert!(!answer.starts_with("HTTP/1.0 303 "), "{answer}");
}

#[test]
fn another_system_calls_with_its_key_until_somebody_stops_it() {
    let dir = tempfile::tempdir().unwrap();
    let (_server, address) = library(dir.path(), true);
    let ana = Ana::signs_in(address);
    let page = ana.opens();
    let shown = ana.get(&page);
    assert!(shown.contains("make a key"), "{shown}");
    let (identifier, secret) = ana.makes_key(&page);

    let given = token(address, &identifier, &secret);
    status(&given, 200);
    assert_eq!(header(&given, "cache-control"), "no-store");
    let given = read(&given);
    assert_eq!(given["token_type"], "Bearer");
    assert_eq!(given["expires_in"], 3600);
    let bearer = given["access_token"].as_str().unwrap().to_owned();
    let account = calls(address, "GET", ACCOUNT, &bearer);
    status(&account, 200);
    let whole = json!({
        "name": "academic", "permissions": ["staff_interface"], "branches": null
    });
    assert_eq!(read(&account), whole);

    // The key by the form too, and a wrong secret, which the library sees.
    let fields = |secret: &str| {
        format!("grant_type=client_credentials&client_id={identifier}&client_secret={secret}")
    };
    status(
        &request(address, "POST", TOKENS, FORM, &fields(&secret)),
        200,
    );
    let wrong = request(address, "POST", TOKENS, FORM, &fields("wrong"));
    status(&wrong, 401);
    let unknown = token(address, "elz-0000000000000000", "wrong");
    status(&unknown, 401);
    assert_eq!(
        body(&wrong),
        body(&unknown),
        "neither says which one is wrong"
    );
    let shown = ana.get(&format!("{page}?chamadas=recusadas"));
    assert!(shown.contains("One refused call on record."), "{shown}");
    assert!(ana.get(&page).contains("4 calls on record."));

    nobody_signs_in_as_it(address);

    // Disabled, its token stops at once, and comes back with it.
    ana.done(&page, "acao=desativar");
    status(&calls(address, "GET", ACCOUNT, &bearer), 401);
    status(&token(address, &identifier, &secret), 401);
    ana.done(&page, "acao=ativar");
    status(&calls(address, "GET", ACCOUNT, &bearer), 200);

    // From another address than the ones it is given, nothing opens.
    let version = between(&ana.get(&page), "name=\"versao\" value=\"", '"').to_owned();
    let described = |networks: &str, version: &str| {
        format!(
            "acao=descrever&versao={version}&para=Registers&responsavel=IT&enderecos={networks}"
        )
    };
    ana.done(&page, &described("192.0.2.0%2F24", &version));
    let elsewhere = json!({"error": "forbidden", "reason": "address"});
    for answer in [
        calls(address, "GET", ACCOUNT, &bearer),
        token(address, &identifier, &secret),
    ] {
        status(&answer, 403);
        assert_eq!(read(&answer), elsewhere);
    }
    // Somebody with the page as it was before is told, and changes nothing.
    status(&ana.sends(&page, &described("", &version)), 409);
    status(&calls(address, "GET", ACCOUNT, &bearer), 403);
    let version = between(&ana.get(&page), "name=\"versao\" value=\"", '"').to_owned();
    ana.done(&page, &described("127.0.0.1", &version));
    status(&calls(address, "GET", ACCOUNT, &bearer), 200);

    // Its key ends, and the other one goes on.
    let (second, second_secret) = ana.makes_key(&page);
    ana.done(&page, &format!("acao=encerrar-chave&chave={identifier}"));
    status(&calls(address, "GET", ACCOUNT, &bearer), 401);
    status(&token(address, &second, &second_secret), 200);
    status(
        &ana.sends(&page, &format!("acao=encerrar-chave&chave={identifier}")),
        409,
    );

    // The History tells who did each thing, and never the secret.
    let id = page.rsplit('/').next().unwrap();
    let history = ana.get(&format!("/equipe/admin/perfis/contas/{id}/historico"));
    status(&history, 200);
    for line in [
        "Account of another system created",
        &format!("Key {identifier} made"),
        &format!("Key {identifier} ended"),
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
    let log = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let kept: i64 = log
        .query_row(
            "SELECT count(*) FROM audit_log WHERE command LIKE '%secret%' AND kind LIKE 'staff_api%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, 0);
}

#[test]
fn a_new_account_is_asked_for_what_it_lacks_and_keeps_what_was_typed() {
    let dir = tempfile::tempdir().unwrap();
    let (_server, address) = library(dir.path(), true);
    let ana = Ana::signs_in(address);
    let sent = "nome=academic&para=Registers+who+enrolled&responsavel=IT+office&perfil=1";
    let answer = ana.sends(NEW, sent);
    status(&answer, 422);
    assert!(answer.contains("choose in which branches"), "{answer}");
    assert!(answer.contains("value=\"Registers who enrolled\""));
    let answer = ana.sends(NEW, &format!("{sent}&reach=everywhere&enderecos=here"));
    status(&answer, 422);
    assert!(answer.contains("not a network address"), "{answer}");
    let page = ana.opens();
    assert!(ana.get(LIST).contains(&format!("href=\"{page}\"")));
    // A name somebody has.
    let answer = ana.sends(NEW, &format!("{sent}&reach=everywhere"));
    status(&answer, 422);
    assert!(
        answer.contains("already uses the login “academic”"),
        "{answer}"
    );
    // The page of a person's account leads here for one of another system, and not back.
    let id = page.rsplit('/').next().unwrap();
    let answer = ana.get(&format!("/equipe/admin/perfis/contas/{id}"));
    status(&answer, 303);
    assert_eq!(header(&answer, "location"), page);
    status(&ana.get(&format!("{LIST}/1")), 303);
    status(&ana.get("/equipe/admin/perfis/contas/1"), 200);
}

#[test]
fn with_the_module_off_there_is_no_such_address() {
    let dir = tempfile::tempdir().unwrap();
    let (_server, address) = library(dir.path(), false);
    let ana = Ana::signs_in(address);
    let never = request(address, "GET", "/api/v1/never", "", "");
    status(&never, 404);
    for path in [CONTRACT, TOKENS, ACCOUNT] {
        let answer = request(address, "GET", path, "", "");
        status(&answer, 404);
        assert_eq!(body(&answer), body(&never));
    }
    status(&ana.get(LIST), 404);
    assert!(!ana.get("/equipe/admin").contains(LIST));
    assert_eq!(on_record(dir.path()), []);
}
