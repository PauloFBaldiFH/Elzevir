// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's login under Administration, through the running server and a simulated
//! provider that speaks TLS (docs/specs/operations/institutional-login.md). Every person and
//! institution is fictional, and nothing leaves the machine.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]
// The program reads the certificates of the test by `SSL_CERT_FILE`, which only this system
// and its like obey.
#![cfg(target_os = "linux")]

mod running_server;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use running_server::{Server, between, header, request, sign_in, start_where};
use serde_json::{Value, json};

const LIST: &str = "/equipe/admin/login-da-instituicao";
const PASSWORD: &str = "synthetic-password";
const SECRET: &str = "fictional-secret-123";
/// Where the staff open the library of the test.
const STAFF: &str = "https://desk.library.example";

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

    /// Goes to the provider: the cookie of the attempt, its state and its nonce.
    fn goes(&self, provider: i64) -> (String, String, String) {
        let gone = self.get(&format!("{LIST}/{provider}/testar"));
        status(&gone, 303);
        let address = header(&gone, "location").unwrap();
        let of = |name: &str| {
            let (_, rest) = address.split_once(&format!("&{name}=")).unwrap();
            rest.split('&').next().unwrap().to_owned()
        };
        let cookie = header(&gone, "set-cookie").unwrap();
        assert!(cookie.contains("HttpOnly"), "{cookie}");
        (
            between(cookie, "", ';').to_owned(),
            of("state"),
            of("nonce"),
        )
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

#[track_caller]
fn status(answer: &str, expected: u16) {
    let start = format!("HTTP/1.0 {expected} ");
    assert!(answer.starts_with(&start), "{answer}");
}

/// A library whose staff open it at [`STAFF`], with somebody who may keep the logins and two
/// people who have only one of the two permissions.
fn library(data: &Path) -> (Server, SocketAddr) {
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
    store.shutdown().unwrap();
    let config = data.join("server.toml");
    std::fs::write(&config, format!("[server]\nstaff_address = '{STAFF}'\n")).unwrap();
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
        status(&one.get("/equipe/entrar/1"), 403);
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
    status(&stranger, 303);
    assert_eq!(header(&stranger, "location"), Some("/equipe/login"));

    // Another client is another way to prove people: it needs a test of its own.
    let other = fields(&provider, 2, &format!("&rede=1&segredo={SECRET}"));
    let other = other.replace("cliente=library", "cliente=another");
    status(&ana.post(&format!("{LIST}/1"), &other), 303);
    assert!(
        ana.get(LIST).contains("Not tested since the last change"),
        "the test no longer counts"
    );
}
