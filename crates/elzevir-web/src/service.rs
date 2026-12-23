// SPDX-License-Identifier: GPL-3.0-or-later
//! The service in progress (interface §24.4, item 5; docs/specs/circulation/lgpd.md, items
//! 51 to 53): the way back from any staff screen to the patron being served, and its end.
//! The session keeps the pointer; the browser learns only that there is one.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Router, routing::get, routing::post};
use elzevir_app::circulation_settings::CirculationSettingsStore;
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronDeskError, PatronRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow};
use elzevir_domain::service_idle::ServiceIdle;
use elzevir_web_templates::StaffLendServed;
use serde::Deserialize;

use crate::circulation::open;
use crate::patrons::{failed, full_name};
use crate::pill_loans::card_holder;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie};
use crate::{AppState, render};

/// The way back to the service: the same address whoever the patron is.
pub(crate) const PATH: &str = "/equipe/atendimento";

/// The patron search, saying that no service is in progress.
const NONE: &str = "/equipe/leitores?atendimento=nenhum";

/// Asks to lend an Item to the patron being served.
const ASK: &str = "/equipe/atendimento/emprestar";

/// Where a pill of the catalog asks to lend to the patron being served, when there is one.
pub(crate) fn lend_served(session: &ActiveSession) -> Option<&'static str> {
    session.serving.map(|_| ASK)
}

/// The routes of the service in progress.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(back))
        .route("/equipe/atendimento/encerrar", post(end))
        .route(ASK, get(ask))
}

/// Makes `patron` the service in progress of this session, for the time without activity
/// the library chose (docs/specs/operations/policy-choices.md, item 32).
pub(crate) async fn begin(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    patron: PatronId,
) {
    let Some(id) = cookie(headers, SESSION_COOKIE) else {
        return;
    };
    let idle = Duration::from_mins(idle(state.circulation_settings.clone()).await.minutes());
    state
        .inner
        .sessions
        .serve(&id, &session.identity, Some((patron, idle)));
}

/// The time without activity in force. Without the choices, or when they cannot be read, the
/// default stands: the service must still end.
async fn idle(choices: Option<Arc<dyn CirculationSettingsStore>>) -> ServiceIdle {
    let default = CirculationPolicy::resolve(&CirculationFile::default(), &CirculationRow::EMPTY)
        .service_idle()
        .value;
    let Some(store) = choices else {
        return default;
    };
    match tokio::task::spawn_blocking(move || store.policy_in_force()).await {
        Ok(Ok(policy)) => policy.service_idle().value,
        _ => default,
    }
}

/// Ends the service in progress of this session, if any.
pub(crate) fn finish(state: &AppState, session: &ActiveSession, headers: &HeaderMap) {
    if let Some(id) = cookie(headers, SESSION_COOKIE) {
        state.inner.sessions.serve(&id, &session.identity, None);
    }
}

/// `GET /equipe/atendimento`: the record of the patron being served, which asks for its own
/// permission and logs the opening. Without a service, the patron search says so.
async fn back(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, patrons) = match open(&state, &headers) {
        Ok((session, patrons, _)) => (session, patrons),
        Err(response) => return *response,
    };
    let Some(patron) = session.serving else {
        return Redirect::to(NONE).into_response();
    };
    match tokio::task::spawn_blocking(move || patrons.patron(patron)).await {
        Ok(Ok(Some(_))) => Redirect::to(&format!("/equipe/leitores/{}", patron.0)).into_response(),
        // Anonymized, merged or deleted since: there is nobody to go back to.
        Ok(Ok(None)) => {
            finish(&state, &session, &headers);
            Redirect::to(NONE).into_response()
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The Item to lend to the patron being served.
#[derive(Deserialize)]
struct Asked {
    instance: i64,
    item: i64,
}

/// `GET /equipe/atendimento/emprestar`: asks, inside the Item's pill, whether to lend it to
/// the patron being served, by name. The form it answers carries the card number it named, so
/// the checkout goes to that patron even if another tab changed the service in between.
/// Showing who they are is an opening of the record, logged before the answer leaves.
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, patrons) = match open(&state, &headers) {
        Ok((session, patrons, _)) => (session, patrons),
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let serving = session.serving;
    let read = tokio::task::spawn_blocking(move || {
        let Some(id) = serving else {
            return Ok(None);
        };
        let found = patrons.patron(id)?;
        if found.is_some() {
            patrons.apply(actor, PatronCommand::View(id))?;
        }
        Ok(found)
    })
    .await;
    let patron = match read {
        Ok(Ok(patron)) => patron.map(|patron| patron.fields),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    render(&StaffLendServed {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        instance: asked.instance,
        item: asked.item,
        patron: patron.map(|fields| {
            (
                full_name(&fields.surname, fields.called()),
                fields.cardnumber,
            )
        }),
    })
}

/// What a code that no Item has turned out to be, read in the checkout field of a record.
pub(crate) enum CardRead {
    /// Nobody's card.
    Unknown,
    /// The card of the patron being served, read once more.
    Served,
    /// Another patron's: the service before ended, and this leads to theirs.
    Next(Response),
}

/// Reads as a card a code that no Item has, in the checkout field of `served`'s record.
/// Another patron's card ends this service and opens theirs; the end is logged, as the
/// opening that follows is (interface §24.4, item 5).
pub(crate) async fn read_card(
    patrons: &Arc<dyn PatronDesk>,
    actor: StaffId,
    (served, code): (PatronId, &str),
) -> Result<CardRead, Box<Response>> {
    let (desk, code) = (Arc::clone(patrons), code.to_owned());
    let read = tokio::task::spawn_blocking(move || {
        let holder = card_holder(desk.as_ref(), &code);
        if holder.is_some_and(|holder| holder != served) {
            log_end(desk.as_ref(), actor, served)?;
        }
        Ok(holder)
    })
    .await;
    match read {
        Ok(Ok(None)) => Ok(CardRead::Unknown),
        Ok(Ok(Some(holder))) if holder == served => Ok(CardRead::Served),
        Ok(Ok(Some(next))) => {
            let to = format!("/equipe/leitores/{}?atendimento=trocado", next.0);
            Ok(CardRead::Next(Redirect::to(&to).into_response()))
        }
        Ok(Err(error)) => Err(Box::new(failed(&error))),
        Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Logs the end of a service. A patron anonymized or merged meanwhile has no History to
/// write to, and the service ends all the same.
fn log_end(
    patrons: &dyn PatronDesk,
    actor: StaffId,
    patron: PatronId,
) -> Result<(), PatronDeskError> {
    match patrons.apply(actor, PatronCommand::EndService(patron)) {
        Ok(_) | Err(PatronDeskError::Refused(PatronRefusal::UnknownPatron)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// The button that ends the service.
#[derive(Deserialize)]
struct EndForm {
    csrf: String,
}

/// `POST /equipe/atendimento/encerrar`: ends the service and leads to the patron search,
/// ready for the next card. The page that follows has nothing of the patron.
async fn end(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<EndForm>,
) -> Response {
    let (session, patrons) = match open(&state, &headers) {
        Ok((session, patrons, _)) => (session, patrons),
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // First the pointer, which must go even if the log cannot be written.
    finish(&state, &session, &headers);
    if let Some(served) = session.serving {
        let actor = session.identity.id;
        match tokio::task::spawn_blocking(move || log_end(patrons.as_ref(), actor, served)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return failed(&error),
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
    Redirect::to("/equipe/leitores?atendimento=encerrado").into_response()
}

#[cfg(test)]
mod tests {
    use elzevir_app::circulation_settings::{
        ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsError, Impact,
        LoggedChange, Policies, PolicyRows,
    };
    use elzevir_app::desk_exceptions::ExceptionReason;
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;
    use elzevir_domain::staff_policy::StaffPolicy;

    use super::*;

    /// A library that saved this time, or whose choices cannot be read.
    struct Choices(Option<ServiceIdle>);

    impl Choices {
        fn unread<T>() -> Result<T, CirculationSettingsError> {
            Err(CirculationSettingsError::Unavailable("offline".to_owned()))
        }
    }

    impl CirculationSettingsStore for Choices {
        fn circulation_row(&self) -> Result<CirculationRow, CirculationSettingsError> {
            Self::unread()
        }

        fn policy_in_force(&self) -> Result<CirculationPolicy, CirculationSettingsError> {
            Ok(self.policies_in_force()?.circulation)
        }

        fn rows(&self) -> Result<PolicyRows, CirculationSettingsError> {
            let Some(saved) = self.0 else {
                return Self::unread();
            };
            Ok(PolicyRows {
                circulation: CirculationRow {
                    service_idle: Some(saved),
                    ..CirculationRow::EMPTY
                },
                ..PolicyRows::EMPTY
            })
        }

        fn resolved(&self, rows: &PolicyRows) -> Policies {
            Policies {
                circulation: CirculationPolicy::resolve(
                    &CirculationFile::default(),
                    &rows.circulation,
                ),
                opac: OpacPolicy::resolve(&OpacFile::default(), &rows.opac),
                staff: StaffPolicy::resolve(&rows.staff),
            }
        }

        fn file_policies(&self) -> Policies {
            self.resolved(&PolicyRows::EMPTY)
        }

        fn file_policy(&self) -> CirculationPolicy {
            CirculationPolicy::koha_defaults()
        }

        fn impact(
            &self,
            _: ChoiceKey,
            _: ChoiceValue,
            _: &jiff::Zoned,
        ) -> Result<Option<Impact>, CirculationSettingsError> {
            Self::unread()
        }

        fn exception_reasons(&self) -> Result<Vec<ExceptionReason>, CirculationSettingsError> {
            Self::unread()
        }

        fn changes(&self) -> Result<Vec<LoggedChange>, CirculationSettingsError> {
            Self::unread()
        }

        fn change(
            &self,
            _: StaffId,
            _: CirculationSettingsCommand,
        ) -> Result<(), CirculationSettingsError> {
            Self::unread()
        }
    }

    /// The library's time counts; without choices, or when they cannot be read, the service
    /// still ends, after the default (policy-choices.md, item 32).
    #[tokio::test]
    async fn a_service_takes_the_time_the_library_chose_or_the_default() {
        assert_eq!(idle(None).await, ServiceIdle::Minutes15);
        let choices = |saved| Some(Arc::new(Choices(saved)) as Arc<dyn CirculationSettingsStore>);
        assert_eq!(idle(choices(None)).await, ServiceIdle::Minutes15);
        assert_eq!(
            idle(choices(Some(ServiceIdle::Minutes5))).await,
            ServiceIdle::Minutes5
        );
    }
}
