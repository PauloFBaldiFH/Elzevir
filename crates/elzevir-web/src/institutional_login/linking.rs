// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of the institution is which staff account
//! (docs/specs/operations/institutional-login.md, items 16 to 19): one's own links, the
//! invitation, the confirmation both end in, and the part of an account's page.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::second_factor::RecoveryCode;
use elzevir_app::sign_in_providers::{
    AccountLinks, INVITATION_LASTS, InvitationDigest, LinkCommand, LinkError, LinkRefusal,
    LinkedBy, NamedProvider, Person, StaffLinks,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::ProfileRefusal;
use elzevir_web_templates::{
    AccountSignIn, I18n, InvitationPage, LinkConfirmation, LinkedRow, Notice, OwnSignIn,
};
use jiff::Timestamp;
use serde::Deserialize;

use super::attempts::{Proved, Purpose};
use super::door::{self, NotSent};
use crate::after_post::{Kept, see_other};
use crate::circulation::{ok, refused};
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::staff::{check_password, current_session, origin};
use crate::{AppState, render, second_factor};

/// One's own links.
pub(crate) const OWN: &str = "/equipe/minha-entrada";
/// Before the secret of an invitation.
const INVITATION: &str = "/equipe/convite";

fn links(state: &AppState) -> Option<Arc<dyn StaffLinks>> {
    let login = state.institution.login.as_ref()?;
    Some(Arc::clone(&login.links))
}

/// The links of `staff`, or the answer that ends the request.
async fn of_account(state: &AppState, staff: StaffId) -> Result<AccountLinks, Box<Response>> {
    let links = links(state).ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    let read = tokio::task::spawn_blocking(move || links.of_account(staff, Timestamp::now()));
    match read.await {
        Ok(Ok(links)) => Ok(links),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Why a change of the links was not made.
enum NotChanged {
    /// To be explained where it was asked for.
    Refused(LinkRefusal),
    /// The answer that ends the request.
    Ended(Box<Response>),
}

async fn change(state: &AppState, by: StaffId, command: LinkCommand) -> Result<(), NotChanged> {
    let ended = |response: Response| NotChanged::Ended(Box::new(response));
    let links = links(state).ok_or_else(|| ended(StatusCode::NOT_FOUND.into_response()))?;
    match tokio::task::spawn_blocking(move || links.change_link(by, command)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(LinkError::Refused(refusal))) => Err(NotChanged::Refused(refusal)),
        Ok(Err(LinkError::Denied)) => {
            Err(ended(crate::refusal::lacks(&[Permission::StaffAccounts])))
        }
        Ok(Err(LinkError::Unavailable)) | Err(_) => {
            Err(ended(StatusCode::SERVICE_UNAVAILABLE.into_response()))
        }
    }
}

/// The rows of an account's links, in words.
fn rows(t: &I18n, links: &AccountLinks) -> Vec<LinkedRow> {
    links
        .providers
        .iter()
        .map(|one| LinkedRow {
            id: one.provider.id.0,
            name: one.provider.name.clone(),
            offered: one.offered,
            since: one.linked_at.map(|at| {
                let when = crate::patrons::logged_text(t, &at.to_string());
                t.get_with("staff-link-since", "when", &when)
            }),
        })
        .collect()
}

/// How the page of one's own links opens.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct OwnParams {
    feito: String,
}

/// The words of a refusal.
fn why(t: &I18n, refusal: LinkRefusal) -> String {
    match refusal {
        LinkRefusal::BeyondOwn(missing) => {
            crate::staff_profiles::refusal_text(t, &ProfileRefusal::BeyondOwn(missing))
        }
        _ => t.get(refusal.message_key()),
    }
}

/// `GET /equipe/minha-entrada` (item 17).
pub(super) async fn own(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<OwnParams>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let t = &state.inner.i18n;
    let notice = match params.feito.as_str() {
        "ligada" => Some(ok(t.get("staff-link-made"))),
        "desfeita" => Some(ok(t.get("staff-link-undone"))),
        "perdida" => Some(refused(t.get("staff-link-lost"))),
        _ => None,
    };
    let notice = notice.or_else(|| second_factor::done(t, &params.feito));
    let codes = match crate::after_post::take(&state, &headers, &session, OWN) {
        Some(Kept::RecoveryCodes(codes)) => codes,
        _ => Vec::new(),
    };
    show_own(&state, &session, (notice, &codes), StatusCode::OK).await
}

/// The page of one's own sign-in, with what was just asked for or why it was not done.
pub(crate) async fn own_page(
    state: &AppState,
    session: &ActiveSession,
    notice: Option<Notice>,
    status: StatusCode,
) -> Response {
    show_own(state, session, (notice, &[]), status).await
}

async fn show_own(
    state: &AppState,
    session: &ActiveSession,
    (notice, codes): (Option<Notice>, &[RecoveryCode]),
    status: StatusCode,
) -> Response {
    let code = match second_factor::own_part(state, session, codes).await {
        Ok(code) => code,
        Err(response) => return *response,
    };
    let linked = match of_account(state, session.identity.id).await {
        Ok(links) => Some(links),
        // This library has the second factor alone.
        Err(_) if code.is_some() && links(state).is_none() => None,
        Err(response) => return *response,
    };
    // Read for what the screens offer, too.
    let _ = door::providers(state).await;
    let t = &state.inner.i18n;
    let mut response = render(&OwnSignIn {
        t,
        csrf: &session.csrf,
        login: &session.identity.login,
        page: OWN,
        rows: linked.map_or_else(Vec::new, |links| rows(t, &links)),
        code,
        notice,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    if codes.is_empty() {
        response
    } else {
        second_factor::not_kept(response)
    }
}

/// `GET /equipe/minha-entrada/{id}/ligar`: goes to the provider. Nothing is linked before
/// the confirmation.
pub(super) async fn begin_own(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    parts: Parts,
) -> Response {
    let Some(session) = current_session(&state, &parts.headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let t = &state.inner.i18n;
    let Some(provider) = door::offered(&state, id).await else {
        let gone = refused(t.get(LinkRefusal::ProviderChanged.message_key()));
        return own_page(&state, &session, Some(gone), StatusCode::CONFLICT).await;
    };
    let name = provider.entry.name.clone();
    let purpose = Purpose::LinkOwn(session.identity.id);
    let text = match door::go(&state, provider, purpose, origin(&parts)).await {
        Ok(response) => return response,
        Err(NotSent::Failed(failure)) => t.get_with(door::words(&failure), "provider", &name),
        Err(NotSent::Broken) => t.get("staff-login-unavailable"),
    };
    let status = StatusCode::SERVICE_UNAVAILABLE;
    own_page(&state, &session, Some(refused(text)), status).await
}

/// Which link to undo.
#[derive(Deserialize)]
pub(super) struct Undoing {
    csrf: String,
    provider: i64,
}

/// `POST /equipe/minha-entrada`: undoes one's own link (item 19).
pub(super) async fn undo_own(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Undoing>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let staff = session.identity.id;
    let done = Redirect::to(&format!("{OWN}?feito=desfeita")).into_response();
    let Some(provider) = door::registered(&state, form.provider).await else {
        // Its links went with it.
        return done;
    };
    let provider = provider.named();
    match change(&state, staff, LinkCommand::UnlinkOwn { staff, provider }).await {
        Ok(()) => done,
        Err(NotChanged::Refused(refusal)) => {
            let text = refused(why(&state.inner.i18n, refusal));
            own_page(&state, &session, Some(text), StatusCode::CONFLICT).await
        }
        Err(NotChanged::Ended(response)) => *response,
    }
}

/// The account that the invitation of this secret is for.
async fn invited(state: &AppState, secret: &str) -> Option<(StaffId, String)> {
    let (links, digest) = (links(state)?, InvitationDigest::of(secret));
    tokio::task::spawn_blocking(move || links.invited(&digest, Timestamp::now()))
        .await
        .ok()?
        .ok()?
}

/// The page of an invitation; of none, it says that this one is not valid.
async fn invitation_page(
    state: &AppState,
    secret: &str,
    login: Option<String>,
    refused: Option<String>,
) -> Response {
    let status = match (&login, &refused) {
        (None, _) => StatusCode::NOT_FOUND,
        (Some(_), None) => StatusCode::OK,
        (Some(_), Some(_)) => StatusCode::CONFLICT,
    };
    let ways = door::providers(state)
        .await
        .into_iter()
        .map(|one| (one.entry.name, format!("{INVITATION}/{secret}/{}", one.id)))
        .collect();
    let mut response = render(&InvitationPage {
        t: &state.inner.i18n,
        login,
        ways,
        refused,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// `GET /equipe/convite/{secret}` (item 18). Opening it uses nothing: a program that looks at
/// the addresses in a message does not spend the invitation.
pub(super) async fn invitation(
    State(state): State<AppState>,
    Path(secret): Path<String>,
) -> Response {
    let login = invited(&state, &secret).await.map(|(_, login)| login);
    invitation_page(&state, &secret, login, None).await
}

/// `GET /equipe/convite/{secret}/{id}`: goes to the provider.
pub(super) async fn begin_invited(
    State(state): State<AppState>,
    Path((secret, id)): Path<(String, i64)>,
    parts: Parts,
) -> Response {
    let Some((staff, login)) = invited(&state, &secret).await else {
        return invitation_page(&state, &secret, None, None).await;
    };
    let t = &state.inner.i18n;
    let Some(provider) = door::offered(&state, id).await else {
        let gone = t.get(LinkRefusal::ProviderChanged.message_key());
        return invitation_page(&state, &secret, Some(login), Some(gone)).await;
    };
    let name = provider.entry.name.clone();
    let purpose = Purpose::LinkInvited(staff, InvitationDigest::of(&secret));
    let text = match door::go(&state, provider, purpose, origin(&parts)).await {
        Ok(response) => return response,
        Err(NotSent::Failed(failure)) => t.get_with(door::words(&failure), "provider", &name),
        Err(NotSent::Broken) => t.get("staff-login-unavailable"),
    };
    invitation_page(&state, &secret, Some(login), Some(text)).await
}

/// Whose account a confirmation links.
struct Confirming {
    proved: Proved,
    staff: StaffId,
    login: String,
    /// The invitation; `None` when it is of whoever is signed in.
    digest: Option<InvitationDigest>,
}

/// What waits for the confirmation at provider `id`, or the answer that ends the request. It
/// is of this browser, and of the account signed in when the account is one's own.
async fn confirming(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
) -> Result<Confirming, Box<Response>> {
    let session = current_session(state, headers);
    let lost = || {
        let at = if session.is_some() {
            format!("{OWN}?feito=perdida")
        } else {
            "/equipe/login".to_owned()
        };
        Box::new(Redirect::to(&at).into_response())
    };
    let proved = door::proved(state, headers, id).ok_or_else(lost)?;
    match proved.purpose.clone() {
        Purpose::LinkOwn(staff) => {
            let session = session.as_ref().ok_or_else(lost)?;
            if session.identity.id != staff {
                return Err(lost());
            }
            Ok(Confirming {
                login: session.identity.login.clone(),
                proved,
                staff,
                digest: None,
            })
        }
        Purpose::LinkInvited(staff, digest) => {
            let links = links(state).ok_or_else(lost)?;
            let asked = digest.clone();
            let read =
                tokio::task::spawn_blocking(move || links.invited(&asked, Timestamp::now())).await;
            match read {
                Ok(Ok(Some((of, login)))) if of == staff => Ok(Confirming {
                    proved,
                    staff,
                    login,
                    digest: Some(digest),
                }),
                Ok(Ok(_)) => Err(Box::new(invitation_page(state, "", None, None).await)),
                _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
            }
        }
        Purpose::SignIn | Purpose::Test(_) | Purpose::Authorize(_) => Err(lost()),
    }
}

/// Who came from the provider, as the person knows themselves there.
fn who(t: &I18n, person: &Person) -> Vec<(String, String)> {
    let email = person.email.as_ref().map(|email| email.address.clone());
    let said: Vec<(String, String)> = [
        ("signin-test-name", person.name.clone()),
        ("signin-test-email", email),
        ("signin-test-username", person.username.clone()),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((t.get(key), value?)))
    .collect();
    if said.is_empty() {
        return vec![(t.get("signin-test-subject"), person.subject.clone())];
    }
    said
}

fn confirmation_page(
    state: &AppState,
    of: &Confirming,
    refused: Option<&str>,
    status: StatusCode,
) -> Response {
    let t = &state.inner.i18n;
    let mut response = render(&LinkConfirmation {
        t,
        csrf: &of.proved.csrf,
        action: door::confirmation_of(of.proved.provider.id),
        login: &of.login,
        provider: &of.proved.provider.name,
        who: who(t, &of.proved.person),
        asks_password: of.digest.is_none(),
        refused,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// `GET /equipe/entrar/{id}/ligar`: who came, before the link is kept.
pub(super) async fn confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    match confirming(&state, &headers, id).await {
        Ok(of) => confirmation_page(&state, &of, None, StatusCode::OK),
        Err(response) => *response,
    }
}

/// The confirmation.
#[derive(Deserialize)]
pub(super) struct Confirmed {
    csrf: String,
    /// The password of here, when the account is one's own.
    #[serde(default)]
    password: String,
}

/// `POST /equipe/entrar/{id}/ligar`: keeps the link. Whoever came by an invitation enters.
pub(super) async fn confirm(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    parts: Parts,
    Form(form): Form<Confirmed>,
) -> Response {
    let headers = &parts.headers;
    let of = match confirming(&state, headers, id).await {
        Ok(of) => of,
        Err(response) => return *response,
    };
    if !tokens_match(&of.proved.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (staff, origin) = (of.staff, origin(&parts));
    if of.digest.is_none() {
        // An open session left at a desk links nobody (item 17).
        let checked = check_password(&state, (&of.login, form.password), origin).await;
        let refused = match checked {
            Ok(identity) if identity.id == staff => None,
            Ok(_) => Some(state.inner.i18n.get("staff-login-invalid")),
            Err(refused) => Some(crate::on_the_spot::refusal(&state, refused)),
        };
        if let Some(text) = refused {
            let status = StatusCode::UNAUTHORIZED;
            return confirmation_page(&state, &of, Some(&text), status);
        }
    }
    let by = match &of.digest {
        None => LinkedBy::Themselves,
        Some(digest) => LinkedBy::Invitation(digest.clone()),
    };
    let command = LinkCommand::Link {
        staff,
        provider: of.proved.provider.clone(),
        subject: of.proved.person.subject.clone(),
        by,
        at: Timestamp::now(),
    };
    match change(&state, staff, command).await {
        Ok(()) => {}
        Err(NotChanged::Refused(refusal)) => {
            let text = why(&state.inner.i18n, refusal);
            return confirmation_page(&state, &of, Some(&text), StatusCode::CONFLICT);
        }
        Err(NotChanged::Ended(response)) => return *response,
    }
    let _ = door::take_proved(&state, headers);
    if of.digest.is_none() {
        return Redirect::to(&format!("{OWN}?feito=ligada")).into_response();
    }
    let who = (of.proved.provider, of.proved.person);
    door::enter(&state, who, origin, Timestamp::now()).await
}

/// The part of an account's page about the institution's sign-in; `None` when no provider is
/// offered and the account is linked nowhere.
pub(crate) async fn part_of(
    state: &AppState,
    staff: StaffId,
    made: Option<String>,
) -> Option<AccountSignIn> {
    let links = of_account(state, staff).await.ok()?;
    if links.providers.is_empty() {
        return None;
    }
    let t = &state.inner.i18n;
    Some(AccountSignIn {
        rows: rows(t, &links),
        invited: links.invited_until.map(|until| {
            let when = crate::patrons::logged_text(t, &until.to_string());
            t.get_with("staff-invitation-until", "when", &when)
        }),
        made,
        can_invite: door::ready(state).is_some() && links.providers.iter().any(|one| one.offered),
    })
}

/// What is asked for about the links of an account.
#[derive(Deserialize)]
pub(crate) struct AccountForm {
    csrf: String,
    /// `convidar`, `cancelar` or `desligar`.
    action: String,
    /// The provider to undo the link of.
    #[serde(default)]
    provider: i64,
}

/// `POST /equipe/admin/perfis/contas/{id}/entrada`: invites, takes the invitation back, or
/// undoes a link (items 18 and 19).
pub(crate) async fn change_account(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<AccountForm>,
) -> Response {
    let (session, _) = match crate::staff_profiles::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let staff = StaffId(id);
    let page = format!("/equipe/admin/perfis/contas/{id}");
    let mut made = None;
    let command = match form.action.as_str() {
        "convidar" => {
            let (Some((_, address)), Ok(secret)) = (door::ready(&state), random_token()) else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            made = Some(format!("{address}{INVITATION}/{secret}"));
            LinkCommand::Invite {
                staff,
                digest: InvitationDigest::of(&secret),
                until: Timestamp::now() + INVITATION_LASTS,
            }
        }
        "cancelar" => LinkCommand::TakeBack(staff),
        "desligar" => match named(&state, form.provider).await {
            Some(provider) => LinkCommand::Unlink { staff, provider },
            // Its links went with it.
            None => {
                return Redirect::to(&format!("{page}?feito=desligada#sign-in")).into_response();
            }
        },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let unlinks = matches!(command, LinkCommand::Unlink { .. });
    match change(&state, session.identity.id, command).await {
        Ok(()) => {}
        Err(NotChanged::Refused(refusal)) => {
            let text = why(&state.inner.i18n, refusal);
            return crate::staff_account::refused_change(&state, &session, staff, text).await;
        }
        Err(NotChanged::Ended(response)) => return *response,
    }
    if unlinks {
        state.inner.sessions.end_accounts(&[staff]);
        return Redirect::to(&format!("{page}?feito=desligada#sign-in")).into_response();
    }
    match made {
        Some(address) => see_other(
            &state,
            (&headers, &session),
            (&page, &format!("{page}?feito=convite#sign-in")),
            Kept::Invitation(address),
        )
        // The session ended meanwhile, and nobody else is told the address.
        .unwrap_or_else(|_| Redirect::to("/equipe/login").into_response()),
        None => Redirect::to(&format!("{page}?feito=convite-cancelado#sign-in")).into_response(),
    }
}

async fn named(state: &AppState, id: i64) -> Option<NamedProvider> {
    Some(door::registered(state, id).await?.named())
}
