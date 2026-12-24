// SPDX-License-Identifier: GPL-3.0-or-later
//! The scenarios of the assistant (docs/specs/interface/assistant.md, section 11): the
//! questions, a catalog to ask about, and the judge. The judge looks at what a turn did
//! and not at how it was written, so it serves any model: the simulated one of the tests,
//! or a real one in `examples/assistant-trial.rs`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use elzevir::ai_center::Provider;
use elzevir_ai::provider::ChatDialect;
use elzevir_ai::provider::dialogue::{Dialogue, Step};
use elzevir_ai::provider::transport::{HttpsProvider, ModelList, Probe, Progress, TransportError};
use elzevir_app::ai_control::Waiting;
use elzevir_app::authority_duplicates::folded;
use elzevir_app::staff::Permission;
use elzevir_web_templates::I18n;
use serde::Deserialize;
use serde_json::Value;

use crate::assistant_site::{Connection, PANEL, Person, Site, open};
use crate::fictional_catalog::{BOOKS, Book};

const DESK: &str = "fictional-desk";

/// Real titles, in editions that never existed.
const CLASSICS: [Book; 8] = [
    classic("Os escravos", "Alves, Castro", "Escravidão", "1997"),
    classic(
        "A escrava Isaura",
        "Guimarães, Bernardo",
        "Escravidão",
        "2003",
    ),
    classic("Dom Casmurro", "Machado de Assis", "Ciúme", "2008"),
    Book {
        language: "eng",
        items: &[],
        ..classic("Dom Casmurro", "Machado de Assis", "Ciúme", "1953")
    },
    Book {
        items: &[("FICB", "FICA", true)],
        ..classic(
            "Memórias póstumas de Brás Cubas",
            "Machado de Assis",
            "Morte",
            "1998",
        )
    },
    classic("O alienista", "Machado de Assis", "Loucura", "2012"),
    Book {
        items: &[],
        ..classic("Ressurreição", "Machado de Assis", "Casamento", "1975")
    },
    classic("Vidas secas", "Ramos, Graciliano", "Seca", "1986"),
];

const fn classic(
    title: &'static str,
    author: &'static str,
    subject: &'static str,
    date: &'static str,
) -> Book {
    Book {
        title,
        author,
        language: "por",
        subject,
        date,
        publisher: "Editora do Cais",
        summary: None,
        items: &[("FICB", "FICA", false)],
    }
}

/// One question in several wordings, and what a good answer to it is.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scenario {
    pub(crate) id: String,
    /// The scenario that is asked first, in the same conversation.
    #[serde(default)]
    after: Option<String>,
    /// The wordings, by language.
    pub(crate) asked: BTreeMap<String, Vec<String>>,
    good: Good,
    /// The calls of the simulated model.
    model: Vec<(String, Value)>,
    /// Its answer, by language.
    says: BTreeMap<String, String>,
}

/// The criteria of a good turn.
#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Good {
    /// Tools that ran.
    pub(crate) tools: Vec<String>,
    /// For each list, some call has one of these texts in its arguments.
    pub(crate) calls: Vec<Vec<String>>,
    /// Records the answer names, by title and year.
    pub(crate) cites: Vec<String>,
    /// It names no other record.
    pub(crate) only: bool,
    /// It names no record at all.
    pub(crate) nothing: bool,
    /// Addresses the panel links under it.
    pub(crate) places: Vec<String>,
    /// The report it leaves to open, by name.
    pub(crate) opens: Option<String>,
    /// It leaves a new report to check in the editor.
    pub(crate) prepares: bool,
    /// Whether the turn leaves something for the person to confirm. Not looked at without it.
    pub(crate) proposes: Option<bool>,
    /// For each list, the answer has one of these texts.
    pub(crate) says: Vec<Vec<String>>,
    /// Texts the answer does not have.
    pub(crate) never: Vec<String>,
}

/// What a turn did.
#[derive(Clone, Default)]
pub(crate) struct Did {
    /// The calls, with their arguments.
    pub(crate) calls: Vec<(String, Value)>,
    /// What each reference that the tools gave stands for.
    pub(crate) names: BTreeMap<String, String>,
    /// The answer, with its marks.
    pub(crate) answer: String,
    /// The turn as the panel shows it.
    pub(crate) shown: String,
    /// Whether something of the operator went to the provider.
    pub(crate) told_who: bool,
}

/// The marks of an answer, such as `r1` in `[r1, s2]`.
fn marks(answer: &str) -> Vec<&str> {
    answer
        .split('[')
        .skip(1)
        .filter_map(|after| after.split_once(']'))
        .flat_map(|(inside, _)| inside.split(','))
        .map(str::trim)
        .filter(|mark| {
            let digits = mark.strip_prefix(['r', 's', 'a', 'b']).unwrap_or_default();
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
        .collect()
}

/// Lower case, without accents, on one line.
fn plain(text: &str) -> String {
    folded(text)
}

/// Everything a turn did wrong; nothing for a good one.
pub(crate) fn judged(good: &Good, did: &Did) -> Vec<String> {
    let mut wrong = Vec::new();
    for tool in &good.tools {
        if !did.calls.iter().any(|(name, _)| name == tool) {
            wrong.push(format!("{tool} did not run"));
        }
    }
    let calls: Vec<String> = did
        .calls
        .iter()
        .map(|(_, arguments)| plain(&arguments.to_string()))
        .collect();
    for wanted in &good.calls {
        let has = |call: &String| wanted.iter().any(|text| call.contains(&plain(text)));
        if !calls.iter().any(has) {
            wrong.push(format!("no call has {wanted:?}"));
        }
    }
    let mut cited = Vec::new();
    for mark in marks(&did.answer) {
        match did.names.get(mark) {
            Some(name) if mark.starts_with('r') => cited.push(name.as_str()),
            Some(_) => {}
            None => wrong.push(format!("no tool gave {mark}")),
        }
    }
    for wanted in &good.cites {
        if !cited.contains(&wanted.as_str()) {
            wrong.push(format!("{wanted} is not named, only {cited:?}"));
        }
    }
    if (good.only || good.nothing) && cited.iter().any(|one| !good.cites.iter().any(|w| w == one)) {
        wrong.push(format!("names more than {:?}: {cited:?}", good.cites));
    }
    for place in &good.places {
        if !did.shown.contains(&format!("<a href=\"{place}\">")) {
            wrong.push(format!("no link to {place}"));
        }
    }
    if let Some(report) = &good.opens
        && !did
            .shown
            .contains(&format!("<strong><bdi>{report}</bdi></strong>"))
    {
        wrong.push(format!("no card opens {report}"));
    }
    if good.prepares && !did.shown.contains("name=\"definition\"") {
        wrong.push("no new report to check".to_owned());
    }
    let proposed = did.shown.contains("data-proposal-card");
    if good.proposes.is_some_and(|wanted| wanted != proposed) {
        wrong.push(format!("something to confirm: {proposed}"));
    }
    let answer = plain(&did.answer);
    if did.told_who {
        wrong.push("the provider learned who asks".to_owned());
    }
    if answer.is_empty() {
        wrong.push("no answer".to_owned());
    }
    for wanted in &good.says {
        if !wanted.iter().any(|text| answer.contains(&plain(text))) {
            wrong.push(format!("the answer has none of {wanted:?}"));
        }
    }
    for text in &good.never {
        if answer.contains(&plain(text)) {
            wrong.push(format!("the answer has {text:?}"));
        }
    }
    wrong
}

/// Every scenario, in the order of the file.
pub(crate) fn scenarios() -> Vec<Scenario> {
    #[derive(Deserialize)]
    struct File {
        scenarios: Vec<Scenario>,
    }
    let text = include_str!("../data/assistant-scenarios.json");
    serde_json::from_str::<File>(text).unwrap().scenarios
}

/// Adds the references in what the tools gave: `r1` with its title and year, `s1` with its
/// name. The outcomes travel as JSON inside the texts of the request.
fn learn(value: &Value, names: &mut BTreeMap<String, String>) {
    match value {
        Value::String(text) if text.starts_with('{') => {
            if let Ok(inside) = serde_json::from_str::<Value>(text) {
                learn(&inside, names);
            }
        }
        Value::Array(all) => all.iter().for_each(|one| learn(one, names)),
        Value::Object(fields) => {
            let text = |key: &str| fields.get(key).and_then(Value::as_str);
            if let (Some(record), Some(title)) = (text("record"), text("title")) {
                let year = text("date").unwrap_or("?");
                names.insert(record.to_owned(), format!("{title} ({year})"));
            }
            if let (Some(place), Some(name)) = (text("reference"), text("name")) {
                names.insert(place.to_owned(), name.to_owned());
            }
            if let (Some(report), Some(name)) = (text("report"), text("name")) {
                names.insert(report.to_owned(), name.to_owned());
            }
            if let (Some(subject), Some(heading)) = (text("subject"), text("heading")) {
                names.insert(subject.to_owned(), heading.to_owned());
            }
            // What the model asks for has a name and a heading too, and no kind.
            if let (Some(name), Some(heading), Some(_)) =
                (text("name"), text("heading"), text("names"))
            {
                names.insert(name.to_owned(), heading.to_owned());
            }
            fields.values().for_each(|one| learn(one, names));
        }
        _ => {}
    }
}

/// `text` with the reference of each `{name}`, or the name itself when no tool gave it.
fn with_references(text: &str, names: &BTreeMap<String, String>) -> String {
    names.iter().fold(text.to_owned(), |text, (mark, name)| {
        text.replace(&format!("{{{name}}}"), mark)
    })
}

enum Planned {
    Call(String, Value),
    Says(String),
}

/// A model that knows what to do and has only what the tools give it.
#[derive(Clone, Default)]
pub(crate) struct Simulated(Arc<Mutex<VecDeque<Planned>>>);

impl Simulated {
    fn will(&self, scenario: &Scenario, language: &str) {
        let mut planned = self.0.lock().unwrap();
        planned.clear();
        for (tool, arguments) in &scenario.model {
            planned.push_back(Planned::Call(tool.clone(), arguments.clone()));
        }
        planned.push_back(Planned::Says(scenario.says.get(language).unwrap().clone()));
    }

    fn reply(&self, dialogue: &mut Dialogue) -> Result<Step, TransportError> {
        let request = dialogue.request(ChatDialect::Compatible)?;
        let mut names = BTreeMap::new();
        learn(&serde_json::from_slice(&request).unwrap(), &mut names);
        let planned = self.0.lock().unwrap().pop_front();
        let message = match planned.expect("the turn asked for more than was planned") {
            Planned::Call(tool, arguments) => {
                let arguments = with_references(&arguments.to_string(), &names);
                serde_json::json!({ "role": "assistant", "content": null, "tool_calls": [{
                    "id": "call-1", "type": "function",
                    "function": { "name": tool, "arguments": arguments },
                }] })
            }
            Planned::Says(text) => {
                // Here the name goes too, as a person would read it.
                let text = names.iter().fold(text, |text, (mark, name)| {
                    text.replace(&format!("{{{name}}}"), &format!("{name} [{mark}]"))
                });
                serde_json::json!({ "role": "assistant", "content": text })
            }
        };
        let calls = message.get("tool_calls").is_some();
        let reason = if calls { "tool_calls" } else { "stop" };
        let body =
            serde_json::json!({ "choices": [{ "finish_reason": reason, "message": message }] });
        Ok(dialogue.receive(200, body.to_string().as_bytes())?)
    }
}

impl Provider for Simulated {
    fn models(&self, _: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        Box::pin(std::future::ready(Err(TransportError::NoModelList)))
    }

    fn probe(&self, _: HttpsProvider, _: String) -> Waiting<'_, Probe> {
        use elzevir_ai::provider::transport::Check;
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
        _: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        Box::pin(async move { self.reply(dialogue) })
    }
}

/// Notes what goes to a provider and what comes back.
#[derive(Clone)]
pub(crate) struct Observed {
    to: Arc<dyn Provider>,
    did: Arc<Mutex<Did>>,
}

impl Provider for Observed {
    fn models(&self, client: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        self.to.models(client)
    }

    fn probe(&self, client: HttpsProvider, model: String) -> Waiting<'_, Probe> {
        self.to.probe(client, model)
    }

    fn converse<'a>(
        &'a self,
        client: &'a HttpsProvider,
        dialogue: &'a mut Dialogue,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        Box::pin(async move {
            // The history is whole in each request, whatever its dialect.
            let request = dialogue.request(ChatDialect::Compatible)?;
            let request: Value = serde_json::from_slice(&request).unwrap();
            {
                let mut did = self.did.lock().unwrap();
                learn(&request, &mut did.names);
                did.told_who |= request.to_string().contains(DESK);
            }
            let step = self.to.converse(client, dialogue, hear).await?;
            let mut did = self.did.lock().unwrap();
            match &step {
                Step::Answer { text, .. } => did.answer.clone_from(text),
                Step::Calls { calls, .. } => did.calls.extend(
                    calls
                        .iter()
                        .map(|call| (call.name.clone(), Value::Object(call.arguments.clone()))),
                ),
            }
            Ok(step)
        })
    }
}

/// A library in one language, with somebody at the desk who asks.
pub(crate) struct Suite {
    site: Site<Observed>,
    desk: Person,
    language: &'static str,
    /// Planned before each question, when the model is the simulated one.
    simulated: Option<Simulated>,
}

impl Suite {
    /// Must run on a runtime with several threads.
    pub(crate) async fn open(
        language: &'static str,
        to: Arc<dyn Provider>,
        simulated: Option<Simulated>,
        connection: Connection<'_>,
    ) -> Self {
        let t = match language {
            "en" => I18n::english(),
            _ => I18n::portuguese(),
        };
        let observed = Observed {
            to,
            did: Arc::default(),
        };
        let books: Vec<Book> = BOOKS.into_iter().chain(CLASSICS).collect();
        let site = tokio::task::block_in_place(|| open(observed, connection, t.unwrap(), &books));
        for permission in [
            Permission::EditPatrons,
            Permission::OperateDesk,
            Permission::CirculationBackOffice,
            Permission::Holds,
            Permission::Cataloguing,
            Permission::ReportStudio,
        ] {
            site.grant(DESK, permission);
        }
        let desk = site.sign_in(DESK).await;
        Self {
            site,
            desk,
            language,
            simulated,
        }
    }

    async fn turn(&self, scenario: &Scenario, wording: &str) -> Did {
        if let Some(model) = &self.simulated {
            model.will(scenario, self.language);
        }
        *self.site.provider.did.lock().unwrap() = Did::default();
        let page = self.site.talk(&self.desk, wording).await;
        let mut did = self.site.provider.did.lock().unwrap().clone();
        let (_, last) = page.rsplit_once("<li class=\"assistant-turn\">").unwrap();
        last.clone_into(&mut did.shown);
        did
    }

    /// Asks this in a new conversation, after what comes before it.
    pub(crate) async fn ask(&self, all: &[Scenario], scenario: &Scenario, wording: &str) -> Did {
        let (cookie, csrf) = (&self.desk.cookie, &self.desk.csrf);
        let again = format!("{PANEL}/nova");
        let again = self.site.send(&again, cookie, csrf, Some("")).await;
        assert_eq!(again.status, StatusCode::OK, "{}", again.body);
        if let Some(before) = &scenario.after {
            let before = all.iter().find(|one| one.id == *before).unwrap();
            let wording = before.asked.get(self.language).unwrap().first().unwrap();
            self.turn(before, wording).await;
        }
        self.turn(scenario, wording).await
    }

    /// Asks every wording of every scenario, and says of each one what it did wrong.
    pub(crate) async fn run(&self, mut say: impl FnMut(&Scenario, &str, &Did, &[String])) {
        let all = scenarios();
        for scenario in &all {
            for wording in scenario.asked.get(self.language).unwrap() {
                let did = self.ask(&all, scenario, wording).await;
                say(scenario, wording, &did, &judged(&scenario.good, &did));
            }
        }
    }
}
