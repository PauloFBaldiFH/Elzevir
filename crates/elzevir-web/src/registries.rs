// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the registries: branches with their contact data, shelving places and
//! collections, and circulation policies (docs/specs/catalog/complete-bibframe.md,
//! items 23d and 23f).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, CodeLists, Named, Place};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::registries::{
    BranchContact, RegistryChange, RegistryEntry, RegistryList, RegistryRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_web_templates::{BranchPart, RegistryRow, StaffRegistries};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const PATH: &str = "/equipe/admin/cadastros";

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct RegistriesParams {
    /// Present after a change was stored.
    saved: Option<String>,
}

/// `GET /equipe/admin/cadastros`.
pub(crate) async fn registries(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<RegistriesParams>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    page(
        &state,
        &session,
        params.saved.is_some(),
        None,
        StatusCode::OK,
    )
    .await
}

/// One posted form.
#[derive(Deserialize)]
pub(crate) struct RegistryForm {
    csrf: String,
    action: String,
    list: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    branch: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    barcode_prefix: Option<String>,
    network: Option<String>,
    /// Where the branch reads the messages about requests to other libraries.
    #[serde(default)]
    requests_email: Option<String>,
    /// Ticked when who enrols on the OPAC may choose the branch.
    #[serde(default)]
    registration: Option<String>,
    /// The shelving place where new Items start, empty for none.
    #[serde(default)]
    new_item_place: String,
    /// Whether the public sees the branch.
    #[serde(default)]
    in_the_opac: Option<String>,
    /// Ticked when holds are picked up at the branch.
    #[serde(default)]
    hold_pickup: Option<String>,
    /// The mark of the contact as its form showed it.
    #[serde(default)]
    read: String,
}

/// The change a form asks for, or `None` when the form does not make sense.
fn change_of(form: RegistryForm) -> Option<RegistryChange> {
    let entry = |id: i64| match form.list.as_str() {
        "branches" => Some(RegistryEntry::Branch(BranchId(id))),
        "sublocations" => Some(RegistryEntry::Sublocation(SublocationId(id))),
        "collections" => Some(RegistryEntry::Collection(CollectionId(id))),
        "policies" => Some(RegistryEntry::Policy(PolicyId(id))),
        _ => None,
    };
    match form.action.as_str() {
        "create" => {
            let list = match (form.list.as_str(), form.branch) {
                ("branches", _) => RegistryList::Branches,
                ("policies", _) => RegistryList::Policies,
                ("sublocations", Some(branch)) => RegistryList::Sublocations(BranchId(branch)),
                ("collections", Some(branch)) => RegistryList::Collections(BranchId(branch)),
                _ => return None,
            };
            Some(RegistryChange::Create {
                list,
                name: form.name,
            })
        }
        "rename" => Some(RegistryChange::Rename {
            entry: entry(form.id?)?,
            name: form.name,
        }),
        "delete" => Some(RegistryChange::Delete(entry(form.id?)?)),
        "contact" if form.list == "branches" => Some(RegistryChange::Contact {
            branch: BranchId(form.id?),
            contact: BranchContact {
                address: form.address,
                phone: form.phone,
                email: form.email,
                url: form.url,
            },
            read: ReadMark::sent(&form.read),
        }),
        "prefix" if form.list == "branches" => Some(RegistryChange::BarcodePrefix {
            branch: BranchId(form.id?),
            prefix: form.barcode_prefix,
        }),
        "registration" if form.list == "branches" => Some(RegistryChange::Registration {
            branch: BranchId(form.id?),
            offered: form.registration.is_some(),
        }),
        "network" if form.list == "branches" => Some(RegistryChange::WorkNetwork {
            branch: BranchId(form.id?),
            network: form.network,
        }),
        "requests-mail" if form.list == "branches" => Some(RegistryChange::RequestsMail {
            branch: BranchId(form.id?),
            email: form.requests_email,
        }),
        "in-the-opac" if form.list == "branches" => Some(RegistryChange::InTheOpac {
            branch: BranchId(form.id?),
            shown: form.in_the_opac.is_some(),
        }),
        "hold-pickup" if form.list == "branches" => Some(RegistryChange::HoldPickup {
            branch: BranchId(form.id?),
            taken: form.hold_pickup.is_some(),
        }),
        "new-item-place" if form.list == "branches" => Some(RegistryChange::NewItemPlace {
            branch: BranchId(form.id?),
            place: match form.new_item_place.as_str() {
                "" => None,
                id => Some(SublocationId(id.parse().ok()?)),
            },
        }),
        _ => None,
    }
}

/// The anchor of the part of the page a change touched.
fn anchor(change: &RegistryChange) -> String {
    match change {
        RegistryChange::Create {
            list: RegistryList::Sublocations(branch) | RegistryList::Collections(branch),
            ..
        }
        | RegistryChange::Contact { branch, .. }
        | RegistryChange::BarcodePrefix { branch, .. }
        | RegistryChange::WorkNetwork { branch, .. }
        | RegistryChange::RequestsMail { branch, .. }
        | RegistryChange::NewItemPlace { branch, .. }
        | RegistryChange::InTheOpac { branch, .. }
        | RegistryChange::HoldPickup { branch, .. } => format!("branch-{}", branch.0),
        RegistryChange::Rename {
            entry: RegistryEntry::Policy(_),
            ..
        }
        | RegistryChange::Delete(RegistryEntry::Policy(_))
        | RegistryChange::Create {
            list: RegistryList::Policies,
            ..
        } => "registry-policies".to_owned(),
        _ => "registry-branches".to_owned(),
    }
}

/// `POST /equipe/admin/cadastros`.
pub(crate) async fn change_registry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RegistryForm>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) || !session.identity.can(Permission::Cataloguing) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(change) = change_of(form) else {
        return (StatusCode::BAD_REQUEST, "unknown change").into_response();
    };
    let target = format!("{PATH}?saved=1#{}", anchor(&change));
    let typed = TypedContact::of(&change);
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::Registry(change))).await;
    match outcome {
        Ok(Ok(CatalogOutput::RegistryChanged(_))) => {
            // Records keep ids, but OPAC pages show the names (item 23f).
            state.inner.records.clear();
            Redirect::to(&target).into_response()
        }
        Ok(Ok(_)) => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        Ok(Err(EditFailed::Refused(CatalogRefusal::Registry(refusal)))) => {
            page(
                &state,
                &session,
                false,
                Some((refusal.message_key(), typed)),
                status_of(refusal),
            )
            .await
        }
        Ok(Err(EditFailed::Refused(refusal))) => {
            (StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()).into_response()
        }
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// A branch's contact as it was sent, shown again when it is refused, with the mark it was
/// read with.
struct TypedContact {
    branch: BranchId,
    contact: BranchContact,
    read: Option<ReadMark>,
}

impl TypedContact {
    fn of(change: &RegistryChange) -> Option<Self> {
        match change {
            RegistryChange::Contact {
                branch,
                contact,
                read,
            } => Some(Self {
                branch: *branch,
                contact: contact.clone(),
                read: read.clone(),
            }),
            _ => None,
        }
    }
}

const fn status_of(refusal: RegistryRefusal) -> StatusCode {
    match refusal {
        RegistryRefusal::BadName
        | RegistryRefusal::BadPrefix
        | RegistryRefusal::BadNetwork
        | RegistryRefusal::BadRequestsMail => StatusCode::UNPROCESSABLE_ENTITY,
        RegistryRefusal::NameTaken
        | RegistryRefusal::InUse
        | RegistryRefusal::PrefixTaken
        | RegistryRefusal::Stale => StatusCode::CONFLICT,
        RegistryRefusal::Unknown => StatusCode::NOT_FOUND,
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    saved: bool,
    refused: Option<(&'static str, Option<TypedContact>)>,
    status: StatusCode,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let (refused, typed) = match refused {
        Some((key, typed)) => (Some(key), typed),
        None => (None, None),
    };
    let mut response = render(&StaffRegistries {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        branches: branches(state, &codes, typed.as_ref()),
        policies: rows(&codes.policies, |id| id.0),
        saved,
        asks_elsewhere: state.modules.requests().is_some(),
        refused,
    });
    *response.status_mut() = status;
    response
}

fn rows<Id: Copy>(named: &[Named<Id>], key: fn(Id) -> i64) -> Vec<RegistryRow> {
    named
        .iter()
        .map(|row| RegistryRow {
            id: key(row.id),
            name: row.name.clone(),
        })
        .collect()
}

fn of_branch<Id: Copy>(
    places: &[Place<Id>],
    branch: BranchId,
    key: fn(Id) -> i64,
) -> Vec<RegistryRow> {
    places
        .iter()
        .filter(|place| place.branch == branch)
        .map(|place| RegistryRow {
            id: key(place.id),
            name: place.name.clone(),
        })
        .collect()
}

fn branches(state: &AppState, codes: &CodeLists, typed: Option<&TypedContact>) -> Vec<BranchPart> {
    codes
        .branches
        .iter()
        .map(|branch| {
            let contact = codes
                .contacts
                .iter()
                .find(|(id, _)| *id == branch.id)
                .map(|(_, contact)| contact.clone())
                .unwrap_or_default();
            let read = ReadMark::of(&contact);
            let (contact, read) = match typed.filter(|typed| typed.branch == branch.id) {
                Some(typed) => (typed.contact.clone(), typed.read.clone().unwrap_or(read)),
                None => (contact, read),
            };
            BranchPart {
                row: RegistryRow {
                    id: branch.id.0,
                    name: branch.name.clone(),
                },
                in_the_file: state.in_the_file(&branch.name, true),
                address: contact.address.unwrap_or_default(),
                phone: contact.phone.unwrap_or_default(),
                email: contact.email.unwrap_or_default(),
                url: contact.url.unwrap_or_default(),
                contact_read: read.as_str().to_owned(),
                barcode_prefix: codes
                    .barcode_prefixes
                    .iter()
                    .find(|(id, _)| *id == branch.id)
                    .map(|(_, prefix)| prefix.as_str().to_owned())
                    .unwrap_or_default(),
                network: codes
                    .work_networks
                    .get(&branch.id)
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                requests_email: codes
                    .requests_mails
                    .get(&branch.id)
                    .cloned()
                    .unwrap_or_default(),
                registration: codes.registration_branches.contains(&branch.id),
                new_item_place: codes
                    .new_item_places
                    .get(&branch.id)
                    .map_or(0, |place| place.0),
                in_the_opac: !codes.not_public.contains(&branch.id),
                hold_pickup: !codes.without_pickup.contains(&branch.id),
                sublocations: of_branch(&codes.locations, branch.id, |id| id.0),
                collections: of_branch(&codes.collections, branch.id, |id| id.0),
            }
        })
        .collect()
}
