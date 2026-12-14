// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff activation through the installed server boundary. No provider connection.
#![allow(clippy::unwrap_used, reason = "synthetic server and database fixtures")]

use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const PHOTOS: &str = "/equipe/acervo/captura/fotos";
const NEW: &str = "/equipe/acervo/nova";
const PIN: &str = "https://never-contact.example.org/v1/messages";
const SECRET: &str = "synthetic-server-sentinel";
const SETTINGS: &str = r#"[ai]
enabled = true
provider = "Fixture service"
protocol = "anthropic-messages"
endpoint = "https://never-contact.example.org/v1/messages"
credential = "TEST"
vision_model = "example/vision"
"#;

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(root: &Path, settings: &str, pin: &str, key: Option<&str>) -> (Server, SocketAddr) {
    std::fs::write(root.join("elzevir.toml"), settings).unwrap();
    let path = root.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    command
        .args(["serve", "--data-dir"])
        .arg(root)
        .args(["--listen", "127.0.0.1:0"])
        .env("ELZEVIR_AI_TEST_ENDPOINT", pin)
        .env_remove("ELZEVIR_AI_TEST_KEY")
        .stdout(output.try_clone().unwrap())
        .stderr(output);
    if let Some(key) = key {
        command.env("ELZEVIR_AI_TEST_KEY", key);
    }
    let mut server = Server(command.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        assert_redacted(&output);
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

fn assert_redacted(text: &str) {
    for value in [
        SECRET,
        PIN,
        "Fixture service",
        "example/vision",
        "ELZEVIR_AI_TEST",
    ] {
        assert!(!text.contains(value));
    }
}

type Response = ureq::http::Response<String>;

fn request(
    address: SocketAddr,
    path: &str,
    cookie: &str,
    token: &str,
    post: Option<(&str, &[u8])>,
) -> Response {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_mins(1)))
            .build(),
    );
    let mut request = ureq::http::Request::builder()
        .uri(format!("http://{address}{path}"))
        .header("Host", "localhost")
        .header("Cookie", cookie)
        .header("x-elzevir-csrf", token);
    let body = if let Some((kind, body)) = post {
        request = request.method("POST").header("Content-Type", kind);
        body
    } else {
        &[]
    };
    let (parts, mut response) = agent.run(request.body(body).unwrap()).unwrap().into_parts();
    let text = response.read_to_string().unwrap();
    assert_redacted(&text);
    Response::from_parts(parts, text)
}

fn institution() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let password_hash = hash_password("fixture-password").unwrap();
    for (login, permission) in [
        ("cataloger", Permission::Cataloguing),
        ("desk", Permission::Circulation),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: password_hash.clone(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    dir
}

fn cookie(response: &Response, name: &str) -> String {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .find(|cookie| cookie.split_once('=').unwrap().0 == name)
        .unwrap()
        .to_owned()
}

fn field<'a>(page: &'a str, prefix: &str) -> &'a str {
    page.split_once(prefix)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn login(address: SocketAddr, name: &str) -> String {
    let page = request(address, "/equipe/login", "", "", None);
    let csrf = field(page.body(), r#"name="csrf" value=""#);
    let form = format!("login={name}&password=fixture-password&csrf={csrf}");
    let signed = request(
        address,
        "/equipe/login",
        &cookie(&page, "elzevir_login_csrf"),
        "",
        Some(("application/x-www-form-urlencoded", form.as_bytes())),
    );
    assert_eq!(signed.status(), 303);
    cookie(&signed, "elzevir_session")
}

fn audit(root: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(root.join("elzevir.db")).unwrap();
    let mut query = db
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'catalog.capture%' ORDER BY seq")
        .unwrap();
    query
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn check_logs(root: &Path, starts: usize, warnings: usize) {
    // The log appender writes asynchronously. Wait for the subsequent startup event.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let logs: String = std::fs::read_dir(root.join("logs"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
            .map(|path| std::fs::read_to_string(path).unwrap())
            .collect();
        assert_redacted(&logs);
        if logs.matches("server.started").count() == starts {
            assert_eq!(
                logs.matches("catalog.capture_unavailable").count(),
                warnings
            );
            return;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn explicit_vision_profile_activates_only_authorized_staff_uploads() {
    let dir = institution();
    let (_server, address) = start(dir.path(), SETTINGS, PIN, Some(SECRET));
    check_logs(dir.path(), 1, 0);
    let session = login(address, "cataloger");
    let form = request(address, NEW, &session, "", None);
    assert_eq!(form.status(), 200);
    assert!(form.body().contains(r#"data-action="photo-open""#));
    let catalog = request(address, "/equipe/acervo", &session, "", None);
    let csrf = field(catalog.body(), r#"data-csrf=""#);
    assert_eq!(request(address, PHOTOS, &session, csrf, None).status(), 204);

    // Pass the multipart signature check but fail the local decoder before DNS.
    let truncated =
        b"--fixture\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"test.jpg\"\r\n\
        Content-Type: image/jpeg\r\n\r\n\xff\xd8\xff\x00\r\n--fixture--\r\n";
    let upload = Some(("multipart/form-data; boundary=fixture", &truncated[..]));
    assert_eq!(request(address, PHOTOS, "", "", upload).status(), 401);
    assert_eq!(
        request(address, PHOTOS, &session, "wrong", upload).status(),
        403
    );
    let desk = login(address, "desk");
    assert_eq!(request(address, NEW, &desk, "", None).status(), 403);
    let bar = request(address, "/equipe/barra", &desk, "", None);
    assert_eq!(bar.status(), 200);
    let desk_csrf = field(bar.body(), r#"name="csrf" value=""#);
    assert_eq!(
        request(address, PHOTOS, &desk, desk_csrf, upload).status(),
        403
    );
    assert!(audit(dir.path()).is_empty());
    assert_eq!(
        request(address, PHOTOS, &session, csrf, upload).status(),
        503
    );
    assert_eq!(
        audit(dir.path()),
        ["catalog.capture_authorized", "catalog.capture_finished"]
    );
    assert_eq!(request(address, NEW, &session, "", None).status(), 200);
}

#[test]
fn missing_or_unusable_vision_keeps_manual_cataloging_available() {
    let dir = institution();
    let mut warnings = 0;
    for (index, (settings, pin, key, warn)) in [
        (String::new(), PIN, None, false),
        (SETTINGS.replace("true", "false"), PIN, Some(SECRET), false),
        (
            SETTINGS.replace("vision_model", "text_model"),
            PIN,
            Some(SECRET),
            false,
        ),
        (
            SETTINGS.to_owned(),
            "https://elsewhere.example.org",
            Some(SECRET),
            true,
        ),
        (SETTINGS.to_owned(), PIN, None, true),
        (
            SETTINGS.replace("anthropic-messages", "unknown"),
            PIN,
            Some(SECRET),
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (_server, address) = start(dir.path(), &settings, pin, key);
        warnings += usize::from(warn);
        check_logs(dir.path(), index + 1, warnings);
        let session = login(address, "cataloger");
        let form = request(address, NEW, &session, "", None);
        assert_eq!(form.status(), 200);
        assert!(form.body().contains("new-record"));
        assert!(!form.body().contains("photo-open"));
        assert_eq!(request(address, PHOTOS, &session, "", None).status(), 404);
        assert!(audit(dir.path()).is_empty());
    }
}
