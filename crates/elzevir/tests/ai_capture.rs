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
        ("desk", Permission::OperateDesk),
        ("admin", Permission::OpacAppearance),
        ("system", Permission::System),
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

fn truncated_upload() -> (&'static str, &'static [u8]) {
    // Pass the multipart signature check but fail the local decoder before DNS.
    let truncated =
        b"--fixture\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"test.jpg\"\r\n\
        Content-Type: image/jpeg\r\n\r\n\xff\xd8\xff\x00\r\n--fixture--\r\n";
    ("multipart/form-data; boundary=fixture", truncated)
}

#[test]
fn parallel_institutions_keep_staff_sessions_grants_and_allowances_separate() {
    let a = institution();
    let b = institution();
    let settings = format!("ai_daily_limit = 1\n{SETTINGS}");
    let (_first, first) = start(a.path(), &settings, PIN, Some(SECRET));
    let (_second, second) = start(b.path(), &settings, PIN, Some(SECRET));
    let session = |address| {
        let cookie = login(address, "cataloger");
        let page = request(address, "/equipe/acervo", &cookie, "", None);
        (cookie, field(page.body(), r#"data-csrf=""#).to_owned())
    };
    let (alice, left) = session(first);
    let (bob, right) = session(second);
    let upload = Some(truncated_upload());
    for (address, local, foreign, token, other) in [
        (first, &alice, &bob, &left, &right),
        (second, &bob, &alice, &right, &left),
    ] {
        assert_eq!(request(address, PHOTOS, local, token, None).status(), 204);
        assert_eq!(
            request(address, PHOTOS, foreign, other, upload).status(),
            401
        );
        assert_eq!(request(address, PHOTOS, local, other, upload).status(), 403);
    }
    assert!(audit(a.path()).is_empty() && audit(b.path()).is_empty());

    // A local decoder failure is audited in just this institution and spends nothing.
    let pair = ["catalog.capture_authorized", "catalog.capture_finished"];
    assert_eq!(request(first, PHOTOS, &alice, &left, upload).status(), 503);
    assert_eq!(audit(a.path()), pair);
    assert!(audit(b.path()).is_empty());
    assert_eq!(request(second, PHOTOS, &bob, &right, upload).status(), 503);
    assert_eq!(audit(b.path()), pair);
    assert_eq!(audit(a.path()), pair);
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

    let upload = Some(truncated_upload());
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
        let bar = request(address, "/equipe/barra", &session, "", None);
        let token = field(bar.body(), r#"name="csrf" value=""#);
        let help = request(address, "/equipe/ia/ajuda/photos", &session, token, None);
        assert_eq!(help.status(), 404);
        assert_eq!(request(address, PHOTOS, &session, "", None).status(), 404);
        assert!(audit(dir.path()).is_empty());
    }
}

#[test]
fn only_an_administrator_can_choose_a_host_profile_for_restart() {
    const ADMIN: &str = "/equipe/admin/ia";
    let dir = institution();
    let primary = SETTINGS
        .replace("Fixture service", "First gateway")
        .replace("example/vision", "first-model");
    let settings = format!(
        "{primary}\n{}",
        primary
            .replace("[ai]", "[[ai_profiles]]")
            .replace("First gateway", "Second gateway")
            .replace("first-model", "other-model")
    );
    let (server, address) = start(dir.path(), &settings, PIN, Some(SECRET));
    let ordinary = login(address, "cataloger");
    assert_eq!(request(address, ADMIN, &ordinary, "", None).status(), 403);
    assert!(
        !request(address, "/equipe/admin", &ordinary, "", None)
            .body()
            .contains(ADMIN)
    );
    let admin = login(address, "system");
    assert!(
        request(address, "/equipe/admin", &admin, "", None)
            .body()
            .contains(ADMIN)
    );
    let page = request(address, ADMIN, &admin, "", None);
    assert_eq!(page.status(), 200);
    assert!(page.body().contains("other-model"));
    assert!(page.body().contains("data-active-profile>First gateway<"));
    let csrf = field(page.body(), r#"name="csrf" value=""#);
    let second = page
        .body()
        .split(r#"name="profile" value=""#)
        .nth(3)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let save = |token: &str, choice: &str, confirm: &str| {
        let body = format!("csrf={token}&revision=0&profile={choice}&confirm={confirm}");
        request(
            address,
            ADMIN,
            &admin,
            "",
            Some(("application/x-www-form-urlencoded", body.as_bytes())),
        )
        .status()
    };
    assert_eq!(save("wrong", second, "yes"), 403);
    assert_eq!(save(csrf, "unknown", "yes"), 422);
    assert_eq!(save(csrf, second, "no"), 422);
    assert_eq!(save(csrf, second, "yes"), 303);
    assert_eq!(save(csrf, "off", "yes"), 409);
    let still_running = request(address, ADMIN, &admin, "", None);
    assert!(
        still_running
            .body()
            .contains("data-active-profile>First gateway<")
    );
    assert_selection_audit(dir.path(), second);
    drop(server);
    // Changing even the model of the selected profile must not redirect traffic.
    let (changed, address) = start(
        dir.path(),
        &settings.replace("other-model", "new-model"),
        PIN,
        Some(SECRET),
    );
    let cataloger = login(address, "cataloger");
    assert_eq!(request(address, PHOTOS, &cataloger, "", None).status(), 404);
    drop(changed);
    let (server, address) = start(dir.path(), &settings, PIN, Some(SECRET));
    let admin = login(address, "system");
    let page = request(address, ADMIN, &admin, "", None);
    assert!(page.body().contains("data-active-profile>Second gateway<"));
    let csrf = field(page.body(), r#"name="csrf" value=""#);
    let body = format!("csrf={csrf}&revision=1&profile=off&confirm=yes");
    assert_eq!(
        request(
            address,
            ADMIN,
            &admin,
            "",
            Some(("application/x-www-form-urlencoded", body.as_bytes()))
        )
        .status(),
        303
    );
    drop(server);
    let (_server, address) = start(dir.path(), &settings, PIN, Some(SECRET));
    let cataloger = login(address, "cataloger");
    assert_eq!(request(address, PHOTOS, &cataloger, "", None).status(), 404);
}

#[test]
fn writer_rechecks_admin_and_rejects_absent_actors() {
    use elzevir_app::{
        ai_settings::{CaptureSettings, Selection, SettingsError},
        staff::{StaffDirectory, StaffId},
    };
    let dir = institution();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let choice = Selection {
        revision: 0,
        profile: None,
    };
    let cataloger = store.by_login("cataloger").unwrap().unwrap().id;
    for actor in [cataloger, StaffId(999)] {
        assert!(matches!(
            store.select(actor, choice.clone()),
            Err(SettingsError::Denied)
        ));
    }
    assert!(
        store
            .submit(WriteCommand::SelectCapture(choice.clone()))
            .unwrap()
            .wait()
            .is_err()
    );
    assert_eq!(store.selection().unwrap(), choice);
    store.shutdown().unwrap();
}

fn assert_selection_audit(root: &Path, profile: &str) {
    let db = rusqlite::Connection::open(root.join("elzevir.db")).unwrap();
    let (count,command):(i64,String)=db.query_row(
        "SELECT count(*),command FROM audit_log WHERE kind='ai.select_capture' AND actor=(SELECT id FROM staff_accounts WHERE login='system')",
        [], |r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert_eq!(count, 1);
    assert_redacted(&command);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&command).unwrap(),
        serde_json::json!({"SelectCapture":{"revision":0,"profile":profile}})
    );
    assert!(serde_json::from_str::<WriteCommand>(&command).is_err());
}

#[test]
fn daily_limit_survives_restart_and_is_visible_only_to_administrators() {
    let dir = institution();
    // The administrator sees the public model and provider labels.
    let profile = SETTINGS
        .replace("Fixture service", "Gateway")
        .replace("example/vision", "reader");
    let settings = format!("ai_daily_limit = 1\n{profile}");
    // The photograph cannot be read, so nothing leaves the server, however often.
    // Then one request leaves, and the only place of the day is taken across restarts.
    for (expected, used, left, rows) in [
        (503, 0, 1, 2),
        (503, 0, 1, 4),
        (429, 1, 0, 6),
        (429, 1, 0, 6),
    ] {
        if rows == 6 && audit(dir.path()).len() == 4 {
            one_request_that_left(dir.path());
        }
        let (_server, address) = start(dir.path(), &settings, PIN, Some(SECRET));
        let session = login(address, "cataloger");
        let catalog = request(address, "/equipe/acervo", &session, "", None);
        let csrf = field(catalog.body(), r#"data-csrf=""#);
        let upload = Some(truncated_upload());
        let response = request(address, PHOTOS, &session, csrf, upload);
        assert_eq!(response.status(), expected);
        if expected == 429 {
            assert_eq!(response.headers()["x-elzevir-limit"], "daily");
            assert!(response.body().contains("(1)"), "{}", response.body());
        }
        assert_eq!(request(address, NEW, &session, "", None).status(), 200);
        assert_eq!(
            request(address, "/equipe/admin/ia", &session, "", None).status(),
            403
        );
        let admin = login(address, "system");
        let page = request(address, "/equipe/admin/ia", &admin, "", None);
        assert_eq!(page.status(), 200);
        assert!(page.body().contains(&format!("data-daily-used>{used}<")));
        assert!(page.body().contains("data-daily-limit>1<"));
        assert!(
            page.body()
                .contains(&format!("data-daily-remaining>{left}<"))
        );
        assert!(!page.body().contains("provider_sha256"));
        assert_eq!(audit(dir.path()).len(), rows);
    }
}

fn one_request_that_left(root: &Path) {
    use elzevir_app::{
        ai_center::AiLimits,
        capture_usage::{Allowance, Day, Event, Operation, Outcome, Profile},
        staff::StaffDirectory,
    };
    let store = open_store(root);
    let scope = store.capture_institution().unwrap();
    let who = store.by_login("cataloger").unwrap().unwrap().id;
    let allowance = Allowance {
        limits: AiLimits::default(),
        day: Day::of(jiff::Timestamp::now(), &jiff::tz::TimeZone::UTC).unwrap(),
    };
    let authorization = store
        .audit_capture(
            who,
            scope,
            Event::Authorized {
                profile: Profile::new("Gateway", "reader"),
                operation: Operation::SuggestGaps,
                allowance,
            },
        )
        .unwrap();
    let end = Event::Finished {
        authorization,
        outcome: Outcome::Failed,
        usage: None,
    };
    store.audit_capture(who, scope, end).unwrap();
    store.shutdown().unwrap();
}

fn open_store(root: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &root.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

#[test]
fn a_connection_set_on_the_screen_serves_unless_the_file_takes_the_decision() {
    use elzevir::ai_key::KeyFile;
    use elzevir_app::{
        ai_center::{
            AiCenterCommand, AiCenterStore as _, AiChange, AiConnection, AiDialect, AiProtocol,
        },
        staff::StaffDirectory,
    };
    let dir = institution();
    let store = open_store(dir.path());
    let system = store.by_login("system").unwrap().unwrap().id;
    let model = || Some("example/vision".to_owned());
    for (revision, change) in (0..).zip([
        AiChange::Connect(AiConnection {
            provider: "Fixture service".into(),
            protocol: AiProtocol::AnthropicMessages,
            endpoint: PIN.into(),
        }),
        AiChange::Models {
            conversation: None,
            photos: model(),
            suggestions: None,
        },
        AiChange::Tested {
            model: "example/vision".into(),
            tools: false,
            image: true,
            dialect: AiDialect::OpenAi,
        },
        AiChange::Functions {
            conversation: false,
            photos: true,
            suggestions: false,
        },
        AiChange::TurnOn,
    ]) {
        store
            .change_ai(system, AiCenterCommand { revision, change })
            .unwrap();
    }
    store.shutdown().unwrap();
    let now = jiff::Timestamp::now();
    let save = |address| {
        KeyFile::of(dir.path())
            .stage(address, SECRET, now)
            .unwrap()
            .publish()
            .unwrap();
    };
    save(PIN);
    let limit = "ai_daily_limit = 5\n";
    let veto = "[ai]\nenabled = false\n";
    let mut warnings = 0;
    for (starts, (settings, address, offered)) in (1..).zip([
        ("", PIN, true),
        (limit, PIN, true),
        (veto, PIN, false),
        ("", "https://elsewhere.example.org/v1/messages", false),
    ]) {
        save(address);
        warnings += usize::from(address != PIN);
        let (_server, address) = start(dir.path(), settings, PIN, None);
        check_logs(dir.path(), starts, warnings);
        let session = login(address, "cataloger");
        let form = request(address, NEW, &session, "", None);
        assert_eq!(form.status(), 200);
        assert_eq!(form.body().contains("photo-open"), offered, "{settings}");
        let catalog = request(address, "/equipe/acervo", &session, "", None);
        let csrf = field(catalog.body(), r#"data-csrf=""#);
        let expected = if offered { 503 } else { 404 };
        let sent = request(address, PHOTOS, &session, csrf, Some(truncated_upload()));
        assert_eq!(sent.status(), expected);
    }
}

#[test]
fn contextual_help_is_private_scoped_and_never_reflects_input() {
    let dir = institution();
    let (_server, address) = start(dir.path(), SETTINGS, PIN, Some(SECRET));
    let read = |topic: &str, session: &str, token: &str| {
        request(
            address,
            &format!("/equipe/ia/ajuda/{topic}"),
            session,
            token,
            None,
        )
    };
    assert_eq!(read("search", "", "").status(), 401);
    let desk = login(address, "desk");
    let bar = request(address, "/equipe/barra", &desk, "", None);
    assert!(bar.body().contains(r#"aria-keyshortcuts="Alt+I""#));
    let token = field(bar.body(), r#"name="csrf" value=""#);
    for (topic, link) in [
        ("search", "/equipe/acervo?advanced=1"),
        ("advanced", "/equipe/acervo?advanced=1"),
        ("other", "/equipe"),
    ] {
        let reply = read(topic, &desk, token);
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.headers()["cache-control"], "no-store");
        assert!(reply.body().contains(&format!(r#""href":"{link}""#)));
        let data: serde_json::Value = serde_json::from_str(reply.body()).unwrap();
        if topic == "other" {
            assert!(data.get("waiting").is_none());
        } else {
            let messages = &data["waiting"];
            for key in ["filters", "clues", "stop", "stopped"] {
                let label = messages[key].as_str().unwrap();
                assert!(!label.is_empty() && !label.starts_with("guided-"));
            }
            assert_ne!(messages["filters"], messages["clues"]);
        }
        assert!(!reply.body().contains(token));
    }
    for topic in ["settings", "daily", "photos"] {
        assert_eq!(read(topic, &desk, token).status(), 403);
    }
    let hostile = read("%3Cscript%3Eprivate", &desk, token);
    assert_eq!(hostile.status(), 404);
    assert!(!hostile.body().contains("private"));
    let cataloger = login(address, "cataloger");
    let catalog = request(address, "/equipe/acervo", &cataloger, "", None);
    let catalog_token = field(catalog.body(), r#"data-csrf=""#);
    assert_eq!(read("daily", &cataloger, token).status(), 403);
    assert_eq!(read("photos", &cataloger, catalog_token).status(), 200);
    let daily = read("daily?q=private", &cataloger, catalog_token);
    assert_eq!(daily.status(), 200);
    assert!(daily.body().contains("midnight"));
    assert!(!daily.body().contains("private"));
    assert!(!daily.body().contains("/equipe/admin"));
    let admin = login(address, "system");
    let bar = request(address, "/equipe/barra", &admin, "", None);
    let settings = read(
        "settings",
        &admin,
        field(bar.body(), r#"name="csrf" value=""#),
    );
    assert_eq!(settings.status(), 200);
    assert!(settings.body().contains("/equipe/admin/ia"));
    assert!(audit(dir.path()).is_empty());
}

#[test]
fn contextual_help_for_deposits_requires_cataloguing_and_only_links_to_the_listing() {
    let dir = institution();
    let (_server, address) = start(dir.path(), "", "", None);
    let reader = login(address, "desk");
    let cataloger = login(address, "cataloger");
    let bar = |cookie| request(address, "/equipe/barra", cookie, "", None);
    let reader_bar = bar(&reader);
    let cataloger_bar = bar(&cataloger);
    let reader_token = field(reader_bar.body(), r#"name="csrf" value=""#);
    let token = field(cataloger_bar.body(), r#"name="csrf" value=""#);
    for topic in [
        "deposit",
        "deposit-file",
        "deposit-version",
        "deposit-collection",
    ] {
        let path = format!("/equipe/ia/ajuda/{topic}");
        let read = |cookie, csrf| request(address, &path, cookie, csrf, None);
        assert_eq!(read("", "").status(), 401);
        assert_eq!(read(&cataloger, reader_token).status(), 403);
        let denied = read(&reader, reader_token);
        assert_eq!(denied.status(), 403);
        assert!(denied.body().is_empty());
        let response = read(&cataloger, token);
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let reply: serde_json::Value = serde_json::from_str(response.body()).unwrap();
        assert_eq!(reply["href"], "/equipe/repositorio");
        assert!(reply.get("waiting").is_none());
        assert!(!response.body().contains(token));
    }
    let listing = request(address, "/equipe/repositorio", &cataloger, "", None);
    assert_eq!(listing.status(), 308);
    assert_eq!(
        listing.headers()["location"],
        "/equipe/acervo?f=deposit%3Aany"
    );
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let changes: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind LIKE 'repository.%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(changes, 0);
}

#[test]
fn guided_discovery_proposes_only_encoded_public_filters_for_the_current_session() {
    let dir = institution();
    let (_server, address) = start(dir.path(), "", PIN, None);
    let desk = login(address, "desk");
    let bar = request(address, "/equipe/barra", &desk, "", None);
    let token = field(bar.body(), r#"name="csrf" value=""#);
    let plan = |cookie: &str, csrf: &str, text: &str| {
        request(
            address,
            "/equipe/ia/pesquisa",
            cookie,
            csrf,
            Some(("text/plain", text.as_bytes())),
        )
    };
    let text = r#"Find works by "Mira &in=barcode" about "Rivers" between 1980 and 2000"#;
    assert_eq!(plan("", "", text).status(), 401);
    assert_eq!(plan(&login(address, "admin"), token, text).status(), 403);
    let reply = plan(&desk, token, text);
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["cache-control"], "no-store");
    assert!(reply.body().contains("/search?q=Mira%20%26in%3Dbarcode&in=author&in2=subject&m2=all&op2=and&q2=Rivers&year_from=1980&year_to=2000&advanced=1"));
    assert!(!reply.body().contains(token));
    for (period, bound) in [
        ("since 2000", "year_from=2000"),
        ("até 2000", "year_to=2000"),
        ("após 2000", "year_from=2001"),
        ("before 2000", "year_to=1999"),
    ] {
        let reply = plan(&desk, token, &format!(r#"by "Mira" {period}"#));
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.headers()["cache-control"], "no-store");
        let json: serde_json::Value = serde_json::from_str(reply.body()).unwrap();
        assert_eq!(
            json["href"],
            format!("/search?q=Mira&in=author&{bound}&advanced=1")
        );
    }
    let title = plan(
        &desk,
        token,
        r#"titled exactly "North &m=any" by "Mira" since 2000"#,
    );
    assert_eq!(title.status(), 200);
    assert_eq!(title.headers()["cache-control"], "no-store");
    let json: serde_json::Value = serde_json::from_str(title.body()).unwrap();
    assert_eq!(
        json["href"],
        "/search?q=North%20%26m%3Dany&in=title&m=exact&in2=author&m2=all&op2=and&q2=Mira&year_from=2000&advanced=1"
    );
    assert_eq!(json["filters"][0][1], "North &m=any");
    let duplicate = plan(&desk, token, r#"titled "Wind" with exact title "Sea""#);
    assert_eq!(duplicate.status(), 422);
    assert!(duplicate.body().is_empty());
    let publication = plan(
        &desk,
        token,
        r#"publisher "North &in=barcode" published in "Porto" series "Tides" after 1999"#,
    );
    assert_eq!(publication.status(), 200);
    assert_eq!(publication.headers()["cache-control"], "no-store");
    let json: serde_json::Value = serde_json::from_str(publication.body()).unwrap();
    assert_eq!(
        json["href"],
        "/search?q=North%20%26in%3Dbarcode&in=publisher&in2=place&m2=all&op2=and&q2=Porto&in3=series&m3=all&op3=and&q3=Tides&year_from=2000&advanced=1"
    );
    assert_eq!(json["filters"].as_array().unwrap().len(), 4);
    let names = plan(
        &desk,
        token,
        r#"person "Vale &in=barcode" organization "North" event "Forum""#,
    );
    assert_eq!(names.status(), 200);
    assert_eq!(names.headers()["cache-control"], "no-store");
    let json: serde_json::Value = serde_json::from_str(names.body()).unwrap();
    assert_eq!(
        json["href"],
        "/search?q=Vale%20%26in%3Dbarcode&in=person&in2=organization&m2=all&op2=and&q2=North&in3=meeting&m3=all&op3=and&q3=Forum&advanced=1"
    );
    let overflow = plan(
        &desk,
        token,
        r#"person "Vale" organization "North" by "Mira" about "Rivers" publisher "East" series "Tides" titled "Water" event "Forum" published in "Porto""#,
    );
    assert_eq!(overflow.status(), 422);
    assert!(overflow.body().is_empty());
    let repeated = plan(&desk, token, r#"publisher "A" editora "B""#);
    assert_eq!(repeated.status(), 422);
    assert!(repeated.body().is_empty());
    let invalid = plan(&desk, token, r#"by "Mira" before 1000"#);
    assert_eq!(invalid.status(), 422);
    assert!(invalid.body().is_empty());
    let refused = plan(&desk, token, r#"by "Mira" or show private loans"#);
    assert_eq!(refused.status(), 422);
    assert!(refused.body().is_empty());
    assert_eq!(plan(&desk, token, &"x".repeat(2049)).status(), 413);
    assert!(audit(dir.path()).is_empty());
}

fn index_clue_records(root: &Path, selected: &[usize]) {
    let records = include_bytes!("data/advanced-search-fictional.mrc");
    let sample: Vec<u8> = records
        .split_inclusive(|b| *b == 0x1d)
        .enumerate()
        .filter(|(index, _)| selected.contains(&(index + 1)))
        .flat_map(|(_, record)| record.iter().copied())
        .collect();
    index_clue_sample(root, &sample, selected.len());
}

fn index_clue_sample(root: &Path, sample: &[u8], count: usize) {
    use elzevir_app::import::{ImportOptions, import_marc21};
    let store = ElzevirStore::open(
        &root.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(sample, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, u64::try_from(count).unwrap());
    // Finish indexing before boot so the first query cannot race the worker.
    let path = root.join("index");
    std::fs::create_dir_all(&path).unwrap();
    let index =
        elzevir_search::TantivyIndex::open(&path, elzevir_app::parallelism::Parallelism::Serial)
            .unwrap();
    elzevir_app::search::index_pending(
        &store,
        &store,
        &index,
        &elzevir_app::search::IndexOptions::default(),
    )
    .unwrap();
    drop(index);
    store.shutdown().unwrap();
}

#[test]
fn discovery_clues_keep_public_links_without_offering_address_fragments() {
    use elzevir_marc::{Field, Record, Subfield, Tag};

    let dir = institution();
    let mut sample = Vec::new();
    for title in ["Serra contato@example.invalid", "Serra de vidro"] {
        Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: vec![Field::Data {
                tag: Tag::new(*b"245"),
                indicators: *b"00",
                subfields: vec![Subfield {
                    code: b'a',
                    value: title.as_bytes().to_vec(),
                }],
            }],
        }
        .write_iso2709(&mut sample)
        .unwrap();
    }
    index_clue_sample(dir.path(), &sample, 2);
    let (_server, address) = start(dir.path(), "", PIN, None);
    let desk = login(address, "desk");
    let bar = request(address, "/equipe/barra", &desk, "", None);
    let token = field(bar.body(), r#"name="csrf" value=""#);
    let reply = request(
        address,
        "/equipe/ia/pistas",
        &desk,
        token,
        Some(("text/plain", b"serra")),
    );
    assert_eq!(reply.status(), 200);
    let result: serde_json::Value = serde_json::from_str(reply.body()).unwrap();
    let choices = result["candidates"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    let find = |title: &str| choices.iter().find(|c| c["title"] == title).unwrap();
    let first = find("Serra contato@example.invalid");
    assert!(first["refinement"].is_null());
    assert_eq!(first["evidence"][0][1], "serra");
    assert_eq!(
        request(address, first["href"].as_str().unwrap(), "", "", None).status(),
        200
    );
    assert_eq!(find("Serra de vidro")["refinement"]["word"], "vidro");
}

#[test]
fn discovery_clues_distinguish_same_title_works_and_recheck_the_added_name() {
    let dir = institution();
    // Two different Works with the same title and different first credits.
    index_clue_records(dir.path(), &[2, 59]);
    let (_server, address) = start(dir.path(), "", PIN, None);
    let desk = login(address, "desk");
    let bar = request(address, "/equipe/barra", &desk, "", None);
    let token = field(bar.body(), r#"name="csrf" value=""#);
    let ask = |text: &str| {
        let response = request(
            address,
            "/equipe/ia/pistas",
            &desk,
            token,
            Some(("text/plain", text.as_bytes())),
        );
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["cache-control"], "no-store");
        serde_json::from_str::<serde_json::Value>(response.body()).unwrap()
    };
    let query = "Uma história sobre inverno";
    let result = ask(query);
    let choices = result["candidates"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    assert_ne!(choices[0]["work"], choices[1]["work"]);
    for (href, name) in [("/record/1", "Holanda"), ("/record/2", "Campos")] {
        let choice = choices.iter().find(|m| m["href"] == href).unwrap();
        assert_eq!(choice["title"], "Vento de inverno");
        assert!(choice["contributor"].as_str().unwrap().contains(name));
        assert_eq!(choice["refinement"]["word"], name);
        assert!(
            choice["refinement"]["label"]
                .as_str()
                .unwrap()
                .contains(name)
        );
        let refined = ask(&format!("{query} {name}"));
        let matches = refined["candidates"].as_array().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0]["href"], href);
        assert_eq!(matches[0]["evidence"][1][1], name.to_lowercase());
        assert!(matches[0]["refinement"].is_null());
    }
}

#[test]
fn discovery_clues_lists_return_the_same_public_evidence_as_plain_words() {
    let dir = institution();
    index_clue_records(dir.path(), &[1, 2, 3, 4, 5, 6]);
    let (_server, address) = start(dir.path(), "", PIN, None);
    let desk = login(address, "desk");
    let bar = request(address, "/equipe/barra", &desk, "", None);
    let token = field(bar.body(), r#"name="csrf" value=""#);
    let search = |text: &str| {
        let reply = request(
            address,
            "/equipe/ia/pistas",
            &desk,
            token,
            Some(("text/plain", text.as_bytes())),
        );
        assert_eq!(reply.status(), 200);
        serde_json::from_str::<serde_json::Value>(reply.body()).unwrap()
    };
    for word in ["azul", "vidro"] {
        let plain = search(&format!("serra {word}"));
        assert_eq!(plain["candidates"].as_array().unwrap().len(), 1);
        assert_eq!(search(&format!("serra,{word}")), plain);
        assert_eq!(search(&format!("uma história sobre serra, {word}")), plain);
    }
    assert!(
        search("serra,azul,vidro")["candidates"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn discovery_clues_verify_distinct_public_works_and_explain_each_match() {
    let dir = institution();
    index_clue_records(dir.path(), &[1, 2, 3, 4, 5, 6]);
    let (_server, address) = start(dir.path(), "", PIN, None);
    let desk = login(address, "desk");
    let bar = request(address, "/equipe/barra", &desk, "", None);
    let token = field(bar.body(), r#"name="csrf" value=""#);
    let ask = |cookie: &str, csrf: &str, text: &str| {
        request(
            address,
            "/equipe/ia/pistas",
            cookie,
            csrf,
            Some(("text/plain", text.as_bytes())),
        )
    };
    assert_eq!(ask("", "", "serra").status(), 401);
    assert_eq!(ask(&desk, "wrong", "serra").status(), 403);
    assert_eq!(ask(&desk, token, &"a".repeat(1025)).status(), 413);
    let refused = |query: &str| {
        let reply = ask(&desk, token, query);
        assert_eq!(reply.status(), 422);
        assert_eq!(reply.headers()["cache-control"], "no-store");
        let body: serde_json::Value = serde_json::from_str(reply.body()).unwrap();
        assert_eq!(body.as_object().unwrap().len(), 1);
        let message = body["message"].as_str().unwrap();
        assert!(!message.is_empty() && !message.contains("FictionalPrivate"));
        message.to_owned()
    };
    assert_eq!(
        refused("serra ou vento"),
        refused("FictionalPrivate OR moon")
    );
    assert_ne!(refused("serra ou vento"), refused("serra e"));
    assert!(refused("one two three four five six FictionalPrivate").contains('6'));
    assert!(refused(&"x".repeat(33)).contains("32"));
    assert!(refused(&"x".repeat(257)).contains("256"));
    let denied = ask(&desk, "wrong", "serra ou vento");
    assert_eq!(denied.status(), 403);
    assert!(denied.body().is_empty());
    let reply = ask(&desk, token, "uma história sobre serra");
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["cache-control"], "no-store");
    let result: serde_json::Value = serde_json::from_str(reply.body()).unwrap();
    let matches = result["candidates"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    assert_ne!(matches[0]["work"], matches[1]["work"]);
    assert!(result["question"].is_string());
    for (title, href) in [("Serra de vidro", "/record/3"), ("Serra azul", "/record/6")] {
        assert!(
            matches
                .iter()
                .any(|m| m["title"] == title && m["href"] == href)
        );
        assert_eq!(request(address, href, "", "", None).status(), 200);
    }
    for (href, word) in [("/record/3", "vidro"), ("/record/6", "azul")] {
        let choice = matches.iter().find(|m| m["href"] == href).unwrap();
        assert_eq!(choice["refinement"]["word"], word);
        assert!(
            choice["refinement"]["label"]
                .as_str()
                .unwrap()
                .contains(word)
        );
        let refined = format!("uma história sobre serra {word}");
        assert_eq!(ask(&desk, "stale", &refined).status(), 403);
        let reply = ask(&desk, token, &refined);
        assert_eq!(reply.status(), 200);
        let next: serde_json::Value = serde_json::from_str(reply.body()).unwrap();
        let only = next["candidates"].as_array().unwrap();
        assert_eq!(only.len(), 1);
        assert_eq!(only[0]["href"], href);
        assert!(only[0]["refinement"].is_null());
        assert_eq!(only[0]["evidence"][1][1], word);
    }
    let full = ask(&desk, token, "serra serra serra serra serra serra");
    let full: serde_json::Value = serde_json::from_str(full.body()).unwrap();
    let choices = full["candidates"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    assert!(choices.iter().all(|m| m["refinement"].is_null()));
    let single = ask(&desk, token, "serra e mares");
    let result: serde_json::Value = serde_json::from_str(single.body()).unwrap();
    assert!(result["question"].is_null());
    let matches = result["candidates"].as_array().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0]["href"], "/record/6");
    let evidence = matches[0]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 2);
    assert_ne!(evidence[0][0], evidence[1][0]);
    assert_eq!(evidence[1][1], "mares");
    assert!(!single.body().contains("litoral"));
    let names = ask(&desk, token, "Duarte astronomia");
    let result: serde_json::Value = serde_json::from_str(names.body()).unwrap();
    assert_eq!(result["candidates"][0]["href"], "/record/1");
    assert_eq!(result["candidates"][0]["evidence"][0][1], "duarte");
    for text in ["serra farol", "serr", "ilustrado"] {
        // No common record, a prefix alone or a note alone cannot confirm a match.
        let empty = ask(&desk, token, text);
        assert_eq!(empty.status(), 200);
        assert!(empty.body().contains(r#""candidates":[]"#), "{text}");
    }
}
