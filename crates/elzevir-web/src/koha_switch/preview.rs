// SPDX-License-Identifier: GPL-3.0-or-later
//! The report before the switch on Administration > Switch from Koha, and its acceptance
//! (docs/specs/migration/before-the-switch.md, items 10 to 15).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::koha_left_behind::Group;
use elzevir_app::koha_switch_report::LINES_PER_PAGE;
use elzevir_app::koha_switch_report::preview::{
    AcceptError, AcceptRefusal, AcceptSwitch, Acceptance, DumpId, PreviewGroup, RecordedPreview,
    SwitchPreviews,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, StaffKohaPreview, StaffKohaPreviewGroup, SwitchGap, SwitchGroup,
};
use serde::Deserialize;

use super::{PATH, SwitchParams, report, when};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The value of `relatorio` that asks for the report before the switch.
pub(super) const BEFORE: &str = "antes";

/// The port the page reads and accepts through.
pub(crate) type Previews = Arc<dyn SwitchPreviews>;

/// The value of `grupo` for each group.
const fn group_param(group: PreviewGroup) -> &'static str {
    match group {
        PreviewGroup::Notices => "o-que-muda",
        PreviewGroup::Left(Group::FinishFirst) => "terminar-no-koha",
        PreviewGroup::Left(Group::SetUpAgain) => "configurar-de-novo",
        PreviewGroup::Left(Group::WorksDifferently) => "funciona-diferente",
        PreviewGroup::Left(Group::NotInVersion) => "fora-da-versao",
        PreviewGroup::Left(Group::SqlReports) => "relatorios-sql",
        PreviewGroup::Left(Group::Notices) => "avisos",
        PreviewGroup::Left(Group::ValueLists) => "listas-de-valores",
        PreviewGroup::Left(Group::AdditionalFields) => "campos-adicionais",
        PreviewGroup::Left(Group::Attachments) => "arquivos",
        PreviewGroup::Left(Group::Cataloguing) => "catalogacao",
        PreviewGroup::Left(Group::Plugins) => "plugins",
        PreviewGroup::Left(Group::OtherTables) => "outras-tabelas",
        PreviewGroup::Left(Group::Columns) => "colunas",
        PreviewGroup::Left(Group::History) => "historico",
        PreviewGroup::RulesNotBrought => "regras-nao-trazidas",
        PreviewGroup::RulesWithoutEffect => "regras-sem-efeito",
        PreviewGroup::OverdueRules => "regras-de-atraso",
        PreviewGroup::PreferencesUnknown => "preferencias-desconhecidas",
        PreviewGroup::PreferencesWithoutEffect => "preferencias-sem-efeito",
        PreviewGroup::PreferencesNotBrought => "preferencias-nao-trazidas",
    }
}

fn group_url(group: PreviewGroup, page: usize) -> String {
    let group = group_param(group);
    if page > 1 {
        format!("{PATH}?grupo={group}&pagina={page}")
    } else {
        format!("{PATH}?grupo={group}")
    }
}

/// The latest report, read outside the async threads.
pub(super) async fn latest(state: &AppState) -> Result<Option<RecordedPreview>, Box<Response>> {
    let Some(previews) = state.switch_previews.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    match tokio::task::spawn_blocking(move || previews.latest_switch_preview()).await {
        Ok(Ok(recorded)) => Ok(recorded),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The report, or the whole list of the group `params` asks for.
pub(super) fn show(
    state: &AppState,
    session: &ActiveSession,
    recorded: &RecordedPreview,
    switched: bool,
    params: &SwitchParams,
) -> Response {
    let asked = params.grupo.as_deref().and_then(|asked| {
        PreviewGroup::ALL
            .into_iter()
            .find(|group| group_param(*group) == asked)
    });
    match asked {
        Some(group) => group_page(&state.inner.i18n, session, recorded, group, params.page()),
        None => report_page(state, session, recorded, switched, None),
    }
}

fn report_page(
    state: &AppState,
    session: &ActiveSession,
    recorded: &RecordedPreview,
    switched: bool,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let (shown, empty) = report::groups(t, &recorded.preview);
    let (status, refused) = refused.map_or((StatusCode::OK, None), |(status, text)| {
        (status, Some(text))
    });
    let body = render(&StaffKohaPreview {
        t,
        csrf: &session.csrf,
        made: t.get_texts(
            "koha-before-made",
            &[
                ("when", &when(t, recorded.at.as_deref())),
                ("copy", recorded.preview.dump.short()),
            ],
        ),
        refused,
        groups: shown
            .into_iter()
            .map(|group| SwitchGroup {
                heading: report::heading(t, group.group, group.total),
                advice: report::group_advice(t, group.group),
                all: (group.total > group.examples.len()).then(|| {
                    let count = report::number(group.total);
                    (
                        group_url(group.group, 1),
                        t.get_numbers("koha-before-see-all", &[("count", count)]),
                    )
                }),
                examples: group.examples,
            })
            .collect(),
        empty: empty.join("; "),
        gaps: report::gaps(t)
            .into_iter()
            .map(|(point, state, note)| SwitchGap { point, state, note })
            .collect(),
        accepted: recorded
            .acceptance
            .as_ref()
            .map(|acceptance| accepted_line(t, "koha-before-accepted", acceptance, None)),
        switched,
        report: recorded.entry,
        dump: recorded.preview.dump.as_str().to_owned(),
    });
    (status, body).into_response()
}

/// Who accepted and when; with the copy when `copy` is given.
pub(super) fn accepted_line(
    t: &I18n,
    key: &str,
    acceptance: &Acceptance,
    copy: Option<&DumpId>,
) -> String {
    let who = acceptance
        .by
        .clone()
        .unwrap_or_else(|| t.get("koha-before-account-gone"));
    t.get_texts(
        key,
        &[
            ("when", &when(t, acceptance.at.as_deref())),
            ("who", &who),
            ("copy", copy.map_or("", DumpId::short)),
        ],
    )
}

fn group_page(
    t: &I18n,
    session: &ActiveSession,
    recorded: &RecordedPreview,
    group: PreviewGroup,
    page: usize,
) -> Response {
    let reports = group == PreviewGroup::Left(Group::SqlReports);
    let lines = recorded.preview.lines(group);
    let pages = lines.len().div_ceil(LINES_PER_PAGE).max(1);
    // A page past the end goes to the last one, as the lists of the switch do.
    if page > pages {
        return Redirect::to(&group_url(group, pages)).into_response();
    }
    let skip = (page - 1) * LINES_PER_PAGE;
    render(&StaffKohaPreviewGroup {
        t,
        name: report::group_name(t, group),
        advice: report::group_advice(t, group),
        note: reports.then(|| t.get("koha-left-group-sql-reports-texts")),
        open: (reports && session.identity.can(Permission::ReportStudio)).then(|| {
            (
                "/equipe/relatorios/estudio/modelos#studio-ready",
                t.get("koha-left-group-sql-reports-open"),
            )
        }),
        lines: lines
            .iter()
            .skip(skip)
            .take(LINES_PER_PAGE)
            .map(|line| report::line(t, *line))
            .collect(),
        total: report::number(lines.len()),
        first: report::number(skip + 1),
        previous_url: (page > 1).then(|| group_url(group, page - 1)),
        next_url: (page < pages).then(|| group_url(group, page + 1)),
        back: format!("{PATH}?relatorio={BEFORE}"),
    })
}

/// The fields of the acceptance: which report was read.
#[derive(Deserialize)]
pub(crate) struct AcceptFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    relatorio: i64,
    #[serde(default)]
    copia: String,
}

/// `POST /equipe/admin/troca-koha/aceite`: accepts the report that was read (item 13).
pub(crate) async fn accept(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<AcceptFields>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::System) {
        return crate::refusal::lacks(&[Permission::System]);
    }
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(previews) = state.switch_previews.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(read) = DumpId::from_hex(&fields.copia) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let accepted = AcceptSwitch {
        dump: read.clone(),
        report: fields.relatorio,
    };
    let actor = session.identity.id;
    let Ok(done) =
        tokio::task::spawn_blocking(move || previews.accept_switch(actor, accepted)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let refused = match done {
        // Accepting twice changes nothing and shows the acceptance there is (item 15).
        Ok(()) | Err(AcceptError::Refused(AcceptRefusal::AlreadyAccepted)) => {
            return Redirect::to(&format!("{PATH}?relatorio={BEFORE}#aceite")).into_response();
        }
        Err(AcceptError::Refused(AcceptRefusal::OtherReport { latest })) => (
            StatusCode::CONFLICT,
            t.get_texts(
                "koha-before-refused-other",
                &[("read", read.short()), ("latest", latest.short())],
            ),
        ),
        Err(AcceptError::Refused(AcceptRefusal::NoReport)) => {
            (StatusCode::CONFLICT, t.get("koha-before-refused-none"))
        }
        Err(AcceptError::Refused(AcceptRefusal::AlreadySwitched)) => {
            (StatusCode::CONFLICT, t.get("koha-before-refused-switched"))
        }
        Err(AcceptError::Busy | AcceptError::Unavailable(_)) => {
            (StatusCode::SERVICE_UNAVAILABLE, t.get("koha-before-busy"))
        }
    };
    let recorded = match latest(&state).await {
        Ok(recorded) => recorded,
        Err(response) => return *response,
    };
    let switched = match super::latest_switch(&state).await {
        Ok(switch) => switch.is_some(),
        Err(response) => return *response,
    };
    match recorded {
        Some(recorded) => report_page(&state, &session, &recorded, switched, Some(refused)),
        None => super::nothing_recorded(&state, Some(refused)),
    }
}
