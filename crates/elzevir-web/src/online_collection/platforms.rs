// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/acervo-online/plataformas`: where the titles are read
//! (docs/specs/acquisitions/electronic-resources.md, section 4).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::online_collection::platforms::{
    MAX_PLATFORM_NAME, Platform, PlatformCommand, PlatformDetails, PlatformId, PlatformRefusal,
};
use elzevir_app::online_collection::{
    MAX_ADDRESS_CHARS, MAX_NOTE_CHARS, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{
    Notice, OnlineFormPage, OnlineInput, OnlineListPage, OnlineRow, OnlineSaid, OnlineSection,
};

use super::forms::{Said as _, Typed, Unread, vendors};
use super::words::said_of_platform;
use super::{
    Asked, PACKAGES, PLATFORMS, Port, SEES, counted, failed, found, go, notice, opened, with,
};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: [Permission; 1] = [Permission::OnlinePackages];

/// The page of a platform.
pub(super) fn address(id: PlatformId) -> String {
    format!("{PLATFORMS}/{}", id.0)
}

fn changes(session: &ActiveSession) -> bool {
    session.identity.can(Permission::OnlinePackages)
}

/// `GET /equipe/acervo-online/plataformas`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (query, offset) = (asked.words(), asked.offset());
    let read = match with(&port, move |port| port.platforms(&query, offset)).await {
        Ok(read) => read,
        Err(error) => return failed(&error, &SEES),
    };
    let t = &state.inner.i18n;
    let (previous, next) = asked.around(PLATFORMS, read.total);
    render(&OnlineListPage {
        t,
        url: PLATFORMS.to_owned(),
        back: super::to_home(t),
        warning: None,
        act: None,
        notice: notice(&state, &headers, &session, PLATFORMS),
        title: t.get("online-platforms"),
        hint: t.get("online-platforms-hint"),
        asked: asked.words(),
        filters: Vec::new(),
        new: changes(&session).then(|| OnlineSaid {
            href: Some(format!("{PLATFORMS}/nova")),
            text: t.get("online-platform-new"),
        }),
        total: counted(t, "online-platforms-total", read.total),
        order: t.get("online-order-in-use"),
        columns: ["online-address", "online-packages", "online-in-use"]
            .map(|key| t.get(key))
            .to_vec(),
        rows: read
            .platforms
            .into_iter()
            .map(|one| OnlineRow {
                href: address(one.id),
                name: one.details.name,
                cells: vec![
                    one.details.address,
                    one.packages.to_string(),
                    super::words::yes_or_no(t, one.details.in_use),
                ],
            })
            .collect(),
        none: t.get("online-platforms-none"),
        previous,
        next,
    })
}

/// `GET /equipe/acervo-online/plataformas/nova`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, _) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let fresh = PlatformDetails {
        in_use: true,
        ..PlatformDetails::default()
    };
    page(&state, &session, None, (values(&fresh), None, false)).await
}

/// `GET /equipe/acervo-online/plataformas/{platform}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = PlatformId(number);
    let kept = match found(with(&port, move |port| port.platform(id)).await) {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let notice = notice(&state, &headers, &session, &address(id));
    let form = (values(&kept.details), notice, false);
    page(&state, &session, Some(kept), form).await
}

/// `GET /equipe/acervo-online/plataformas/{platform}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    crate::entity_trail::of_online_platform(&state, &headers, number, &query).await
}

fn values(details: &PlatformDetails) -> Typed {
    let mut form = Typed::default();
    let vendor = details.vendor.map(|vendor| vendor.0.to_string());
    form.put("nome", &details.name);
    form.put("nome_publico", &details.public_name);
    form.put("endereco", &details.address);
    form.put("fornecedor", vendor.unwrap_or_default());
    form.tick("proxy", details.needs_proxy);
    form.put("nota", &details.note);
    form.tick("em_uso", details.in_use);
    form
}

fn details(form: &Typed) -> Result<PlatformDetails, Unread> {
    Ok(PlatformDetails {
        name: form.text("nome"),
        public_name: form.text("nome_publico"),
        address: form.text("endereco"),
        vendor: form.number("fornecedor", "online-vendor")?.map(VendorId),
        needs_proxy: form.is_ticked("proxy"),
        note: form.text("nota"),
        in_use: form.is_ticked("em_uso"),
    })
}

/// The page of `kept`, or of a new one, with the form, what was done, and whether the form
/// holds what was typed and not saved.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    kept: Option<Platform>,
    (form, notice, warns): (Typed, Option<Notice>, bool),
) -> Response {
    let t = &state.inner.i18n;
    let chosen = kept.as_ref().and_then(|kept| kept.details.vendor);
    let vendors = vendors(state, chosen).await;
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let line = OnlineInput::Line(MAX_PLATFORM_NAME);
    let fields = vec![
        form.field(t, "nome", "online-name", line.clone())
            .required()
            .focused(kept.is_none() || warns),
        form.field(t, "nome_publico", "online-public-name", line)
            .helped(t, "online-public-name-hint"),
        form.field(
            t,
            "endereco",
            "online-address",
            OnlineInput::Address(MAX_ADDRESS_CHARS),
        )
        .required(),
        form.field(t, "fornecedor", "online-vendor", vendors),
        form.field(t, "proxy", "online-needs-proxy", OnlineInput::Tick)
            .helped(t, "online-needs-proxy-hint"),
        form.field(t, "nota", "online-note", OnlineInput::Text(MAX_NOTE_CHARS)),
        form.field(t, "em_uso", "online-in-use", OnlineInput::Tick)
            .helped(t, "online-platform-in-use-hint"),
    ];
    let packages = kept.as_ref().filter(|kept| kept.packages > 0).map(|kept| {
        vec![OnlineSaid {
            href: Some(format!("{PACKAGES}?plataforma={}", kept.id.0)),
            text: t.get_numbers("online-packages-on-it", &[("count", kept.packages)]),
        }]
    });
    let page = OnlineFormPage {
        t,
        csrf: &session.csrf,
        url: kept
            .as_ref()
            .map_or_else(|| format!("{PLATFORMS}/nova"), |kept| address(kept.id)),
        back: OnlineSaid {
            href: Some(PLATFORMS.to_owned()),
            text: t.get("online-platforms"),
        },
        title: kept.as_ref().map_or_else(
            || t.get("online-platform-new"),
            |kept| kept.details.name.clone(),
        ),
        is_kept: kept.is_some(),
        row_version: kept.as_ref().map_or(0, |kept| kept.row_version),
        ways: kept
            .as_ref()
            .map(|kept| OnlineSaid {
                href: Some(super::usage::address(kept.id)),
                text: t.get("online-usage"),
            })
            .into_iter()
            .collect(),
        warnings: Vec::new(),
        sections: vec![OnlineSection {
            title: t.get("online-about"),
            fields,
            ..OnlineSection::default()
        }],
        said: vec![(t.get("online-packages"), packages.unwrap_or_default())],
        delete_hint: changes(session).then(|| t.get("online-platform-delete-hint")),
        warns,
        notice,
    };
    let mut response = render(&page);
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `POST /equipe/acervo-online/plataformas/nova`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    act(&state, &headers, None, pairs).await
}

/// `POST /equipe/acervo-online/plataformas/{platform}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    act(&state, &headers, Some(PlatformId(number)), pairs).await
}

async fn act(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<PlatformId>,
    pairs: Vec<(String, String)>,
) -> Response {
    let (session, port) = match opened(state, headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::sent(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row_version = typed.text("versao").parse().unwrap_or_default();
    let (command, done) = match (typed.text("acao").as_str(), id) {
        ("salvar", None) => (
            details(&typed).map(PlatformCommand::Add),
            "online-platform-added",
        ),
        ("salvar", Some(id)) => (
            details(&typed).map(|details| PlatformCommand::Change {
                id,
                row_version,
                details,
            }),
            "online-saved",
        ),
        ("apagar", Some(id)) => (
            Ok(PlatformCommand::Delete { id, row_version }),
            "online-platform-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, Ok(PlatformCommand::Delete { .. }));
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    let said = match command {
        Err(Unread(label)) => super::words::unread(t, label),
        Ok(command) => {
            let command = OnlineCommand::Platform(command);
            match with(&port, move |port| port.change_online(actor, command)).await {
                Ok(OnlineOutput::Platform(id)) if !deletes => {
                    return go(state, (headers, &session), &address(id), ok(t.get(done)));
                }
                Ok(_) => return go(state, (headers, &session), PLATFORMS, ok(t.get(done))),
                Err(OnlineError::Refused(OnlineRefusal::Platform(refusal))) => {
                    let said = said_of_platform(t, &refusal);
                    if refusal == PlatformRefusal::Unknown {
                        return go(state, (headers, &session), PLATFORMS, refused(said));
                    }
                    said
                }
                Err(error) => return failed(&error, &NEEDED),
            }
        }
    };
    // Read again, with the version of now: somebody may have changed it meanwhile.
    let kept = match read_again(&port, id).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let typed = match &kept {
        Some(kept) if deletes => values(&kept.details),
        _ => typed,
    };
    page(
        state,
        &session,
        kept,
        (typed, Some(refused(said)), !deletes),
    )
    .await
}

async fn read_again(
    port: &Port,
    id: Option<PlatformId>,
) -> Result<Option<Platform>, Box<Response>> {
    match id {
        None => Ok(None),
        Some(id) => found(with(port, move |port| port.platform(id)).await).map(Some),
    }
}
