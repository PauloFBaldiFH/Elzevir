// SPDX-License-Identifier: GPL-3.0-or-later
//! The screens of the AI Center over the real store, with a simulated provider: from
//! nothing to AI on, with no file and no restart
//! (docs/specs/interface/assistant.md, section 2).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test fixtures"
)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir::ai_center::{AiCenter, Provider};
use elzevir::capture_provider::Quota;
use elzevir_ai::provider::dialogue::{Dialogue, Step};
use elzevir_ai::provider::transport::{
    Check, HttpsProvider, ModelList, Probe, Progress, TransportError,
};
use elzevir_ai::provider::{ChatDialect, ProviderError};
use elzevir_app::ai_control::Waiting;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

const PAGE: &str = "/equipe/admin/ia";
const REFUSED_KEY: &str = "fictional-refused-key-000-aaaa";
const KEY: &str = "fictional-working-key-111-bbbb";

struct NoCounters;
impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// A provider that refuses the key first. Only `sees` reads images.
#[derive(Clone, Default)]
struct Simulated(Arc<Mutex<bool>>);

impl Simulated {
    fn models(&self) -> Result<ModelList, TransportError> {
        if *self.0.lock().unwrap() {
            Ok(ModelList {
                names: vec!["blind".into(), "sees".into()],
                complete: true,
            })
        } else {
            Err(ProviderError::Unauthorized.into())
        }
    }
}

impl Provider for Simulated {
    fn models(&self, _: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        Box::pin(std::future::ready(self.models()))
    }

    fn probe(&self, _: HttpsProvider, model: String) -> Waiting<'_, Probe> {
        Box::pin(std::future::ready(Probe {
            models: self.models(),
            answer: Check::Passed,
            tool: Check::NotShown,
            image: if model == "sees" {
                Check::Passed
            } else {
                Check::Failed(ProviderError::Http(400).into())
            },
            dialect: ChatDialect::OpenAi,
        }))
    }

    fn converse<'a>(
        &'a self,
        _: &'a HttpsProvider,
        _: &'a mut Dialogue,
        _: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        // The conversation itself is tested by its own page.
        Box::pin(std::future::ready(Err(ProviderError::InvalidReply.into())))
    }
}

struct Site {
    app: Router,
    /// Every page read, to look for the key in them all.
    seen: Mutex<String>,
}

struct Person {
    cookie: String,
    csrf: String,
}

fn site(folder: &Path, provider: &Simulated, secure_cookies: bool) -> Site {
    site_with(folder, provider, secure_cookies, None)
}

fn site_with(folder: &Path, provider: &Simulated, secure_cookies: bool, file: Option<u32>) -> Site {
    let store = Arc::new(open(folder));
    let zone = jiff::tz::TimeZone::UTC;
    let state = AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index: Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap()) as _,
        },
        StaffPorts {
            listing: Arc::clone(&store) as _,
            records: Arc::clone(&store) as _,
            editor: Arc::clone(&store) as _,
            suggestions: Arc::clone(&store) as _,
            items: Arc::clone(&store) as _,
            statements: Arc::clone(&store) as _,
            history: Arc::clone(&store) as _,
            authorities: Arc::clone(&store) as _,
            work_lists: Arc::clone(&store) as _,
        },
        I18n::english().unwrap(),
        WebConfig {
            secure_cookies,
            time_zone: zone.clone(),
            ..WebConfig::default()
        },
    )
    .with_trail(Arc::clone(&store) as _)
    .with_staff_profiles(Arc::clone(&store) as _)
    .with_ai_limits(Arc::clone(&store) as _)
    .with_capture_settings_and_limit(Arc::clone(&store) as _, Vec::new(), None, None, file);
    let center = AiCenter::new(
        folder,
        store,
        (state.photo_station(), state.assistant_station()),
        Quota { file, zone },
        Arc::new(provider.clone()),
    );
    center.apply().unwrap();
    Site {
        app: router(state.with_ai_center(Arc::new(center))),
        seen: Mutex::default(),
    }
}

fn open(folder: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &folder.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn institution() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let password_hash = hash_password("s3cret").unwrap();
    for (login, permission) in [
        ("system", Permission::System),
        ("cataloger", Permission::Cataloguing),
        ("portal", Permission::OpacAppearance),
    ] {
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: login.into(),
            password_hash: password_hash.clone(),
            permissions: [Permission::StaffInterface, permission].into(),
        });
        store.submit(create).unwrap().wait().unwrap();
    }
    store.shutdown().unwrap();
    dir
}

struct Answer {
    status: StatusCode,
    location: String,
    cookies: Vec<String>,
    body: String,
}

impl Site {
    async fn send(&self, path: &str, cookie: &str, form: Option<&str>) -> Answer {
        let request = Request::builder()
            .method(if form.is_some() { "POST" } else { "GET" })
            .uri(path)
            .header(header::HOST, "library.example.org")
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.unwrap_or_default().to_owned()))
            .unwrap();
        let answer = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        let body = String::from_utf8_lossy(&body).into_owned();
        self.seen.lock().unwrap().push_str(&body);
        let text = |value: &header::HeaderValue| value.to_str().unwrap().to_owned();
        Answer {
            status: parts.status,
            location: parts
                .headers
                .get(header::LOCATION)
                .map(text)
                .unwrap_or_default(),
            cookies: parts
                .headers
                .get_all(header::SET_COOKIE)
                .iter()
                .map(|value| text(value).split(';').next().unwrap().to_owned())
                .collect(),
            body,
        }
    }

    async fn sign_in(&self, login: &str) -> Person {
        let page = self.send("/equipe/login", "", None).await;
        let form = format!(
            "login={login}&password=s3cret&csrf={}",
            value(&page.body, "csrf")
        );
        let signed = self
            .send("/equipe/login", page.cookies.first().unwrap(), Some(&form))
            .await;
        let cookie = signed
            .cookies
            .iter()
            .find(|cookie| cookie.starts_with("elzevir_session="))
            .expect("a session")
            .clone();
        let bar = self.send("/equipe/barra", &cookie, None).await;
        Person {
            cookie,
            csrf: value(&bar.body, "csrf"),
        }
    }

    async fn page(&self, who: &Person) -> String {
        let page = self.send(PAGE, &who.cookie, None).await;
        assert_eq!(page.status, StatusCode::OK);
        page.body
    }

    /// Sends a form as the page would, with the revision the page shows.
    async fn act(&self, who: &Person, action: &str, fields: &str) -> Answer {
        let revision = value(&self.page(who).await, "revision");
        let form = format!("csrf={}&revision={revision}&{fields}", who.csrf);
        self.send(&format!("{PAGE}/{action}"), &who.cookie, Some(&form))
            .await
    }
}

/// The value of the first hidden field with this name.
fn value(html: &str, name: &str) -> String {
    let after = html
        .split_once(&format!("name=\"{name}\" value=\""))
        .expect("the page has the field")
        .1;
    after.split_once('"').unwrap().0.to_owned()
}

#[track_caller]
fn went(answer: &Answer, done: &str) {
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(answer.location, format!("{PAGE}?feito={done}"));
}

#[track_caller]
fn holds(html: &str, parts: &[&str]) {
    for part in parts {
        assert!(html.contains(part), "{part} not in {html}");
    }
}

async fn in_the_history(site: &Site, system: &Person) {
    let history = site
        .send(&format!("{PAGE}/historico"), &system.cookie, None)
        .await;
    assert_eq!(history.status, StatusCode::OK);
    holds(
        &history.body,
        &[
            "Provider chosen: OpenAI",
            "Models chosen: sees · blind",
            "Model tested: sees",
            "Functions on: reading photographs and cataloging suggestions",
            "Access key saved",
            "AI turned on",
        ],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_library_goes_from_nothing_to_ai_on_by_the_screen() {
    let dir = tokio::task::block_in_place(institution);
    let provider = Simulated::default();
    let site = site(dir.path(), &provider, true);
    let system = site.sign_in("system").await;
    let cataloger = site.sign_in("cataloger").await;
    let new_record = "/equipe/acervo/nova";
    let offered = async || {
        let form = site.send(new_record, &cataloger.cookie, None).await;
        assert_eq!(form.status, StatusCode::OK);
        form.body.contains("photo-open")
    };
    assert!(!offered().await);
    let page = site.page(&system).await;
    holds(
        &page,
        &["data-ai-state=\"off\"", "Google Gemini", "OpenRouter"],
    );
    assert!(!page.contains("data-ai-key") && !page.contains("ai-model-photos"));
    // Before the first choice the page explains, and has no use or diagnosis to show.
    holds(&page, &["data-ai-first", "No patron data goes with them"]);
    assert!(!page.contains("ai-diagnosis") && !page.contains("ai-usage"));

    // The provider refuses the first key, and the page says so.
    let typed = format!("preset=openai&whose=library&key={REFUSED_KEY}");
    went(&site.act(&system, "provedor", &typed).await, "provedor");
    holds(
        &site.page(&system).await,
        &["ending in aaaa", "The provider refused the key"],
    );
    *provider.0.lock().unwrap() = true;
    let typed = format!("preset=openai&key=+{KEY}%0A");
    went(&site.act(&system, "provedor", &typed).await, "provedor");
    let page = site.page(&system).await;
    holds(&page, &["ending in bbbb", "listed 2 models"]);
    holds(&page, &["<option value=\"sees\">", "type=\"password\""]);

    // A model that reads no image cannot read photographs.
    let tried = "conversation=blind&photos=blind&suggestions=blind&action=test";
    went(&site.act(&system, "modelos", tried).await, "testado");
    let page = site.page(&system).await;
    holds(
        &page,
        &["did not read the test image", "data-ai-step=\"failed\""],
    );
    holds(&page, &["unexpected provider HTTP status 400"]);
    // Nor can one that asks Elzevir for nothing talk about the catalog.
    holds(
        &page,
        &["This model did not ask Elzevir for data in the test"],
    );
    holds(&page, &["No account has the permission to use it yet"]);
    let refused = site.act(&system, "funcoes", "conversation=yes").await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    holds(&refused.body, &["Conversation: the model blind has not"]);
    let refused = site.act(&system, "funcoes", "photos=yes").await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    holds(&refused.body, &["the model blind has not passed the test"]);

    let tried = "photos=sees&suggestions=blind&action=test";
    went(&site.act(&system, "modelos", tried).await, "testado");
    holds(
        &site.page(&system).await,
        &["This model read the test image"],
    );
    let on = site
        .act(&system, "funcoes", "photos=yes&suggestions=yes")
        .await;
    went(&on, "ligada");
    holds(
        &site.page(&system).await,
        &["data-ai-state=\"on\"", "AI is on. OpenAI answers."],
    );
    let page = site.page(&system).await;
    assert!(!page.contains("data-ai-first"));
    let diagnosis = page.split_once("ai-diagnosis").unwrap().1;
    holds(diagnosis, &["https://api.openai.com/v1/chat/completions"]);
    holds(diagnosis, &["sees · on", "blind · on", "ending in bbbb"]);
    assert!(offered().await, "the cataloger has it with no restart");

    in_the_history(&site, &system).await;
    went(&site.act(&system, "desligar", "").await, "desligada");
    assert!(!offered().await);
    let bare = site.act(&system, "chave/remover", "").await;
    assert_eq!(bare.status, StatusCode::UNPROCESSABLE_ENTITY);
    let removed = site.act(&system, "chave/remover", "confirm=yes").await;
    went(&removed, "removida");
    assert!(!dir.path().join("ai-key.json").exists());

    let seen = site.seen.lock().unwrap();
    for key in [KEY, REFUSED_KEY] {
        assert!(!seen.contains(key), "a page showed the key");
        assert!(
            !seen.contains(
                key.strip_suffix("aaaa")
                    .or(key.strip_suffix("bbbb"))
                    .unwrap()
            )
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_say_why_and_change_nothing() {
    let dir = tokio::task::block_in_place(institution);
    let provider = Simulated(Arc::new(Mutex::new(true)));
    let site = site(dir.path(), &provider, true);
    let system = site.sign_in("system").await;
    let typed = format!("preset=mistral&whose=library&key={KEY}");

    // Whoever looks after the portal has no part in it, and is told what is missing.
    let portal = site.sign_in("portal").await;
    let page = site.send(PAGE, &portal.cookie, None).await;
    assert_eq!(page.status, StatusCode::FORBIDDEN);
    let form = format!("csrf={}&revision=0&{typed}", portal.csrf);
    let path = format!("{PAGE}/provedor");
    let denied = site.send(&path, &portal.cookie, Some(&form)).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let form = format!("csrf=forged&revision=0&{typed}");
    let forged = site.send(&path, &system.cookie, Some(&form)).await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN);

    for (fields, reason) in [
        ("preset=&key=x-fictional-000", "Choose a provider."),
        ("preset=mistral&whose=library", "Type the access key"),
        (
            "preset=mistral&whose=library&key=two+words",
            "does not look like",
        ),
        (
            "preset=other&whose=library&name=Mine&protocol=chat-completions&address=https://127.0.0.1/v1&key=x-fictional-000",
            "outside the local network",
        ),
    ] {
        let answer = site.act(&system, "provedor", fields).await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
        holds(&answer.body, &[reason, "role=\"alert\""]);
        assert!(!answer.body.contains("x-fictional-000"));
    }
    // What was typed about another provider comes back, except the key.
    let answer = site
        .act(&system, "provedor", "preset=other&whose=library&name=Mine&protocol=anthropic-messages&address=http://plain.example.org/v1/messages&key=x-fictional-000")
        .await;
    holds(
        &answer.body,
        &["value=\"Mine\"", "http://plain.example.org/v1/messages"],
    );
    holds(&answer.body, &["value=\"anthropic-messages\" selected"]);
    assert_eq!(value(&site.page(&system).await, "revision"), "0");
    assert!(!dir.path().join("ai-key.json").exists());

    went(&site.act(&system, "provedor", &typed).await, "provedor");
    let form = format!("csrf={}&revision=0&photos=sees&action=save", system.csrf);
    let stale = site
        .send(&format!("{PAGE}/modelos"), &system.cookie, Some(&form))
        .await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    holds(&stale.body, &["Someone else saved a change"]);
    let none = site.act(&system, "modelos", "action=test").await;
    holds(&none.body, &["Choose at least one model"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_is_not_received_over_an_open_connection() {
    let dir = tokio::task::block_in_place(institution);
    let site = site(dir.path(), &Simulated::default(), false);
    let system = site.sign_in("system").await;
    let answer = site
        .act(&system, "provedor", &format!("preset=openai&key={KEY}"))
        .await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    holds(&answer.body, &["this connection is not protected"]);
    assert!(!answer.body.contains(KEY));
    assert!(!dir.path().join("ai-key.json").exists());
}

const USE: &str = "/equipe/admin/ia/uso";

#[tokio::test(flavor = "multi_thread")]
async fn the_daily_limits_are_set_by_the_screen_and_the_file_has_precedence() {
    let dir = tokio::task::block_in_place(institution);
    let site = site(dir.path(), &Simulated::default(), true);
    let system = site.sign_in("system").await;
    let read = async |days: &str| {
        let page = site
            .send(&format!("{USE}{days}"), &system.cookie, None)
            .await;
        assert_eq!(page.status, StatusCode::OK);
        page.body
    };
    let save = async |fields: &str| {
        let revision = value(&read("").await, "revision");
        let form = format!("csrf={}&revision={revision}&{fields}", system.csrf);
        site.send(USE, &system.cookie, Some(&form)).await
    };
    holds(&read("").await, &["Nobody used AI", "No daily limit"]);
    let saved = save("institution=50&operator=").await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    assert_eq!(saved.location, format!("{USE}?feito=limites"));
    let page = read("?feito=limites").await;
    holds(
        &page,
        &["Limits saved", "<strong data-daily-limit>50</strong>"],
    );
    for (fields, given_back) in [
        ("institution=-1&operator=7", "value=\"-1\""),
        ("institution=50&operator=many", "value=\"many\""),
    ] {
        let refused = save(fields).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
        holds(&refused.body, &["A limit is a whole number", given_back]);
    }
    let stale = format!("csrf={}&revision=0&institution=9&operator=", system.csrf);
    let stale = site.send(USE, &system.cookie, Some(&stale)).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    let forged = "csrf=forged&revision=1&institution=9&operator=";
    let forged = site.send(USE, &system.cookie, Some(forged)).await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN);
    let portal = site.sign_in("portal").await;
    let denied = site.send(USE, &portal.cookie, None).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    // A period that is not offered shows the ordinary one.
    holds(&read("?dias=9999").await, &["dias=30\" aria-current"]);
    holds(&read("?dias=7").await, &["dias=7\" aria-current"]);
    let history = site
        .send(&format!("{PAGE}/historico"), &system.cookie, None)
        .await;
    holds(&history.body, &["Daily limits changed"]);
    drop(site);

    // With a limit in the file, only the one of each person is asked for, and the saved
    // one of the library waits unchanged.
    let site = site_with(dir.path(), &Simulated::default(), true, Some(12));
    let system = site.sign_in("system").await;
    let page = site.send(USE, &system.cookie, None).await.body;
    holds(&page, &["12 requests a day", "ai_daily_limit"]);
    assert!(!page.contains("name=\"institution\""));
    let revision = value(&page, "revision");
    let form = format!("csrf={}&revision={revision}&operator=3", system.csrf);
    let saved = site.send(USE, &system.cookie, Some(&form)).await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER);
    drop(site);
    let limits = tokio::task::block_in_place(|| {
        use elzevir_app::ai_center::AiCenterStore as _;
        open(dir.path()).ai_settings().unwrap().limits
    });
    assert_eq!((limits.institution, limits.operator), (Some(50), Some(3)));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_use_says_how_much_of_the_input_came_from_the_cache() {
    use elzevir_app::ai_center::AiLimits;
    use elzevir_app::assistant::audit::{TurnEvent, TurnOutcome};
    use elzevir_app::capture_usage::{Allowance, Day, Profile, ReportedUsage};
    use elzevir_app::staff::StaffDirectory as _;
    let dir = tokio::task::block_in_place(institution);
    tokio::task::block_in_place(|| {
        let store = open(dir.path());
        let scope = store.capture_institution().unwrap();
        let who = store.by_login("system").unwrap().unwrap().id;
        let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let grant = "INSERT INTO staff_permissions VALUES (?1, 'assistant')";
        db.execute(grant, [who.0]).unwrap();
        let now = jiff::Timestamp::now();
        let asked = TurnEvent::Authorized {
            profile: Profile::new("provider.test", "model"),
            own_key: false,
            allowance: Allowance {
                limits: AiLimits::default(),
                day: Day::of(now, &jiff::tz::TimeZone::UTC).unwrap(),
            },
        };
        let ended = TurnEvent::Finished {
            authorization: store.audit_turn(who, scope, asked).unwrap(),
            outcome: TurnOutcome::Answered,
            tools: Vec::new(),
            usage: Some(ReportedUsage {
                input_tokens: 30,
                output_tokens: 9,
                cache_creation_input_tokens: Some(6),
                cache_read_input_tokens: Some(64),
            }),
        };
        store.audit_turn(who, scope, ended).unwrap();
    });
    let site = site(dir.path(), &Simulated::default(), true);
    let system = site.sign_in("system").await;
    let page = site.send(USE, &system.cookie, None).await.body;
    let input = "100 <small>(64 from the provider’s cache)</small>";
    assert_eq!(page.matches(input).count(), 2, "{page}");
}
