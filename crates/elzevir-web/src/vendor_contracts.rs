// SPDX-License-Identifier: GPL-3.0-or-later
//! A vendor's contracts: the list on the vendor's page and the page that changes them
//! (docs/specs/acquisitions/vendors.md, item 23). Staff with the vendors or the contracts
//! permission see them; only the contracts permission changes them (item 22).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::{
    ContractId, StoredContract, VendorChangeRefusal, VendorCommand, VendorId, VendorOutput,
    Vendors, VendorsError,
};
use elzevir_domain::acquisitions::contract::{ContractDraft, ContractRefusal};
use elzevir_web_templates::{
    ContractForm, ContractRow, I18n, Notice, StaffVendorContracts, VendorContracts,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::vendors::{page_of, read};
use crate::{AppState, render};

/// Where vendor `id`'s contracts are changed.
fn contracts_of(id: VendorId) -> String {
    format!("{}/contratos", page_of(id))
}

/// Whether the operator may change contracts (item 22).
fn changes_contracts(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Contracts)
}

/// Whether the operator sees a vendor's contracts, as `open` checks it (item 23).
pub(crate) fn sees_contracts(state: &AppState, session: &ActiveSession) -> bool {
    state.vendors.is_some()
        && (session.identity.can(Permission::Vendors) || changes_contracts(session))
}

/// The signed-in operator who sees contracts, with the vendors or the contracts
/// permission, and the store; or the answer that ends the request (item 23).
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn Vendors>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(vendors) = state.vendors.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Vendors) && !changes_contracts(&session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, vendors))
}

/// The contracts of vendor `id`; the answer that ends the request when storage fails.
async fn read_contracts(
    vendors: Arc<dyn Vendors>,
    id: VendorId,
) -> Result<Vec<StoredContract>, Box<Response>> {
    match tokio::task::spawn_blocking(move || vendors.contracts(id)).await {
        Ok(Ok(contracts)) => Ok(contracts),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The list as shown on `today`, with links to change each one when `manage` is given.
fn listed(
    t: &I18n,
    contracts: &[StoredContract],
    today: Date,
    manage: Option<String>,
) -> VendorContracts {
    let rows = contracts
        .iter()
        .map(|stored| ContractRow {
            name: stored.contract.name.clone(),
            start: shown(t, stored.contract.start),
            end: shown(t, stored.contract.end),
            ended: stored.contract.ended(today),
            edit: manage
                .as_ref()
                .map(|url| format!("{url}?editar={}", stored.id.0)),
        })
        .collect();
    VendorContracts { rows, manage }
}

/// The contracts on the page of vendor `id` (item 23); none when they cannot be read, so
/// the vendor's page still opens.
pub(crate) async fn beside_vendor(
    state: &AppState,
    session: &ActiveSession,
    vendors: Arc<dyn Vendors>,
    id: VendorId,
) -> Option<VendorContracts> {
    let contracts = read_contracts(vendors, id).await.ok()?;
    let manage = changes_contracts(session).then(|| contracts_of(id));
    Some(listed(&state.inner.i18n, &contracts, today(state), manage))
}

/// The form showing `contract`.
fn form_of(id: Option<ContractId>, draft: &ContractDraft) -> ContractForm {
    let day = |day: Option<Date>| day.map(|day| day.to_string()).unwrap_or_default();
    ContractForm {
        id: id.map(|id| id.0),
        name: draft.name.clone(),
        description: draft.description.clone(),
        start: day(draft.start),
        end: day(draft.end),
        refused_field: String::new(),
    }
}

/// The field a refusal names.
const fn refused_field(refusal: ContractRefusal) -> &'static str {
    match refusal {
        ContractRefusal::NameMissing | ContractRefusal::NameTooLong => "name",
        ContractRefusal::DescriptionTooLong => "description",
        ContractRefusal::StartMissing => "start",
        ContractRefusal::EndMissing | ContractRefusal::EndBeforeStart => "end",
    }
}

/// What the page shows of vendor `id` and its contracts.
struct Shown {
    vendor: VendorId,
    name: String,
    contracts: Vec<StoredContract>,
}

/// The page with `form`, or without one for staff who only see contracts.
fn page(
    state: &AppState,
    session: &ActiveSession,
    shown: &Shown,
    notices: Vec<Notice>,
    form: Option<ContractForm>,
) -> Response {
    let t = &state.inner.i18n;
    let refusal = notices.iter().any(|notice| notice.refused);
    let action = contracts_of(shown.vendor);
    let manage = form.is_some().then(|| action.clone());
    let mut response = render(&StaffVendorContracts {
        t,
        csrf: &session.csrf,
        heading: t.get_with("contracts-of", "vendor", &shown.name),
        vendor_page: session
            .identity
            .can(Permission::Vendors)
            .then(|| page_of(shown.vendor)),
        action,
        notices,
        contracts: listed(t, &shown.contracts, today(state), manage),
        form,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Reads vendor `id` and its contracts; the answer that ends the request when it is
/// unknown or storage fails.
async fn shown_of(vendors: &Arc<dyn Vendors>, id: VendorId) -> Result<Shown, Box<Response>> {
    let stored = read(Arc::clone(vendors), id).await?;
    let contracts = read_contracts(Arc::clone(vendors), id).await?;
    Ok(Shown {
        vendor: id,
        name: stored.vendor.name,
        contracts,
    })
}

/// Query string of the contracts page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ContractParams {
    #[serde(default)]
    editar: Option<i64>,
    #[serde(default)]
    salvo: Option<String>,
    #[serde(default)]
    apagado: Option<String>,
}

/// `GET /equipe/aquisicao/fornecedores/{id}/contratos` (item 23): the list, and the form
/// for a new contract, or for contract `editar`, with the contracts permission.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ContractParams>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let shown = match shown_of(&vendors, VendorId(id)).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let form = if changes_contracts(&session) {
        match params.editar {
            None => Some(ContractForm::default()),
            Some(editing) => {
                let Some(stored) = shown.contracts.iter().find(|stored| stored.id.0 == editing)
                else {
                    return StatusCode::NOT_FOUND.into_response();
                };
                let contract = &stored.contract;
                Some(form_of(
                    Some(stored.id),
                    &ContractDraft {
                        name: contract.name.clone(),
                        description: contract.description.clone(),
                        start: Some(contract.start),
                        end: Some(contract.end),
                    },
                ))
            }
        }
    } else {
        None
    };
    let t = &state.inner.i18n;
    let mut notices = Vec::new();
    if params.salvo.is_some() {
        notices.push(ok(t.get("contracts-saved")));
    }
    if params.apagado.is_some() {
        notices.push(ok(t.get("contracts-deleted")));
    }
    page(&state, &session, &shown, notices, form)
}

/// The contract form as posted.
#[derive(Deserialize)]
pub(crate) struct ContractPosted {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    start: String,
    #[serde(default)]
    end: String,
    #[serde(default)]
    remove: Option<String>,
}

impl ContractPosted {
    /// The contract typed; a day that cannot be read counts as missing, which the command
    /// refuses and names.
    fn draft(&self) -> ContractDraft {
        let day = |text: &str| text.trim().parse::<Date>().ok();
        ContractDraft {
            name: self.name.clone(),
            description: self.description.clone(),
            start: day(&self.start),
            end: day(&self.end),
        }
    }
}

/// `POST /equipe/aquisicao/fornecedores/{id}/contratos` (items 22 and 23): adds, changes
/// or deletes a contract of the vendor, with the contracts permission.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<ContractPosted>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !changes_contracts(&session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let vendor = VendorId(id);
    let shown = match shown_of(&vendors, vendor).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    // A contract is changed only on its own vendor's page.
    let editing = posted.id.map(ContractId);
    if editing.is_some_and(|editing| !shown.contracts.iter().any(|stored| stored.id == editing)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let draft = posted.draft();
    let command = match (editing, posted.remove.is_some()) {
        (Some(id), true) => VendorCommand::DeleteContract(id),
        (Some(id), false) => VendorCommand::EditContract {
            id,
            contract: draft.clone(),
        },
        (None, _) => VendorCommand::AddContract {
            vendor,
            contract: draft.clone(),
        },
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&vendors);
    let done = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let back = contracts_of(vendor);
    match done {
        Ok(Ok(VendorOutput::ContractSaved(_))) => {
            Redirect::to(&format!("{back}?salvo=1")).into_response()
        }
        Ok(Ok(VendorOutput::ContractDeleted(_))) => {
            Redirect::to(&format!("{back}?apagado=1")).into_response()
        }
        Ok(Err(VendorsError::Refused(refusal))) => {
            let t = &state.inner.i18n;
            let mut form = ContractForm {
                // What was typed is kept, the days as sent.
                start: posted.start.clone(),
                end: posted.end.clone(),
                ..form_of(editing, &draft)
            };
            if let VendorChangeRefusal::Contract(problem) = refusal {
                refused_field(problem).clone_into(&mut form.refused_field);
            }
            let reason = match refusal {
                VendorChangeRefusal::ContractInUse { baskets } => t.get_numbers(
                    refusal.message_key(),
                    &[("count", u64::try_from(baskets).unwrap_or(u64::MAX))],
                ),
                VendorChangeRefusal::ContractOfAgreement { periods } => {
                    t.get_numbers(refusal.message_key(), &[("count", periods)])
                }
                _ => t.get(refusal.message_key()),
            };
            let notices = vec![refused(reason)];
            page(&state, &session, &shown, notices, Some(form))
        }
        // A contract command answers only "saved" or "deleted"; anything else means
        // storage failed.
        Ok(Ok(_) | Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_day_counts_as_missing() {
        let posted = ContractPosted {
            csrf: String::new(),
            id: None,
            name: "Anual".to_owned(),
            description: String::new(),
            start: "2027-01-01".to_owned(),
            end: "31/12/2027".to_owned(),
            remove: None,
        };
        let draft = posted.draft();
        assert_eq!(draft.start, Some(jiff::civil::date(2027, 1, 1)));
        assert_eq!(draft.end, None);
        assert_eq!(refused_field(ContractRefusal::EndBeforeStart), "end");
    }

    #[test]
    fn ended_contracts_are_marked_and_links_need_the_form() {
        let t = I18n::english().unwrap();
        let stored = StoredContract {
            id: ContractId(4),
            vendor: VendorId(1),
            contract: ContractDraft {
                name: "Anual".to_owned(),
                description: String::new(),
                start: Some(jiff::civil::date(2026, 1, 1)),
                end: Some(jiff::civil::date(2026, 12, 31)),
            }
            .checked()
            .unwrap(),
        };
        let today = jiff::civil::date(2027, 1, 1);
        let seen = listed(&t, std::slice::from_ref(&stored), today, None);
        assert!(seen.rows[0].ended);
        assert_eq!(seen.rows[0].edit, None);
        let managed = listed(&t, &[stored], today, Some("/c".to_owned()));
        assert_eq!(managed.rows[0].edit.as_deref(), Some("/c?editar=4"));
    }
}
