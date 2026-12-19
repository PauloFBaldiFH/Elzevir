// SPDX-License-Identifier: GPL-3.0-or-later
//! OPAC and staff listing latency over a large catalog (task 1.9 criteria: p95 under 50 ms
//! for a search and under 30 ms for a record; task 2.3: p95 under 50 ms for a page of the
//! staff listing, browsing or searching; task 2.10: the same with the facets strip and a
//! filter; task 9.10: the advanced search, its live count and the staff's extras of part c;
//! all over one million
//! records). Run with
//! `cargo bench -p elzevir --bench opac`; `ELZEVIR_BENCH_RECORDS` sets the catalog size
//! (default 1 000 000) and `ELZEVIR_BENCH_TERMS=distinct` gives it distinct names, subjects
//! and series ([`catalog::Terms`]). `ELZEVIR_BENCH_DIR` keeps the catalog in that directory and, when
//! one is already there, measures it again without importing. Prints numbers; it asserts
//! nothing, because speed depends on the machine.
//!
//! The catalog is the staff export repeated, without barcodes so the copies do not
//! collide and with numbered uniform titles so that they do not share Hubs
//! ([`numbered_copies`]): a word query matches thousands of records, which is the hard
//! case for ranking and counting. Requests go through the whole router, rendering included.
#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    reason = "benchmark binary: fails loudly and prints its measurements"
)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::listing::sort_key;
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_marc::{Limits, MarcReader, Record};
use elzevir_store::ElzevirStore;
use elzevir_web_templates::url_encode;
use http_body_util::BodyExt;
use tower::ServiceExt;

mod catalog;

use catalog::STAFF_EXPORT;

const QUERIES: &str = include_str!("../tests/data/koha-opac-search.tsv");
const REQUESTS: usize = 2000;

fn main() {
    // `cargo bench` passes `--bench`; test runners that list every target get nothing.
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    let records = catalog::records_asked();
    // A kept directory saves the half hour a million records take to import and index.
    let temporary = tempfile::tempdir().unwrap();
    let kept = catalog::kept_directory();
    let directory = kept.as_deref().unwrap_or(temporary.path());
    let (store, index, _reused) =
        catalog::open_or_build(directory, records, catalog::Terms::from_env());
    let store = Arc::new(store);
    let mut index = index;
    // As the server does: the database decides what the public sees (W1-1).
    index.follow_visibility(Arc::clone(&store) as _);
    let index = Arc::new(index);
    let app = catalog::app(&store, &index);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(measure(&app, records));
    create_account(&store);
    let session = runtime.block_on(sign_in(&app));
    runtime.block_on(measure_listing(&app, &session, records));
}

/// Creates the staff account the listing is measured with.
fn create_account(store: &ElzevirStore) {
    let password_hash = hash_password("bench-password").unwrap();
    // A kept catalog may already have the account, or may have been built by the stage
    // bench, which creates none: a refusal for an existing login is expected, and signing
    // in fails loudly if the account is missing for any other reason.
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "bench".to_owned(),
            password_hash,
            permissions: [Permission::StaffInterface].into(),
        }))
        .unwrap()
        .wait();
    drop(created);
}

/// Signs in; the session cookie.
async fn sign_in(app: &Router) -> String {
    let form = app
        .clone()
        .oneshot(Request::get("/equipe/login").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let login_cookie = cookie(&form, "elzevir_login_csrf");
    let html = String::from_utf8(
        form.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    let csrf = html
        .split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned();
    let signed = app
        .clone()
        .oneshot(
            Request::post("/equipe/login")
                .header(header::COOKIE, login_cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "login=bench&password=bench-password&csrf={csrf}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    cookie(&signed, "elzevir_session")
}

/// The `name=value` part of the response cookie called `name`.
fn cookie(response: &axum::http::Response<Body>, name: &str) -> String {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with(&format!("{name}=")))
        .and_then(|value| value.split(';').next())
        .unwrap()
        .to_owned()
}

/// Staff listing pages: browsing from cursors spread over the catalog, and searching.
async fn measure_listing(app: &Router, session: &str, records: usize) {
    let titles = titles(STAFF_EXPORT);
    let mut browse = Vec::with_capacity(REQUESTS);
    browse.push(time_as(app, "/equipe/acervo", session).await);
    for n in 1..REQUESTS {
        // A real cursor shape: a title's key and a Work id somewhere in the catalog.
        let key = sort_key(titles.get(n % titles.len()).unwrap());
        let work = (n * 7919) % records + 1;
        let token = url_encode(&format!("w{work}.{key}"));
        browse.push(time_as(app, &format!("/equipe/acervo?after={token}"), session).await);
    }
    report("staff listing, browse page", browse);
    let queries: Vec<&str> = QUERIES
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    let mut search = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let query = url_encode(queries.get(n % queries.len()).unwrap());
        let from = n / queries.len() % 3 * 30;
        search.push(
            time_as(
                app,
                &format!("/equipe/acervo?q={query}&from={from}"),
                session,
            )
            .await,
        );
    }
    report("staff listing, search page", search);
    // Facets (docs/specs/catalog/facets.md): a filter alone, and words with a filter.
    let mut filtered = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let uri = if n % 2 == 0 {
            "/equipe/acervo?q=&f=language%3Apor".to_owned()
        } else {
            let query = url_encode(queries.get(n % queries.len()).unwrap());
            format!("/equipe/acervo?q={query}&f=language%3Apor")
        };
        filtered.push(time_as(app, &uri, session).await);
    }
    report("staff listing, filtered page", filtered);
    // Work lists (facetas.md, item 16): what the import brought today, its first pages.
    let mut listed = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let from = n % 10 * 30;
        listed.push(
            time_as(
                app,
                &format!("/equipe/acervo?list=imported-today&from={from}"),
                session,
            )
            .await,
        );
    }
    report("staff listing, work list page", listed);
    measure_advanced(app, session, &queries).await;
    measure_part_c(app, session, &queries).await;
}

/// Part c of the advanced search (docs/specs/catalog/advanced-search.md, item 62): an item
/// status filter, an acquisition range, the call number order, browse pages, a misspelt
/// search with its suggestion, and the API with advanced parameters.
async fn measure_part_c(app: &Router, session: &str, queries: &[&str]) {
    let word = |n: usize| {
        let query = queries.get(n % queries.len()).unwrap();
        query.split_whitespace().next().unwrap_or(query).to_owned()
    };
    let staff: [Measured; 4] = [
        (
            "staff listing, item status filter (item 45)",
            |n: usize, word: &str| {
                let status = ["not_for_loan", "damaged", "withdrawn"].get(n % 3).unwrap();
                format!(
                    "/equipe/acervo?q={}&f=item_status%3A{status}",
                    url_encode(word)
                )
            },
        ),
        (
            "staff listing, acquisition range (item 47)",
            |n: usize, _: &str| {
                let month = n % 12 + 1;
                format!("/equipe/acervo?q=&acquired_from=2000-{month:02}-01&acquired_to=2030-12-31")
            },
        ),
        (
            "staff listing, call number order (item 49)",
            |_: usize, word: &str| {
                format!("/equipe/acervo?q={}&sort=call-number", url_encode(word))
            },
        ),
        (
            "staff listing, browse page of authors (item 58)",
            |_: usize, word: &str| {
                format!("/equipe/acervo?q={}&in=author&m=browse", url_encode(word))
            },
        ),
    ];
    for (what, uri) in staff {
        let mut samples = Vec::with_capacity(REQUESTS);
        for n in 0..REQUESTS {
            samples.push(time_as(app, &uri(n, &word(n)), session).await);
        }
        report(what, samples);
    }
    let public: [Measured; 3] = [
        (
            "OPAC, browse page of subjects (item 58)",
            |_: usize, word: &str| format!("/search?q={}&in=subject&m=browse", url_encode(word)),
        ),
        (
            "OPAC, misspelt search and its suggestion (item 60)",
            |_: usize, word: &str| format!("/search?q={}", url_encode(&misspelt(word))),
        ),
        (
            "API, rows with a filter and an order (item 61)",
            |_: usize, word: &str| {
                format!(
                    "/api/v1/search?q={}&in=title&op2=or&q2={}&in2=subject&f=language%3Apor&sort=title",
                    url_encode(word),
                    url_encode(word)
                )
            },
        ),
    ];
    for (what, uri) in public {
        let mut samples = Vec::with_capacity(REQUESTS);
        for n in 0..REQUESTS {
            samples.push(time(app, &uri(n, &word(n))).await);
        }
        report(what, samples);
    }
}

/// What is measured, and the address of its request `n` for a query's first word.
type Measured = (&'static str, fn(usize, &str) -> String);

/// `word` with its second and third letters swapped, a typing error the suggestion fixes.
fn misspelt(word: &str) -> String {
    let mut letters: Vec<char> = word.chars().collect();
    if letters.len() > 3 {
        letters.swap(1, 2);
    }
    letters.into_iter().collect()
}

/// The advanced search (docs/specs/catalog/advanced-search.md, items 20 and 44): three rows
/// joined with `or`, a year range with two languages, the panel's live count, the
/// approximate and exact modes, and a name row available now.
async fn measure_advanced(app: &Router, session: &str, queries: &[&str]) {
    let word = |n: usize| {
        let query = queries.get(n % queries.len()).unwrap();
        url_encode(query.split_whitespace().next().unwrap_or(query))
    };
    let mut rows = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let uri = format!(
            "/equipe/acervo?q={}&in=title&op2=or&q2={}&in2=author&op3=or&q3={}&in3=subject",
            word(n),
            word(n + 1),
            word(n + 2)
        );
        rows.push(time_as(app, &uri, session).await);
    }
    report("staff listing, advanced page (three rows with or)", rows);
    let mut ranged = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let from = 1900 + n % 80;
        let uri = format!(
            "/equipe/acervo?q=&f=language%3Apor&f=language%3Aeng&year_from={from}&year_to={}",
            from + 30
        );
        ranged.push(time_as(app, &uri, session).await);
    }
    report("staff listing, year range with two languages", ranged);
    let mut counted = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let uri = format!(
            "/equipe/acervo/contagem?q={}&in=title&op2=or&q2={}&f=language%3Apor",
            word(n),
            word(n + 1)
        );
        counted.push(time_as(app, &uri, session).await);
    }
    report("advanced panel, live count", counted);
    let mut modes = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let title = queries.get(n % queries.len()).unwrap();
        let uri = format!(
            "/equipe/acervo?q={}&in=title&m=approximate&op2=or&q2={}&in2=title&m2=exact",
            word(n),
            url_encode(title)
        );
        modes.push(time_as(app, &uri, session).await);
    }
    report("staff listing, approximate and exact rows (item 44)", modes);
    let mut counted_modes = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let title = queries.get(n % queries.len()).unwrap();
        let uri = format!(
            "/equipe/acervo/contagem?q={}&in=title&m=approximate&op2=or&q2={}&in2=title&m2=exact",
            word(n),
            url_encode(title)
        );
        counted_modes.push(time_as(app, &uri, session).await);
    }
    report(
        "advanced panel, live count of approximate and exact rows (item 44)",
        counted_modes,
    );
    let mut available = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let uri = format!(
            "/equipe/acervo/contagem?q={}&in=person&f=availability%3Aavailable",
            word(n)
        );
        available.push(time_as(app, &uri, session).await);
    }
    report(
        "advanced panel, live count of a name row available now (item 44)",
        available,
    );
}

/// The Work titles (`245 $a`) of the export.
fn titles(file: &[u8]) -> Vec<String> {
    let mut titles = Vec::new();
    let mut reader = MarcReader::new(file, Limits::default());
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        record.marc21_to_utf8();
        titles.push(marc_to_bibframe(&record, None).unwrap().work_title);
    }
    titles
}

async fn measure(app: &Router, records: usize) {
    let queries: Vec<&str> = QUERIES
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    let mut search = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        let query = url_encode(queries.get(n % queries.len()).unwrap());
        let page = n / queries.len() % 3 + 1;
        search.push(time(app, &format!("/search?q={query}&page={page}")).await);
    }
    report("search", search);
    // Spread over the catalog with a fixed stride; every id is visited once cold, then again.
    let ids: Vec<usize> = (0..REQUESTS)
        .map(|n| (n * 7919) % records + 1)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut cold = Vec::with_capacity(ids.len());
    for id in &ids {
        cold.push(time(app, &format!("/record/{id}")).await);
    }
    report("record, first view", cold);
    let mut warm = Vec::with_capacity(ids.len());
    for id in &ids {
        warm.push(time(app, &format!("/record/{id}")).await);
    }
    report("record, cached", warm);
}

async fn time(app: &Router, uri: &str) -> Duration {
    time_request(app, Request::get(uri).body(Body::empty()).unwrap(), uri).await
}

async fn time_as(app: &Router, uri: &str, session: &str) -> Duration {
    let request = Request::get(uri)
        .header(header::COOKIE, session)
        .body(Body::empty())
        .unwrap();
    time_request(app, request, uri).await
}

async fn time_request(app: &Router, request: Request<Body>, uri: &str) -> Duration {
    let started = Instant::now();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    response.into_body().collect().await.unwrap();
    started.elapsed()
}

fn report(what: &str, mut samples: Vec<Duration>) {
    samples.sort();
    // Nearest rank: the sample below which `percent` of the samples fall.
    let at = |percent: usize| {
        let rank = (samples.len() * percent).div_ceil(100).max(1);
        samples.get(rank - 1).unwrap().as_secs_f64() * 1000.0
    };
    println!(
        "{what}: {} requests, p50 {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
        samples.len(),
        at(50),
        at(95),
        at(99),
        at(100)
    );
}
