// SPDX-License-Identifier: GPL-3.0-or-later
//! Administration > Switch from Koha: the latest switch report, one list at a time
//! (docs/specs/migration/koha-cutover.md, item 11a), and the report read and accepted
//! before it (docs/specs/migration/before-the-switch.md).

pub(crate) mod preview;
pub mod report;

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::koha_migration::{KohaRule, RuleLeftover};
use elzevir_app::koha_switch_report::preview::SwitchStart;
use elzevir_app::koha_switch_report::{
    LINES_PER_PAGE, Outcome, PreferenceFate, PreferenceLine, RecordedSwitch, ReportLine, RuleFate,
    RuleLine, SwitchReport, SwitchStep,
};
use elzevir_app::staff::Permission;
use elzevir_data::RuleKind;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::circulation_rules::{AbsentModule, PendingRule};
use elzevir_web_templates::{I18n, StaffKohaSwitch, SwitchListLink, SwitchRow};
use serde::Deserialize;

use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/admin/troca-koha";

/// Most pages asked for; a list of the report is far shorter.
const MAX_PAGE: usize = 10_000;

/// The query string: the list and its page.
#[derive(Deserialize)]
pub(crate) struct SwitchParams {
    lista: Option<String>,
    pagina: Option<String>,
    /// `antes`: the report read before the switch.
    relatorio: Option<String>,
    /// A group of that report, whole.
    grupo: Option<String>,
}

/// The value of `lista` for each list.
const fn list_key(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Applied => "aplicado",
        Outcome::StoredWithoutEffect => "guardado",
        Outcome::NotBrought => "nao-trazido",
    }
}

impl SwitchParams {
    /// The list asked for; stored without effect by default, the one the page is for.
    fn outcome(&self) -> Outcome {
        Outcome::ALL
            .into_iter()
            .find(|outcome| self.lista.as_deref() == Some(list_key(*outcome)))
            .unwrap_or(Outcome::StoredWithoutEffect)
    }

    fn page(&self) -> usize {
        self.pagina
            .as_deref()
            .and_then(|page| page.trim().parse().ok())
            .unwrap_or(1)
            .clamp(1, MAX_PAGE)
    }
}

fn list_url(outcome: Outcome, page: usize) -> String {
    let list = list_key(outcome);
    if page > 1 {
        format!("{PATH}?lista={list}&pagina={page}")
    } else {
        format!("{PATH}?lista={list}")
    }
}

/// `GET /equipe/admin/troca-koha`, with the system permission.
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SwitchParams>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::System) {
        return crate::refusal::lacks(&[Permission::System]);
    }
    let recorded = match latest_switch(&state).await {
        Ok(recorded) => recorded,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    // Before the switch the page is the report to read and accept, and afterward it is one
    // link away (before-the-switch.md, item 10).
    let before = recorded.is_none() || params.relatorio.is_some() || params.grupo.is_some();
    let preview = match preview::latest(&state).await {
        Ok(preview) => preview,
        Err(response) => return *response,
    };
    if let (true, Some(preview)) = (before, preview.as_ref()) {
        return preview::show(&state, &session, preview, recorded.is_some(), &params);
    }
    let Some(recorded) = recorded else {
        return nothing_recorded(&state, None);
    };
    let outcome = params.outcome();
    let total = recorded.report.lines(outcome).count();
    let pages = total.div_ceil(LINES_PER_PAGE).max(1);
    let page = params.page();
    // A page past the end goes to the last one, as the patron list does.
    if page > pages {
        return Redirect::to(&list_url(outcome, pages)).into_response();
    }
    let skip = (page - 1) * LINES_PER_PAGE;
    let rows = recorded
        .report
        .lines(outcome)
        .skip(skip)
        .take(LINES_PER_PAGE)
        .map(|line| row(t, line))
        .collect();
    render(&StaffKohaSwitch {
        t,
        recorded: Some(recorded_line(t, &recorded)),
        started: started_line(t, &recorded.report.start),
        before: preview.map(|_| format!("{PATH}?relatorio={}", preview::BEFORE)),
        refused: None,
        notices: (recorded.report.notices.iter())
            .map(|notice| report::notice_line(t, notice))
            .collect(),
        lists: lists(t, &recorded.report, outcome),
        rows,
        total: u64::try_from(total).unwrap_or(u64::MAX),
        first: u64::try_from(skip + 1).unwrap_or(u64::MAX),
        previous_url: (page > 1).then(|| list_url(outcome, page - 1)),
        next_url: (page < pages).then(|| list_url(outcome, page + 1)),
    })
}

/// The latest switch, read outside the async threads.
async fn latest_switch(state: &AppState) -> Result<Option<RecordedSwitch>, Box<Response>> {
    let Some(reader) = state.switch_reports.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    match tokio::task::spawn_blocking(move || reader.latest_switch_report()).await {
        Ok(Ok(recorded)) => Ok(recorded),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The page without a switch and without a report: how to make one
/// (before-the-switch.md, item 12).
fn nothing_recorded(state: &AppState, refused: Option<(StatusCode, String)>) -> Response {
    let (status, refused) = refused.map_or((StatusCode::OK, None), |(status, text)| {
        (status, Some(text))
    });
    let body = render(&StaffKohaSwitch {
        t: &state.inner.i18n,
        recorded: None,
        started: None,
        before: None,
        refused,
        notices: Vec::new(),
        lists: Vec::new(),
        rows: Vec::new(),
        total: 0,
        first: 0,
        previous_url: None,
        next_url: None,
    });
    (status, body).into_response()
}

/// An instant of the audit log as people read it.
fn when(t: &I18n, at: Option<&str>) -> String {
    at.map_or_else(String::new, |at| crate::patrons::logged_text(t, at))
}

/// How the switch started, when it recorded it (before-the-switch.md, item 18).
fn started_line(t: &I18n, start: &SwitchStart) -> Option<String> {
    match start {
        SwitchStart::Unrecorded => None,
        SwitchStart::Rehearsal => Some(t.get("koha-switch-started-rehearsal")),
        SwitchStart::Accepted { dump, acceptance } => Some(preview::accepted_line(
            t,
            "koha-switch-started-accepted",
            acceptance,
            Some(dump),
        )),
    }
}

/// When the switch ran, and that it ran from the command line or by whom.
fn recorded_line(t: &I18n, recorded: &RecordedSwitch) -> String {
    let when = when(t, recorded.at.as_deref());
    let who = recorded
        .actor
        .clone()
        .unwrap_or_else(|| t.get("koha-switch-command-line"));
    t.get_texts("koha-switch-recorded", &[("when", &when), ("who", &who)])
}

fn lists(t: &I18n, report: &SwitchReport, shown: Outcome) -> Vec<SwitchListLink> {
    Outcome::ALL
        .into_iter()
        .zip(report.counts())
        .map(|(outcome, count)| {
            let key = match outcome {
                Outcome::Applied => "koha-switch-applied",
                Outcome::StoredWithoutEffect => "koha-switch-stored",
                Outcome::NotBrought => "koha-switch-not-brought",
            };
            SwitchListLink {
                label: t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(0))]),
                url: list_url(outcome, 1),
                current: outcome == shown,
            }
        })
        .collect()
}

fn row(t: &I18n, line: ReportLine<'_>) -> SwitchRow {
    match line {
        ReportLine::Preference(line) => preference_row(t, line),
        ReportLine::Rule(line) => rule_row(t, line),
    }
}

/// What the report says of a value that `field` did not take, and what holds in its place
/// (koha-preferences.md, item 11a).
fn refused_text(t: &I18n, field: &str) -> String {
    // A policy choice is never written to the file, so only its page can put it right.
    let refused = match ChoiceKey::from_key(field) {
        Some(choice) => t.get_with(
            "koha-switch-choice-refuses",
            "choice",
            &t.get(choice.info().question),
        ),
        None => t.get_with("koha-switch-field-refuses", "field", field),
    };
    match report::held_meanwhile(t, field) {
        Some(value) => format!(
            "{refused} {}",
            t.get_with("koha-switch-meanwhile", "value", &value)
        ),
        None => refused,
    }
}

fn preference_row(t: &I18n, line: &PreferenceLine) -> SwitchRow {
    let reason = match &line.fate {
        PreferenceFate::Field(field) => t.get_with("koha-switch-field", "field", field),
        PreferenceFate::FieldRefuses(field) => refused_text(t, field),
        PreferenceFate::TurnedOff(field) => t.get_with("koha-switch-turned-off", "field", field),
        PreferenceFate::Step(step) => t.get(step_key(*step)),
        PreferenceFate::Choice(key) => {
            let question = ChoiceKey::from_key(key)
                .map_or_else(|| key.clone(), |choice| t.get(choice.info().question));
            t.get_with("koha-switch-choice", "choice", &question)
        }
        PreferenceFate::ColumnsLeft(columns) => {
            t.get_with("koha-switch-columns-left", "columns", &columns.join(", "))
        }
        PreferenceFate::Unreadable => t.get("koha-switch-unreadable"),
        PreferenceFate::NoFieldYet => t.get("koha-switch-no-field"),
        PreferenceFate::BecomesRule => t.get("koha-switch-becomes-rule"),
        PreferenceFate::LaterModule => t.get("koha-switch-later-module"),
        PreferenceFate::ToDecide => t.get("koha-switch-to-decide"),
        PreferenceFate::Secret => t.get("koha-switch-secret"),
        PreferenceFate::NotInVersion => t.get("koha-switch-not-in-version"),
        PreferenceFate::Fixed => t.get("koha-switch-fixed"),
        PreferenceFate::Interface => t.get("koha-switch-interface"),
        PreferenceFate::AddStation => t.get("koha-switch-add-station"),
        PreferenceFate::Platform => t.get("koha-switch-platform"),
    };
    SwitchRow {
        kind: t.get("koha-switch-preference"),
        name: line.name.clone(),
        value: String::new(),
        reason,
    }
}

const fn step_key(step: SwitchStep) -> &'static str {
    match step {
        SwitchStep::RecordTypes => "koha-switch-step-record-types",
        SwitchStep::PullOrder => "koha-switch-step-pull-order",
        SwitchStep::TransferLimits => "koha-switch-step-transfer-limits",
        SwitchStep::Guarantors => "koha-switch-step-guarantors",
        SwitchStep::Covers => "koha-switch-step-covers",
        SwitchStep::LabelTemplates => "koha-switch-step-label-templates",
        SwitchStep::AuthorityRecords => "koha-switch-step-authority-records",
        SwitchStep::Appearance => "koha-switch-step-appearance",
        SwitchStep::Languages => "koha-switch-step-languages",
        SwitchStep::NoticeLanguages => "koha-switch-step-notice-languages",
        SwitchStep::CashRegisters => "koha-switch-step-cash-registers",
        SwitchStep::Sales => "koha-switch-step-sales",
        SwitchStep::Rotation => "koha-switch-step-rotation",
        SwitchStep::HomeDelivery => "koha-switch-step-home-delivery",
        SwitchStep::Edi => "koha-switch-step-edi",
        SwitchStep::Desks => "koha-switch-step-desks",
        SwitchStep::ArticleCopies => "koha-switch-step-article-copies",
        SwitchStep::InterlibraryLoan => "koha-switch-step-interlibrary",
        SwitchStep::CourseReserves => "koha-switch-step-course-reserves",
        SwitchStep::Bookings => "koha-switch-step-bookings",
        SwitchStep::Kits => "koha-switch-step-kits",
        SwitchStep::Recalls => "koha-switch-step-recalls",
        SwitchStep::NewItems => "koha-switch-step-new-items",
        SwitchStep::FineValues => "koha-switch-step-fine-values",
        SwitchStep::PatronCategories => "koha-switch-step-patron-categories",
        SwitchStep::ItemStatuses => "koha-switch-step-item-statuses",
        SwitchStep::LostItemCharges => "koha-switch-step-lost-item-charges",
        SwitchStep::SortBins => "koha-switch-step-sort-bins",
        SwitchStep::StaffAccounts => "koha-switch-step-staff-accounts",
        SwitchStep::PublicVisibility => "koha-switch-step-public-visibility",
        SwitchStep::GeneralRule => "koha-switch-step-general-rule",
    }
}

fn rule_row(t: &I18n, line: &RuleLine) -> SwitchRow {
    let id = line.id.to_string();
    let (name, value) = line.rule.as_ref().map_or_else(
        || (t.get_with("koha-switch-rule-id", "id", &id), String::new()),
        |rule| (rule_name(t, rule, &id), rule.value.clone()),
    );
    SwitchRow {
        kind: t.get("koha-switch-rule"),
        name,
        value,
        reason: t.get(rule_reason_key(line.fate)),
    }
}

/// The rule's kind as the rules screen names it, its Koha `id` and its scope by Koha's
/// codes.
fn rule_name(t: &I18n, rule: &KohaRule, id: &str) -> String {
    let kind = RuleKind::from_koha_name(&rule.name).map_or_else(
        || rule.name.clone(),
        |kind| t.get(&format!("rule-kind-{}", kind.koha_name())),
    );
    let any = t.get("rules-any");
    let code = |code: &Option<String>| code.clone().unwrap_or_else(|| any.clone());
    t.get_texts(
        if rule.id == 0 {
            "koha-switch-fee-name"
        } else {
            "koha-switch-rule-name"
        },
        &[
            ("kind", &kind),
            ("id", id),
            ("branch", &code(&rule.branch)),
            ("category", &code(&rule.category)),
            ("itemtype", &code(&rule.item_type)),
        ],
    )
}

const fn rule_reason_key(fate: RuleFate) -> &'static str {
    match fate {
        RuleFate::Decides => "koha-switch-decides",
        RuleFate::Note => "koha-switch-note",
        RuleFate::SuspendsByTheDay => "koha-switch-suspends-by-the-day",
        RuleFate::NeverSuspends => "koha-switch-never-suspends",
        RuleFate::SummedTypes => "koha-switch-summed-types",
        RuleFate::Pending(PendingRule::HoldRules) => "koha-switch-pending-hold-rules",
        RuleFate::Pending(PendingRule::WaitingHoldCancellation) => {
            "koha-switch-pending-waiting-cancellation"
        }
        RuleFate::Pending(PendingRule::Fees) => "koha-switch-pending-fees",
        RuleFate::Hidden(AbsentModule::Recalls) => "koha-switch-hidden-recalls",
        RuleFate::Hidden(AbsentModule::Bookings) => "koha-switch-hidden-bookings",
        RuleFate::Hidden(AbsentModule::ArticleRequests) => "koha-switch-hidden-article-requests",
        RuleFate::Hidden(AbsentModule::UnseenRenewals) => "koha-switch-hidden-unseen-renewals",
        RuleFate::Left(why) => leftover_key(why),
    }
}

const fn leftover_key(why: RuleLeftover) -> &'static str {
    match why {
        RuleLeftover::Incomplete => "koha-switch-left-incomplete",
        RuleLeftover::UnknownKind => "koha-switch-left-unknown-kind",
        RuleLeftover::OutOfScope => "koha-switch-left-out-of-scope",
        RuleLeftover::BadValue => "koha-switch-left-bad-value",
        RuleLeftover::AmountOutOfRange => "koha-switch-left-amount-too-large",
        RuleLeftover::Empty => "koha-switch-left-empty",
        RuleLeftover::UnknownBranch => "koha-switch-left-unknown-branch",
        RuleLeftover::UnknownCategory => "koha-switch-left-unknown-category",
        RuleLeftover::UnknownItemType => "koha-switch-left-unknown-item-type",
        RuleLeftover::FinesOff => "koha-switch-left-fines-off",
    }
}

/// The port the page reads.
pub(crate) type Reader = Arc<dyn elzevir_app::koha_switch_report::SwitchReportReader>;
