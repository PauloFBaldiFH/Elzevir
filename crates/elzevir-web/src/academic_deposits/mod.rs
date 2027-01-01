// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/trabalhos`: the works an author sends to the repository
//! (docs/specs/repository/academic-output.md, sections 4 and 5).

mod files;
mod form;
mod list;
pub(crate) mod review;
mod sending;
mod words;

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::submissions::{
    AuthorStanding, SendBar, SendRules, Submission, SubmissionAction, SubmissionCommand,
    SubmissionDesk, SubmissionError, SubmissionId, SubmissionRefusal,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::I18n;
use tokio::sync::Semaphore;

use crate::AppState;
use crate::patron_login::{current_patron, sign_in_then};
use crate::patrons::{now, today};
use crate::session::Live;

/// The address of the list.
pub(crate) const PAGE: &str = "/conta/trabalhos";

/// How many files arrive at once.
const UPLOADS: usize = 4;

/// The most megabytes the library may let a file have, and the room around it in a form.
const MOST_BYTES: usize = 1025 * 1024 * 1024;

/// The works sent, and the room for the files that arrive.
#[derive(Clone)]
pub(crate) struct Works {
    port: Arc<dyn SubmissionDesk>,
    uploads: Arc<Semaphore>,
}

impl Works {
    pub(crate) fn new(port: Arc<dyn SubmissionDesk>) -> Self {
        Self {
            port,
            uploads: Arc::new(Semaphore::new(UPLOADS)),
        }
    }
}

/// The routes of the module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(list::list).post(form::begin))
        .route("/conta/trabalhos/novo", get(form::new))
        .route("/conta/trabalhos/{work}", get(form::show).post(form::write))
        .route(
            "/conta/trabalhos/{work}/arquivos",
            post(files::attach).layer(DefaultBodyLimit::max(MOST_BYTES)),
        )
        .route(
            "/conta/trabalhos/{work}/arquivos/{file}",
            get(files::open).post(files::detach),
        )
        .route(
            "/conta/trabalhos/{work}/enviar",
            get(sending::review).post(sending::send),
        )
        .route("/conta/trabalhos/{work}/retirar", post(sending::withdraw))
        .route("/conta/trabalhos/{work}/apagar", post(sending::discard))
        .route("/equipe/repositorio/recebidos", get(review::list))
        .route(
            "/equipe/repositorio/recebidos/{work}",
            get(review::show).post(review::decide),
        )
        .route(
            "/equipe/repositorio/recebidos/{work}/arquivos/{file}",
            get(review::file),
        )
}

/// Who is signed in, and where they stand.
struct Author {
    session: Live<PatronIdentity>,
    works: Works,
    standing: AuthorStanding,
}

fn failed() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// The address of one work.
fn address(id: SubmissionId) -> String {
    format!("{PAGE}/{}", id.0)
}

async fn with<T: Send + 'static>(
    works: &Works,
    what: impl FnOnce(&dyn SubmissionDesk) -> Result<T, SubmissionError> + Send + 'static,
) -> Result<T, SubmissionError> {
    let port = Arc::clone(&works.port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(SubmissionError::Unavailable(error.to_string())))
}

/// Who is signed in; else the sign-in page, which leads back to `here`.
async fn author(
    state: &AppState,
    headers: &HeaderMap,
    here: &str,
) -> Result<Author, Box<Response>> {
    let works = state.modules.works().cloned();
    let Some(works) = works.filter(|_| state.has_accounts()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Box::new(sign_in_then(here)));
    };
    let (patron, day) = (session.identity.id, today(state));
    match with(&works, move |port| port.standing(patron, day)).await {
        Ok(Some(standing)) => Ok(Author {
            session,
            works,
            standing,
        }),
        Ok(None) => Err(Box::new(Redirect::to("/conta/entrar").into_response())),
        Err(_) => Err(Box::new(failed())),
    }
}

impl Author {
    fn id(&self) -> PatronId {
        self.session.identity.id
    }

    /// The work `id`, which must be theirs.
    async fn work(&self, id: SubmissionId) -> Result<Submission, Box<Response>> {
        let patron = self.id();
        match with(&self.works, move |port| port.own_work(patron, id)).await {
            Ok(Some(work)) => Ok(work),
            Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
            Err(_) => Err(Box::new(failed())),
        }
    }

    /// Does `action` now.
    async fn act(
        &self,
        state: &AppState,
        action: SubmissionAction,
    ) -> Result<SubmissionId, SubmissionError> {
        let moment = now(state);
        let command = SubmissionCommand {
            patron: self.id(),
            action,
            at: moment.timestamp(),
            today: moment.date(),
        };
        with(&self.works, move |port| port.change_works(command)).await
    }
}

/// What the library asks of a work now.
async fn rules(state: &AppState) -> Result<SendRules, Box<Response>> {
    let policy = crate::policy_in_force::read_opac(state)
        .await
        .map_err(|status| Box::new(status.into_response()))?;
    let t = &state.inner.i18n;
    let kinds: Vec<String> = policy
        .sent_work_kinds()
        .value
        .lines()
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
        .map(str::to_owned)
        .collect();
    let declaration = policy.sent_declaration().value.trim();
    Ok(SendRules {
        kinds: if kinds.is_empty() {
            words::FACTORY_KINDS.map(str::to_owned).into()
        } else {
            kinds
        },
        embargo_months: policy.sent_embargo_months().value,
        file_megabytes: policy.sent_file_megabytes().value,
        only_pdf: policy.sent_only_pdf().value,
        declaration: if declaration.is_empty() {
            t.get("works-declaration")
        } else {
            declaration.to_owned()
        },
    })
}

/// The address of the list, for the account page of `patron`: not for who may not send and
/// never did.
pub(crate) async fn link(state: &AppState, patron: PatronId) -> Option<&'static str> {
    let works = state.modules.works()?;
    let day = today(state);
    let offers = with(works, move |port| {
        let closed = port
            .standing(patron, day)?
            .is_none_or(|standing| standing.bar == Some(SendBar::Category));
        Ok(!closed || !port.own_works(patron)?.is_empty())
    });
    // The account page stays readable without the link.
    offers.await.unwrap_or(false).then_some(PAGE)
}

/// What a refusal says, or the answer that ends the request when it is not for the page to
/// say.
fn explained(t: &I18n, error: &SubmissionError) -> Result<String, Box<Response>> {
    match error {
        SubmissionError::Refused(SubmissionRefusal::Unknown) => {
            Err(Box::new(StatusCode::NOT_FOUND.into_response()))
        }
        SubmissionError::Unavailable(_) => Err(Box::new(failed())),
        other => Ok(words::why(t, other)),
    }
}
