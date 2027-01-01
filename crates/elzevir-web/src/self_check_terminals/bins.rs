// SPDX-License-Identifier: GPL-3.0-or-later
//! The bins of the sorters: which one a returned Item falls in
//! (docs/specs/circulation/sip2.md, item 51).
//!
//! Koha: the preference `SIP2SortBinMapping`, a text the staff writes line by line.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CodeLists, Place};
use elzevir_app::sip_terminals::{
    SipTerminal, TerminalCommand, TerminalError, TerminalId, TerminalRefusal,
};
use elzevir_app::sort_bins::{
    ClassEnd, ClassNumber, KeptSortRule, MAX_BIN_NAME, MAX_SORT_RULES, SortRule, SortRuleCommand,
    SortRuleRefusal, SortScope, SortTests, Test,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_web_templates::{
    BinChoice, BinEnd, BinField, BinGroup, BinRow, BinTest, I18n, TerminalBinPage, TerminalBinsPage,
};
use serde::Deserialize;

use super::{ListQuery, SelfCheckTerminals, Unread, open, unavailable};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the list.
const BINS: &str = "/equipe/admin/autoatendimento/separacao";

/// What the pages read: the rules in their order, the terminals and what a rule may name.
struct Sorting {
    rules: Vec<KeptSortRule>,
    terminals: Vec<SipTerminal>,
    codes: CodeLists,
}

async fn sorting(state: &AppState, port: &SelfCheckTerminals) -> Result<Sorting, Unread> {
    let terminals = Arc::clone(&port.terminals);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = move || -> Result<Sorting, Unread> {
        Ok(Sorting {
            rules: terminals.sort_rules().map_err(|_| Unread)?,
            terminals: terminals.terminals().map_err(|_| Unread)?,
            codes: catalog.codes().map_err(|_| Unread)?,
        })
    };
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|_| Unread)?
}

impl Sorting {
    fn branch(&self, id: BranchId) -> &str {
        self.codes
            .branches
            .iter()
            .find(|branch| branch.id == id)
            .map_or("", |branch| branch.name.as_str())
    }

    /// "Terminals of Central" or "Terminal Entrance".
    fn scope_text(&self, t: &I18n, scope: SortScope) -> String {
        match scope {
            SortScope::Branch(id) => t.get_with("terminal-bins-of-branch", "name", self.branch(id)),
            SortScope::Terminal(id) => {
                let name = self.terminals.iter().find(|one| one.id == id);
                let name = name.map_or("", |one| one.entry.name.as_str());
                t.get_with("terminal-bins-of-terminal", "name", name)
            }
        }
    }

    /// What a rule asks of an Item, one text for each thing.
    fn tests_text(&self, t: &I18n, tests: &SortTests) -> Vec<String> {
        let codes = &self.codes;
        let policy = tests.policy.map(|test| {
            let named = codes.policies.iter().find(|one| one.id == test.value);
            ("policy", test.is, named.map(|one| one.name.as_str()))
        });
        let collection = tests.collection.map(|test| {
            (
                "collection",
                test.is,
                place_name(&codes.collections, &test.value),
            )
        });
        let location = tests.location.map(|test| {
            (
                "location",
                test.is,
                place_name(&codes.locations, &test.value),
            )
        });
        let home = tests
            .home
            .map(|test| ("home", test.is, Some(self.branch(test.value))));
        let named = [policy, collection, location, home].into_iter().flatten();
        let mut lines: Vec<String> = named
            .map(|(field, is, value)| {
                let key = if is {
                    "terminal-bins-text-is"
                } else {
                    "terminal-bins-text-is-not"
                };
                let field = t.get(&format!("terminal-bins-{field}"));
                let value = value.unwrap_or_default();
                t.get_texts(key, &[("field", &field), ("value", value)])
            })
            .collect();
        for (end, included, excluded) in [
            (
                &tests.from,
                "terminal-bins-text-from",
                "terminal-bins-text-after",
            ),
            (
                &tests.to,
                "terminal-bins-text-to",
                "terminal-bins-text-before",
            ),
        ] {
            if let Some(end) = end {
                let key = if end.included { included } else { excluded };
                lines.push(t.get_with(key, "number", &end.number.to_string()));
            }
        }
        lines
    }
}

fn place_name<'a, Id: PartialEq>(places: &'a [Place<Id>], id: &Id) -> Option<&'a str> {
    let place = places.iter().find(|place| place.id == *id)?;
    Some(&place.name)
}

fn page_of(kept: &KeptSortRule) -> String {
    format!("{BINS}/{}", kept.id.0)
}

/// `GET /equipe/admin/autoatendimento/separacao`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(read) = sorting(&state, &port).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let mut groups: Vec<(SortScope, BinGroup)> = Vec::new();
    for kept in &read.rules {
        let scope = kept.rule.scope;
        let place = groups.iter().position(|(other, _)| *other == scope);
        let group = if let Some(group) = place.and_then(|place| groups.get_mut(place)) {
            &mut group.1
        } else {
            let group = BinGroup {
                heading: read.scope_text(t, scope),
                own: matches!(scope, SortScope::Terminal(_)),
                rows: Vec::new(),
            };
            &mut groups.push_mut((scope, group)).1
        };
        let place = group.rows.len() + 1;
        let raise = (place > 1).then(|| {
            t.get_texts(
                "terminal-bins-raise-one",
                &[("place", &place.to_string()), ("bin", &kept.rule.bin)],
            )
        });
        group.rows.push(BinRow {
            url: page_of(kept),
            place,
            bin: kept.rule.bin.clone(),
            tests: read.tests_text(t, &kept.rule.tests),
            row_version: kept.row_version,
            raise,
        });
    }
    // Those of the branches first, each by name.
    groups.sort_by(|(_, one), (_, other)| {
        (one.own.cmp(&other.own))
            .then_with(|| elzevir_domain::names::compare(&one.heading, &other.heading))
    });
    let count = u64::try_from(read.rules.len()).unwrap_or(u64::MAX);
    render(&TerminalBinsPage {
        t,
        csrf: &session.csrf,
        total: t.get_numbers("terminal-bins-total", &[("count", count)]),
        groups: groups.into_iter().map(|(_, group)| group).collect(),
        notice: match query.feito.as_deref() {
            Some("salvo") => Some((t.get("terminal-bins-saved"), false)),
            Some("subiu") => Some((t.get("terminal-bins-raised"), false)),
            Some("retirado") => Some((t.get("terminal-bins-removed"), false)),
            Some("sumiu") => Some((t.get("terminal-bins-error-gone"), true)),
            Some("mudou") => Some((t.get("terminal-bins-error-moved"), true)),
            _ => None,
        },
    })
    .into_response()
}

/// The posted form. "Move up" and "Delete" post no field but the version.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(super) struct Posted {
    csrf: String,
    /// The button: `salvar`, `subir` or `retirar`.
    acao: String,
    row_version: i64,
    /// `f` and the branch, or `t` and the terminal.
    alvo: String,
    caixa: String,
    #[serde(rename = "politica-e")]
    policy_how: String,
    politica: String,
    #[serde(rename = "colecao-e")]
    collection_how: String,
    colecao: String,
    #[serde(rename = "local-e")]
    location_how: String,
    local: String,
    #[serde(rename = "filial-e")]
    home_how: String,
    filial: String,
    de: String,
    #[serde(rename = "de-inclui")]
    from_included: String,
    ate: String,
    #[serde(rename = "ate-inclui")]
    to_included: String,
}

/// Why nothing was saved, and the field to correct.
type Refused = (String, Option<BinField>);

/// Why the form says no rule yet.
enum Unsaid {
    /// A field to correct.
    Refused(Refused),
    /// A list has a value the page never offers.
    Unknown,
}

impl Posted {
    /// The form that says `rule`.
    fn of(rule: &SortRule) -> Self {
        fn said<T>(test: Option<Test<T>>, id: impl Fn(T) -> i64) -> (String, String) {
            test.map_or_else(
                || ("sim".to_owned(), String::new()),
                |test| {
                    let how = if test.is { "sim" } else { "nao" };
                    (how.to_owned(), id(test.value).to_string())
                },
            )
        }
        fn end(end: Option<&ClassEnd>, first: bool) -> (String, String) {
            // An empty range offers what people mean by "from 300 to 400": 300 enters.
            let included = end.map_or(first, |end| end.included);
            (
                end.map(|end| end.number.to_string()).unwrap_or_default(),
                if included { "sim" } else { "" }.to_owned(),
            )
        }
        let tests = &rule.tests;
        let (policy_how, politica) = said(tests.policy, |id| id.0);
        let (collection_how, colecao) = said(tests.collection, |id| id.0);
        let (location_how, local) = said(tests.location, |id| id.0);
        let (home_how, filial) = said(tests.home, |id| id.0);
        let (de, from_included) = end(tests.from.as_ref(), true);
        let (ate, to_included) = end(tests.to.as_ref(), false);
        Self {
            alvo: scope_value(rule.scope),
            caixa: rule.bin.clone(),
            policy_how,
            politica,
            collection_how,
            colecao,
            location_how,
            local,
            home_how,
            filial,
            de,
            from_included,
            ate,
            to_included,
            ..Self::default()
        }
    }

    /// The rule the form says.
    fn rule(&self, t: &I18n) -> Result<SortRule, Unsaid> {
        fn test<T>(
            how: &str,
            value: &str,
            id: impl Fn(i64) -> T,
        ) -> Result<Option<Test<T>>, Unsaid> {
            if value.is_empty() {
                return Ok(None);
            }
            let is = match how {
                "sim" => true,
                "nao" => false,
                _ => return Err(Unsaid::Unknown),
            };
            let value = value.parse().map(id).map_err(|_| Unsaid::Unknown)?;
            Ok(Some(Test { is, value }))
        }
        let end = |typed: &str, included: &str, field| {
            if typed.trim().is_empty() {
                return Ok(None);
            }
            let number = ClassNumber::parse(typed).map_err(|_| {
                let why = t.get_with("terminal-bins-error-number", "typed", typed.trim());
                Unsaid::Refused((why, Some(field)))
            })?;
            Ok(Some(ClassEnd {
                number,
                included: !included.is_empty(),
            }))
        };
        if self.alvo.is_empty() {
            let why = t.get("terminal-bins-error-scope");
            return Err(Unsaid::Refused((why, Some(BinField::Scope))));
        }
        let scope = |id: &str| id.parse::<i64>().map_err(|_| Unsaid::Unknown);
        let scope = if let Some(branch) = self.alvo.strip_prefix('f') {
            SortScope::Branch(BranchId(scope(branch)?))
        } else if let Some(terminal) = self.alvo.strip_prefix('t') {
            SortScope::Terminal(TerminalId(scope(terminal)?))
        } else {
            return Err(Unsaid::Unknown);
        };
        Ok(SortRule {
            scope,
            bin: self.caixa.trim().to_owned(),
            tests: SortTests {
                policy: test(&self.policy_how, &self.politica, PolicyId)?,
                collection: test(&self.collection_how, &self.colecao, CollectionId)?,
                location: test(&self.location_how, &self.local, SublocationId)?,
                home: test(&self.home_how, &self.filial, BranchId)?,
                from: end(&self.de, &self.from_included, BinField::From)?,
                to: end(&self.ate, &self.to_included, BinField::To)?,
            },
        })
    }
}

fn scope_value(scope: SortScope) -> String {
    match scope {
        SortScope::Branch(id) => format!("f{}", id.0),
        SortScope::Terminal(id) => format!("t{}", id.0),
    }
}

/// The values of a list, with `chosen` marked by its number.
fn choices<'a>(named: impl Iterator<Item = (i64, &'a str)>, chosen: &str) -> Vec<BinChoice> {
    named
        .map(|(id, name)| BinChoice {
            value: id.to_string(),
            label: name.to_owned(),
            chosen: id.to_string() == chosen,
        })
        .collect()
}

/// A location or a collection once for each name, because a rule looks for the name in
/// every branch.
fn by_name<Id: Copy>(
    places: &[Place<Id>],
    number: impl Fn(Id) -> i64,
    chosen: &str,
) -> Vec<BinChoice> {
    let chosen = places
        .iter()
        .find(|place| number(place.id).to_string() == chosen)
        .map(|place| place.name.as_str());
    let mut seen = BTreeSet::new();
    places
        .iter()
        .filter(|place| seen.insert(place.name.as_str()))
        .map(|place| BinChoice {
            value: number(place.id).to_string(),
            label: place.name.clone(),
            chosen: chosen == Some(place.name.as_str()),
        })
        .collect()
}

/// What the form shows besides the rule: whether it was typed, why it was refused, and
/// whether someone else changed it.
type Said = (bool, Option<Refused>, bool);

fn form(
    state: &AppState,
    session: &ActiveSession,
    read: &Sorting,
    kept: Option<&KeptSortRule>,
    fields: &Posted,
    (typed, refused, conflict): Said,
) -> Response {
    let t = &state.inner.i18n;
    let branches = || {
        let branches = read.codes.branches.iter();
        branches.map(|branch| (branch.id.0, branch.name.as_str()))
    };
    let scopes = branches()
        .map(|(id, _)| SortScope::Branch(BranchId(id)))
        .chain(read.terminals.iter().map(|one| SortScope::Terminal(one.id)))
        .map(|scope| BinChoice {
            value: scope_value(scope),
            label: read.scope_text(t, scope),
            chosen: scope_value(scope) == fields.alvo,
        })
        .collect();
    let policies = read.codes.policies.iter();
    let policies = policies.map(|one| (one.id.0, one.name.as_str()));
    let tests = [
        (
            "politica",
            "policy",
            &fields.policy_how,
            choices(policies, &fields.politica),
        ),
        (
            "colecao",
            "collection",
            &fields.collection_how,
            by_name(&read.codes.collections, |id| id.0, &fields.colecao),
        ),
        (
            "local",
            "location",
            &fields.location_how,
            by_name(&read.codes.locations, |id| id.0, &fields.local),
        ),
        (
            "filial",
            "home",
            &fields.home_how,
            choices(branches(), &fields.filial),
        ),
    ]
    .into_iter()
    .map(|(field, key, how, values)| {
        let label = t.get(&format!("terminal-bins-{key}"));
        BinTest {
            field,
            how_label: t.get_with("terminal-bins-how", "field", &label),
            label,
            is: how != "nao",
            values,
        }
    })
    .collect();
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let page = render(&TerminalBinPage {
        t,
        csrf: &session.csrf,
        heading: match kept {
            Some(kept) => t.get_with("terminal-bins-one", "bin", &kept.rule.bin),
            None => t.get("terminal-bins-new"),
        },
        action: kept.map_or_else(|| format!("{BINS}/nova"), page_of),
        row_version: kept.map(|kept| kept.row_version),
        scopes,
        bin: fields.caixa.clone(),
        tests,
        from: BinEnd {
            number: fields.de.clone(),
            included: !fields.from_included.is_empty(),
        },
        to: BinEnd {
            number: fields.ate.clone(),
            included: !fields.to_included.is_empty(),
        },
        unsaved: typed,
        refused,
        conflict,
    });
    (status, page).into_response()
}

/// `GET /equipe/admin/autoatendimento/separacao/nova`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let fields = Posted {
        from_included: "sim".to_owned(),
        ..Posted::default()
    };
    match sorting(&state, &port).await {
        Ok(read) => form(&state, &session, &read, None, &fields, (false, None, false)),
        Err(Unread) => unavailable(),
    }
}

/// `GET /equipe/admin/autoatendimento/separacao/{id}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(read) = sorting(&state, &port).await else {
        return unavailable();
    };
    match read.rules.iter().find(|kept| kept.id.0 == id) {
        Some(kept) => {
            let fields = Posted::of(&kept.rule);
            let said = (false, None, false);
            form(&state, &session, &read, Some(kept), &fields, said)
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `POST /equipe/admin/autoatendimento/separacao/nova`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    write(&state, &headers, None, &posted).await
}

/// `POST /equipe/admin/autoatendimento/separacao/{id}`: saves the rule, raises it or takes
/// it away.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    write(&state, &headers, Some(id), &posted).await
}

fn back(done: &str) -> Response {
    Redirect::to(&format!("{BINS}?feito={done}")).into_response()
}

async fn write(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<i64>,
    posted: &Posted,
) -> Response {
    let (session, port) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(read) = sorting(state, &port).await else {
        return unavailable();
    };
    let kept = id.and_then(|id| read.rules.iter().find(|kept| kept.id.0 == id));
    if id.is_some() && kept.is_none() {
        return back("sumiu");
    }
    let t = &state.inner.i18n;
    let row_version = posted.row_version;
    let (command, done) = match (posted.acao.as_str(), kept) {
        ("subir", Some(kept)) => {
            let (id, bin) = (kept.id, kept.rule.bin.clone());
            let command = SortRuleCommand::Raise {
                id,
                row_version,
                bin,
            };
            (command, "subiu")
        }
        ("retirar", Some(kept)) => {
            let (id, bin) = (kept.id, kept.rule.bin.clone());
            let command = SortRuleCommand::Remove {
                id,
                row_version,
                bin,
            };
            (command, "retirado")
        }
        ("salvar", kept) => {
            let rule = match posted.rule(t) {
                Ok(rule) => rule,
                Err(Unsaid::Unknown) => return StatusCode::BAD_REQUEST.into_response(),
                Err(Unsaid::Refused(why)) => {
                    let said = (true, Some(why), false);
                    return form(state, &session, &read, kept, posted, said);
                }
            };
            let command = match kept {
                None => SortRuleCommand::Add(rule),
                Some(kept) => SortRuleCommand::Change {
                    id: kept.id,
                    row_version,
                    rule,
                },
            };
            (command, "salvo")
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let actor = session.identity.id;
    let terminals = Arc::clone(&port.terminals);
    let changed = tokio::task::spawn_blocking(move || {
        terminals.change_terminals(Some(actor), TerminalCommand::SortRule(command))
    })
    .await;
    match changed {
        Ok(Ok(_)) => back(done),
        Ok(Err(TerminalError::Refused(TerminalRefusal::Gone))) => back("sumiu"),
        // Only the form has what was typed to keep.
        Ok(Err(TerminalError::Refused(TerminalRefusal::Stale))) if done == "subiu" => back("mudou"),
        Ok(Err(TerminalError::Refused(refusal))) => {
            let Ok(now) = sorting(state, &port).await else {
                return unavailable();
            };
            let kept = id.and_then(|id| now.rules.iter().find(|kept| kept.id.0 == id));
            let conflict = refusal == TerminalRefusal::Stale;
            let said = (done == "salvo", Some(refused_text(t, &refusal)), conflict);
            let kept_fields = kept.map(|kept| Posted::of(&kept.rule));
            let fields = match (&kept_fields, done) {
                (Some(fields), "retirado") => fields,
                _ => posted,
            };
            form(state, &session, &now, kept, fields, said)
        }
        Ok(Err(TerminalError::Denied)) => crate::refusal::lacks(&[Permission::SelfCheckTerminals]),
        _ => unavailable(),
    }
}

/// Why a change was refused, and the field to correct.
fn refused_text(t: &I18n, refusal: &TerminalRefusal) -> Refused {
    let limited = |key: &str, limit: usize| {
        t.get_numbers(key, &[("limit", u64::try_from(limit).unwrap_or(u64::MAX))])
    };
    match refusal {
        TerminalRefusal::SortRule(SortRuleRefusal::Bin) => (
            limited("terminal-bins-error-bin", MAX_BIN_NAME),
            Some(BinField::Bin),
        ),
        TerminalRefusal::SortRule(SortRuleRefusal::SaysNothing) => {
            (t.get("terminal-bins-error-nothing"), None)
        }
        TerminalRefusal::SortRule(SortRuleRefusal::EmptyRange) => {
            (t.get("terminal-bins-error-range"), Some(BinField::From))
        }
        TerminalRefusal::SortRule(SortRuleRefusal::NamesGone) => {
            (t.get("terminal-bins-error-names"), None)
        }
        TerminalRefusal::SortRule(SortRuleRefusal::TooMany) => {
            (limited("terminal-bins-error-many", MAX_SORT_RULES), None)
        }
        TerminalRefusal::Stale => (t.get("terminal-bins-error-stale"), None),
        // The others are of the terminals, and no rule meets them.
        _ => (t.get("terminal-bins-error-gone"), None),
    }
}
