// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/parceiras/{partner}/sistema`: the system of a partner library, by which
//! it is asked (docs/specs/circulation/interlibrary-loan.md, items 114 to 116).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::interlibrary::partner_system::{
    CodeState, PartnerSystem, PartnerSystems, SecurityCode, Symbol, SymbolList, SystemField,
    SystemProblem,
};
use elzevir_app::interlibrary::partners::{Partner, PartnerError, PartnerId, PartnerRefusal};
use elzevir_web_templates::{I18n, Notice, PartnerSystemPage, PartnerSystemTyped};
use serde::Deserialize;

use super::PARTNERS;
use super::partners::{self, Port, address, failed, go, there, with};
use crate::circulation::ok;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

type Systems = Arc<dyn PartnerSystems>;

/// A partner, and its system when the library said what it is.
type Known = (Partner, Option<PartnerSystem>);

/// The page of the system of `partner`.
fn page_of(partner: PartnerId) -> String {
    format!("{}/sistema", address(partner))
}

/// The session, the partners and their systems, for who keeps them.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Port, Systems), Box<Response>> {
    let (session, port) = partners::opened(state, headers)?;
    match state.modules.partner_systems().cloned() {
        Some(systems) => Ok((session, port, systems)),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// The partner with its system, or the answer when it is not there.
async fn read(port: &Port, partner: PartnerId) -> Result<Known, Box<Response>> {
    let found = there(port, partner).await?;
    match with(port, |port| port.systems()).await {
        Ok(systems) => {
            let system = systems.into_iter().find(|(id, _)| *id == partner);
            Ok((found, system.map(|(_, system)| system)))
        }
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// `GET /equipe/circulacao/parceiras/{partner}/sistema`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port, _) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let known = match read(&port, PartnerId(number)).await {
        Ok(known) => known,
        Err(response) => return *response,
    };
    let notice = partners::notice(&state, &headers, &session, &page_of(known.0.id));
    page((&state, &headers), &session, &known, (notice, None))
}

/// What a person sent. It has the code, so it never shows itself.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Sent {
    csrf: String,
    /// `salvar` or `tirar`.
    acao: String,
    versao: i64,
    endereco: String,
    lista_nossa: String,
    nosso: String,
    lista_dela: String,
    dela: String,
    conta: String,
    codigo: String,
    /// Any value when it is ticked.
    rede: Option<String>,
}

impl Sent {
    fn typed(&self) -> PartnerSystemTyped {
        PartnerSystemTyped {
            address: self.endereco.clone(),
            our_list: self.lista_nossa.clone(),
            ours: self.nosso.clone(),
            their_list: self.lista_dela.clone(),
            theirs: self.dela.clone(),
            account: self.conta.clone(),
            own_network: self.rede.is_some(),
        }
    }

    /// The system, and the code when one was typed.
    fn system(&self) -> Result<(PartnerSystem, Option<SecurityCode>), SystemProblem> {
        let symbol = |list: &str, value: &str| Symbol {
            // The form offers the lists there are.
            list: SymbolList::named(list).unwrap_or_default(),
            value: value.to_owned(),
        };
        let system = PartnerSystem {
            address: self.endereco.clone(),
            ours: symbol(&self.lista_nossa, &self.nosso),
            theirs: symbol(&self.lista_dela, &self.dela),
            account: self.conta.clone(),
            own_network: self.rede.is_some(),
            code: CodeState::Needed,
        };
        let typed = !self.codigo.trim().is_empty();
        let code = typed.then(|| SecurityCode::new(&self.codigo)).transpose()?;
        Ok((system, code))
    }
}

/// `POST /equipe/circulacao/parceiras/{partner}/sistema`.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Sent>,
) -> Response {
    let (session, port, systems) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (partner, actor) = (PartnerId(number), session.identity.id);
    let version = (partner, sent.versao);
    let (answer, there, done) = match sent.acao.as_str() {
        "salvar" => {
            let answer = match sent.system() {
                Ok((system, code)) => {
                    away(move || systems.save_system(actor, version, system, code.as_ref())).await
                }
                Err(problem) => Err(PartnerRefusal::System(problem).into()),
            };
            (answer, page_of(partner), "partner-system-saved")
        }
        "tirar" => (
            away(move || systems.remove_system(actor, version)).await,
            address(partner),
            "partner-system-removed",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let t = &state.inner.i18n;
    let refusal = match answer {
        Ok(()) => return go(&state, (&headers, &session), &there, ok(t.get(done))),
        Err(PartnerError::Refused(refusal)) => refusal,
        Err(error) => return failed(&error),
    };
    let said = partners::said(t, &refusal);
    if refusal == PartnerRefusal::Unknown {
        return go(&state, (&headers, &session), PARTNERS, said);
    }
    // Read again, with the version of now: somebody may have changed it meanwhile.
    let known = match read(&port, partner).await {
        Ok(known) => known,
        Err(response) => return *response,
    };
    let typed = (sent.acao == "salvar").then(|| sent.typed());
    page((&state, &headers), &session, &known, (Some(said), typed))
}

/// Does `what` away from the async threads.
async fn away(
    what: impl FnOnce() -> Result<(), PartnerError> + Send + 'static,
) -> Result<(), PartnerError> {
    tokio::task::spawn_blocking(what)
        .await
        .unwrap_or_else(|error| Err(PartnerError::Unavailable(error.to_string())))
}

/// What the form shows of a system.
fn typed(system: &PartnerSystem) -> PartnerSystemTyped {
    PartnerSystemTyped {
        address: system.address.clone(),
        our_list: system.ours.list.name().to_owned(),
        ours: system.ours.value.clone(),
        their_list: system.theirs.list.name().to_owned(),
        theirs: system.theirs.value.clone(),
        account: system.account.clone(),
        own_network: system.own_network,
    }
}

/// Where the system of a partner answers: under the public address of the library, or the
/// one the page was asked at (item 123).
fn answers_at(state: &AppState, headers: &HeaderMap) -> String {
    let site = state.inner.config.public_address.clone();
    let site = site.or_else(|| crate::catalog::request_origin(state, headers));
    let site = site.unwrap_or_default();
    format!("{}/iso18626", site.trim_end_matches('/'))
}

fn page(
    (state, headers): (&AppState, &HeaderMap),
    session: &ActiveSession,
    (partner, system): &Known,
    (notice, sent): (Option<Notice>, Option<PartnerSystemTyped>),
) -> Response {
    let answers_at = answers_at(state, headers);
    let t = &state.inner.i18n;
    let warns = sent.is_some();
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let fresh = || PartnerSystemTyped {
        theirs: partner.details.code.clone(),
        ..PartnerSystemTyped::default()
    };
    let (code, needs_code) = match system.as_ref().map(|system| &system.code) {
        None => ("partner-system-code-new", true),
        Some(CodeState::Needed) => ("partner-system-code-again", true),
        Some(CodeState::Kept(_)) => ("partner-system-code-kept", false),
    };
    let page = PartnerSystemPage {
        t,
        csrf: &session.csrf,
        url: page_of(partner.id),
        back: address(partner.id),
        notice,
        name: partner.details.name.clone(),
        row_version: partner.row_version,
        typed: sent.unwrap_or_else(|| system.as_ref().map_or_else(fresh, typed)),
        lists: SymbolList::ALL.map(SymbolList::name).to_vec(),
        is_there: system.is_some(),
        answers_at,
        code: t.get(code),
        needs_code,
        warns,
    };
    let mut response = render(&page);
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Why what was said of a system is not taken.
pub(super) fn said(t: &I18n, problem: SystemProblem) -> String {
    let named = |key: &str, field: SystemField| {
        let (label, most) = (t.get(field_key(field)), field.most().to_string());
        t.get_texts(key, &[("field", &label), ("most", &most)])
    };
    match problem {
        SystemProblem::Missing(SystemField::Code) => t.get("partner-system-refused-code"),
        SystemProblem::Missing(field) => named("partner-system-refused-missing", field),
        SystemProblem::BadText(field) => named("partners-refused-text", field),
        SystemProblem::BadAddress => t.get("partner-system-refused-address"),
    }
}

/// The label of a field.
const fn field_key(field: SystemField) -> &'static str {
    match field {
        SystemField::Address => "partner-system-address",
        SystemField::Ours => "partner-system-ours",
        SystemField::Theirs => "partner-system-theirs",
        SystemField::Account => "partner-system-account",
        SystemField::Code => "partner-system-code",
    }
}
