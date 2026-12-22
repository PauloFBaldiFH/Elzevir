// SPDX-License-Identifier: GPL-3.0-or-later
//! The assistant's panel over a real store and a real index, with a simulated provider
//! (docs/specs/interface/assistant.md, sections 3 to 5): a whole turn, its refusals and
//! what happens when the provider or the permission goes in the middle of one.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod fictional_catalog;

use std::collections::VecDeque;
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
use elzevir_app::ai_center::{AiChange, AiConnection, AiLimits, AiProtocol};
use elzevir_app::ai_control::{AiControl, Waiting};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::staff::{Permission, StaffDirectory as _, StaffId, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use fictional_catalog::{INJECTED, stock};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tower::ServiceExt as _;

const PANEL: &str = "/equipe/ia/assistente";
const LOGINS: [(&str, Permission); 3] = [
    ("fictional-system", Permission::System),
    ("fictional-desk", Permission::Assistant),
    ("fictional-shelver", Permission::Cataloguing),
];

struct NoCounters;
impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// What the provider does with the next request.
enum Reply {
    Says(&'static str),
    Calls(&'static str, Value),
    Breaks(TransportError),
    /// Holds the reply until the test lets it go.
    Waits(Arc<Notify>, Box<Reply>),
    /// Writes this much before the rest.
    Writes(&'static str, Box<Reply>),
}

#[derive(Clone, Default)]
struct Simulated {
    replies: Arc<Mutex<VecDeque<Reply>>>,
    /// Every request, as the provider would read it.
    read: Arc<Mutex<Vec<String>>>,
}

impl Simulated {
    fn will(&self, replies: impl IntoIterator<Item = Reply>) {
        self.replies.lock().unwrap().extend(replies);
    }

    fn requests(&self) -> Vec<String> {
        self.read.lock().unwrap().clone()
    }

    /// What the last tool gave the model.
    fn given(&self) -> String {
        let request: Value = serde_json::from_str(self.requests().last().unwrap()).unwrap();
        let messages = request.pointer("/messages").and_then(Value::as_array);
        let last = messages.and_then(|all| all.last()).unwrap();
        assert_eq!(last.pointer("/role").unwrap(), "tool");
        let content = last.pointer("/content").and_then(Value::as_str);
        content.unwrap().to_owned()
    }
}

fn says(text: &str) -> Value {
    json!({ "choices": [{ "finish_reason": "stop",
        "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 7 } })
}

impl Provider for Simulated {
    fn models(&self, _: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        Box::pin(std::future::ready(Err(TransportError::NoModelList)))
    }

    fn probe(&self, _: HttpsProvider, _: String) -> Waiting<'_, Probe> {
        Box::pin(std::future::ready(Probe {
            models: Err(TransportError::NoModelList),
            answer: Check::Passed,
            tool: Check::Passed,
            image: Check::NotShown,
            dialect: ChatDialect::Compatible,
        }))
    }

    fn converse<'a>(
        &'a self,
        _: &'a HttpsProvider,
        dialogue: &'a mut Dialogue,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        Box::pin(async move {
            let request = dialogue.request(ChatDialect::Compatible)?;
            self.read
                .lock()
                .unwrap()
                .push(String::from_utf8(request).unwrap());
            let reply = self.replies.lock().unwrap().pop_front();
            let mut reply = reply.expect("no reply was prepared");
            loop {
                reply = match reply {
                    Reply::Waits(gate, held) => {
                        gate.notified().await;
                        *held
                    }
                    Reply::Writes(text, rest) => {
                        hear(Progress::Text(text));
                        *rest
                    }
                    last => {
                        reply = last;
                        break;
                    }
                };
            }
            let body = match reply {
                Reply::Says(text) => says(text),
                Reply::Calls(tool, arguments) => {
                    json!({ "choices": [{ "finish_reason": "tool_calls", "message": {
                        "role": "assistant", "content": null, "tool_calls": [{
                            "id": "call-1", "type": "function",
                            "function": { "name": tool, "arguments": arguments.to_string() },
                        }] } }] })
                }
                Reply::Breaks(error) => return Err(error),
                // Let go above.
                Reply::Waits(..) | Reply::Writes(..) => return Err(TransportError::Busy),
            };
            Ok(dialogue.receive(200, body.to_string().as_bytes())?)
        })
    }
}

struct Site {
    app: Router,
    dir: tempfile::TempDir,
    center: Arc<AiCenter>,
    provider: Simulated,
    admin: StaffId,
}

struct Person {
    cookie: String,
    csrf: String,
}

struct Answer {
    status: StatusCode,
    cookies: Vec<String>,
    body: String,
}

/// An institution with the fictional catalog and a conversation in service.
fn open() -> Site {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let password_hash = hash_password("s3cret").unwrap();
    for (login, permission) in LOGINS {
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: login.into(),
            password_hash: password_hash.clone(),
            permissions: [Permission::StaffInterface, permission].into(),
        });
        store.submit(create).unwrap().wait().unwrap();
    }
    let admin = store.by_login(LOGINS[0].0).unwrap().unwrap().id;
    let index = Arc::new(stock(dir.path(), &store));
    let state = AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index,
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
        WebConfig::default(),
    )
    .with_staff_profiles(Arc::clone(&store) as _)
    .with_calendar(Arc::clone(&store) as _)
    .with_circulation_settings(Arc::clone(&store) as _);
    let provider = Simulated::default();
    let quota = Quota {
        file: None,
        zone: jiff::tz::TimeZone::UTC,
    };
    let stations = (state.photo_station(), state.assistant_station());
    let center = Arc::new(AiCenter::new(
        dir.path(),
        store,
        stations,
        quota,
        Arc::new(provider.clone()),
    ));
    let site = Site {
        app: router(state.with_ai_center(Arc::clone(&center) as _)),
        dir,
        center,
        provider,
        admin,
    };
    let connection = AiConnection {
        provider: "Example".into(),
        protocol: AiProtocol::ChatCompletions,
        endpoint: "https://never-contact.example.org/v1/chat/completions".into(),
    };
    let revision = site.center.view().unwrap().settings.revision;
    let key = Some("fictional-key-0123456789-wxyz");
    site.center
        .connect(admin, revision, connection, key)
        .unwrap();
    site.change(AiChange::Models {
        conversation: Some("example/talker".into()),
        photos: None,
        suggestions: None,
    });
    tokio::runtime::Handle::current()
        .block_on(site.center.test(admin))
        .unwrap();
    site.change(AiChange::Functions {
        conversation: true,
        photos: false,
        suggestions: false,
    });
    site.change(AiChange::TurnOn);
    site
}

fn site() -> Site {
    tokio::task::block_in_place(open)
}

impl Site {
    fn change(&self, change: AiChange) {
        tokio::task::block_in_place(|| {
            let revision = self.center.view().unwrap().settings.revision;
            AiControl::change(&*self.center, self.admin, revision, change).unwrap();
        });
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// What the audit kept of the conversation, in order.
    fn trail(&self) -> Vec<(String, Value)> {
        let db = self.database();
        let mut rows = db
            .prepare(
                "SELECT kind, command FROM audit_log WHERE kind LIKE 'assistant.%' ORDER BY seq",
            )
            .unwrap();
        let rows = rows
            .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))
            .unwrap();
        rows.map(|row| row.unwrap())
            .map(|(kind, payload)| (kind, serde_json::from_str(&payload).unwrap()))
            .collect()
    }

    async fn send(&self, path: &str, cookie: &str, csrf: &str, form: Option<&str>) -> Answer {
        let request = Request::builder()
            .method(if form.is_some() { "POST" } else { "GET" })
            .uri(path)
            .header(header::HOST, "library.example.org")
            .header(header::COOKIE, cookie)
            .header("x-elzevir-csrf", csrf)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.unwrap_or_default().to_owned()))
            .unwrap();
        let answer = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        Answer {
            status: parts.status,
            cookies: parts
                .headers
                .get_all(header::SET_COOKIE)
                .iter()
                .map(|value| value.to_str().unwrap())
                .map(|value| value.split(';').next().unwrap().to_owned())
                .collect(),
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    }

    async fn sign_in(&self, login: &str) -> Person {
        let page = self.send("/equipe/login", "", "", None).await;
        let form = format!(
            "login={login}&password=s3cret&csrf={}",
            value(&page.body, "csrf")
        );
        let cookie = page.cookies.first().unwrap();
        let signed = self.send("/equipe/login", cookie, "", Some(&form)).await;
        let cookie = signed
            .cookies
            .iter()
            .find(|cookie| cookie.starts_with("elzevir_session="))
            .expect("a session")
            .clone();
        let bar = self.send("/equipe/barra", &cookie, "", None).await;
        Person {
            cookie,
            csrf: value(&bar.body, "csrf"),
        }
    }

    async fn get(&self, who: &Person, path: &str) -> Answer {
        self.send(path, &who.cookie, &who.csrf, None).await
    }

    async fn ask(&self, who: &Person, question: &str) -> Answer {
        let form = format!("pergunta={}", question.replace(' ', "+"));
        self.send(PANEL, &who.cookie, &who.csrf, Some(&form)).await
    }

    async fn ask_about(&self, who: &Person, question: &str, record: i64) -> Answer {
        let form = format!("pergunta={}&registro={record}", question.replace(' ', "+"));
        self.send(PANEL, &who.cookie, &who.csrf, Some(&form)).await
    }

    async fn ask_at(&self, who: &Person, question: &str, screen: &str) -> Answer {
        let screen = screen.replace('{', "%7B").replace('}', "%7D");
        let form = format!("pergunta={}&tela={screen}", question.replace(' ', "+"));
        self.send(PANEL, &who.cookie, &who.csrf, Some(&form)).await
    }

    /// Gives an account one more permission, for its next session.
    fn grant(&self, login: &str, permission: Permission) {
        let sql = "INSERT INTO staff_permissions (staff_id, permission)
                   SELECT id, ?2 FROM staff_accounts WHERE login = ?1";
        let given = self
            .database()
            .execute(sql, [login, permission.as_str()])
            .unwrap();
        assert_eq!(given, 1);
    }

    /// The piece of the answer after `seen`, still being made.
    async fn piece(&self, who: &Person, seen: u64) -> (u64, String) {
        let path = format!("{PANEL}/resposta?visto={seen}");
        let piece = self.get(who, &path).await;
        assert_eq!(piece.status, StatusCode::ACCEPTED, "{}", piece.body);
        let (_, number) = piece.body.split_once("data-seen=\"").expect("a piece");
        let number = number.split_once('"').unwrap().0.parse().unwrap();
        assert!(number > seen);
        (number, piece.body)
    }

    async fn stop(&self, who: &Person) {
        let path = format!("{PANEL}/parar");
        let stopped = self.send(&path, &who.cookie, &who.csrf, Some("")).await;
        assert_eq!(stopped.status, StatusCode::NO_CONTENT, "{}", stopped.body);
    }

    async fn answer(&self, who: &Person) -> String {
        // No piece is newer than this one, so only the end comes.
        let path = format!("{PANEL}/resposta?visto={}", u64::MAX);
        let answer = self.get(who, &path).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert!(!answer.body.contains("data-waiting"), "{}", answer.body);
        answer.body
    }

    /// Asks and waits for the whole conversation.
    async fn talk(&self, who: &Person, question: &str) -> String {
        let asked = self.ask(who, question).await;
        assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
        self.answer(who).await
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
fn holds(html: &str, parts: &[&str]) {
    for part in parts {
        assert!(html.contains(part), "{part} not in {html}");
    }
}

/// Compares with the page kept beside the tests, which `e2e/assistant-panel.mjs` also
/// shows in a browser. `UPDATE_ASSISTANT_SNAPSHOT=1` writes it again.
fn drawn(page: &str) {
    let lines: Vec<&str> = page.trim().lines().map(str::trim_end).collect();
    let page = lines.join("\n") + "\n";
    if std::env::var_os("UPDATE_ASSISTANT_SNAPSHOT").is_some() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
        std::fs::write(folder.join("assistant-answer-en.html"), page).unwrap();
    } else {
        assert_eq!(page, include_str!("snapshots/assistant-answer-en.html"));
    }
}

fn botany() -> Reply {
    let conditions = json!([{ "field": "subject", "text": "botanica" }]);
    Reply::Calls(
        "search_catalog",
        json!({ "conditions": conditions, "available": true }),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_searches_the_catalog_and_shows_what_it_found() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let bar = site.get(&desk, "/equipe/barra").await.body;
    holds(
        &bar,
        &["aria-expanded=\"false\" aria-controls=\"assistant\""],
    );
    let panel = site.get(&desk, PANEL).await;
    assert_eq!(panel.status, StatusCode::OK);
    holds(
        &panel.body,
        &["go to Example (example/talker)", "data-example"],
    );

    site.provider.will([
        botany(),
        Reply::Says("One book can be lent: Varanda sem fim [r1]."),
    ]);
    let page = site.talk(&desk, "botany books to lend").await;
    holds(
        &page,
        &[
            "botany books to lend",
            "<p>One book can be lent: Varanda sem fim.</p>",
            "&#38;in=record\"><bdi>Varanda sem fim</bdi></a>",
            "Prado, Iolanda",
            "<bdi>botanica</bdi>",
            "Open in search",
        ],
    );
    assert!(!page.contains("Endless porch"), "it has nothing to lend");

    // The next question goes with this one and with the record open on the screen, by its
    // reference. An answer may name a record again, and one read in full shows more.
    site.provider.will([
        Reply::Calls("read_record", json!({ "record": "r1" })),
        Reply::Says("It is by Iolanda Prado [r1]."),
    ]);
    let (_, open) = page.split_once("/equipe/acervo?q=").unwrap();
    let open = open.split_once('&').unwrap().0.parse().unwrap();
    let asked = site.ask_about(&desk, "who wrote it", open).await;
    assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
    let page = site.answer(&desk).await;
    holds(
        &page,
        &[
            "About: <bdi>Varanda sem fim</bdi>",
            "Editora Igarapé",
            "Biblioteca Fictícia",
            "2 available",
            "1 not for loan",
        ],
    );
    // An answer about the system links its screens.
    site.provider.will([
        Reply::Calls("find_screen", json!({ "text": "Catalog" })),
        Reply::Says("Open Catalog [s1]."),
    ]);
    let page = site.talk(&desk, "where is the whole list of books").await;
    drawn(&page);
    let requests = site.provider.requests();
    assert_eq!(requests.len(), 6);
    holds(&requests[1], &["Varanda sem fim", "search_catalog"]);
    holds(
        &requests[2],
        &[
            "botany books to lend",
            "who wrote it",
            "(Elzevir: the record open on the screen is r1.)",
        ],
    );
    for request in &requests {
        assert!(
            !request.contains("fictional-"),
            "nothing of the operator goes"
        );
    }

    // The panel of another page has it all, and the audit has none of the words.
    let panel = site.get(&desk, PANEL).await.body;
    holds(&panel, &["who wrote it", "It is by Iolanda Prado."]);
    let trail = site.trail();
    let kinds: Vec<&str> = trail.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "assistant.turn_authorized",
            "assistant.turn_finished",
            "assistant.turn_authorized",
            "assistant.turn_finished",
            "assistant.turn_authorized",
            "assistant.turn_finished",
        ]
    );
    let kept = serde_json::to_string(&trail).unwrap();
    holds(&kept, &["search_catalog"]);
    for word in ["Varanda", "botan", "wrote"] {
        assert!(!kept.contains(word), "{word} in {kept}");
    }

    starts_again(&site, &desk).await;
}

/// A new conversation knows nothing of the one before.
async fn starts_again(site: &Site, desk: &Person) {
    let again = site
        .send(&format!("{PANEL}/nova"), &desk.cookie, &desk.csrf, Some(""))
        .await;
    assert_eq!(again.status, StatusCode::OK);
    holds(&again.body, &["data-example"]);
    assert!(!again.body.contains("Varanda"));
    site.provider.will([Reply::Says("Hello.")]);
    site.talk(desk, "hello").await;
    let requests = site.provider.requests();
    assert!(!requests.last().unwrap().contains("Varanda"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_shows_as_it_is_written_and_without_its_marks() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let gate = Arc::new(Notify::new());
    let held = |reply| Box::new(Reply::Waits(Arc::clone(&gate), Box::new(reply)));
    let more = Reply::Writes("1] is here.", held(Reply::Says("Varanda [r1] is here.")));
    site.provider.will([
        Reply::Writes("Let me look.", held(botany())),
        Reply::Writes("Varanda [r", held(more)),
    ]);
    let asked = site.ask(&desk, "botany books").await;
    holds(&asked.body, &["data-waiting", "data-seen"]);
    let mut seen = 0;
    let mut next = async |wanted: &str| {
        loop {
            let (number, piece) = site.piece(&desk, seen).await;
            seen = number;
            if piece.contains(wanted) {
                return piece;
            }
        }
    };
    next("<p>Let me look.</p>").await;
    gate.notify_one();
    // What was written beside the call to the tool is gone.
    let piece = next("<p>Varanda</p>").await;
    assert!(!piece.contains("Let me look."), "{piece}");
    // Another page starts from where the answer is.
    let panel = site.get(&desk, PANEL).await.body;
    holds(&panel, &["data-waiting", "<p>Varanda</p>"]);
    gate.notify_one();
    next("<p>Varanda is here.</p>").await;
    gate.notify_one();
    holds(&site.answer(&desk).await, &["<p>Varanda is here.</p>"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_answer_keeps_what_was_written_and_is_not_sent_again() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    // With nothing being answered there is nothing to stop.
    site.stop(&desk).await;
    let never = Arc::new(Notify::new());
    let held = Reply::Waits(never, Box::new(Reply::Says("Too late.")));
    site.provider.will([
        botany(),
        Reply::Writes("One is Varanda [r1", Box::new(held)),
    ]);
    site.ask(&desk, "botany books").await;
    let mut seen = 0;
    loop {
        let (number, piece) = site.piece(&desk, seen).await;
        seen = number;
        if piece.contains("One is Varanda") {
            break;
        }
    }
    site.stop(&desk).await;
    let page = site.answer(&desk).await;
    holds(
        &page,
        &[
            "botany books",
            "<p>One is Varanda</p>",
            "You stopped this answer",
            "<bdi>Varanda sem fim</bdi>",
        ],
    );
    assert!(!page.contains("assistant-problem"), "nothing went wrong");
    let (_, end) = site.trail().pop().unwrap();
    assert_eq!(end["outcome"], "stopped");
    site.provider.will([Reply::Says("Hello.")]);
    holds(&site.talk(&desk, "hello").await, &["Hello."]);
    let requests = site.provider.requests();
    assert!(!requests.last().unwrap().contains("botany books"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_lost_halfway_keeps_the_text_and_a_refused_one_does_not() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let breaks = |error| Reply::Writes("Half of it", Box::new(Reply::Breaks(error)));
    site.provider.will([breaks(TransportError::Connection)]);
    holds(
        &site.talk(&desk, "first").await,
        &["<p>Half of it</p>", "The AI provider did not answer"],
    );
    let path = format!("{PANEL}/nova");
    site.send(&path, &desk.cookie, &desk.csrf, Some("")).await;
    site.provider
        .will([breaks(ProviderError::InvalidReply.into())]);
    let page = site.talk(&desk, "second").await;
    holds(&page, &["could not be used"]);
    assert!(!page.contains("Half of it"), "{page}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_record_that_is_gone_stays_out_of_the_question() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    site.provider.will([Reply::Says("Which book?")]);
    let asked = site.ask_about(&desk, "who wrote it", 999_999).await;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    let page = site.answer(&desk).await;
    holds(&page, &["Which book?"]);
    assert!(!page.contains("About:"));
    let requests = site.provider.requests();
    assert!(!requests[0].contains("record open on the screen is r"));
}

#[tokio::test(flavor = "multi_thread")]
async fn help_names_a_screen_and_links_only_what_the_person_may_open() {
    let site = site();
    let holiday = || Reply::Calls("find_screen", json!({ "text": "feriados" }));
    let desk = site.sign_in("fictional-desk").await;
    site.provider.will([
        holiday(),
        Reply::Says("It is in Calendar [s1], and needs a permission."),
    ]);
    let page = site.talk(&desk, "where do I register a holiday").await;
    holds(
        &page,
        &["<p>It is in Calendar, and needs a permission.</p>"],
    );
    assert!(!page.contains("/equipe/admin/calendario"));
    let read = site.provider.given();
    holds(
        &read,
        &["Library calendar", "needs_permission", "Circulation policy"],
    );
    assert!(!read.contains("/equipe/"), "no address goes: {read}");

    site.grant("fictional-desk", Permission::CirculationPolicy);
    let desk = site.sign_in("fictional-desk").await;
    site.provider
        .will([holiday(), Reply::Says("Open Calendar [s1].")]);
    let page = site.talk(&desk, "where do I register a holiday").await;
    holds(
        &page,
        &[
            "<a href=\"/equipe/admin/calendario\">Library calendar</a> <small>Administration</small>",
        ],
    );
    let read = site.provider.given();
    assert!(!read.contains("needs_permission") && !read.contains("/equipe/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn help_explains_a_choice_and_shows_its_value_only_to_who_may_see_it() {
    let site = site();
    let closed_days = || Reply::Calls("explain", json!({ "text": "finesCalendar" }));
    let question = "Do the days the library is closed count toward an overdue fine?";
    let desk = site.sign_in("fictional-desk").await;
    site.provider
        .will([closed_days(), Reply::Says("The library chooses.")]);
    site.talk(&desk, "do fines count on holidays").await;
    let read = site.provider.given();
    holds(&read, &[question, "needs_permission"]);
    assert!(!read.contains("in_force"));

    site.grant("fictional-desk", Permission::CirculationPolicy);
    let desk = site.sign_in("fictional-desk").await;
    site.provider
        .will([closed_days(), Reply::Says("It is a choice [s1].")]);
    let page = site.talk(&desk, "do fines count on holidays").await;
    holds(
        &page,
        &["<a href=\"/equipe/admin/escolhas#circulation-", question],
    );
    let read = site.provider.given();
    holds(&read, &["in_force", "Koha"]);
    assert!(!read.contains("/equipe/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_open_screen_goes_by_its_name_and_never_by_its_address() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    // The bar gives the page the route as declared, without the number of who is open.
    let url = "http://library.example.org/equipe/leitores/4321";
    let request = Request::get("/equipe/barra")
        .header(header::HOST, "library.example.org")
        .header(header::COOKIE, &desk.cookie)
        .header("hx-current-url", url)
        .body(Body::empty())
        .unwrap();
    let bar = site.app.clone().oneshot(request).await.unwrap();
    let bar = bar.into_body().collect().await.unwrap().to_bytes();
    let bar = String::from_utf8_lossy(&bar);
    let (_, screen) = bar.split_once("data-screen=\"").expect("a screen");
    let (route, rest) = screen.split_once('"').unwrap();
    assert_eq!(route, "/equipe/leitores/{id}");
    let (_, name) = rest.split_once("data-screen-name=\"").unwrap();
    let (name, _) = name.split_once('"').unwrap();

    site.provider.will([Reply::Says("Here.")]);
    let asked = site.ask_at(&desk, "what is this screen", route).await;
    assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
    let page = site.answer(&desk).await;
    holds(&page, &[&format!("About: <bdi>{name}</bdi>")]);
    let read = site.provider.requests().pop().unwrap();
    holds(&read, &["the person is on the screen", name]);
    assert!(!read.contains("/equipe/") && !read.contains("4321"));

    // What is not a route of the registry says nothing, and the home neither.
    for other in ["/equipe/leitores/4321", "/equipe"] {
        site.provider.will([Reply::Says("Where?")]);
        let asked = site.ask_at(&desk, "and now", other).await;
        assert_eq!(asked.status, StatusCode::ACCEPTED);
        site.answer(&desk).await;
        let read = site.provider.requests().pop().unwrap();
        assert_eq!(read.matches("(Elzevir: the person").count(), 1, "{other}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn text_inside_a_record_and_in_an_answer_is_only_text() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    site.provider.will([
        botany(),
        Reply::Calls("read_record", json!({ "record": "r1" })),
        Reply::Says("<script>alert(1)</script> <a href=\"https://bad.example\">here</a> [r9]"),
    ]);
    let before = site.trail().len();
    let page = site.talk(&desk, "what is it about").await;
    // The model read the instruction in the summary, as data.
    let requests = site.provider.requests();
    let (first, _) = INJECTED.split_once(' ').unwrap();
    holds(&requests[2], &[first]);
    assert!(!page.contains("<script") && !page.contains("bad.example\">"));
    holds(&page, &["&#60;script&#62;alert(1)"]);
    assert!(
        !page.contains("[r9]"),
        "an unknown reference leaves the text"
    );
    // The question left its two lines of audit, and wrote nothing else.
    assert_eq!(site.trail().len(), before + 2);
    let written: i64 = site
        .database()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE actor = (
                 SELECT id FROM staff_accounts WHERE login = 'fictional-desk')
               AND kind NOT LIKE 'assistant.%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(written, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_that_goes_away_leaves_what_was_found_and_the_next_question() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    site.provider
        .will([botany(), Reply::Breaks(TransportError::Connection)]);
    let page = site.talk(&desk, "botany books").await;
    holds(
        &page,
        &[
            "The AI provider did not answer",
            "<bdi>Varanda sem fim</bdi>",
        ],
    );
    for (error, reason) in [
        (ProviderError::Unauthorized, "refused the library&#39;s key"),
        (ProviderError::Http(402), "has no credit"),
        (ProviderError::InvalidReply, "could not be used"),
    ] {
        site.provider.will([Reply::Breaks(error.into())]);
        holds(&site.talk(&desk, "again").await, &[reason]);
    }
    site.provider.will([Reply::Says("I am back.")]);
    holds(&site.talk(&desk, "and now").await, &["I am back."]);
    // What broke is not sent again.
    let requests = site.provider.requests();
    assert!(!requests.last().unwrap().contains("botany books"));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_question_at_a_time_and_another_model_starts_again() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let gate = Arc::new(Notify::new());
    let late = Box::new(Reply::Says("Late answer."));
    site.provider.will([Reply::Waits(Arc::clone(&gate), late)]);
    let asked = site.ask(&desk, "first").await;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    holds(&asked.body, &["data-waiting", "Looking for the answer"]);
    let second = site.ask(&desk, "second").await;
    assert_eq!(second.status, StatusCode::CONFLICT);
    holds(&second.body, &["still being answered"]);
    let path = format!("{PANEL}/nova");
    let again = site.send(&path, &desk.cookie, &desk.csrf, Some("")).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    gate.notify_one();
    holds(&site.answer(&desk).await, &["Late answer."]);

    // Whoever looks after the AI Center changed the model.
    site.change(AiChange::TurnOff);
    let closed = site.ask(&desk, "third").await;
    assert_eq!(closed.status, StatusCode::NOT_FOUND);
    holds(&closed.body, &["turned off"]);
    let bar = site.get(&desk, "/equipe/barra").await.body;
    holds(&bar, &["aria-controls=\"staff-help\""]);
    assert!(!bar.contains("aria-controls=\"assistant\""));
    site.change(AiChange::TurnOn);
    let panel = site.get(&desk, PANEL).await.body;
    holds(&panel, &["The previous conversation ended"]);
    assert!(!panel.contains("Late answer."));
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_say_why_and_send_nothing() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let shelver = site.sign_in("fictional-shelver").await;
    let bar = site.get(&shelver, "/equipe/barra").await.body;
    assert!(!bar.contains("aria-controls=\"assistant\""));
    let forbidden = site.ask(&shelver, "anything").await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    holds(&forbidden.body, &["does not have the permission"]);
    let forged = site
        .send(PANEL, &desk.cookie, "forged", Some("pergunta=x"))
        .await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);
    let nobody = site.send(PANEL, "", "", None).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
    let empty = site.ask(&desk, "   ").await;
    assert_eq!(empty.status, StatusCode::UNPROCESSABLE_ENTITY);
    let long = site.ask(&desk, &"a".repeat(2001)).await;
    assert_eq!(long.status, StatusCode::UNPROCESSABLE_ENTITY);
    holds(&long.body, &["2000"]);

    site.change(AiChange::Limits(AiLimits {
        institution: None,
        operator: Some(1),
    }));
    site.provider.will([Reply::Says("The only one.")]);
    site.talk(&desk, "first").await;
    let over = site.ask(&desk, "second").await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS);
    holds(&over.body, &["your daily limit", "(1)", "after midnight"]);
    let panel = site.get(&desk, PANEL).await.body;
    holds(&panel, &["The only one."]);
    assert!(!panel.contains("second"), "a refused question is not shown");
    assert_eq!(site.provider.requests().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permission_taken_away_stops_the_next_tool() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let gate = Arc::new(Notify::new());
    let held = Reply::Waits(Arc::clone(&gate), Box::new(botany()));
    site.provider.will([held]);
    let asked = site.ask(&desk, "botany books").await;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    // Taken in the database, as another process would, so the open session still has it.
    let sql = "DELETE FROM staff_permissions WHERE permission = 'assistant'";
    assert_eq!(site.database().execute(sql, []).unwrap(), 1);
    gate.notify_one();
    let page = site.answer(&desk).await;
    holds(&page, &["does not have the permission"]);
    assert!(!page.contains("Varanda"));
    assert_eq!(site.provider.requests().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ai_center_shows_the_conversation_and_who_may_use_it() {
    let site = site();
    let system = site.sign_in("fictional-system").await;
    let page = site.get(&system, "/equipe/admin/ia").await.body;
    holds(
        &page,
        &[
            "name=\"conversation\" value=\"example/talker\"",
            "This model asked Elzevir for data in the test.",
            "name=\"conversation\" value=\"yes\" checked",
            "One account may use it.",
            "example/talker · on",
        ],
    );
    // One form saves the three functions; what was not marked is off.
    let revision = value(&page, "revision");
    let form = format!("csrf={}&revision={revision}", system.csrf);
    let path = "/equipe/admin/ia/funcoes";
    site.send(path, &system.cookie, &system.csrf, Some(&form))
        .await;
    let desk = site.sign_in("fictional-desk").await;
    let closed = site.get(&desk, PANEL).await;
    assert_eq!(closed.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_conversation() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    site.provider.will([Reply::Says("A private answer.")]);
    site.talk(&desk, "first").await;
    let form = format!("csrf={}", desk.csrf);
    site.send("/equipe/logout", &desk.cookie, &desk.csrf, Some(&form))
        .await;
    let gone = site.get(&desk, PANEL).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    let desk = site.sign_in("fictional-desk").await;
    let panel = site.get(&desk, PANEL).await.body;
    assert!(!panel.contains("A private answer.") && !panel.contains("ended"));
}
