// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons for another system to read (docs/specs/operations/staff-api.md, items 12 and
//! 17 to 20). Opening one counts as opening the record on the screen, by the same command, and
//! is written before the answer leaves.
//!
//! Koha: `Koha::REST::V1::Patrons::list` and `get`.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::patrons::{Patron, PatronCommand, PatronDeskError, PatronRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::staff_api_reads::{MOST_PER_PAGE, PatronLine, PatronNamed, PatronsAsked};
use elzevir_app::system_accounts::Caller;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Cpf, PatronCategoryId, PatronId};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::gate::OpenedPatrons;
use super::unavailable;
use crate::AppState;
use crate::api::error;
use crate::staff_reading_history::Sight;

/// How the staff reach a person; none of it while the library hides it from them.
#[derive(Serialize)]
struct Contacts {
    email: Option<String>,
    second_email: Option<String>,
    phone: Option<String>,
    mobile_number: Option<String>,
    address: Option<String>,
}

/// An additional field of the library.
#[derive(Serialize)]
struct FieldJson {
    name: String,
    /// `null` when the field is of sensitive data, and `covered` is true (item 20).
    value: Option<String>,
    covered: bool,
}

/// A record (item 19), without what item 20 keeps out: the password, the ID number whole, the
/// note of the staff and the reading history.
#[derive(Serialize)]
struct PatronJson {
    patron: i64,
    card: String,
    external_id: Option<String>,
    /// Masked, as on the screen.
    id_number: Option<String>,
    surname: String,
    first_name: Option<String>,
    preferred_name: Option<String>,
    branch_id: i64,
    branch: String,
    category_id: i64,
    category: String,
    expires: Option<String>,
    /// `null` while the library hides them, and `contacts_hidden` is true.
    contacts: Option<Contacts>,
    contacts_hidden: bool,
    fields: Vec<FieldJson>,
    /// Whether something keeps the patron from borrowing until it is settled.
    restricted: bool,
    /// What is owed in all, in cents.
    owed: i64,
}

impl PatronJson {
    fn new(patron: Patron, (restricted, owed): (bool, i64), hides_contacts: bool) -> Self {
        let fields = patron.fields;
        let contacts = (!hides_contacts).then_some(Contacts {
            email: fields.email,
            second_email: fields.second_email,
            phone: fields.phone,
            mobile_number: (fields.mobile_number).map(|number| number.as_str().to_owned()),
            address: fields.address,
        });
        Self {
            patron: patron.id.0,
            card: fields.cardnumber,
            external_id: fields.external_id,
            id_number: fields.cpf.map(|cpf| cpf.masked()),
            surname: fields.surname,
            first_name: fields.first_name,
            preferred_name: fields.preferred_name,
            branch_id: fields.branch.0,
            branch: patron.branch_name,
            category_id: fields.category.0,
            category: patron.category_name,
            expires: fields.expires.map(|day| day.to_string()),
            contacts,
            contacts_hidden: hides_contacts,
            fields: (patron.extra_lines.into_iter())
                .map(|line| FieldJson {
                    name: line.name,
                    value: (!line.covered).then_some(line.value),
                    covered: line.covered,
                })
                .collect(),
            restricted,
            owed,
        }
    }
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found")
}

fn bad_request() -> Response {
    error(StatusCode::BAD_REQUEST, "bad_request")
}

/// The record of `patron`, opened by `actor`. A patron out of sight is answered as one that
/// does not exist (item 12).
async fn record(state: &AppState, actor: StaffId, patron: PatronId) -> Response {
    let (Some(desk), Some(loans)) = (state.patrons.clone(), state.loans.clone()) else {
        return unavailable();
    };
    let Ok(sight) = Sight::read(state).await else {
        return unavailable();
    };
    let today = crate::patrons::today(state);
    let read = tokio::task::spawn_blocking(move || {
        match desk.apply(actor, PatronCommand::View(patron)) {
            Ok(_) => {}
            Err(PatronDeskError::Refused(
                PatronRefusal::UnknownPatron | PatronRefusal::OtherBranch(_),
            )) => return Ok(None),
            Err(_) => return Err(()),
        }
        let Some(found) = desk.patron(patron).map_err(drop)? else {
            return Ok(None);
        };
        let restricted = !loans.restrictions(patron, today).map_err(drop)?.is_empty();
        let owed = loans.owed(patron).map_err(drop)?.0;
        let version = found.row_version;
        let shown = PatronJson::new(found, (restricted, owed), sight.hides_contacts());
        Ok(Some((version, shown)))
    })
    .await;
    let (version, shown) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return not_found(),
        Ok(Err(())) | Err(_) => return unavailable(),
    };
    let mut response = Json(shown).into_response();
    // What a change sends back (item 14).
    if let Ok(tag) = HeaderValue::from_str(&format!("\"{version}\"")) {
        response.headers_mut().insert(header::ETAG, tag);
    }
    opened(response, vec![patron])
}

/// `response`, with the patrons it opened for the record of the call.
fn opened(mut response: Response, patrons: Vec<PatronId>) -> Response {
    response.extensions_mut().insert(OpenedPatrons(patrons));
    response
}

/// `GET /api/v1/staff/patrons/{id}`.
pub(super) async fn patron(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Response {
    let Ok(id) = id.parse().map(PatronId) else {
        return not_found();
    };
    record(&state, caller.staff, id).await
}

/// The body of `POST /api/v1/staff/patrons/lookup`: one of the three.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Asked {
    card: Option<String>,
    external_id: Option<String>,
    id_number: Option<String>,
}

impl Asked {
    /// Which one was sent; `None` unless it is one alone and can be read.
    fn named(self) -> Option<PatronNamed> {
        let whole = |text: String| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        match (self.card, self.external_id, self.id_number) {
            (Some(card), None, None) => whole(card).map(PatronNamed::Card),
            (None, Some(number), None) => whole(number).map(PatronNamed::ExternalId),
            (None, None, Some(number)) => Cpf::parse(&number).ok().map(PatronNamed::IdNumber),
            _ => None,
        }
    }
}

/// `POST /api/v1/staff/patrons/lookup`: what finds a person goes in the body, because
/// addresses stay in logs (item 18).
pub(super) async fn lookup(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    asked: Result<Json<Asked>, JsonRejection>,
) -> Response {
    let named = asked.ok().and_then(|Json(asked)| asked.named());
    let Some(named) = named else {
        return bad_request();
    };
    let Some(api) = state.modules.staff_api().cloned() else {
        return not_found();
    };
    let actor = caller.staff;
    match tokio::task::spawn_blocking(move || api.reads.patron_named(actor, &named)).await {
        Ok(Ok(Some(patron))) => record(&state, actor, patron).await,
        Ok(Ok(None)) => not_found(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// Which page of `GET /api/v1/staff/patrons`.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ListAsked {
    branch_id: Option<i64>,
    category_id: Option<i64>,
    ends_from: Option<Date>,
    ends_until: Option<Date>,
    page: Option<usize>,
    per_page: Option<usize>,
}

/// A patron in the list: numbers and dates, and not who they are.
#[derive(Serialize)]
struct LineJson {
    patron: i64,
    card: String,
    external_id: Option<String>,
    branch_id: i64,
    branch: String,
    category_id: i64,
    category: String,
    expires: String,
}

impl From<PatronLine> for LineJson {
    fn from(line: PatronLine) -> Self {
        Self {
            patron: line.id.0,
            card: line.cardnumber,
            external_id: line.external_id,
            branch_id: line.branch.0,
            branch: line.branch_name,
            category_id: line.category.0,
            category: line.category_name,
            expires: line.expires.to_string(),
        }
    }
}

#[derive(Serialize)]
struct ListJson {
    total: u64,
    page: usize,
    has_next: bool,
    patrons: Vec<LineJson>,
}

/// `GET /api/v1/staff/patrons`.
pub(super) async fn list(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    asked: Result<Query<ListAsked>, QueryRejection>,
) -> Response {
    let Ok(Query(asked)) = asked else {
        return bad_request();
    };
    let (page, limit) = (
        asked.page.unwrap_or(1),
        asked.per_page.unwrap_or(MOST_PER_PAGE),
    );
    if page == 0 || limit == 0 || limit > MOST_PER_PAGE {
        return bad_request();
    }
    let (Some(api), Some(desk)) = (state.modules.staff_api().cloned(), state.patrons.clone())
    else {
        return not_found();
    };
    let filter = PatronsAsked {
        branch: asked.branch_id.map(BranchId),
        category: asked.category_id.map(PatronCategoryId),
        ends_from: asked.ends_from,
        ends_until: asked.ends_until,
    };
    let actor = caller.staff;
    let offset = (page - 1).saturating_mul(limit);
    let read = tokio::task::spawn_blocking(move || {
        let found = api
            .reads
            .patrons(actor, &filter, (offset, limit))
            .map_err(drop)?;
        let patrons: Vec<PatronId> = found.lines.iter().map(|line| line.id).collect();
        if !patrons.is_empty() {
            let viewed = PatronCommand::ViewListed {
                patrons: patrons.clone(),
            };
            desk.apply(actor, viewed).map_err(drop)?;
        }
        Ok::<_, ()>((found, patrons))
    });
    let Ok(Ok((found, patrons))) = read.await else {
        return unavailable();
    };
    let seen = u64::try_from(offset.saturating_add(patrons.len())).unwrap_or(u64::MAX);
    let body = ListJson {
        total: found.total,
        page,
        has_next: found.total > seen,
        patrons: found.lines.into_iter().map(LineJson::from).collect(),
    };
    opened(Json(body).into_response(), patrons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookup_is_by_one_number_that_can_be_read() {
        let named = |body: &str| {
            serde_json::from_str::<Asked>(body)
                .ok()
                .and_then(Asked::named)
        };
        assert_eq!(
            named(r#"{"card": " 0042 "}"#),
            Some(PatronNamed::Card("0042".to_owned()))
        );
        assert_eq!(
            named(r#"{"external_id": "2026001"}"#),
            Some(PatronNamed::ExternalId("2026001".to_owned()))
        );
        assert!(matches!(
            named(r#"{"id_number": "529.982.247-25"}"#),
            Some(PatronNamed::IdNumber(_))
        ));
        for wrong in [
            "{}",
            r#"{"card": " "}"#,
            r#"{"card": "1", "external_id": "2"}"#,
            r#"{"id_number": "123"}"#,
            r#"{"name": "Silva"}"#,
        ] {
            assert_eq!(named(wrong), None, "{wrong}");
        }
    }
}
