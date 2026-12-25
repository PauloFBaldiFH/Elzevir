// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's lists in the OPAC over the real store and index, with the 200 records of
//! the staff export (docs/specs/opac/lists.md, items 3, 5, 6, 7 and 12).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::commands::WriteCommand;
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::record_lists::{
    LibraryListChange, LibraryListCommand, LibraryListOutput, LibraryLists, ListId,
};
use elzevir_app::search::{
    IndexOptions, SearchIndex, SearchQuery, SearchScope, Sort, index_pending,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use jiff::Timestamp;
use tower::ServiceExt;

use common::imported;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

fn options() -> IndexOptions {
    IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    }
}

fn app(store: &Arc<ElzevirStore>, index: &Arc<TantivyIndex>) -> Router {
    router(
        AppState::new(
            Arc::clone(store) as _,
            Arc::new(NoCounters),
            OpacPorts {
                catalog: Arc::clone(store) as _,
                index: Arc::clone(index) as _,
            },
            StaffPorts {
                listing: Arc::clone(store) as _,
                records: Arc::clone(store) as _,
                editor: Arc::clone(store) as _,
                suggestions: Arc::clone(store) as _,
                items: Arc::clone(store) as _,
                statements: Arc::clone(store) as _,
                history: Arc::clone(store) as _,
                authorities: Arc::clone(store) as _,
                work_lists: Arc::clone(store) as _,
            },
            I18n::english().unwrap(),
            WebConfig::default(),
        )
        .with_library_lists(Arc::clone(store) as _),
    )
}

fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let (status, _, body) = get_with_name(app, uri);
    (status, body)
}

/// The status, the attachment's `Content-Disposition` if any, and the body.
fn get_with_name(app: &Router, uri: &str) -> (StatusCode, Option<String>, String) {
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
        let name = response
            .headers()
            .get("content-disposition")
            .map(|value| value.to_str().unwrap().to_owned());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, name, String::from_utf8(bytes.to_vec()).unwrap())
    })
}

/// The Instances a page shows, in order.
fn shown(page: &str) -> Vec<i64> {
    page.split("class=\"result-title\" href=\"/record/")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0.parse().unwrap())
        .collect()
}

fn change(store: &ElzevirStore, change: LibraryListChange) -> ListId {
    // A staff account to run the changes as; the lists keep who changed them.
    let answer = store.change_library_list(
        StaffId(1),
        LibraryListCommand {
            change,
            at: Timestamp::from_second(1_796_000_000).unwrap(),
        },
    );
    match answer.unwrap() {
        LibraryListOutput::Saved(list) | LibraryListOutput::Deleted(list) => list,
    }
}

/// The store with its index, a staff account, and the first `count` Instances in title
/// order, the second of them hidden from the OPAC.
fn library(
    count: usize,
) -> (
    tempfile::TempDir,
    Arc<ElzevirStore>,
    Arc<TantivyIndex>,
    Vec<InstanceId>,
) {
    let (dir, store) = imported();
    let store = Arc::new(store);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'public_lists');",
        )
        .unwrap();
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let query = SearchQuery {
        sort: Some(Sort::Title),
        ..SearchQuery::words("")
    };
    let instances: Vec<InstanceId> = index
        .search(&query, SearchScope::Staff, 0, count)
        .unwrap()
        .hits
        .iter()
        .map(|hit| hit.instance)
        .collect();
    let hidden = instances.get(1).copied().unwrap();
    let version = store.instance(hidden).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance: hidden,
                row_version: version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    (dir, store, index, instances)
}

#[test]
fn only_a_published_list_is_in_the_opac_without_what_the_opac_hides() {
    let (_dir, store, index, instances) = library(4);
    // Added out of title order: the fourth, the first, the hidden second, the third.
    let added = vec![instances[3], instances[0], instances[1], instances[2]];
    let list = change(
        &store,
        LibraryListChange::Create {
            name: ListName::parse("Summer reading").unwrap(),
            sort: ListSort::Title,
            instances: added,
        },
    );
    let page = format!("/listas/{}", list.0);
    let unpublished = app(&store, &index);
    assert_eq!(get(&unpublished, &page).0, StatusCode::NOT_FOUND);
    let (status, lists) = get(&unpublished, "/listas");
    assert_eq!(status, StatusCode::OK);
    assert!(!lists.contains("Summer reading"), "{lists}");
    assert!(!get(&unpublished, "/").1.contains("href=\"/listas\""));

    change(
        &store,
        LibraryListChange::Publish {
            list,
            published: true,
        },
    );
    let opac = app(&store, &index);
    assert!(get(&opac, "/").1.contains("href=\"/listas\""));
    let lists = get(&opac, "/listas").1;
    assert!(
        lists.contains("Summer reading") && lists.contains("3 titles"),
        "{lists}"
    );
    let (status, html) = get(&opac, &page);
    assert_eq!(status, StatusCode::OK);
    let ids = |list: &[InstanceId]| list.iter().map(|id| id.0).collect::<Vec<_>>();
    assert_eq!(
        shown(&html),
        ids(&[instances[0], instances[2], instances[3]])
    );
    assert!(html.contains("<option value=\"title\" selected>"), "{html}");
    // The reader's sort: the last added first, without changing the list's own.
    let newest = get(&opac, &format!("{page}?ordem=added")).1;
    assert_eq!(
        shown(&newest),
        ids(&[instances[2], instances[0], instances[3]])
    );
    assert_eq!(
        store.library_list(list).unwrap().unwrap().sort,
        ListSort::Title
    );
    // An unknown sort shows the list's own; an unknown list is not found.
    assert_eq!(shown(&get(&opac, &format!("{page}?ordem=x")).1).len(), 3);
    assert_eq!(get(&opac, "/listas/999").0, StatusCode::NOT_FOUND);
    assert_eq!(
        get(&opac, &format!("{page}?pagina=2")).0,
        StatusCode::NOT_FOUND
    );
}

#[test]
fn a_long_list_comes_twenty_titles_a_page() {
    let (_dir, store, index, instances) = library(26);
    let list = change(
        &store,
        LibraryListChange::Create {
            name: ListName::parse("Everything").unwrap(),
            sort: ListSort::Title,
            instances: instances.clone(),
        },
    );
    change(
        &store,
        LibraryListChange::Publish {
            list,
            published: true,
        },
    );
    let opac = app(&store, &index);
    let page = format!("/listas/{}", list.0);
    let first = get(&opac, &page).1;
    assert_eq!(shown(&first).len(), 20);
    assert!(first.contains("25 titles"), "the hidden one is not counted");
    assert!(
        first.contains(&format!("{page}?ordem=title&#38;pagina=2")),
        "{first}"
    );
    let second = get(&opac, &format!("{page}?ordem=title&pagina=2")).1;
    assert_eq!(shown(&second).len(), 5);
    assert!(second.contains(&format!("{page}?ordem=title&#38;pagina=1")));
    assert_eq!(
        get(&opac, &format!("{page}?pagina=3")).0,
        StatusCode::NOT_FOUND
    );
}

#[test]
fn save_list_writes_what_the_opac_shows_in_the_list_sort() {
    let (_dir, store, index, instances) = library(4);
    let list = change(
        &store,
        LibraryListChange::Create {
            name: ListName::parse("Summer reading").unwrap(),
            sort: ListSort::Title,
            instances: vec![instances[3], instances[0], instances[1], instances[2]],
        },
    );
    let export = format!("/listas/{}/export", list.0);
    let opac = app(&store, &index);
    assert_eq!(
        get(&opac, &format!("{export}?format=ris")).0,
        StatusCode::NOT_FOUND,
        "not published yet"
    );
    change(
        &store,
        LibraryListChange::Publish {
            list,
            published: true,
        },
    );
    let opac = app(&store, &index);
    assert!(
        get(&opac, &format!("/listas/{}", list.0))
            .1
            .contains("Save list")
    );
    assert_eq!(
        get(&opac, &format!("{export}?format=marc")).0,
        StatusCode::BAD_REQUEST
    );
    let (status, name, ris) = get_with_name(&opac, &format!("{export}?format=ris"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        name.as_deref(),
        Some(format!("attachment; filename=\"elzevir-lista-{}.ris\"", list.0).as_str())
    );
    assert_eq!(
        ris.matches("TY  - ").count(),
        3,
        "the hidden one is left out"
    );
    // The same records, in the same order, as each record's own file.
    let alone: Vec<String> = [instances[0], instances[2], instances[3]]
        .iter()
        .map(|id| get(&opac, &format!("/record/{}/export?format=ris", id.0)).1)
        .collect();
    assert_eq!(ris, alone.join("\n"));
    let (_, name, mods) = get_with_name(&opac, &format!("{export}?format=mods"));
    assert!(name.unwrap().ends_with("-mods.xml\""));
    assert!(mods.contains("<modsCollection "));
    assert_eq!(mods.matches("</mods>").count(), 3);
    let dc = get(&opac, &format!("{export}?format=dc")).1;
    assert_eq!(dc.matches("<oai_dc:dc ").count(), 3);
    let bibtex = get(&opac, &format!("{export}?format=bibtex")).1;
    assert_eq!(
        bibtex.lines().filter(|line| line.starts_with('@')).count(),
        3
    );
}

#[test]
fn a_list_and_a_record_are_cited_without_what_the_opac_hides() {
    let (_dir, store, index, instances) = library(4);
    let list = change(
        &store,
        LibraryListChange::Create {
            name: ListName::parse("Summer reading").unwrap(),
            sort: ListSort::DateAdded,
            instances: vec![instances[3], instances[0], instances[1], instances[2]],
        },
    );
    let cite = format!("/listas/{}/cite", list.0);
    assert_eq!(
        get(&app(&store, &index), &cite).0,
        StatusCode::NOT_FOUND,
        "not published yet"
    );
    change(
        &store,
        LibraryListChange::Publish {
            list,
            published: true,
        },
    );
    let opac = app(&store, &index);
    let list_page = get(&opac, &format!("/listas/{}", list.0)).1;
    assert!(
        list_page.contains(&format!("href=\"{cite}\">Cite these titles")),
        "{list_page}"
    );
    let references = |page: &str| -> Vec<String> {
        page.split("<p class=\"card-reference\">")
            .skip(1)
            .map(|rest| rest.split_once("</p>").unwrap().0.to_owned())
            .collect()
    };
    let (status, page) = get(&opac, &cite);
    assert_eq!(status, StatusCode::OK);
    let all = references(&page);
    assert_eq!(all.len(), 3, "the hidden one is left out: {page}");
    let mut alone: Vec<String> = [instances[0], instances[2], instances[3]]
        .iter()
        .flat_map(|id| {
            let record = get(&opac, &format!("/record/{}", id.0)).1;
            assert!(record.contains(&format!("href=\"/record/{}/cite\">Cite", id.0)));
            let (status, page) = get(&opac, &format!("/record/{}/cite", id.0));
            assert_eq!(status, StatusCode::OK);
            assert!(page.contains(&format!("/record/{}/export?format=ris", id.0)));
            let one = references(&page);
            assert_eq!(one.len(), 1, "{page}");
            one
        })
        .collect();
    assert!(
        all.is_sorted_by_key(|reference| reference.to_lowercase()),
        "{all:?}"
    );
    alone.sort();
    let mut sorted = all.clone();
    sorted.sort();
    assert_eq!(sorted, alone);

    for missing in [
        format!("/record/{}/cite", instances[1].0),
        "/record/999999/cite".to_owned(),
        "/record/x/cite".to_owned(),
        "/listas/999/cite".to_owned(),
        // This library keeps no lists of patrons.
        "/conta/listas/1/cite".to_owned(),
    ] {
        assert_eq!(get(&opac, &missing).0, StatusCode::NOT_FOUND, "{missing}");
    }
}
