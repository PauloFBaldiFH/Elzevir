// SPDX-License-Identifier: GPL-3.0-or-later
//! A person creating their own patron account in the OPAC
//! (docs/specs/opac/patron-account.md, items 35 to 40).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patrons::{PatronField, PatronRefusal, check_password_of, checked_patron};
use elzevir_app::self_registration::{RegistrationOffer, SelfRegistration, SelfRegistrations};
use elzevir_app::staff::hash_password;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{OpacRegistration, RegistrationStep, RegistrationValues};
use jiff::civil::Date;
use serde::Deserialize;

use crate::patron_login::{form_token, form_token_matches, with_panel_cookie};
use crate::patron_password::refusal_key;
use crate::{AppState, render};

/// What self-registration needs: the writes and where new patrons go.
pub(crate) struct Registration {
    pub(crate) patrons: Arc<dyn SelfRegistrations>,
    pub(crate) offer: RegistrationOffer,
}

/// Self-registration, when the library turned it on and patrons have accounts (item 35).
fn registration(state: &AppState) -> Option<Arc<Registration>> {
    state.accounts.as_ref()?;
    state.registration.clone()
}

fn page(state: &AppState, step: RegistrationStep, status: StatusCode) -> Response {
    let mut response = render(&OpacRegistration {
        t: &state.inner.i18n,
        step,
    });
    *response.status_mut() = status;
    response
}

/// The form, with what was typed and the reason it was refused, if any.
fn form_page(
    state: &AppState,
    registration: &Registration,
    values: RegistrationValues,
    refusal: Option<(&'static str, StatusCode)>,
) -> Response {
    let csrf = form_token();
    let step = RegistrationStep::Form {
        csrf: csrf.clone().unwrap_or_default(),
        values,
        branches: registration
            .offer
            .branches
            .iter()
            .map(|(id, name)| (id.0, name.clone()))
            .collect(),
        error: refusal.map(|(key, _)| key),
    };
    let status = refusal.map_or(StatusCode::OK, |(_, status)| status);
    let response = page(state, step, status);
    with_panel_cookie(state, response, csrf.as_deref())
}

/// `GET /conta/cadastro`.
pub(crate) async fn form(State(state): State<AppState>) -> Response {
    let Some(registration) = registration(&state) else {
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
    form_page(&state, &registration, values, None)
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
}

impl RegistrationFields {
    fn values(&self) -> RegistrationValues {
        RegistrationValues {
            surname: self.surname.clone(),
            first_name: self.first_name.clone(),
            date_of_birth: self.date_of_birth.clone(),
            email: self.email.clone(),
            phone: self.phone.clone(),
            address: self.address.clone(),
            branch: self.branch.trim().parse().unwrap_or(0),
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
    let first_name = optional(&fields.first_name).ok_or(bad(PatronField::FirstName))?;
    let registration = SelfRegistration {
        surname: fields.surname.trim().to_owned(),
        first_name,
        date_of_birth,
        email: optional(&fields.email),
        phone: optional(&fields.phone),
        address: optional(&fields.address),
        branch,
        category: offer.category,
        enrolled: today,
        password_hash: String::new(),
    };
    // The same rules as the staff form; the writer checks them again.
    checked_patron(registration.fields("1".to_owned())).map_err(PatronRefusal::message_key)?;
    if fields.senha != fields.repetir {
        return Err("opac-password-mismatch");
    }
    check_password_of(&fields.senha, "", None).map_err(refusal_key)?;
    Ok(registration)
}

const fn status_of(refusal: PatronRefusal) -> StatusCode {
    match refusal {
        PatronRefusal::PossibleDuplicate => StatusCode::CONFLICT,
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
    let Some(registration) = registration(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !form_token_matches(&headers, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    if !fields.site.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let today = jiff::Timestamp::now()
        .to_zoned(state.inner.config.time_zone.clone())
        .date();
    let mut person = match typed(&fields, &registration.offer, today) {
        Ok(person) => person,
        Err(key) => {
            let refusal = Some((key, StatusCode::UNPROCESSABLE_ENTITY));
            return form_page(&state, &registration, fields.values(), refusal);
        }
    };
    let patrons = Arc::clone(&registration.patrons);
    let password = fields.senha.clone();
    // Argon2 and the write are blocking work.
    let done = tokio::task::spawn_blocking(move || {
        person.password_hash = hash_password(&password).ok()?;
        patrons.register(person).ok()
    })
    .await;
    match done {
        Ok(Some(Ok(registered))) => page(
            &state,
            RegistrationStep::Done {
                cardnumber: registered.cardnumber,
            },
            StatusCode::OK,
        ),
        Ok(Some(Err(refusal))) => {
            let refused = Some((refusal.message_key(), status_of(refusal)));
            form_page(&state, &registration, fields.values(), refused)
        }
        Ok(None) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
