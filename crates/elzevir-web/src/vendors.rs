// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the vendor registry (docs/specs/acquisitions/vendors.md, items 9 and
//! 10).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_duplicates::folded;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_search::SubscriptionQuery;
use elzevir_app::vendors::{
    StoredVendor, VendorChangeRefusal, VendorCommand, VendorId, VendorLine, VendorOutput, Vendors,
    VendorsError,
};
use elzevir_domain::acquisitions::purchasing::{Purchasing, PurchasingRefusal};
use elzevir_domain::acquisitions::vendor::{Contact, Vendor, VendorRefusal};
use elzevir_web_templates::{
    ContactCard, I18n, Notice, StaffVendor, StaffVendors, VendorForm, VendorRow,
    VendorSubscriptions,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::serials::subscriptions::sees_subscriptions;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where the list is.
const LIST: &str = "/equipe/aquisicao/fornecedores";

/// The highest contact number a form may post: twice the most contacts a vendor keeps, so
/// that cards added and removed on the page still fit (item 2).
const MAX_CARD_NUMBER: usize = 200;

/// The signed-in operator with the vendors permission and the store, or the answer that
/// ends the request (items 8 and 9).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn Vendors>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(vendors) = state.vendors.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Vendors) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, vendors))
}

/// Whether the operator may keep the vendors, for the drawer.
pub(crate) fn keeps_vendors(state: &AppState, session: &ActiveSession) -> bool {
    state.vendors.is_some() && session.identity.can(Permission::Vendors)
}

/// The page of vendor `id`.
pub(crate) fn page_of(id: VendorId) -> String {
    format!("{LIST}/{}", id.0)
}

/// Query string of the list (item 9).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    nome: String,
    #[serde(default)]
    inativos: Option<String>,
    #[serde(default)]
    apagado: Option<String>,
}

/// The lines shown: active ones unless `inactive`, whose name holds `filter` without
/// regard to case or accents.
fn shown<'a>(lines: &'a [VendorLine], filter: &str, inactive: bool) -> Vec<&'a VendorLine> {
    let wanted = folded(filter);
    lines
        .iter()
        .filter(|line| inactive || line.active)
        .filter(|line| wanted.is_empty() || folded(&line.name).contains(&wanted))
        .collect()
}

/// `GET /equipe/aquisicao/fornecedores` (item 9).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (_, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(Ok(lines)) = tokio::task::spawn_blocking(move || vendors.vendors()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let inactive = params.inativos.is_some();
    let filter = params.nome.chars().take(200).collect::<String>();
    let rows: Vec<VendorRow> = shown(&lines, &filter, inactive)
        .into_iter()
        .map(|line| VendorRow {
            href: page_of(line.id),
            name: line.name.clone(),
            active: line.active,
            contacts: t.get_numbers(
                "vendors-contact-count",
                &[("count", u64::from(line.contacts))],
            ),
        })
        .collect();
    let total = lines.iter().filter(|line| inactive || line.active).count();
    let count = t.get_numbers(
        "vendors-count",
        &[
            ("shown", u64::try_from(rows.len()).unwrap_or(u64::MAX)),
            ("total", u64::try_from(total).unwrap_or(u64::MAX)),
        ],
    );
    let notices = params
        .apagado
        .map(|name| vec![ok(t.get_with("vendors-deleted", "name", &name))])
        .unwrap_or_default();
    render(&StaffVendors {
        t,
        notices,
        rows,
        filter,
        inactive,
        none: lines.is_empty(),
        count,
    })
}

/// The form as posted: its plain fields and the contact cards by number.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    name: String,
    active: bool,
    notes: String,
    cards: BTreeMap<usize, ContactCard>,
}

impl Posted {
    /// Reads the pairs of the form; `None` for a form no page sends.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        let mut posted = Self::default();
        for (key, value) in pairs {
            match key.as_str() {
                "csrf" => posted.csrf = value,
                "row_version" => posted.row_version = Some(value.parse().ok()?),
                "name" => posted.name = value,
                "active" => posted.active = true,
                "notes" => posted.notes = value,
                _ => {
                    let Some((number, field)) = key
                        .strip_prefix("contact-")
                        .and_then(|rest| rest.split_once('-'))
                    else {
                        continue;
                    };
                    let number: usize = number.parse().ok()?;
                    if number == 0 || number > MAX_CARD_NUMBER {
                        return None;
                    }
                    let card = posted.cards.entry(number).or_default();
                    match field {
                        "name" => card.name = value,
                        "position" => card.position = value,
                        "phone" => card.phone = value,
                        "other_phone" => card.other_phone = value,
                        "email" => card.email = value,
                        "notes" => card.notes = value,
                        "serial_claims" => card.serial_claims = true,
                        "serials_primary" => card.serials_primary = true,
                        _ => {}
                    }
                }
            }
        }
        Some(posted)
    }

    /// The cards in their order, numbered again from 1.
    fn cards(&self) -> Vec<ContactCard> {
        self.cards
            .values()
            .enumerate()
            .map(|(index, card)| ContactCard {
                number: index + 1,
                error: None,
                ..card.clone()
            })
            .collect()
    }

    /// The vendor the form describes, with the acquisitions fields `purchasing`, which
    /// the form does not show yet; contact rows are counted as the cards are shown.
    fn vendor(&self, purchasing: Purchasing) -> Vendor {
        Vendor {
            name: self.name.clone(),
            active: self.active,
            notes: self.notes.clone(),
            contacts: self
                .cards
                .values()
                .map(|card| Contact {
                    name: card.name.clone(),
                    position: card.position.clone(),
                    phone: card.phone.clone(),
                    other_phone: card.other_phone.clone(),
                    email: card.email.clone(),
                    notes: card.notes.clone(),
                    serial_claims: card.serial_claims,
                    serials_primary: card.serials_primary,
                    ..Contact::default()
                })
                .collect(),
            purchasing,
        }
    }

    /// The form showing what was posted, ending with an empty card.
    fn form(&self, action: String) -> VendorForm {
        VendorForm {
            action,
            name: self.name.clone(),
            active: self.active,
            notes: self.notes.clone(),
            contacts: with_empty_card(self.cards()),
            row_version: self.row_version,
        }
    }
}

/// `cards` followed by one empty card, unless the last one is empty already, so the form
/// works without scripts (item 10).
fn with_empty_card(mut cards: Vec<ContactCard>) -> Vec<ContactCard> {
    let last_empty = cards.last().is_some_and(|card| {
        [
            &card.name,
            &card.position,
            &card.phone,
            &card.other_phone,
            &card.email,
            &card.notes,
        ]
        .iter()
        .all(|text| text.trim().is_empty())
            && !card.serial_claims
            && !card.serials_primary
    });
    if !last_empty {
        cards.push(ContactCard {
            number: cards.len() + 1,
            ..ContactCard::default()
        });
    }
    cards
}

/// The form of a stored vendor.
fn stored_form(stored: &StoredVendor) -> VendorForm {
    let cards = stored
        .vendor
        .contacts
        .iter()
        .enumerate()
        .map(|(index, contact)| ContactCard {
            number: index + 1,
            name: contact.name.clone(),
            position: contact.position.clone(),
            phone: contact.phone.clone(),
            other_phone: contact.other_phone.clone(),
            email: contact.email.clone(),
            notes: contact.notes.clone(),
            serial_claims: contact.serial_claims,
            serials_primary: contact.serials_primary,
            error: None,
        })
        .collect();
    VendorForm {
        action: page_of(stored.id),
        name: stored.vendor.name.clone(),
        active: stored.vendor.active,
        notes: stored.vendor.notes.clone(),
        contacts: with_empty_card(cards),
        row_version: Some(stored.row_version),
    }
}

/// The page around `form`.
fn vendor_page(
    t: &I18n,
    session: &ActiveSession,
    heading: String,
    notices: Vec<Notice>,
    form: VendorForm,
    subscriptions: Option<VendorSubscriptions>,
) -> Response {
    let refusal = notices.iter().any(|notice| notice.refused);
    let delete = form
        .row_version
        .is_some()
        .then(|| format!("{}/apagar", form.action));
    let mut response = render(&StaffVendor {
        t,
        csrf: &session.csrf,
        heading,
        notices,
        form,
        delete,
        subscriptions,
        blank: ContactCard::default(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Reads one vendor; the answer that ends the request when it is unknown or storage fails.
async fn read(vendors: Arc<dyn Vendors>, id: VendorId) -> Result<StoredVendor, Box<Response>> {
    match tokio::task::spawn_blocking(move || vendors.vendor(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// `GET /equipe/aquisicao/fornecedores/novo` (item 10).
pub(crate) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let form = VendorForm {
        action: format!("{LIST}/novo"),
        active: true,
        contacts: with_empty_card(Vec::new()),
        ..VendorForm::default()
    };
    vendor_page(t, &session, t.get("vendors-new"), Vec::new(), form, None)
}

/// Query string of a vendor's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    salvo: Option<String>,
}

/// `GET /equipe/aquisicao/fornecedores/{id}` (item 10).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(vendors, VendorId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let named = subscriptions_of(&state, &session, stored.id).await;
    let t = &state.inner.i18n;
    let notices = params
        .salvo
        .map(|_| vec![ok(t.get("vendors-saved"))])
        .unwrap_or_default();
    vendor_page(
        t,
        &session,
        stored.vendor.name.clone(),
        notices,
        stored_form(&stored),
        named,
    )
}

/// How many subscriptions name vendor `id`, with the list they are in, for staff who see
/// subscriptions (item 12); none when they do not, or the index cannot answer.
async fn subscriptions_of(
    state: &AppState,
    session: &ActiveSession,
    id: VendorId,
) -> Option<VendorSubscriptions> {
    if !sees_subscriptions(state, session) {
        return None;
    }
    let index = state.subscription_index.clone()?;
    let today = today(state);
    let counted = tokio::task::spawn_blocking(move || {
        let asked = SubscriptionQuery {
            words: "",
            branch: None,
            vendor: Some(id),
            state: None,
            today,
        };
        index.search(&asked, 0, 0).map(|found| found.total)
    });
    let count = counted.await.ok()?.ok()?;
    Some(VendorSubscriptions {
        text: state.inner.i18n.get_numbers(
            "vendor-subscriptions",
            &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
        ),
        url: (count > 0).then(|| {
            format!(
                "/equipe/periodicos/assinaturas?situacao=all&fornecedor={}",
                id.0
            )
        }),
    })
}

/// The refusal in words, and the card it names, if any.
fn refusal_text(t: &I18n, refusal: VendorChangeRefusal) -> (String, Option<usize>) {
    let reason = t.get(refusal.message_key());
    match refusal {
        VendorChangeRefusal::Invalid(VendorRefusal::Contact { row, .. }) => (
            t.get_texts(
                "vendor-error-in-contact",
                &[("number", &row.to_string()), ("reason", &reason)],
            ),
            Some(row),
        ),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::OtherName {
            row,
            ..
        })) => (
            t.get_texts(
                "vendor-error-in-other-name",
                &[("number", &row.to_string()), ("reason", &reason)],
            ),
            None,
        ),
        VendorChangeRefusal::UnknownCurrency(code)
        | VendorChangeRefusal::ArchivedCurrency(code) => (
            t.get_texts(refusal.message_key(), &[("code", code.as_str())]),
            None,
        ),
        VendorChangeRefusal::InUse { subscriptions } => (
            t.get_numbers(
                "vendor-error-in-use",
                &[("count", u64::try_from(subscriptions).unwrap_or(u64::MAX))],
            ),
            None,
        ),
        _ => (reason, None),
    }
}

/// Sends `command`; on a refusal, shows the form again with what was posted.
async fn submit(
    state: &AppState,
    session: &ActiveSession,
    vendors: Arc<dyn Vendors>,
    posted: &Posted,
    command: VendorCommand,
    action: String,
    heading: String,
) -> Response {
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || vendors.change(actor, command)).await;
    let t = &state.inner.i18n;
    match done {
        Ok(Ok(VendorOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Err(VendorsError::Refused(refusal))) => {
            let (text, row) = refusal_text(t, refusal);
            let mut form = posted.form(action);
            if let Some(card) = row.and_then(|row| form.contacts.get_mut(row - 1)) {
                card.error = Some(t.get(refusal.message_key()));
            }
            vendor_page(t, session, heading, vec![refused(text)], form, None)
        }
        // A save never answers "deleted"; any other answer means storage failed.
        Ok(
            Ok(
                VendorOutput::Deleted(_)
                | VendorOutput::Switched { .. }
                | VendorOutput::PaymentMethodChanged,
            )
            | Err(_),
        )
        | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `POST /equipe/aquisicao/fornecedores/novo` (item 10).
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(posted) = Posted::read(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = VendorCommand::Add(posted.vendor(Purchasing::new_vendor()));
    let heading = state.inner.i18n.get("vendors-new");
    submit(
        &state,
        &session,
        vendors,
        &posted,
        command,
        format!("{LIST}/novo"),
        heading,
    )
    .await
}

/// `POST /equipe/aquisicao/fornecedores/{id}` (items 5 and 10).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(posted) = Posted::read(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = VendorId(id);
    let stored = match read(Arc::clone(&vendors), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let command = VendorCommand::Edit {
        id,
        row_version,
        vendor: posted.vendor(stored.vendor.purchasing.clone()),
    };
    submit(
        &state,
        &session,
        vendors,
        &posted,
        command,
        page_of(id),
        stored.vendor.name,
    )
    .await
}

/// The delete form (item 10).
#[derive(Deserialize)]
pub(crate) struct DeleteForm {
    csrf: String,
    row_version: i64,
}

/// `POST /equipe/aquisicao/fornecedores/{id}/apagar` (items 7 and 10).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = VendorId(id);
    let stored = match read(Arc::clone(&vendors), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&vendors);
    let command = VendorCommand::Delete {
        id,
        row_version: form.row_version,
    };
    let done = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let t = &state.inner.i18n;
    match done {
        Ok(Ok(VendorOutput::Deleted(_))) => {
            let query = serde_urlencoded::to_string([("apagado", stored.vendor.name.as_str())])
                .unwrap_or_default();
            Redirect::to(&format!("{LIST}?{query}")).into_response()
        }
        Ok(Err(VendorsError::Refused(refusal))) => {
            let (text, _) = refusal_text(t, refusal);
            vendor_page(
                t,
                &session,
                stored.vendor.name.clone(),
                vec![refused(text)],
                stored_form(&stored),
                // The refusal already says how many subscriptions name it.
                None,
            )
        }
        // A delete never answers "saved"; any other answer means storage failed.
        Ok(
            Ok(
                VendorOutput::Saved { .. }
                | VendorOutput::Switched { .. }
                | VendorOutput::PaymentMethodChanged,
            )
            | Err(_),
        )
        | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn cards_are_read_by_number_and_numbered_again() {
        let posted = Posted::read(pairs(&[
            ("csrf", "x"),
            ("name", "Agência"),
            ("active", "1"),
            ("contact-7-name", "Bia"),
            ("contact-2-name", "Ana"),
            ("contact-2-email", "ana@example.org"),
            ("contact-2-serial_claims", "1"),
            ("contact-9-name", ""),
        ]))
        .unwrap();
        let cards = posted.cards();
        let names: Vec<_> = cards
            .iter()
            .map(|card| (card.number, card.name.as_str()))
            .collect();
        assert_eq!(names, [(1, "Ana"), (2, "Bia"), (3, "")]);
        assert!(cards[0].serial_claims);
        let vendor = posted.vendor(Purchasing::new_vendor());
        assert!(vendor.active);
        assert_eq!(vendor.contacts.len(), 3);
        // The last card is empty, so the form adds no other.
        assert_eq!(posted.form(String::new()).contacts.len(), 3);
    }

    #[test]
    fn the_new_refusals_name_the_row_and_the_currency() {
        let t = I18n::english().unwrap();
        let (text, row) = refusal_text(
            &t,
            VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::OtherName {
                row: 2,
                problem: elzevir_domain::acquisitions::purchasing::OtherNameProblem::Twice,
            })),
        );
        assert!(text.starts_with("Other name 2: "), "{text}");
        assert_eq!(row, None);
        let code = elzevir_domain::acquisitions::currency::CurrencyCode::parse("USD").unwrap();
        let (text, _) = refusal_text(&t, VendorChangeRefusal::ArchivedCurrency(code));
        assert!(text.contains("USD"), "{text}");
    }

    #[test]
    fn forms_no_page_sends_are_refused() {
        assert!(Posted::read(pairs(&[("contact-0-name", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("contact-201-name", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("contact-x-name", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("row_version", "um")])).is_none());
        assert!(Posted::read(pairs(&[("contact-200-name", "Ana"), ("outro", "?")])).is_some());
    }

    #[test]
    fn the_filter_ignores_case_and_accents_and_hides_inactive_vendors() {
        let line = |id: i64, name: &str, active: bool| VendorLine {
            id: VendorId(id),
            name: name.to_owned(),
            active,
            contacts: 0,
        };
        let lines = [
            line(1, "Agência Periódicos Sul", true),
            line(2, "Editora Norte", true),
            line(3, "Agencia Antiga", false),
        ];
        let ids = |shown: Vec<&VendorLine>| shown.iter().map(|line| line.id.0).collect::<Vec<_>>();
        assert_eq!(ids(shown(&lines, "agencia", false)), [1]);
        assert_eq!(ids(shown(&lines, "AGÊNCIA", true)), [1, 3]);
        assert_eq!(ids(shown(&lines, "", false)), [1, 2]);
    }
}
