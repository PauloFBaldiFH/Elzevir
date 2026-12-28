// SPDX-License-Identifier: GPL-3.0-or-later
//! The AI key of one person, from the choice of the library to the questions it answers
//! (docs/specs/interface/assistant.md, item 2.11), with a simulated provider. A question
//! names its model, which is how these tests know by whose key it went.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod assistant_site;
mod fictional_catalog;

use std::sync::{Arc, Mutex};

use assistant_site::{Answer, NOWHERE, PANEL, Person, open, value};
use axum::http::StatusCode;
use elzevir::ai_center::Provider;
use elzevir_ai::provider::dialogue::{Dialogue, Step};
use elzevir_ai::provider::transport::{
    Check, HttpsProvider, ModelList, Probe, Progress, TransportError,
};
use elzevir_ai::provider::{ChatDialect, ProviderError};
use elzevir_app::ai_center::{AiChange, AiLimits};
use elzevir_app::ai_control::Waiting;
use elzevir_app::staff::Permission;
use elzevir_web_templates::I18n;
use fictional_catalog::BOOKS;
use serde_json::{Value, json};

type Site = assistant_site::Site<Simulated>;

const OWN: &str = "/equipe/ia/minha-chave";
const CENTER: &str = "/equipe/admin/ia";
// The last four characters are no hexadecimal digits: a page also holds random tokens, and
// one of them may have any four digits in a row.
const KEY: &str = "fictional-personal-key-222-qrst";
const OTHER_KEY: &str = "fictional-personal-key-333-dddd";

#[derive(Clone, Default)]
struct Simulated {
    /// The model of every question received.
    asked: Arc<Mutex<Vec<String>>>,
    /// The provider refuses questions to this model.
    broke: Arc<Mutex<Option<&'static str>>>,
}

impl Simulated {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

impl Provider for Simulated {
    fn models(&self, _: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        Box::pin(std::future::ready(Ok(ModelList {
            names: vec!["mine/talker".into(), "mine/mute".into()],
            complete: true,
        })))
    }

    fn probe(&self, _: HttpsProvider, model: String) -> Waiting<'_, Probe> {
        Box::pin(std::future::ready(Probe {
            models: Err(TransportError::NoModelList),
            answer: Check::Passed,
            tool: if model == "mine/mute" {
                Check::NotShown
            } else {
                Check::Passed
            },
            image: Check::NotShown,
            dialect: ChatDialect::Compatible,
        }))
    }

    fn converse<'a>(
        &'a self,
        _: &'a HttpsProvider,
        dialogue: &'a mut Dialogue,
        _: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        Box::pin(async move {
            let request = dialogue.request(ChatDialect::Compatible)?;
            let request: Value = serde_json::from_slice(&request).unwrap();
            let model = request.pointer("/model").and_then(Value::as_str).unwrap();
            self.asked.lock().unwrap().push(model.to_owned());
            if *self.broke.lock().unwrap() == Some(model) {
                return Err(ProviderError::Http(402).into());
            }
            let body = json!({ "choices": [{ "finish_reason": "stop",
                "message": { "role": "assistant", "content": "An answer." } }] });
            Ok(dialogue.receive(200, body.to_string().as_bytes())?)
        })
    }
}

fn site() -> Site {
    let t = I18n::english().unwrap();
    let site = tokio::task::block_in_place(|| open(Simulated::default(), NOWHERE, t, &BOOKS));
    site.grant("fictional-shelver", Permission::Assistant);
    site
}

impl Site {
    async fn act(&self, who: &Person, page: &str, action: &str, fields: &str) -> Answer {
        let shown = self.get(who, page).await.body;
        let revision = value(&shown, "revision");
        let form = format!("csrf={}&revision={revision}&{fields}", who.csrf);
        let path = format!("{page}{action}");
        self.send(&path, &who.cookie, &who.csrf, Some(&form)).await
    }

    /// Registers a key and tests its model, as the page asks.
    async fn register(&self, who: &Person, key: &str, model: &str) {
        let saved = self
            .act(who, OWN, "", &format!("preset=mistral&key={key}"))
            .await;
        assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
        let tested = self
            .act(who, OWN, "/modelo", &format!("model={model}"))
            .await;
        assert_eq!(tested.status, StatusCode::SEE_OTHER, "{}", tested.body);
    }

    fn key_files(&self) -> usize {
        std::fs::read_dir(self.dir.path().join("ai-keys")).map_or(0, Iterator::count)
    }
}

#[track_caller]
fn holds(html: &str, parts: &[&str]) {
    for part in parts {
        assert!(html.contains(part), "{part} not in {html}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_of_ones_own_answers_its_owner_and_nobody_else() {
    let site = site();
    let desk = site.sign_in("fictional-desk").await;
    let shelver = site.sign_in("fictional-shelver").await;
    // Not accepted yet: the page says who decides, and the form is refused.
    let page = site.get(&desk, OWN).await.body;
    holds(
        &page,
        &[
            "does not accept keys of each person",
            "own-key-state=\"library\"",
        ],
    );
    assert!(!page.contains("type=\"password\""));
    let form = format!("csrf={}&revision=0&preset=mistral&key={KEY}", desk.csrf);
    let refused = site.send(OWN, &desk.cookie, &desk.csrf, Some(&form)).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(site.key_files(), 0, "a refused key is erased");
    holds(
        &site.get(&desk, PANEL).await.body,
        &["data-key=\"library\""],
    );

    site.change(AiChange::OwnKeys(true));
    // Saved but not tested, it does not answer yet.
    let typed = format!("preset=mistral&key={KEY}");
    site.act(&desk, OWN, "", &typed).await;
    holds(
        &site.get(&desk, OWN).await.body,
        &["ending in qrst", "does not answer yet", "listed 2 models"],
    );
    site.act(&desk, OWN, "/modelo", "model=mine/mute").await;
    holds(
        &site.get(&desk, OWN).await.body,
        &["did not ask Elzevir for data", "own-key-state=\"library\""],
    );
    site.talk(&desk, "first").await;
    assert_eq!(site.provider.asked(), ["example/talker"]);
    site.register(&desk, KEY, "mine/talker").await;
    holds(
        &site.get(&desk, OWN).await.body,
        &["You use your own key: Mistral (mine/talker)."],
    );

    let panel = site.get(&desk, PANEL).await.body;
    holds(&panel, &["data-key=\"own\"", "Only you use it", OWN]);
    holds(&panel, &["The previous conversation ended"]);
    site.talk(&desk, "second").await;
    assert_eq!(site.provider.asked(), ["mine/talker"]);
    let panel = site.get(&shelver, PANEL).await.body;
    holds(&panel, &["data-key=\"library\"", "Use a key of my own"]);
    site.talk(&shelver, "third").await;
    assert_eq!(site.provider.asked(), ["example/talker"]);

    // Nobody sees another person's key, not even whoever looks after the AI Center.
    let system = site.sign_in("fictional-system").await;
    let center = site.get(&system, CENTER).await.body;
    holds(&center, &["One person has a key of their own"]);
    let other = site.get(&shelver, OWN).await.body;
    for page in [center, other] {
        assert!(!page.contains("qrst") && !page.contains("mine/talker"));
    }
    let db = std::fs::read(site.dir.path().join("elzevir.db")).unwrap();
    assert!(!String::from_utf8_lossy(&db).contains(KEY));

    // Removed, the library's answers again and the file is gone.
    let bare = site.act(&desk, OWN, "/remover", "").await;
    assert_eq!(bare.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(site.key_files(), 1);
    site.act(&desk, OWN, "/remover", "confirm=yes").await;
    assert_eq!(site.key_files(), 0);
    site.talk(&desk, "fourth").await;
    assert_eq!(site.provider.asked(), ["example/talker"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_left_open_saves_nothing_over_what_another_saved() {
    let site = site();
    site.change(AiChange::OwnKeys(true));
    let desk = site.sign_in("fictional-desk").await;
    let open = value(&site.get(&desk, OWN).await.body, "revision");
    site.register(&desk, KEY, "mine/talker").await;
    let form = format!(
        "csrf={}&revision={open}&preset=other&name=Fictional+provider\
         &address=https%3A%2F%2Flate.example%2Fv1&protocol=chat-completions&key=another",
        desk.csrf
    );
    let late = site.send(OWN, &desk.cookie, &desk.csrf, Some(&form)).await;
    assert_eq!(late.status, StatusCode::CONFLICT, "{}", late.body);
    // What was typed stays on the page, but for the key, and what was saved stays saved.
    holds(
        &late.body,
        &[
            "role=\"alert\"",
            "Someone else saved a change while this page was open.",
            "https://late.example/v1",
        ],
    );
    assert!(!late.body.contains("another"), "{}", late.body);
    assert_eq!(site.key_files(), 1);
    site.talk(&desk, "first").await;
    assert_eq!(site.provider.asked(), ["mine/talker"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_never_changes_account_by_itself() {
    let site = site();
    site.change(AiChange::OwnKeys(true));
    let desk = site.sign_in("fictional-desk").await;
    site.register(&desk, KEY, "mine/talker").await;
    *site.provider.broke.lock().unwrap() = Some("mine/talker");
    let page = site.talk(&desk, "first").await;
    holds(&page, &["Your account with the AI provider has no credit"]);
    assert_eq!(site.provider.asked(), ["mine/talker"], "asked only once");
    holds(&site.get(&desk, PANEL).await.body, &["data-key=\"own\""]);

    // The panel was drawn with one key, and another answers now: nothing is sent.
    let shown = value(&site.get(&desk, PANEL).await.body, "destino");
    site.act(&desk, OWN, "/remover", "confirm=yes").await;
    let form = format!("pergunta=second&destino={}", shown.replace(' ', "+"));
    let changed = site
        .send(PANEL, &desk.cookie, &desk.csrf, Some(&form))
        .await;
    assert_eq!(changed.status, StatusCode::PRECONDITION_FAILED);
    holds(&changed.body, &["Your question was not sent"]);
    let bare = site.send(PANEL, &desk.cookie, &desk.csrf, Some("pergunta=third"));
    assert_eq!(bare.await.status, StatusCode::PRECONDITION_FAILED);
    assert!(site.provider.asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_key_of_the_library_each_person_brings_one() {
    let site = site();
    let system = site.sign_in("fictional-system").await;
    let desk = site.sign_in("fictional-desk").await;
    let removed = site.act(&system, CENTER, "/chave/remover", "confirm=yes");
    assert_eq!(removed.await.status, StatusCode::SEE_OTHER);
    let closed = site.get(&desk, PANEL).await;
    assert_eq!(closed.status, StatusCode::NOT_FOUND);

    // The first key asks whose it is, with nothing marked, and does not guess.
    let page = site.get(&system, CENTER).await.body;
    holds(&page, &["Whose key is this?", "value=\"mine\" required>"]);
    holds(&page, &["value=\"library\" required>"]);
    let typed = format!("preset=mistral&key={KEY}");
    let unsaid = site.act(&system, CENTER, "/provedor", &typed).await;
    assert_eq!(unsaid.status, StatusCode::UNPROCESSABLE_ENTITY);
    holds(&unsaid.body, &["Say whose key this is"]);
    // "Mine" takes the permission of the assistant, which this account lacks.
    let mine = format!("{typed}&whose=mine");
    let denied = site.act(&system, CENTER, "/provedor", &mine).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    holds(&denied.body, &["needs the permission to use the assistant"]);
    assert!(!site.dir.path().join("ai-key.json").exists());
    assert_eq!(site.key_files(), 0);

    site.grant("fictional-system", Permission::Assistant);
    let system = site.sign_in("fictional-system").await;
    let saved = site.act(&system, CENTER, "/provedor", &mine).await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    assert!(!site.dir.path().join("ai-key.json").exists());
    let tested = site.act(&system, OWN, "/modelo", "model=mine/talker");
    assert_eq!(tested.await.status, StatusCode::SEE_OTHER);
    site.talk(&system, "first").await;
    assert_eq!(site.provider.asked(), ["mine/talker"]);

    // For the others the button explains what is missing, and asks nothing.
    let bar = site.get(&desk, "/equipe/barra").await.body;
    holds(&bar, &["aria-controls=\"assistant\""]);
    let panel = site.get(&desk, PANEL).await;
    assert_eq!(panel.status, StatusCode::OK);
    holds(&panel.body, &["No access key answers you yet", OWN]);
    assert!(!panel.body.contains("textarea"));
    let asked = site.send(PANEL, &desk.cookie, &desk.csrf, Some("pergunta=x"));
    assert_eq!(asked.await.status, StatusCode::PRECONDITION_FAILED);
    site.register(&desk, OTHER_KEY, "mine/talker").await;
    site.talk(&desk, "second").await;
    assert_eq!(site.provider.asked(), ["mine/talker"]);
    assert_eq!(site.key_files(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_library_stops_these_keys_and_its_limits_do_not_count_them() {
    let site = site();
    let system = site.sign_in("fictional-system").await;
    let desk = site.sign_in("fictional-desk").await;
    let saved = site.act(&system, CENTER, "/chaves-pessoais", "offered=yes");
    assert_eq!(saved.await.status, StatusCode::SEE_OTHER);
    site.register(&desk, KEY, "mine/talker").await;
    site.change(AiChange::Limits(AiLimits {
        institution: Some(0),
        operator: Some(0),
    }));
    site.talk(&desk, "first").await;
    assert_eq!(site.provider.asked(), ["mine/talker"]);

    let saved = site.act(&system, CENTER, "/chaves-pessoais", "").await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER);
    let page = site.get(&desk, OWN).await.body;
    holds(&page, &["stopped accepting", "own-key-state=\"library\""]);
    holds(&page, &["Delete my key"]);
    let over = site.ask(&desk, "second").await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(site.provider.asked().is_empty());
    assert_eq!(site.key_files(), 1, "it is kept");

    // Accepted again, it answers again, also after another start of the server.
    site.change(AiChange::OwnKeys(true));
    tokio::task::block_in_place(|| site.center.apply()).unwrap();
    site.talk(&desk, "third").await;
    assert_eq!(site.provider.asked(), ["mine/talker"]);
    // A disabled account loses the file at the next start.
    let sql = "INSERT INTO disabled_staff (staff_id)
               SELECT id FROM staff_accounts WHERE login = 'fictional-desk'";
    site.database().execute(sql, []).unwrap();
    tokio::task::block_in_place(|| site.center.apply()).unwrap();
    assert_eq!(site.key_files(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_of_ones_own_follows_the_choice_about_patrons() {
    let site = site();
    site.grant("fictional-desk", Permission::OperateDesk);
    site.change(AiChange::OwnKeys(true));
    let desk = site.sign_in("fictional-desk").await;
    site.register(&desk, KEY, "mine/talker").await;
    for accepts in [false, true, false] {
        site.change(AiChange::Patrons(accepts));
        let panel = site.get(&desk, PANEL).await.body;
        holds(&panel, &["data-key=\"own\""]);
        assert_eq!(panel.contains("Choose a patron"), accepts, "{panel}");
    }
}
