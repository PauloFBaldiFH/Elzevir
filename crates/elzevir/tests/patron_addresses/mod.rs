// SPDX-License-Identifier: GPL-3.0-or-later
//! Refused sign-ins from one network address, through the router, which is told where each
//! request comes from (docs/specs/opac/patron-account.md, item 7a).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_search::TantivyIndex;
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use tokio::runtime::Runtime;
use tower::ServiceExt;

use super::{library, open};

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// The site on the library's data, with 40 more cards whose passwords match nothing: a stored
/// text that is no hash is refused at once, and the test does not wait for Argon2.
fn site(data: &std::path::Path) -> Router {
    library(data);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE numbers(n) AS
                 (SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < 40)
             INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires,
                                  password_hash)
                 SELECT 'F' || n, 'Fictional', branch_id, category_id, enrolled, expires, 'no hash'
                 FROM patrons, numbers WHERE cardnumber = '000123';",
        )
        .unwrap();
    let store = Arc::new(open(data));
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let state = AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index: Arc::new(index),
        },
        StaffPorts {
            listing: Arc::clone(&store) as _,
            records: Arc::clone(&store) as _,
            editor: Arc::clone(&store) as _,
            suggestions: Arc::clone(&store) as _,
            items: Arc::clone(&store) as _,
            statements: Arc::clone(&store) as _,
            history: Arc::clone(&store) as _,
            authorities: Arc::clone(&store) as _,
            work_lists: Arc::clone(&store) as _,
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    );
    router(state.with_patron_accounts(store as _))
}

/// The status of a sign-in through the API with `card`, from `address`.
fn try_card((site, runtime): &(Router, Runtime), address: [u8; 4], card: &str) -> StatusCode {
    let mut request = Request::post("/api/v1/patron/tokens")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            "{{\"card\":\"{card}\",\"password\":\"12345678\"}}"
        )))
        .unwrap();
    let peer = SocketAddr::from((address, 40_000));
    request.extensions_mut().insert(ConnectInfo(peer));
    let answer = runtime.block_on(site.clone().oneshot(request));
    answer.unwrap().status()
}

#[test]
fn refusals_on_many_cards_make_the_address_wait_and_no_other() {
    let data = tempfile::tempdir().unwrap();
    // The store is written and closed outside the runtime, as it waits for its writer.
    let site = (site(data.path()), Runtime::new().unwrap());
    let (here, there) = ([192, 0, 2, 7], [192, 0, 2, 8]);
    // Four on each card, so that no card is locked.
    for n in 0..100 {
        let status = try_card(&site, here, &format!("F{}", n / 4 + 1));
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{n}");
    }
    let waits = StatusCode::TOO_MANY_REQUESTS;
    assert_eq!(try_card(&site, here, "F40"), waits);
    assert_eq!(try_card(&site, there, "F40"), StatusCode::UNAUTHORIZED);
    // Visits that a program of this computer passes on are of everybody, and only each card
    // is counted.
    let passed_on = [127, 0, 0, 1];
    for n in 0..104 {
        let status = try_card(&site, passed_on, &format!("F{}", n % 13 + 26));
        let expected = if n < 5 * 13 {
            StatusCode::UNAUTHORIZED
        } else {
            waits
        };
        assert_eq!(status, expected, "{n}");
    }
    assert_eq!(try_card(&site, passed_on, "F39"), StatusCode::UNAUTHORIZED);
}
