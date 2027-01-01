// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's login under Administration, through the running server and a simulated
//! provider that speaks TLS (docs/specs/operations/institutional-login.md). Every person and
//! institution is fictional, and nothing leaves the machine.
#![expect(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]
// The program reads the certificates of the test by `SSL_CERT_FILE`, which only this system
// and its like obey.
#![cfg(target_os = "linux")]

mod institution_newcomers;
mod institution_only;
mod running_server;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use running_server::{Server, between, header, request, sign_in, start_where};
use serde_json::{Value, json};

const LIST: &str = "/equipe/admin/login-da-instituicao";
const PASSWORD: &str = "synthetic-password";
const SECRET: &str = "fictional-secret-123";
/// Where the staff open the library of the test.
const STAFF: &str = "https://desk.library.example";
/// Where the patrons do.
const PUBLIC: &str = "https://library.example";

/// The institution's login, on this machine.
struct Provider {
    issuer: String,
    key: EcdsaKeyPair,
    claims: Mutex<Value>,
    /// The last request for an answer.
    asked: Mutex<String>,
}

impl Provider {
    /// Starts it, and writes the certificate the program has to trust in `folder`.
    fn start(folder: &Path) -> Arc<Self> {
        let asked = rcgen::CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        let tls_key = rcgen::KeyPair::generate().unwrap();
        let certificate = asked.self_signed(&tls_key).unwrap();
        std::fs::write(folder.join("trusted.pem"), certificate.pem()).unwrap();
        let tls = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(tls_key.serialize_der()).into(),
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let random = SystemRandom::new();
        let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
        let provider = Arc::new(Self {
            issuer: format!(
                "https://localhost:{}",
                listener.local_addr().unwrap().port()
            ),
            key: EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, key.as_ref(), &random)
                .unwrap(),
            claims: Mutex::new(json!({})),
            asked: Mutex::default(),
        });
        let serving = Arc::clone(&provider);
        let tls = Arc::new(tls);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let connection = rustls::ServerConnection::new(Arc::clone(&tls)).unwrap();
                let mut stream = rustls::StreamOwned::new(connection, stream.unwrap());
                // A connection given up is not of the test.
                drop(serving.answer(&mut stream));
            }
        });
        provider
    }

    fn answer(&self, stream: &mut (impl Read + Write)) -> std::io::Result<()> {
        let mut reader = BufReader::new(&mut *stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if reader.read_line(&mut head)? == 0 {
                return Ok(());
            }
        }
        let length = head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, value)| value.parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let path = head.split(' ').nth(1).unwrap();
        let answer = match path {
            "/.well-known/openid-configuration" => self.document(),
            "/keys" => self.keys(),
            "/token" => {
                *self.asked.lock().unwrap() = head.clone() + std::str::from_utf8(&body).unwrap();
                json!({
                    "access_token": "fictional-access",
                    "token_type": "Bearer",
                    "id_token": self.token(),
                })
            }
            other => panic!("nobody asks {other}"),
        }
        .to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{answer}",
            answer.len()
        )?;
        stream.flush()
    }

    fn document(&self) -> Value {
        let at = |path: &str| format!("{}/{path}", self.issuer);
        json!({
            "issuer": self.issuer,
            "authorization_endpoint": at("auth"),
            "token_endpoint": at("token"),
            "jwks_uri": at("keys"),
            "response_types_supported": ["code"],
            "subject_types_supported": ["public"],
            "id_token_signing_alg_values_supported": ["ES256"],
            "end_session_endpoint": at("leave"),
        })
    }

    fn keys(&self) -> Value {
        // The mark of a whole point, and its two numbers of 32 bytes.
        let (x, y) = self.key.public_key().as_ref().split_at(1).1.split_at(32);
        json!({ "keys": [{
            "kty": "EC", "crv": "P-256", "use": "sig", "kid": "one",
            "x": URL_SAFE_NO_PAD.encode(x),
            "y": URL_SAFE_NO_PAD.encode(y),
        }]})
    }

    fn token(&self) -> String {
        let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let header = json!({ "alg": "ES256", "typ": "JWT", "kid": "one" });
        let text = format!("{}.{}", part(&header), part(&self.claims.lock().unwrap()));
        let signature = self
            .key
            .sign(&SystemRandom::new(), text.as_bytes())
            .unwrap();
        format!("{text}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()))
    }

    /// The person signs in there, for the attempt that has `nonce`.
    fn someone_signs_in(&self, nonce: &str, client: &str) {
        let now = Timestamp::now().as_second();
        *self.claims.lock().unwrap() = json!({
            "iss": self.issuer, "sub": "f3a1", "aud": client,
            "iat": now, "exp": now + 300, "auth_time": now, "nonce": nonce,
            "name": "Ana Fictícia", "email": "ana@ficticia.example",
            "email_verified": true, "preferred_username": "ana.f",
            "matricula": "2026001",
        });
    }
}

struct Person {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Person {
    fn of(address: SocketAddr, login: &str) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, path: &str, fields: &str) -> String {
        request(
            self.address,
            "POST",
            path,
            &format!(
                "{}Content-Type: application/x-www-form-urlencoded\r\n",
                self.session
            ),
            &format!("csrf={}&{fields}", self.csrf),
        )
    }

    /// Goes to the provider for its test: the cookie of the attempt, its state and its nonce.
    fn goes(&self, provider: i64) -> (String, String, String) {
        went(&self.get(&format!("{LIST}/{provider}/testar")))
    }

    /// Comes back with `cookie`, and the page then shown.
    fn comes_back(&self, provider: i64, cookie: &str, state: &str) -> String {
        let session = self.session.trim_end();
        let back = request(
            self.address,
            "GET",
            &format!("/equipe/entrar/{provider}?code=fictional-code&state={state}"),
            &format!("{session}; {cookie}\r\n"),
            "",
        );
        status(&back, 303);
        let page = format!("{LIST}/{provider}");
        assert_eq!(header(&back, "location"), Some(page.as_str()));
        self.get(&page)
    }
}

/// The answer that sends the browser to the provider: the cookie of the attempt, its state and
/// its nonce.
#[track_caller]
fn went(gone: &str) -> (String, String, String) {
    status(gone, 303);
    let address = header(gone, "location").unwrap();
    let of = |name: &str| {
        let (_, rest) = address.split_once(&format!("&{name}=")).unwrap();
        rest.split('&').next().unwrap().to_owned()
    };
    // Computers are shared: the password is asked of whoever is signed in there, too.
    assert!(address.contains("prompt=login"), "{address}");
    let cookie = header(gone, "set-cookie").unwrap();
    assert!(cookie.contains("HttpOnly"), "{cookie}");
    (
        between(cookie, "", ';').to_owned(),
        of("state"),
        of("nonce"),
    )
}

/// A browser at the address the staff open, with nobody signed in and `cookies`.
struct Browser {
    address: SocketAddr,
    cookies: String,
}

impl Browser {
    fn new(address: SocketAddr) -> Self {
        Self {
            address,
            cookies: String::new(),
        }
    }

    fn head(&self) -> String {
        format!("Cookie: {}\r\n", self.cookies)
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.head(), "")
    }

    fn post(&self, path: &str, fields: &str) -> String {
        let head = self.head() + "Content-Type: application/x-www-form-urlencoded\r\n";
        request(self.address, "POST", path, &head, fields)
    }

    /// Goes to the provider by the link at `way`, where the person of `subject` signs in, and
    /// comes back: the answer.
    fn enters(&mut self, provider: &Provider, way: &str, subject: &str) -> String {
        self.comes_by(
            provider,
            way,
            "/equipe/entrar/1",
            &[("sub", json!(subject))],
        )
    }

    /// The same, back to the address `door`, with what the provider says of the person.
    fn comes_by(
        &mut self,
        provider: &Provider,
        way: &str,
        door: &str,
        says: &[(&str, Value)],
    ) -> String {
        let (cookie, state, nonce) = went(&self.get(way));
        let session = std::mem::replace(&mut self.cookies, cookie);
        if !session.is_empty() {
            self.cookies = format!("{session}; {}", self.cookies);
        }
        provider.someone_signs_in(&nonce, "library");
        let mut claims = provider.claims.lock().unwrap();
        for (name, value) in says {
            claims[*name] = value.clone();
        }
        drop(claims);
        let back = format!("{door}?code=fictional-code&state={state}");
        let came = self.get(&back);
        if let Some(cookie) = header(&came, "set-cookie") {
            let given = between(cookie, "", ';').to_owned();
            self.cookies = if session.is_empty()
                || given.starts_with("elzevir_session")
                || given.starts_with("elzevir_patron=")
            {
                given
            } else if given.ends_with('=') {
                // An empty one is forgotten, as a browser does.
                session
            } else {
                format!("{session}; {given}")
            };
        }
        came
    }
}

#[track_caller]
fn status(answer: &str, expected: u16) {
    let start = format!("HTTP/1.0 {expected} ");
    assert!(answer.starts_with(&start), "{answer}");
}

/// A library whose staff open it at [`STAFF`], with somebody who may keep the logins and two
/// people who have only one of the two permissions.
fn library(data: &Path) -> (Server, SocketAddr) {
    library_with(data, |_| {})
}

/// The same, with `more` in it before it opens.
fn library_with(data: &Path, more: impl FnOnce(&ElzevirStore)) -> (Server, SocketAddr) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("ana", &[Permission::StaffAccounts, Permission::System][..]),
        ("rui", &[Permission::StaffAccounts]),
        ("eva", &[Permission::System]),
        ("desk", &[Permission::OperateDesk, Permission::EditPatrons]),
    ] {
        let mut permissions: std::collections::BTreeSet<_> = permissions.iter().copied().collect();
        permissions.insert(Permission::StaffInterface);
        let create = StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions,
        };
        let sent = store.submit(WriteCommand::Staff(create));
        sent.unwrap().wait().unwrap();
    }
    patrons(&store);
    more(&store);
    store.shutdown().unwrap();
    let config = data.join("server.toml");
    std::fs::write(
        &config,
        format!("[server]\nstaff_address = '{STAFF}'\npublic_address = '{PUBLIC}'\n"),
    )
    .unwrap();
    let config = config.to_str().unwrap().to_owned();
    start_where(data, &["--config", &config, "--lang", "en"], |command| {
        command.env("SSL_CERT_FILE", data.join("trusted.pem"));
        // The proxy of the machine is not for a server of the test.
        for proxy in ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"] {
            command.env_remove(proxy);
            command.env_remove(proxy.to_lowercase());
        }
        command.env_remove("SSL_CERT_DIR");
    })
}

/// Two patrons, of whom the institution knows the first by the number 2026001.
fn patrons(store: &ElzevirStore) {
    let done = |command| store.submit(command).unwrap().wait().unwrap();
    let branch = CatalogCommand::CreateBranch {
        name: "Central".to_owned(),
    };
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = done(WriteCommand::Catalog(branch))
    else {
        panic!("no branch");
    };
    let category = PatronCommand::ChangeCategory(CategoryChange::Create {
        name: "Student".to_owned(),
        enrolment: Enrolment::Months(12),
    });
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) =
        done(WriteCommand::Patrons(category))
    else {
        panic!("no category");
    };
    for (card, name, external_id) in [("70", "Bia", Some("2026001")), ("71", "Caio", None)] {
        let fields = PatronFields {
            cardnumber: card.to_owned(),
            surname: "Fictícia".to_owned(),
            first_name: Some(name.to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: external_id.map(str::to_owned),
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: Some(date(2099, 1, 31)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        done(WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))));
    }
}

fn fields(provider: &Provider, version: i64, more: &str) -> String {
    let issuer = provider.issuer.replace(':', "%3A").replace('/', "%2F");
    format!("row_version={version}&nome=University&endereco={issuer}&cliente=library{more}")
}

/// The files of the secrets.
fn secrets(data: &Path) -> usize {
    std::fs::read_dir(data.join("sign-in-secrets")).map_or(0, Iterator::count)
}

#[test]
fn a_login_is_registered_with_a_secret_that_shows_nowhere() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    // Each permission alone is not enough.
    for login in ["rui", "eva"] {
        let one = Person::of(address, login);
        status(&one.get(LIST), 403);
        status(&one.post(&format!("{LIST}/novo"), "nome=x"), 403);
        // Nobody began anything: each goes to what is of their own account.
        let nothing = one.get("/equipe/entrar/1");
        assert_eq!(
            header(&nothing, "location"),
            Some("/equipe/minha-entrada?feito=perdida")
        );
    }
    let page = ana.get(LIST);
    status(&page, 200);
    assert!(page.contains("No login registered."), "{page}");

    let new = format!("{LIST}/novo");
    status(&ana.get(&new), 200);
    let refused = ana.post(
        &new,
        "nome=University&endereco=http%3A%2F%2Flogin.example.edu&cliente=library&segredo=fictional-secret-123",
    );
    status(&refused, 422);
    assert!(
        refused.contains("does not begin with https://"),
        "{refused}"
    );
    assert!(refused.contains("value=\"University\"") && !refused.contains(SECRET));
    let forged = request(
        address,
        "POST",
        &new,
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            ana.session
        ),
        "csrf=forged&nome=University",
    );
    status(&forged, 403);

    let whole = fields(&provider, 0, &format!("&rede=1&segredo={SECRET}"));
    let saved = ana.post(&new, &whole);
    status(&saved, 303);
    let page = ana.get(header(&saved, "location").unwrap());
    assert!(
        page.contains("Saved.")
            && page.contains(&format!("{STAFF}/equipe/entrar/1"))
            && page.contains("The secret is kept.")
            && page.contains("Not tested since the last change"),
        "{page}"
    );
    assert_eq!(secrets(data.path()), 1);
    // Another with the same address and client is refused, and leaves no file.
    let twice = ana.post(&new, &whole.replace("University", "Other"));
    status(&twice, 422);
    assert_eq!(secrets(data.path()), 1);

    // A page opened before says what changed, and keeps what was typed.
    let renamed = fields(&provider, 1, "&rede=1").replace("University", "Our+university");
    status(&ana.post(&format!("{LIST}/1"), &renamed), 303);
    let late = ana.post(&format!("{LIST}/1"), &fields(&provider, 1, "&rede=1"));
    status(&late, 422);
    assert!(
        late.contains("differs from what is kept now in: Name") && late.contains("\"University\""),
        "{late}"
    );
    // For another client, the secret kept does not serve.
    let other = fields(&provider, 2, "&rede=1").replace("cliente=library", "cliente=another");
    let other = ana.post(&format!("{LIST}/1"), &other);
    status(&other, 422);
    assert!(other.contains("Type the secret of this registration."));

    let history = ana.get(&format!("{LIST}/1/historico"));
    status(&history, 200);
    assert!(
        history.contains("Login registered") && history.contains("Our university"),
        "{history}"
    );
    status(
        &ana.post(&format!("{LIST}/1/remover"), "row_version=1"),
        422,
    );
    status(
        &ana.post(&format!("{LIST}/1/remover"), "row_version=2"),
        303,
    );
    assert_eq!(secrets(data.path()), 0);
    status(&ana.get(&format!("{LIST}/1/historico")), 200);

    // The secret was in its file alone.
    for file in ["elzevir.db", "elzevir.db-wal", "output.log"] {
        let bytes = std::fs::read(data.path().join(file)).unwrap_or_default();
        let secret = SECRET.as_bytes();
        assert!(
            !bytes.windows(secret.len()).any(|part| part == secret),
            "{file}"
        );
    }
    assert!(!history.contains(SECRET) && !page.contains(SECRET));
}

#[test]
fn the_test_shows_who_came_and_opens_nothing() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let whole = fields(&provider, 0, &format!("&segredo={SECRET}"));
    status(&ana.post(&format!("{LIST}/novo"), &whole), 303);

    // Without the mark of the own network, nothing goes to this machine by its address.
    let inside = ana.get(&format!("{LIST}/1/testar"));
    status(&inside, 303);
    let page = ana.get(&format!("{LIST}/1"));
    assert!(
        page.contains("The address is inside a private network"),
        "{page}"
    );
    // It is said once.
    assert!(
        !ana.get(&format!("{LIST}/1"))
            .contains("inside a private network")
    );
    status(
        &ana.post(&format!("{LIST}/1"), &fields(&provider, 1, "&rede=1")),
        303,
    );

    let (cookie, attempt, nonce) = ana.goes(1);
    provider.someone_signs_in(&nonce, "library");
    // In another browser the end of the attempt is worth nothing, and the attempt still waits.
    let page = ana.comes_back(1, "elzevir_entrar=other", &attempt);
    assert!(page.contains("The test was not completed"), "{page}");
    assert!(provider.asked.lock().unwrap().is_empty());
    let page = ana.comes_back(1, &cookie, &attempt);
    for said in [
        "The test worked",
        "Ana Fictícia",
        "ana@ficticia.example (checked by the institution)",
        "ana.f",
        "f3a1",
        "The test worked on",
    ] {
        assert!(page.contains(said), "{said} in {page}");
    }
    let asked = provider.asked.lock().unwrap().clone();
    assert!(
        asked.contains("code=fictional-code") && asked.contains("code_verifier="),
        "{asked}"
    );
    // Once used, it is gone.
    let page = ana.comes_back(1, &cookie, &attempt);
    assert!(page.contains("The test was not completed"), "{page}");

    // An answer made for another program proves nobody.
    let (cookie, attempt, nonce) = ana.goes(1);
    provider.someone_signs_in(&nonce, "another");
    let page = ana.comes_back(1, &cookie, &attempt);
    assert!(page.contains("it was made for another program"), "{page}");

    // The person was never kept, and nobody new is signed in.
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert_eq!(history.matches("Test that worked").count(), 1, "{history}");
    assert!(!history.contains("f3a1") && !history.contains("Fict"));
    let stranger = request(
        address,
        "GET",
        "/equipe/entrar/1?code=fictional-code&state=x",
        "",
        "",
    );
    status(&stranger, 401);
    assert!(
        stranger.contains("The sign-in was not completed"),
        "{stranger}"
    );

    // Another client is another way to prove people: it needs a test of its own.
    let other = fields(&provider, 2, &format!("&rede=1&segredo={SECRET}"));
    let other = other.replace("cliente=library", "cliente=another");
    status(&ana.post(&format!("{LIST}/1"), &other), 303);
    assert!(
        ana.get(LIST).contains("Not tested since the last change"),
        "the test no longer counts"
    );
}

/// Registers the provider, tests it and offers it to the staff.
fn offered(ana: &Person, provider: &Provider) {
    let whole = fields(provider, 0, &format!("&rede=1&segredo={SECRET}"));
    status(&ana.post(&format!("{LIST}/novo"), &whole), 303);
    // Not before it is tested.
    let early = ana.post(&format!("{LIST}/1/equipe"), "row_version=1&equipe=sim");
    status(&early, 422);
    assert!(early.contains("Test it, then offer it"), "{early}");
    let (cookie, attempt, nonce) = ana.goes(1);
    provider.someone_signs_in(&nonce, "library");
    assert!(
        ana.comes_back(1, &cookie, &attempt)
            .contains("The test worked")
    );
    let done = ana.post(&format!("{LIST}/1/equipe"), "row_version=1&equipe=sim");
    status(&done, 303);
}

#[test]
fn the_staff_enter_by_it_once_their_account_is_linked() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let way = "/equipe/entrar/1/ir?daqui=1";
    assert!(
        !Browser::new(address)
            .get("/equipe/login")
            .contains("Enter with")
    );
    offered(&ana, &provider);
    let page = Browser::new(address).get("/equipe/login");
    assert!(
        page.contains("Enter with University") && page.contains("/equipe/entrar/1/ir"),
        "{page}"
    );
    // A browser that came by another address goes first to the one the provider knows.
    let elsewhere = Browser::new(address).get("/equipe/entrar/1/ir");
    let there = format!("{STAFF}{way}");
    assert_eq!(header(&elsewhere, "location"), Some(there.as_str()));

    // Proved, and of nobody here: neither the user name nor the e-mail finds an account.
    let mut stranger = Browser::new(address);
    let nobody = stranger.enters(&provider, way, "f3a1");
    status(&nobody, 401);
    assert!(
        nobody.contains("no account of the library is linked"),
        "{nobody}"
    );
    assert!(
        stranger
            .get("/equipe/minha-entrada")
            .contains("/equipe/login")
    );

    // Rui links their own account, with the password of here.
    let rui = Person::of(address, "rui");
    let own = rui.get("/equipe/minha-entrada");
    assert!(own.contains("Link my account"), "{own}");
    let session = rui.session.trim_end().trim_start_matches("Cookie: ");
    let mut desk = Browser {
        address,
        cookies: session.to_owned(),
    };
    let came = desk.enters(&provider, "/equipe/minha-entrada/1/ligar", "f3a1");
    status(&came, 303);
    let confirm = "/equipe/entrar/1/ligar";
    assert_eq!(header(&came, "location"), Some(confirm));
    let page = desk.get(confirm);
    assert!(
        page.contains("Ana Fictícia") && page.contains("enters Elzevir as"),
        "{page}"
    );
    let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
    status(&desk.post(confirm, "csrf=forged&password=x"), 403);
    let wrong = desk.post(confirm, &format!("csrf={csrf}&password=wrong"));
    status(&wrong, 401);
    let done = desk.post(confirm, &format!("csrf={csrf}&password={PASSWORD}"));
    status(&done, 303);
    assert!(rui.get("/equipe/minha-entrada").contains("Linked since"));

    // From then on the person enters, and the password goes on working.
    let mut browser = Browser::new(address);
    let entered = browser.enters(&provider, way, "f3a1");
    status(&entered, 303);
    assert!(browser.get("/equipe").contains("rui"));
    let _ = Person::of(address, "rui");
    let history = ana.get("/equipe/admin/perfis/contas/2/historico");
    assert!(
        history.contains("Account linked to the login University") && !history.contains("f3a1"),
        "{history}"
    );

    // Whoever keeps the accounts undoes the link, and the session ends.
    let account = "/equipe/admin/perfis/contas/2";
    let undone = ana.post(&format!("{account}/entrada"), "action=desligar&provider=1");
    status(&undone, 303);
    assert_eq!(
        header(&browser.get("/equipe"), "location"),
        Some("/equipe/login")
    );
    status(&Browser::new(address).enters(&provider, way, "f3a1"), 401);
}

#[test]
fn an_invitation_links_the_account_and_enters() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    offered(&ana, &provider);
    let account = "/equipe/admin/perfis/contas/3";
    // Eva administers the system: Rui, who does not, cannot invite for that account.
    let rui = Person::of(address, "rui");
    status(
        &rui.post(&format!("{account}/entrada"), "action=convidar"),
        409,
    );
    let made = ana.post(&format!("{account}/entrada"), "action=convidar");
    status(&made, 303);
    let page = ana.get(account);
    let invitation = between(&page, &format!("<code>{STAFF}"), '<').to_owned();
    assert!(invitation.starts_with("/equipe/convite/"), "{page}");
    // It is told once.
    let again = ana.get(account);
    assert!(!again.contains("/equipe/convite/") && again.contains("valid until"));

    let mut eva = Browser::new(address);
    let page = eva.get(&invitation);
    status(&page, 200);
    assert!(
        page.contains("eva") && page.contains("Enter with University"),
        "{page}"
    );
    status(
        &eva.enters(&provider, &format!("{invitation}/1"), "b7c2"),
        303,
    );
    let confirm = "/equipe/entrar/1/ligar";
    let page = eva.get(confirm);
    assert!(!page.contains("type=\"password\""), "{page}");
    let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
    let entered = eva.post(confirm, &format!("csrf={csrf}"));
    status(&entered, 303);
    assert_eq!(header(&entered, "location"), Some("/equipe"));

    let used = Browser::new(address).get(&invitation);
    status(&used, 404);
    assert!(used.contains("no longer valid"), "{used}");
    // The address and its secret are in no file of the server.
    let secret = invitation.rsplit('/').next().unwrap().as_bytes();
    for file in ["elzevir.db", "elzevir.db-wal", "output.log"] {
        let bytes = std::fs::read(data.path().join(file)).unwrap_or_default();
        assert!(
            !bytes.windows(secret.len()).any(|part| part == secret),
            "{file}"
        );
    }

    // The provider goes, and its people with it: sessions and links.
    let mut browser = Browser::new(address);
    status(
        &browser.enters(&provider, "/equipe/entrar/1/ir?daqui=1", "b7c2"),
        303,
    );
    let page = ana.get(&format!("{LIST}/1"));
    assert!(page.contains("1 account is linked to it."), "{page}");
    let removed = ana.post(&format!("{LIST}/1/remover"), "row_version=2");
    status(&removed, 303);
    assert_eq!(
        header(&browser.get("/equipe"), "location"),
        Some("/equipe/login")
    );
    assert!(
        !Browser::new(address)
            .get("/equipe/login")
            .contains("Enter with")
    );
}

/// Whoever changes patrons sees the link on the record, and undoes it.
fn the_desk_undoes_the_link(address: SocketAddr, provider: &Provider, ana: &Person) {
    let (way, door) = ("/conta/entrar/1/ir?daqui=1", "/conta/entrar/1");
    let mut bia = Browser::new(address);
    status(&bia.comes_by(provider, way, door, &[]), 303);
    let undo = "/equipe/leitores/1/entrada";
    let refused = ana.post(undo, "provider=1");
    status(&refused, 403);
    let desk = Person::of(address, "desk");
    let record = desk.get("/equipe/leitores/1/editar");
    assert!(
        record.contains("only by the institution") && !record.contains("f3a1"),
        "{record}"
    );
    status(&desk.post(undo, "provider=1"), 303);
    assert_eq!(
        header(&bia.get("/conta"), "location"),
        Some("/conta/entrar")
    );
    let history = desk.get("/equipe/leitores/1/historico");
    assert!(
        history.contains("Linked to the login University")
            && history.contains("Link to the login University undone")
            && !history.contains("f3a1"),
        "{history}"
    );
}

#[test]
fn the_patrons_enter_by_it_once_it_is_offered_to_them() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    offered(&ana, &provider);
    let (way, door) = ("/conta/entrar/1/ir?daqui=1", "/conta/entrar/1");
    // What is offered to the staff is not offered to the patrons.
    let public = Browser::new(address);
    assert!(!public.get("/conta/entrar").contains("Sign in with"));
    status(&public.get(way), 401);
    let page = ana.get(&format!("{LIST}/1"));
    assert!(
        page.contains(&format!("{PUBLIC}/conta/entrar/1"))
            && page.contains("1 patron has it filled in."),
        "{page}"
    );
    let offer = format!("{LIST}/1/leitores");
    let nameless = ana.post(
        &offer,
        "row_version=2&leitores=sim&achar=external_id&campo=",
    );
    status(&nameless, 422);
    assert!(
        nameless.contains("name of the field is blank"),
        "{nameless}"
    );
    let whole = "row_version=2&leitores=sim&achar=external_id&campo=matricula";
    status(&ana.post(&offer, whole), 303);
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert!(
        history.contains("comes in the field matricula"),
        "{history}"
    );

    // The link leads back to the page asked for, from the address the provider knows.
    let page = public.get("/conta/entrar?voltar=/conta/listas");
    assert!(
        page.contains("Sign in with University")
            && page.contains("/conta/entrar/1/ir?voltar=%2Fconta%2Flistas"),
        "{page}"
    );
    assert!(public.get("/").contains("Sign in with University"));
    let elsewhere = public.get("/conta/entrar/1/ir?voltar=/conta/listas");
    let there = format!("{PUBLIC}/conta/entrar/1/ir?voltar=%2Fconta%2Flistas&daqui=1");
    assert_eq!(header(&elsewhere, "location"), Some(there.as_str()));

    // Proved, and with a number no record has.
    let nobody = Browser::new(address).comes_by(
        &provider,
        way,
        door,
        &[("sub", json!("c9")), ("matricula", json!("2026999"))],
    );
    status(&nobody, 401);
    assert!(nobody.contains("did not find your record"), "{nobody}");

    let mut bia = Browser::new(address);
    let to_lists = format!("{way}&voltar=/conta/listas");
    let entered = bia.comes_by(&provider, &to_lists, door, &[]);
    status(&entered, 303);
    assert_eq!(header(&entered, "location"), Some("/conta/listas"));
    let account = bia.get("/conta");
    assert!(
        account.contains("Bia") && account.contains("Linked since"),
        "{account}"
    );
    // The answer was used, and another person with the number of Bia is not Bia.
    status(
        &Browser::new(address).comes_by(&provider, way, door, &[("sub", json!("other"))]),
        401,
    );
    // The session of a patron opens nothing of the staff's.
    assert_eq!(
        header(&bia.get("/equipe"), "location"),
        Some("/equipe/login")
    );

    // Leaving goes on to the provider.
    let csrf = between(&account, "name=\"csrf\" value=\"", '"').to_owned();
    let left = bia.post("/conta/sair", &format!("csrf={csrf}"));
    status(&left, 200);
    let leave = format!("0; url={}/leave?client_id=library", provider.issuer);
    assert_eq!(header(&left, "refresh"), Some(leave.as_str()));
    assert_eq!(
        header(&bia.get("/conta"), "location"),
        Some("/conta/entrar")
    );

    the_desk_undoes_the_link(address, &provider, &ana);

    // Taken back, it signs nobody in.
    status(
        &ana.post(&offer, "row_version=3&leitores=nao&achar=email"),
        303,
    );
    status(&public.get(way), 401);
}
