// SPDX-License-Identifier: GPL-3.0-or-later
//! A person creating their own patron account in the OPAC, at once or after opening a link
//! sent to their e-mail (docs/specs/opac/patron-account.md, items 35 to 44).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::account_messages::AccountMessage;
use elzevir_app::notices::MailNow;
use elzevir_app::password_recovery::{MAX_KEY_TEXT, key_hash};
use elzevir_app::patrons::{
    PORTAL_FIELDS, PatronField, PatronRefusal, check_form, check_password_of, checked_patron,
};
use elzevir_app::self_registration::{
    Registered, RegistrationOffer, SelfRegistration, SelfRegistrations,
};
use elzevir_app::staff::hash_password;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::patron_form::{FormField, PatronForm};
use elzevir_web_templates::{
    OpacRegistration, PatronFieldTexts, RegistrationStep, RegistrationValues,
};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::Deserialize;

use crate::account_messages::tell;
use crate::patron_login::{form_token, form_token_matches, with_panel_cookie};
use crate::patron_password::refusal_key;
use crate::security::random_token;
use crate::{AppState, render};

/// What the server knows of self-registration, whether or not the library offers it now.
pub(crate) struct RegistrationDoor {
    pub(crate) patrons: Arc<dyn SelfRegistrations>,
    /// Where `elzevir.toml` says new patrons go, while the library marks no category.
    pub(crate) file: Option<RegistrationOffer>,
    /// The mail server and the OPAC's public address, with which the e-mail is verified
    /// first (item 41).
    pub(crate) verify: Option<Verify>,
}

/// Self-registration as one request offers it: the writes and where new patrons go.
pub(crate) struct Registration {
    pub(crate) patrons: Arc<dyn SelfRegistrations>,
    pub(crate) offer: RegistrationOffer,
    /// How the e-mail is verified, when it is (item 41).
    pub(crate) verify: Option<Verify>,
}

/// Verifying the e-mail before the patron exists (items 41 to 43).
#[derive(Clone)]
pub(crate) struct Verify {
    pub(crate) mail: Arc<dyn MailNow>,
    /// Where the e-mailed link points, without a trailing `/`.
    pub(crate) address: String,
}

/// Whether the library offers self-registration now and patrons have accounts (item 35). A
/// library that verifies the e-mail and has no way to send the link offers nothing, so
/// nobody enters unverified (item 41).
pub(crate) fn offered(state: &AppState) -> bool {
    let chosen = state.inner.i18n.portal();
    state.accounts.is_some()
        && chosen.self_registration
        && state.registration.as_ref().is_some_and(|door| {
            (chosen.registration_category || door.file.is_some())
                && (!chosen.verify_registration || door.verify.is_some())
        })
}

/// Self-registration with where new patrons go now, when it is offered: the library's marks,
/// or the file's names while no category is marked (item 35).
async fn in_force(state: &AppState) -> Option<Arc<Registration>> {
    if !offered(state) {
        return None;
    }
    let door = state.registration.clone()?;
    let verify = state.inner.i18n.portal().verify_registration;
    let read = tokio::task::spawn_blocking(move || {
        let offer = door.patrons.marked().ok()?.or_else(|| door.file.clone())?;
        // A library with no branch has none to offer.
        (!offer.branches.is_empty()).then(|| {
            Arc::new(Registration {
                patrons: Arc::clone(&door.patrons),
                offer,
                verify: door.verify.clone().filter(|_| verify),
            })
        })
    });
    // A failure to read closes the form, as a library that offers none does.
    read.await.ok().flatten()
}

/// The category new patrons wait in, also after the library stops taking registrations, so
/// that who waits is not forgotten; `None` when the library named none (item 40a).
pub(crate) async fn waiting_category(state: &AppState) -> Option<PatronCategoryId> {
    let door = state.registration.clone()?;
    tokio::task::spawn_blocking(move || {
        let marked = door.patrons.waiting_category().ok()?;
        marked.or_else(|| door.file.as_ref().map(|offer| offer.category))
    })
    .await
    .ok()
    .flatten()
}

fn page(state: &AppState, step: RegistrationStep, status: StatusCode) -> Response {
    page_with(state, step, PatronFieldTexts::default(), status)
}

/// The page with the library's names and helps of the fields.
fn page_with(
    state: &AppState,
    step: RegistrationStep,
    texts: PatronFieldTexts,
    status: StatusCode,
) -> Response {
    let mut response = render(&OpacRegistration {
        t: &state.inner.i18n,
        step,
        texts,
    });
    *response.status_mut() = status;
    response
}

/// The form, with what was typed and the reason it was refused, if any.
async fn form_page(
    state: &AppState,
    registration: &Registration,
    values: RegistrationValues,
    refusal: Option<(&'static str, StatusCode)>,
) -> Response {
    let csrf = form_token();
    let category = registration.offer.category;
    let (form, texts) = crate::patron_template::of_category(state, category).await;
    let policy = match crate::policy_consent::asked_of_new_patrons(state).await {
        Ok(policy) => policy,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let fee = crate::enrolment_fee::of(state, category).await;
    let step = RegistrationStep::Form {
        fee: fee.map(|fee| {
            let amount = crate::circulation::money(t, fee);
            t.get_with("opac-enrolment-fee", "amount", &amount)
        }),
        policy,
        rules: crate::patron_form_rules::registration(form, registration.verify.is_some()),
        age_limit: crate::patron_form_rules::age_limit(state, true).await,
        csrf: csrf.clone().unwrap_or_default(),
        values: Box::new(values),
        branches: registration
            .offer
            .branches
            .iter()
            .map(|(id, name)| (id.0, name.clone()))
            .collect(),
        error: refusal.map(|(key, _)| key),
    };
    let status = refusal.map_or(StatusCode::OK, |(_, status)| status);
    let response = page_with(state, step, texts, status);
    with_panel_cookie(state, response, csrf.as_deref())
}

/// `GET /conta/cadastro`.
pub(crate) async fn form(State(state): State<AppState>) -> Response {
    let Some(registration) = in_force(&state).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let values = RegistrationValues {
        branch: registration
            .offer
            .branches
            .first()
            .map_or(0, |(id, _)| id.0),
        ..RegistrationValues::default()
    };
    form_page(&state, &registration, values, None).await
}

/// Fields of the form; `site` is the one people leave empty (item 36).
#[derive(Deserialize)]
pub(crate) struct RegistrationFields {
    csrf: String,
    #[serde(default)]
    surname: String,
    #[serde(default)]
    first_name: String,
    #[serde(default)]
    preferred_name: String,
    #[serde(default)]
    date_of_birth: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    senha: String,
    #[serde(default)]
    repetir: String,
    #[serde(default)]
    site: String,
    /// The box of the privacy policy (privacy-policy-consent.md, item 8).
    #[serde(default)]
    politica: String,
}

impl RegistrationFields {
    fn values(&self) -> RegistrationValues {
        RegistrationValues {
            surname: self.surname.clone(),
            first_name: self.first_name.clone(),
            preferred_name: self.preferred_name.clone(),
            date_of_birth: self.date_of_birth.clone(),
            email: self.email.clone(),
            phone: self.phone.clone(),
            address: self.address.clone(),
            branch: self.branch.trim().parse().unwrap_or(0),
            accepts_policy: !self.politica.is_empty(),
        }
    }
}

fn optional(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The person as the writer takes them, before the password's hash; the key of the first
/// refusal otherwise (item 37).
fn typed(
    fields: &RegistrationFields,
    offer: &RegistrationOffer,
    today: Date,
    form: PatronForm,
) -> Result<SelfRegistration, &'static str> {
    let bad = |field| PatronRefusal::BadField(field).message_key();
    let branch = fields
        .branch
        .trim()
        .parse()
        .ok()
        .map(BranchId)
        .filter(|branch| offer.branches.iter().any(|(id, _)| id == branch))
        .ok_or(PatronRefusal::UnknownBranch.message_key())?;
    let date_of_birth = match fields.date_of_birth.trim() {
        "" => None,
        text => Some(
            text.parse::<Date>()
                .map_err(|_| bad(PatronField::DateOfBirth))?,
        ),
    };
    let required = |field| PatronRefusal::RequiredField(field).message_key();
    let first_name = match optional(&fields.first_name) {
        Some(name) => name,
        None if form.shows(FormField::FirstName) => return Err(required(PatronField::FirstName)),
        None => String::new(),
    };
    let registration = SelfRegistration {
        surname: fields.surname.trim().to_owned(),
        first_name,
        preferred_name: optional(&fields.preferred_name),
        date_of_birth,
        email: optional(&fields.email),
        phone: optional(&fields.phone),
        address: optional(&fields.address),
        branch,
        category: offer.category,
        enrolled: today,
        password_hash: String::new(),
        accepted_policy: None,
    };
    // The same rules as the staff form; the writer checks them again.
    let person = checked_patron(registration.fields("1".to_owned()));
    let person = person.map_err(PatronRefusal::message_key)?;
    check_form(&person, form, &PORTAL_FIELDS).map_err(PatronRefusal::message_key)?;
    if fields.senha != fields.repetir {
        return Err("opac-password-mismatch");
    }
    check_password_of(&fields.senha, "", None).map_err(refusal_key)?;
    Ok(registration)
}

const fn status_of(refusal: PatronRefusal) -> StatusCode {
    match refusal {
        PatronRefusal::PossibleDuplicate | PatronRefusal::EmailTaken => StatusCode::CONFLICT,
        PatronRefusal::NoCardnumber => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// `POST /conta/cadastro`: enrols the person in the waiting category (items 37 to 39).
pub(crate) async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<RegistrationFields>,
) -> Response {
    let Some(registration) = in_force(&state).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !form_token_matches(&headers, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    if !fields.site.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let today = Timestamp::now()
        .to_zoned(state.inner.config.time_zone.clone())
        .date();
    let category = registration.offer.category;
    let (form, _) = crate::patron_template::of_category(&state, category).await;
    let mut person = match typed(&fields, &registration.offer, today, form) {
        Ok(person) => person,
        Err(key) => {
            let refusal = Some((key, StatusCode::UNPROCESSABLE_ENTITY));
            return form_page(&state, &registration, fields.values(), refusal).await;
        }
    };
    match crate::policy_consent::asked_of_new_patrons(&state).await {
        Ok(Some(_)) if fields.politica.is_empty() => {
            let refusal = Some(("opac-policy-required", StatusCode::UNPROCESSABLE_ENTITY));
            return form_page(&state, &registration, fields.values(), refusal).await;
        }
        Ok(policy) => person.accepted_policy = policy.map(|url| (Timestamp::now(), url)),
        Err(response) => return response,
    }
    if registration.verify.is_some() && person.email.is_none() {
        let refusal = Some((
            PatronRefusal::BadField(PatronField::Email).message_key(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ));
        return form_page(&state, &registration, fields.values(), refusal).await;
    }
    let mail = match registration
        .verify
        .as_ref()
        .map(|verify| link_mail(&state, verify))
    {
        Some(Some(mail)) => Some(mail),
        Some(None) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        None => None,
    };
    let work = Arc::clone(&registration);
    let password = fields.senha.clone();
    let key_hash = mail.as_ref().map(|mail| mail.key_hash.clone());
    let to = person.email.clone();
    // Argon2 and the write are blocking work.
    let kept = tokio::task::spawn_blocking(move || {
        let Ok(hash) = hash_password(&password) else {
            return Outcome::Failed;
        };
        person.password_hash = hash;
        match key_hash {
            Some(key_hash) => keep_request(&work, person, key_hash),
            None => outcome(work.patrons.register(person)),
        }
    })
    .await
    .unwrap_or(Outcome::Failed);
    let done = match (kept, mail, to) {
        (Outcome::Sent, Some(mail), Some(to)) => send_link(&state, &registration, to, mail).await,
        (kept, ..) => kept,
    };
    let email = fields.email.trim().to_owned();
    match done {
        Outcome::Registered(registered) => done_page(&state, registered).await,
        Outcome::Sent => page(&state, RegistrationStep::Sent { email }, StatusCode::OK),
        Outcome::Refused(refusal) => {
            let refused = Some((refusal.message_key(), status_of(refusal)));
            form_page(&state, &registration, fields.values(), refused).await
        }
        Outcome::MailFailed => {
            let refused = Some((
                "opac-registration-mail-failed",
                StatusCode::SERVICE_UNAVAILABLE,
            ));
            form_page(&state, &registration, fields.values(), refused).await
        }
        Outcome::Failed => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What the blocking work of a form or a link did.
enum Outcome {
    Registered(Registered),
    Sent,
    Refused(PatronRefusal),
    MailFailed,
    Failed,
}

fn outcome(
    done: Result<
        Result<Registered, PatronRefusal>,
        elzevir_app::patron_account::PatronAccountError,
    >,
) -> Outcome {
    match done {
        Ok(Ok(registered)) => Outcome::Registered(registered),
        Ok(Err(refusal)) => Outcome::Refused(refusal),
        Err(_) => Outcome::Failed,
    }
}

async fn done_page(state: &AppState, registered: Registered) -> Response {
    tell(state, registered.patron, AccountMessage::Welcome).await;
    let step = RegistrationStep::Done {
        cardnumber: registered.cardnumber,
    };
    page(state, step, StatusCode::OK)
}

/// The mail of one request, written before the blocking work.
struct Mail {
    key_hash: String,
    subject: String,
    body: String,
}

/// A new key and the mail with its link (item 42); `None` without randomness.
fn link_mail(state: &AppState, verify: &Verify) -> Option<Mail> {
    let secret = random_token().ok()?;
    let t = &state.inner.i18n;
    let link = format!("{}/conta/cadastro/confirmar?chave={secret}", verify.address);
    Some(Mail {
        key_hash: key_hash(&secret),
        subject: t.get("opac-registration-mail-subject"),
        body: t.get_with("opac-registration-mail-body", "link", &link),
    })
}

/// Keeps the request, whose link is then sent (item 42).
fn keep_request(
    registration: &Registration,
    person: SelfRegistration,
    key_hash: String,
) -> Outcome {
    match registration
        .patrons
        .request(key_hash, person, Timestamp::now())
    {
        Ok(Ok(())) => Outcome::Sent,
        Ok(Err(refusal)) => Outcome::Refused(refusal),
        Err(_) => Outcome::Failed,
    }
}

/// Sends the link of a kept request; a mail that does not go takes it back (item 42).
async fn send_link(
    state: &AppState,
    registration: &Arc<Registration>,
    to: String,
    mail: Mail,
) -> Outcome {
    let Some(verify) = &registration.verify else {
        return Outcome::Failed;
    };
    let text = (mail.subject, mail.body);
    if state.inner.mail_lane.send(&verify.mail, to, text).await {
        return Outcome::Sent;
    }
    let work = Arc::clone(registration);
    // Withdrawing can fail as well; the request then ends with its time.
    let _withdrawn =
        tokio::task::spawn_blocking(move || work.patrons.withdraw(mail.key_hash)).await;
    Outcome::MailFailed
}

/// The key of a link: `None` for one that cannot be real.
fn key_of(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= MAX_KEY_TEXT).then(|| key_hash(text))
}

fn gone(state: &AppState, error: &'static str, status: StatusCode) -> Response {
    page(state, RegistrationStep::Gone { error }, status)
}

/// The key of a link in the query string.
#[derive(Deserialize)]
pub(crate) struct KeyQuery {
    #[serde(default)]
    chave: String,
}

/// `GET /conta/cadastro/confirmar?chave=...`: the button, for a key that works (item 43).
pub(crate) async fn confirm_form(
    State(state): State<AppState>,
    Query(query): Query<KeyQuery>,
) -> Response {
    let Some(registration) = in_force(&state).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let working = match key_of(&query.chave) {
        Some(hash) => {
            let patrons = Arc::clone(&registration.patrons);
            tokio::task::spawn_blocking(move || patrons.waiting(&hash, Timestamp::now())).await
        }
        None => Ok(Ok(false)),
    };
    match working {
        Ok(Ok(true)) => {
            let csrf = form_token();
            let step = RegistrationStep::Confirm {
                csrf: csrf.clone().unwrap_or_default(),
                key: query.chave,
            };
            let response = page(&state, step, StatusCode::OK);
            with_panel_cookie(&state, response, csrf.as_deref())
        }
        Ok(Ok(false)) => gone(&state, "opac-registration-gone", StatusCode::GONE),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Fields of the button's form.
#[derive(Deserialize)]
pub(crate) struct ConfirmFields {
    csrf: String,
    #[serde(default)]
    chave: String,
}

/// `POST /conta/cadastro/confirmar`: enrols the person of a working key (item 43).
pub(crate) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ConfirmFields>,
) -> Response {
    let Some(registration) = in_force(&state).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !form_token_matches(&headers, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let Some(hash) = key_of(&fields.chave) else {
        return gone(&state, "opac-registration-gone", StatusCode::GONE);
    };
    let at = Timestamp::now();
    let today = at.to_zoned(state.inner.config.time_zone.clone()).date();
    let patrons = Arc::clone(&registration.patrons);
    let done = tokio::task::spawn_blocking(move || outcome(patrons.confirm(hash, at, today)))
        .await
        .unwrap_or(Outcome::Failed);
    match done {
        Outcome::Registered(registered) => done_page(&state, registered).await,
        Outcome::Refused(PatronRefusal::RegistrationGone) => {
            gone(&state, "opac-registration-gone", StatusCode::GONE)
        }
        Outcome::Refused(refusal) => gone(&state, refusal.message_key(), status_of(refusal)),
        Outcome::Sent | Outcome::MailFailed | Outcome::Failed => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
