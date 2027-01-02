// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules that hide copies from the public, under Administration
//! (docs/specs/catalog/opac-visibility.md, items 18 to 21).

// Its choice is a form of this page. Declared here because `lib.rs` is at the size limit.
#[path = "own_searches.rs"]
pub(crate) mod own_searches;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::item_status::{StatusKind, StatusName};
use elzevir_app::missed_searches::KeptDays;
use elzevir_app::opac_rules::{
    HiddenCount, ItemRule, OpacRules, OpacRulesCommand, OpacRulesError, OpacRulesRefusal,
    OpacRulesStore, OpacSight, RuleStatus,
};
use elzevir_app::patrons::PatronCategory;
use elzevir_app::staff::Permission;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_web_templates::{
    I18n, MissedDaysView, NextShelfView, OnOrderView, OpacExemptCategory, OpacRuleGroup,
    OpacRuleOption, OpacRulesPage, WhoReportsView,
};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the page.
pub(crate) const PAGE: &str = "/equipe/admin/visibilidade";

/// Whether the operator changes the rules.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.opac_rules.is_some() && session.identity.can(Permission::CatalogPolicy)
}

/// Who reads the OPAC, for [`sight_of`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Viewer {
    /// The patron signed in, if any.
    pub patron: Option<PatronId>,
    /// Whether they are at a computer where the library shows the records hidden by their
    /// own flag (item 31).
    pub inside: bool,
}

impl Viewer {
    /// `patron` at the computer that sent `headers`.
    pub(crate) fn of(patron: Option<PatronId>, headers: &HeaderMap) -> Self {
        Self {
            patron,
            inside: crate::opac_closed::sees_hidden_records(headers),
        }
    }

    /// The staff, at a desk of the library.
    pub(crate) const fn desk() -> Self {
        Self {
            patron: None,
            inside: true,
        }
    }

    /// `patron`, wherever they are.
    pub(crate) const fn patron(patron: PatronId) -> Self {
        Self {
            patron: Some(patron),
            inside: false,
        }
    }
}

/// How `viewer` sees the OPAC (items 26 and 31): as anyone, unless the library lets their
/// category see what the rules hide or shows the hidden records at their computer. A
/// category that cannot be read is taken as anyone's. It reads the database, so it is called
/// where blocking is allowed.
pub(crate) fn sight_of(state: &AppState, viewer: Viewer) -> OpacSight {
    let sight = match (&state.opac_rules, viewer.patron) {
        (Some(store), Some(patron)) => store.sight_of(patron).unwrap_or_default(),
        _ => OpacSight::Public,
    };
    sight.at(viewer.inside)
}

/// Who sent `headers` to the OPAC, for [`sight_of`].
pub(crate) fn viewer(state: &AppState, headers: &HeaderMap) -> Viewer {
    let patron = crate::patron_login::current_patron(state, headers);
    Viewer::of(patron.map(|session| session.identity.id), headers)
}

/// The signed-in operator and the rules, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn OpacRulesStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.opac_rules.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::CatalogPolicy) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogPolicy,
        ])));
    }
    Ok((session, store))
}

/// The name of a status in every one of its rules.
const fn status_key(status: RuleStatus) -> &'static str {
    match status {
        RuleStatus::Lost => "item-status-lost",
        RuleStatus::Damaged => "item-status-damaged",
        RuleStatus::Withdrawn => "item-status-withdrawn",
        RuleStatus::NotForLoan => "item-status-not-for-loan",
        RuleStatus::Restricted => "item-status-restricted",
    }
}

/// The kind whose numbers the library names; it names none of "restricted".
const fn named_kind(status: RuleStatus) -> Option<StatusKind> {
    match status {
        RuleStatus::Lost => Some(StatusKind::Lost),
        RuleStatus::Damaged => Some(StatusKind::Damaged),
        RuleStatus::Withdrawn => Some(StatusKind::Withdrawn),
        RuleStatus::NotForLoan => Some(StatusKind::NotForLoan),
        RuleStatus::Restricted => None,
    }
}

/// The value a rule is posted with: `lost`, `lost:2`, `collection:14`.
fn posted(rule: ItemRule) -> String {
    match rule.parts() {
        (criterion, Some(value)) => format!("{criterion}:{value}"),
        (criterion, None) => criterion.to_owned(),
    }
}

/// The rule of a posted value.
fn rule_of(posted: &str) -> Option<ItemRule> {
    match posted.split_once(':') {
        Some((criterion, value)) => ItemRule::from_parts(criterion, Some(value.parse().ok()?)),
        None => ItemRule::from_parts(posted, None),
    }
}

/// What the page reads, together.
struct Read {
    rules: OpacRules,
    now: HiddenCount,
    /// How many Items each rule matches.
    copies: BTreeMap<ItemRule, u64>,
    codes: CodeLists,
    names: Vec<StatusName>,
    /// The patron categories, which may see what the rules hide.
    categories: Vec<PatronCategory>,
    /// The form of the copies on the way.
    on_order: Option<OnOrderView>,
    /// The form of the period of the searches without a result.
    missed_days: Option<MissedDaysView>,
    /// The form of who may report a mistake.
    who_reports: Vec<WhoReportsView>,
    /// The form of the page of the most used titles.
    popular: Option<OnOrderView>,
    /// The form of the next shelf.
    shelf: Option<NextShelfView>,
    /// The form of the visitor's own searches.
    own_searches: Option<OnOrderView>,
}

async fn read(state: &AppState, store: &Arc<dyn OpacRulesStore>) -> Result<Read, Box<Response>> {
    read_asking(state, store, None).await
}

/// [`read`], with what keeping the searches without a result for `asked` days would delete.
async fn read_asking(
    state: &AppState,
    store: &Arc<dyn OpacRulesStore>,
    asked: Option<KeptDays>,
) -> Result<Read, Box<Response>> {
    let store = Arc::clone(store);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let statuses = state.item_statuses.clone();
    let patrons = state.patrons.clone();
    let worker_state = state.clone();
    let read = move || -> Result<Read, OpacRulesError> {
        let unavailable =
            |error: &dyn std::fmt::Display| OpacRulesError::Unavailable(error.to_string());
        let rules = store.opac_rules()?;
        Ok(Read {
            now: store.hidden_by(&rules.rules, rules.hide_emptied_records)?,
            copies: store.copies_by_rule()?,
            codes: catalog.codes().map_err(|error| unavailable(&error))?,
            names: statuses
                .map(|statuses| statuses.status_names())
                .transpose()
                .map_err(|error| unavailable(&error))?
                .unwrap_or_default(),
            categories: patrons
                .map(|patrons| patrons.categories())
                .transpose()
                .map_err(|error| unavailable(&error))?
                .unwrap_or_default(),
            on_order: crate::opac_on_order::view(&worker_state),
            missed_days: crate::missed_days::view(&worker_state, asked),
            who_reports: crate::report_choice::views(&worker_state),
            popular: crate::popular::view(&worker_state),
            shelf: crate::next_shelf::view(&worker_state),
            own_searches: own_searches::view(&worker_state),
            rules,
        })
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(read)) => Ok(read),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The groups of the form, drawn over one set of marks.
struct Groups<'a> {
    t: &'a I18n,
    read: &'a Read,
    marked: &'a BTreeSet<ItemRule>,
}

impl Groups<'_> {
    fn option(&self, rule: ItemRule, label: String) -> OpacRuleOption {
        let copies = self.read.copies.get(&rule).copied().unwrap_or(0);
        OpacRuleOption {
            value: posted(rule),
            label,
            count: self
                .t
                .get_numbers("opac-rules-copies", &[("count", copies)]),
            checked: self.marked.contains(&rule),
        }
    }

    /// `None` when the library has nothing to choose there.
    fn group(&self, key: &str, options: Vec<OpacRuleOption>) -> Option<OpacRuleGroup> {
        let marked = options.iter().filter(|option| option.checked).count();
        (!options.is_empty()).then(|| OpacRuleGroup {
            name: self.t.get(key),
            marked: (marked > 0).then(|| {
                self.t.get_numbers(
                    "opac-rules-marked",
                    &[("count", u64::try_from(marked).unwrap_or(u64::MAX))],
                )
            }),
            open: marked > 0 || key == "opac-rules-group-status",
            options,
        })
    }

    /// "Lost: long overdue", or "Lost (2)" for a number without a name.
    fn status_label(&self, status: RuleStatus, name: &str, number: i64) -> String {
        let named = self
            .read
            .names
            .iter()
            .find(|named| Some(named.kind) == named_kind(status) && named.number == number);
        match named {
            Some(named) => self.t.get_texts(
                "opac-rules-one-status",
                &[("status", name), ("name", &named.label)],
            ),
            None => format!("{name} ({number})"),
        }
    }

    /// Any number of each status, then each number the library named, uses or hides.
    fn statuses(&self) -> Vec<OpacRuleOption> {
        let mut options = Vec::new();
        for status in RuleStatus::ALL {
            let any = ItemRule::Status {
                status,
                number: None,
            };
            let name = self.t.get(status_key(status));
            options.push(self.option(any, self.t.get_with("opac-rules-any", "status", &name)));
            let named = self
                .read
                .names
                .iter()
                .filter(|named| Some(named.kind) == named_kind(status))
                .map(|named| named.number);
            let known = self
                .read
                .copies
                .keys()
                .chain(self.marked)
                .filter_map(|rule| match *rule {
                    ItemRule::Status { status: of, number } if of == status => number,
                    _ => None,
                });
            for number in named.chain(known).collect::<BTreeSet<_>>() {
                let label = self.status_label(status, &name, number);
                let number = Some(number);
                options.push(self.option(ItemRule::Status { status, number }, label));
            }
        }
        options
    }

    fn all(&self) -> Vec<OpacRuleGroup> {
        let codes = &self.read.codes;
        let branches = |rule: fn(_) -> ItemRule| {
            codes
                .branches
                .iter()
                .map(|branch| self.option(rule(branch.id), branch.name.clone()))
                .collect()
        };
        let placed = |branch, name: &str| format!("{} / {name}", codes.branch(branch));
        [
            self.group("opac-rules-group-status", self.statuses()),
            self.group(
                "opac-rules-group-policy",
                codes
                    .policies
                    .iter()
                    .map(|policy| self.option(ItemRule::Policy(policy.id), policy.name.clone()))
                    .collect(),
            ),
            self.group(
                "opac-rules-group-collection",
                codes
                    .collections
                    .iter()
                    .map(|collection| {
                        self.option(
                            ItemRule::Collection(collection.id),
                            placed(collection.branch, &collection.name),
                        )
                    })
                    .collect(),
            ),
            self.group(
                "opac-rules-group-sublocation",
                codes
                    .locations
                    .iter()
                    .map(|place| {
                        self.option(
                            ItemRule::Sublocation(place.id),
                            placed(place.branch, &place.name),
                        )
                    })
                    .collect(),
            ),
            self.group("opac-rules-group-home", branches(ItemRule::HomeBranch)),
            self.group(
                "opac-rules-group-holding",
                branches(ItemRule::HoldingBranch),
            ),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// "214 copies are hidden, and 37 records leave the OPAC with them."
fn count_text(t: &I18n, key: &str, count: HiddenCount) -> String {
    t.get_numbers(key, &[("copies", count.copies), ("records", count.records)])
}

/// A save, as a line of the History (item 21).
pub(crate) fn said(
    t: &I18n,
    rules: usize,
    hides_emptied_records: bool,
    exempt_categories: usize,
) -> String {
    let emptied = if hides_emptied_records {
        "trail-opac-rules-emptied-leave"
    } else {
        "trail-opac-rules-emptied-stay"
    };
    let line = |key: &str, count: usize| {
        t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(u64::MAX))])
    };
    let mut said = format!(
        "{} {}",
        line("trail-opac-rules-save", rules),
        t.get(emptied)
    );
    if exempt_categories > 0 {
        said.push(' ');
        said.push_str(&line("trail-opac-rules-exempt", exempt_categories));
    }
    said
}

/// What the form holds, marked and not saved yet.
struct Marked {
    rules: BTreeSet<ItemRule>,
    hides_emptied: bool,
    exempt: BTreeSet<PatronCategoryId>,
}

impl Marked {
    /// The choice to save: the default stays the default until the library picks the other.
    fn choice(&self, saved: Option<bool>) -> Option<bool> {
        match (saved, self.hides_emptied) {
            (None, true) => None,
            (_, picked) => Some(picked),
        }
    }
}

/// What the page says above the form.
#[derive(Default)]
struct Said {
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
    preview: Option<String>,
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    read: &Read,
    marked: Option<Marked>,
    said: Said,
) -> Response {
    let t = &state.inner.i18n;
    let saved: BTreeSet<ItemRule> = read.rules.rules.iter().copied().collect();
    let saved_exempt: BTreeSet<_> = read.rules.exempt_categories.iter().copied().collect();
    let marked = marked.unwrap_or_else(|| Marked {
        rules: saved.clone(),
        hides_emptied: read.rules.hides_emptied_records(),
        exempt: saved_exempt.clone(),
    });
    let source = if read.rules.hide_emptied_records.is_some() {
        "opac-rules-emptied-library"
    } else {
        "opac-rules-emptied-default"
    };
    let status = said
        .refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let groups = Groups {
        t,
        read,
        marked: &marked.rules,
    };
    let body = render(&OpacRulesPage {
        t,
        csrf: &session.csrf,
        row_version: read.rules.row_version,
        now: if saved.is_empty() {
            t.get("opac-rules-now-none")
        } else {
            count_text(t, "opac-rules-now", read.now)
        },
        groups: groups.all(),
        hides_emptied: marked.hides_emptied,
        source: t.get(source),
        exempt: read
            .categories
            .iter()
            .map(|category| OpacExemptCategory {
                id: category.id.0,
                name: category.name.clone(),
                checked: marked.exempt.contains(&category.id),
            })
            .collect(),
        preview: said.preview,
        unsaved: marked.rules != saved
            || marked.hides_emptied != read.rules.hides_emptied_records()
            || marked.exempt != saved_exempt,
        notice: said.notice,
        refused: said.refused.map(|(_, message)| message),
        on_order: read.on_order.clone(),
        missed_days: read.missed_days.clone(),
        who_reports: read.who_reports.clone(),
        popular: read.popular.clone(),
        shelf: read.shelf.clone(),
        own_searches: read.own_searches.clone(),
    });
    (status, body).into_response()
}

/// Query string of the page: what the last change did.
#[derive(Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
    /// The period previewed for the searches without a result.
    #[serde(default)]
    dias: Option<u16>,
}

/// `GET /equipe/admin/visibilidade` (item 18).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let said = Said {
        notice: match params.feito.as_deref() {
            Some("salvo") => Some(state.inner.i18n.get("opac-rules-saved")),
            Some(
                "a-caminho" | "erros" | "problemas" | "populares" | "estante" | "minhas-buscas",
            ) => Some(state.inner.i18n.get("opac-on-order-saved")),
            Some("buscas") => Some(state.inner.i18n.get("missed-days-saved")),
            _ => None,
        },
        ..Said::default()
    };
    match read_asking(&state, &store, params.dias.and_then(KeptDays::new)).await {
        Ok(read) => page(&state, &session, &read, None, said),
        Err(response) => *response,
    }
}

/// The page as it is stored now, saying why another of its forms was refused.
pub(crate) async fn refused_page(
    state: &AppState,
    headers: &HeaderMap,
    message: String,
) -> Response {
    let (session, store) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let said = Said {
        refused: Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
        ..Said::default()
    };
    match read(state, &store).await {
        Ok(read) => page(state, &session, &read, None, said),
        Err(response) => *response,
    }
}

/// The fields of a posted form.
struct Fields {
    csrf: String,
    row_version: i64,
    marked: Marked,
    saves: bool,
}

/// The posted fields; `None` for one the form does not have.
fn fields_of(posted: Vec<(String, String)>) -> Option<Fields> {
    let mut fields = Fields {
        csrf: String::new(),
        row_version: 0,
        marked: Marked {
            rules: BTreeSet::new(),
            hides_emptied: true,
            exempt: BTreeSet::new(),
        },
        saves: false,
    };
    for (name, value) in posted {
        match (name.as_str(), value.as_str()) {
            ("csrf", _) => fields.csrf = value,
            ("row_version", _) => fields.row_version = value.parse().ok()?,
            ("regra", _) => {
                fields.marked.rules.insert(rule_of(&value)?);
            }
            ("categoria", _) => {
                let id = value.parse().ok()?;
                fields.marked.exempt.insert(PatronCategoryId(id));
            }
            ("vazio", "sai") => fields.marked.hides_emptied = true,
            ("vazio", "fica") => fields.marked.hides_emptied = false,
            ("acao", "salvar") => fields.saves = true,
            ("acao", "previa") => fields.saves = false,
            _ => return None,
        }
    }
    Some(fields)
}

/// `POST /equipe/admin/visibilidade`: previews or saves (items 19 and 20).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Vec<(String, String)>>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(fields) = fields_of(posted) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let read = match read(&state, &store).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let rules: Vec<ItemRule> = fields.marked.rules.iter().copied().collect();
    let hide_emptied_records = fields.marked.choice(read.rules.hide_emptied_records);
    if !fields.saves {
        let counted =
            tokio::task::spawn_blocking(move || store.hidden_by(&rules, hide_emptied_records));
        let Ok(Ok(count)) = counted.await else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let said = Said {
            preview: Some(count_text(t, "opac-rules-preview", count)),
            ..Said::default()
        };
        return page(&state, &session, &read, Some(fields.marked), said);
    }
    let command = OpacRulesCommand::Save {
        rules,
        hide_emptied_records,
        exempt_categories: fields.marked.exempt.iter().copied().collect(),
        row_version: fields.row_version,
    };
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || store.change_opac_rules(actor, command)).await {
        Ok(Ok(())) => Redirect::to(&format!("{PAGE}?feito=salvo")).into_response(),
        Ok(Err(OpacRulesError::Refused(refusal))) => {
            // The marks stay, over the version stored now: saving again is a decision.
            let said = Said {
                refused: Some((StatusCode::UNPROCESSABLE_ENTITY, refused_text(t, refusal))),
                ..Said::default()
            };
            page(&state, &session, &read, Some(fields.marked), said)
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn refused_text(t: &I18n, refusal: OpacRulesRefusal) -> String {
    let count = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    match refusal {
        OpacRulesRefusal::Stale => t.get("opac-rules-error-stale"),
        OpacRulesRefusal::TooMany { given, limit } => t.get_numbers(
            "opac-rules-error-too-many",
            &[("given", count(given)), ("limit", count(limit))],
        ),
        OpacRulesRefusal::Unregistered(_) => t.get("opac-rules-error-unregistered"),
        OpacRulesRefusal::UnknownCategory(_) => t.get("opac-rules-error-category"),
        OpacRulesRefusal::NoStatus(status) => t.get_with(
            "opac-rules-error-no-status",
            "status",
            &t.get(status_key(status)),
        ),
    }
}
