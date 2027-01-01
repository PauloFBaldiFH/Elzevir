// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff API, for the other systems of the institution, and the page of their accounts
//! (docs/specs/operations/staff-api.md).

use std::sync::Arc;
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Json, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Router};
use elzevir_app::sign_in_guard::SignInGuard;
use elzevir_app::staff::Permission;
use elzevir_app::staff_api_reads::StaffApiReads;
use elzevir_app::staff_profiles::Reach;
use elzevir_app::system_accounts::{Caller, SystemAccounts};
use elzevir_app::system_requests::SystemRequests;
use serde::Serialize;

use crate::AppState;
use crate::api::error;

mod fields;
mod form;
mod gate;
mod holds;
mod items;
mod limits;
mod pages;
mod patrons;
mod refusals;
mod tokens;
mod writes;

pub(crate) use gate::gate;
pub(crate) use pages::{LIST, ending_keys, offered, page_of};

use gate::Needs;

/// How the addresses of the staff API start.
const PREFIX: &str = "/api/v1/staff/";
/// Path of the contract.
const CONTRACT: &str = "/api/v1/staff/openapi.json";
/// Path of the tokens.
const TOKENS: &str = "/api/v1/staff/tokens";
/// Path of the account itself.
const ACCOUNT: &str = "/api/v1/staff/account";

/// Path of the search of an Item.
const ITEM_LOOKUP: &str = "/api/v1/staff/items/lookup";
/// Path of an Item.
const ITEM: &str = "/api/v1/staff/items/{id}";
/// Path of the Items of a record.
const ITEMS: &str = "/api/v1/staff/instances/{id}/items";
/// Path of the list of patrons.
const PATRONS: &str = "/api/v1/staff/patrons";
/// Path of the search of a patron.
const PATRON_LOOKUP: &str = "/api/v1/staff/patrons/lookup";
/// Path of a patron.
const PATRON: &str = "/api/v1/staff/patrons/{id}";
/// Path of the holds.
const HOLDS: &str = "/api/v1/staff/holds";
/// Path of a hold.
const HOLD: &str = "/api/v1/staff/holds/{id}";
/// Path of the suspension of a hold.
const SUSPENSION: &str = "/api/v1/staff/holds/{id}/suspension";
/// Path of the pickup branch of a hold.
const PICKUP: &str = "/api/v1/staff/holds/{id}/pickup";
/// Path of the place of a hold in the queue.
const POSITION: &str = "/api/v1/staff/holds/{id}/position";
/// Path of the enrolment of a patron.
const ENROLMENT: &str = "/api/v1/staff/patrons/{id}/enrolment";

/// The contract, written by hand and compared with [`OPERATIONS`] by the tests.
const OPENAPI: &str = include_str!("openapi.json");

/// Largest body of a request, in bytes.
const MAX_BODY: usize = 64 * 1024;

/// One thing the staff API does.
struct Operation {
    path: &'static str,
    method: &'static str,
    needs: Needs,
}

/// Every operation, with what it needs. The gate answers nothing that is not here.
const OPERATIONS: [Operation; 19] = [
    Operation {
        path: CONTRACT,
        method: "GET",
        needs: Needs::Nothing,
    },
    Operation {
        path: TOKENS,
        method: "POST",
        needs: Needs::Key,
    },
    Operation {
        path: ACCOUNT,
        method: "GET",
        needs: Needs::Account,
    },
    Operation {
        path: ITEM_LOOKUP,
        method: "POST",
        needs: Needs::Account,
    },
    Operation {
        path: ITEM,
        method: "GET",
        needs: Needs::Account,
    },
    Operation {
        path: ITEMS,
        method: "GET",
        needs: Needs::Account,
    },
    Operation {
        path: PATRONS,
        method: "GET",
        needs: Needs::Permission(Permission::SeePatrons),
    },
    Operation {
        path: PATRON_LOOKUP,
        method: "POST",
        needs: Needs::Permission(Permission::SeePatrons),
    },
    Operation {
        path: PATRON,
        method: "GET",
        needs: Needs::Permission(Permission::SeePatrons),
    },
    Operation {
        path: PATRONS,
        method: "POST",
        needs: Needs::Permission(Permission::EditPatrons),
    },
    Operation {
        path: PATRON,
        method: "PATCH",
        needs: Needs::Permission(Permission::EditPatrons),
    },
    Operation {
        path: ENROLMENT,
        method: "POST",
        needs: Needs::Permission(Permission::EditPatrons),
    },
    Operation {
        path: HOLDS,
        method: "GET",
        needs: Needs::Permission(Permission::Holds),
    },
    Operation {
        path: HOLDS,
        method: "POST",
        needs: Needs::Permission(Permission::Holds),
    },
    Operation {
        path: HOLD,
        method: "DELETE",
        needs: Needs::Permission(Permission::Holds),
    },
    Operation {
        path: SUSPENSION,
        method: "PUT",
        needs: Needs::Permission(Permission::Holds),
    },
    Operation {
        path: SUSPENSION,
        method: "DELETE",
        needs: Needs::Permission(Permission::Holds),
    },
    Operation {
        path: PICKUP,
        method: "PUT",
        needs: Needs::Permission(Permission::Holds),
    },
    Operation {
        path: POSITION,
        method: "PUT",
        needs: Needs::Permission(Permission::ReorderHolds),
    },
];

/// The accounts of other systems, and what is known of them in memory.
#[derive(Clone)]
pub(crate) struct StaffApi {
    accounts: Arc<dyn SystemAccounts>,
    reads: Arc<dyn StaffApiReads>,
    requests: Arc<dyn SystemRequests>,
    tokens: Arc<tokens::Tokens>,
    limits: Arc<limits::Limits>,
    /// The refused keys, apart from the refused passwords (item 8).
    refusals: Arc<SignInGuard>,
}

impl StaffApi {
    /// The staff API over `accounts`, which reads by `reads` and writes by
    /// `requests`.
    pub(crate) fn new(
        accounts: Arc<dyn SystemAccounts>,
        reads: Arc<dyn StaffApiReads>,
        requests: Arc<dyn SystemRequests>,
    ) -> Self {
        Self {
            accounts,
            reads,
            requests,
            tokens: Arc::default(),
            limits: Arc::default(),
            refusals: Arc::default(),
        }
    }
}

/// The addresses of the module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/staff/openapi.json", get(contract))
        .route("/api/v1/staff/tokens", post(tokens::issue))
        .route("/api/v1/staff/account", get(account))
        .route("/api/v1/staff/items/lookup", post(items::lookup))
        .route("/api/v1/staff/items/{id}", get(items::item))
        .route(
            "/api/v1/staff/instances/{id}/items",
            get(items::of_instance),
        )
        .route(
            "/api/v1/staff/patrons",
            get(patrons::list).post(writes::register),
        )
        .route("/api/v1/staff/patrons/lookup", post(patrons::lookup))
        .route(
            "/api/v1/staff/patrons/{id}",
            get(patrons::patron).patch(writes::change),
        )
        .route("/api/v1/staff/patrons/{id}/enrolment", post(writes::enrol))
        .route("/api/v1/staff/holds", get(holds::list).post(holds::place))
        .route("/api/v1/staff/holds/{id}", delete(holds::cancel))
        .route(
            "/api/v1/staff/holds/{id}/suspension",
            put(holds::suspend).delete(holds::resume),
        )
        .route("/api/v1/staff/holds/{id}/pickup", put(holds::move_pickup))
        .route(
            "/api/v1/staff/holds/{id}/position",
            put(holds::move_in_queue),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .merge(pages::routes())
}

fn unavailable() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}

/// `429`, and in how many seconds to try again (items 8 and 16).
fn retry_after(left: Duration) -> Response {
    let mut response = error(StatusCode::TOO_MANY_REQUESTS, "busy");
    let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    response
}

/// `GET /api/v1/staff/openapi.json`.
async fn contract() -> Response {
    let mut response = OPENAPI.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

/// `GET /api/v1/staff/account`: what the account is and may do, to try a key with.
async fn account(Extension(caller): Extension<Caller>) -> Response {
    #[derive(Serialize)]
    struct Body {
        name: String,
        permissions: Vec<&'static str>,
        /// The branches of its reach; `null` when it is every one.
        branches: Option<Vec<i64>>,
    }
    Json(Body {
        name: caller.login,
        permissions: caller.permissions.iter().map(|one| one.as_str()).collect(),
        branches: match caller.reach {
            Reach::Everywhere => None,
            Reach::Only(branches) => Some(branches.iter().map(|branch| branch.0).collect()),
        },
    })
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contract_describes_every_operation_and_no_other() {
        let document: serde_json::Value = serde_json::from_str(OPENAPI).unwrap();
        let mut described: Vec<(String, String)> = document["paths"]
            .as_object()
            .unwrap()
            .iter()
            .flat_map(|(path, methods)| {
                methods
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(|method| (path.clone(), method.to_uppercase()))
            })
            .collect();
        let mut answered: Vec<(String, String)> = OPERATIONS
            .iter()
            .map(|one| (one.path.to_owned(), one.method.to_owned()))
            .collect();
        described.sort();
        answered.sort();
        assert_eq!(described, answered);
    }

    /// The contract says what each operation needs, so whoever writes the other system knows
    /// which permission to ask the library for.
    #[test]
    fn the_contract_says_what_each_operation_needs() {
        let document: serde_json::Value = serde_json::from_str(OPENAPI).unwrap();
        for operation in &OPERATIONS {
            let described = &document["paths"][operation.path][operation.method.to_lowercase()];
            let scheme = described["security"][0]
                .as_object()
                .and_then(|one| one.keys().next().cloned());
            let expected = match operation.needs {
                Needs::Nothing => None,
                Needs::Key => Some("key"),
                Needs::Account | Needs::Permission(_) => Some("token"),
            };
            assert_eq!(scheme.as_deref(), expected, "{}", operation.path);
            let permission = match operation.needs {
                Needs::Permission(permission) => Some(permission.as_str()),
                _ => None,
            };
            assert_eq!(
                described["x-elzevir-permission"].as_str(),
                permission,
                "{}",
                operation.path
            );
        }
    }
}
