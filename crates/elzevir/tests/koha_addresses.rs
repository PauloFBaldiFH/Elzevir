// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's search and record addresses answer with the equivalent Elzevir page
//! (docs/specs/catalog/advanced-search.md, items 51 and 52), over two fictional records
//! switched from a fictional Koha.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A fictional book Koha numbered `biblionumber`, with one Item at `location`.
fn book(biblionumber: &str, title: &str, location: &str, barcode: &str) -> Vec<u8> {
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"008"),
                value: b"200101s2008    bl            000 1 por d".to_vec(),
            },
            data(*b"245", &[(b'a', title)]),
            data(
                *b"952",
                &[
                    (b'a', "FICB"),
                    (b'b', "FICB"),
                    (b'c', location),
                    (b'p', barcode),
                    (b'y', "FICL"),
                ],
            ),
            data(*b"999", &[(b'c', biblionumber), (b'd', biblionumber)]),
        ],
    };
    let mut out = Vec::new();
    record.write_iso2709(&mut out).unwrap();
    out
}

fn app() -> (tempfile::TempDir, Router) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let named = [
        (CodeTable::Branch, "FICB", "Biblioteca Fictícia"),
        (CodeTable::ItemType, "FICL", "Livro"),
        (CodeTable::Location, "FICA", "Acervo geral"),
        (CodeTable::Location, "FICR", "Referência"),
    ]
    .iter()
    .map(|(table, code, name)| NamedCode {
        table: *table,
        code: (*code).to_owned(),
        name: (*name).to_owned(),
    })
    .collect();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(named)))
        .unwrap()
        .wait()
        .unwrap();
    let mut marc = book("901", "Farol do norte", "FICA", "FIC-1");
    marc.extend(book("902", "Farol do sul", "FICR", "FIC-2"));
    let report = import_marc21(marc.as_slice(), &*store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 2, "{report:?}");
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&*store, &*store, &*index, &options).unwrap();
    let app = router(AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index: Arc::clone(&index) as _,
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
    ));
    (dir, app)
}

/// The status and the `Location` header (or the body) of one request.
fn answer(app: &Router, uri: &str) -> (StatusCode, String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        if let Some(location) = response.headers().get(header::LOCATION) {
            return (status, location.to_str().unwrap().to_owned());
        }
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    })
}

#[test]
fn koha_record_addresses_lead_to_the_switched_record() {
    let (_dir, app) = app();
    for page in ["opac-detail.pl", "opac-MARCdetail.pl", "opac-ISBDdetail.pl"] {
        assert_eq!(
            answer(&app, &format!("/cgi-bin/koha/{page}?biblionumber=902")),
            (StatusCode::SEE_OTHER, "/record/2".to_owned()),
            "{page}"
        );
    }
    // A number the switch did not bring, or no number, is the OPAC's not-found page.
    for uri in [
        "/cgi-bin/koha/opac-detail.pl?biblionumber=903",
        "/cgi-bin/koha/opac-detail.pl?biblionumber=x",
        "/cgi-bin/koha/opac-detail.pl",
    ] {
        assert_eq!(answer(&app, uri).0, StatusCode::NOT_FOUND, "{uri}");
    }
    // The staff's addresses ask for a sign-in first.
    assert_eq!(
        answer(&app, "/cgi-bin/koha/catalogue/detail.pl?biblionumber=902"),
        (StatusCode::SEE_OTHER, "/equipe/login".to_owned())
    );
    assert_eq!(
        answer(&app, "/cgi-bin/koha/catalogue/search.pl?q=farol").1,
        "/equipe/login"
    );
}

#[test]
fn a_koha_search_address_leads_to_the_same_search_in_the_opac() {
    let (_dir, app) = app();
    let (status, location) = answer(
        &app,
        "/cgi-bin/koha/opac-search.pl?idx=ti&q=farol&limit=mc-loc:FICR&limit=mc-itype,phr:FICL&sort_by=call_number_asc",
    );
    assert_eq!(status, StatusCode::SEE_OTHER);
    // The title row, the location the code became; no item type and no staff order.
    assert!(
        location.starts_with("/search?q=farol&in=title&f=location%3A"),
        "{location}"
    );
    assert!(!location.contains("sort"), "{location}");
    let (status, page) = answer(&app, &location);
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Farol do sul"));
    assert!(!page.contains("Farol do norte"));
    // Who followed the search in Koha goes on following it (search-feed.md, item 9).
    for format in ["rss", "rss2", "atom"] {
        let address = format!("/cgi-bin/koha/opac-search.pl?q=farol&count=50&format={format}");
        let (status, location) = answer(&app, &address);
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location, "/search/rss?q=farol");
    }
}
