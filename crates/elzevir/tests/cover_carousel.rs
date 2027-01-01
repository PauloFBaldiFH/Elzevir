// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of the home carousel, from the store through the index
//! (docs/specs/opac/cover-carousel.md, items 1 to 5 and edge cases 1 to 3): which
//! Instances count, and that covers, outside addresses and Item statuses reindex them;
//! and the carousel the OPAC home draws (items 6 to 11). The catalog is fictional and
//! the covers are drawn here.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::appearance::{AppearanceCommand, AppearanceSettings};
use elzevir_app::carousel::{
    Carousel, CarouselCount, CarouselModel, CarouselRead, CarouselSettings, CarouselSource,
    HomeCarousel, ReadSource,
};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::cover_lookup::{CoverLink, FoundCover, LinkSource, Looked};
use elzevir_app::covers::{CoverCommand, CoverLibrary, CoverOutput, CoverSource, prepare};
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::record_lists::ListId;
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;
use tower::ServiceExt;

const CATALOGUER: StaffId = StaffId(1);

/// Eight fictional Instances, each with one Item (Item `n` of Instance `n`). Instance 6
/// is hidden from the OPAC, Instance 5's only copy is withdrawn, Instance 7 has two
/// copies, one of them lost, and Instance 8 has no Item at all.
fn library() -> (tempfile::TempDir, ElzevirStore, TantivyIndex) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'cataloguing'),
                                              (1, 'operate_desk'), (1, 'opac_appearance');
         INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
         WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n WHERE id < 8)
         INSERT INTO works (id, title) SELECT id, 'Obra fictícia ' || id FROM n;
         INSERT INTO instances (id, work_id, title, opac_hidden)
             SELECT id, id, 'Obra fictícia ' || id, id = 6 FROM works;
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id, withdrawn)
             SELECT id, id, 1, 1, 1, id = 5 FROM instances WHERE id < 8;
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id, lost)
             VALUES (17, 7, 1, 1, 1, 1);",
    )
    .unwrap();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    (dir, store, index)
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(90, 140, Rgb([120, 40, 70])))
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    bytes
}

fn kept(instance: i64, number: i64) -> Looked {
    Looked {
        instance: InstanceId(instance),
        isbn: "8571647593".to_owned(),
        partial: false,
        found: Some(FoundCover::Kept {
            cover: Box::new(prepare(&png()).unwrap()),
            source: CoverSource::OpenLibrary {
                cover_number: number,
            },
        }),
    }
}

fn linked(instance: i64, link: CoverLink) -> Looked {
    Looked {
        instance: InstanceId(instance),
        isbn: "8571647593".to_owned(),
        found: Some(FoundCover::Link(link)),
        partial: false,
    }
}

fn google() -> CoverLink {
    CoverLink::google(
        "https://books.google.com/books/content?id=Fict10n&printsec=frontcover&img=1&zoom=5",
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// Keeps what the hourly run found, as it does, then brings the index up to date.
fn look(store: &ElzevirStore, index: &TantivyIndex, results: Vec<Looked>) {
    let at = Timestamp::from_second(1_800_000_000).unwrap();
    let command = WriteCommand::Cover(CoverCommand::Looked { results, at });
    assert!(matches!(
        submit(store, command),
        WriteOutput::Cover(CoverOutput::Looked { .. })
    ));
    catch_up(store, index);
}

fn catch_up(store: &ElzevirStore, index: &TantivyIndex) {
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(50).unwrap(),
    };
    index_pending(store, store, index, &options).unwrap();
}

fn titles(read: &CarouselRead) -> Vec<i64> {
    read.titles.iter().map(|hit| hit.instance.0).collect()
}

/// Every Instance but 3 has a cover from a source: kept covers for 1, 5, 6 and 7, a
/// Google address for 2 and 8, and an Amazon address for 4.
fn covered(store: &ElzevirStore, index: &TantivyIndex) {
    look(
        store,
        index,
        vec![
            kept(1, 101),
            linked(2, google()),
            linked(4, CoverLink::amazon("8571647593").unwrap()),
            kept(5, 105),
            kept(6, 106),
            kept(7, 107),
            linked(8, google()),
        ],
    );
}

#[test]
fn only_shown_titles_with_a_cover_from_a_source_and_a_usable_copy_count() {
    let (_dir, store, index) = library();
    covered(&store, &index);
    let read = |links: &[LinkSource]| {
        Carousel::new(links)
            .read(CarouselSettings::default(), &index, &store)
            .unwrap()
    };
    // 8 has no Item, 6 is hidden, 5's only copy is withdrawn, 3 has no cover; 7 keeps
    // its copy that is not lost.
    let all = read(&[LinkSource::Google, LinkSource::Amazon]);
    assert_eq!(all.source, ReadSource::NewTitles);
    assert_eq!(titles(&all), [7, 4, 2, 1]);
    assert!(all.shows_carousel());
    assert_eq!(all.titles[0].title, "Obra fictícia 7");
    // With Amazon off, its address does not count, and three titles leave the text strip.
    let google_only = read(&[LinkSource::Google]);
    assert_eq!(titles(&google_only), [7, 2, 1]);
    assert!(!google_only.shows_carousel());
    assert_eq!(titles(&read(&[])), [7, 1]);
}

#[test]
fn a_cover_or_an_item_that_changes_moves_its_title_after_the_index_commits() {
    let (_dir, store, index) = library();
    covered(&store, &index);
    let carousel = Carousel::new(&[LinkSource::Google, LinkSource::Amazon]);
    let read = || {
        titles(
            &carousel
                .read(CarouselSettings::default(), &index, &store)
                .unwrap(),
        )
    };
    assert_eq!(read(), [7, 4, 2, 1]);
    // Edge case 1: a first cover brings the title in once the index commits.
    look(&store, &index, vec![kept(3, 103)]);
    assert_eq!(read(), [7, 4, 3, 2, 1]);
    // Edge case 2: the last usable copy lost takes it out.
    let lost = ItemStatusChange {
        desk: None,
        item: ItemId(1),
        kind: StatusKind::Lost,
        from: 0,
        to: 1,
        at: "2026-12-12T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        price: None,
    };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetItemStatus(lost)),
    );
    catch_up(&store, &index);
    assert_eq!(read(), [7, 4, 3, 2]);
    // Removing the only kept cover takes the title out too.
    let cover = store.covers(InstanceId(3)).unwrap()[0].id;
    CoverLibrary::change(
        &store,
        CATALOGUER,
        CoverCommand::Remove {
            instance: InstanceId(3),
            cover,
        },
    )
    .unwrap();
    catch_up(&store, &index);
    assert_eq!(read(), [7, 4, 2]);
    // And removing an outside address.
    CoverLibrary::change(
        &store,
        CATALOGUER,
        CoverCommand::RemoveLink {
            instance: InstanceId(2),
        },
    )
    .unwrap();
    catch_up(&store, &index);
    assert_eq!(read(), [7, 4]);
}

#[test]
fn a_published_list_gives_its_titles_in_its_order_and_a_hidden_one_is_skipped() {
    let (dir, store, index) = library();
    covered(&store, &index);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    // Added last first: 6 (hidden), 1, 4, 5 (withdrawn), 2, 3 (no cover).
    db.execute_batch(
        "INSERT INTO record_lists (id, name, sort, published, created_at, changed_at)
             VALUES (1, 'Leituras de verão', 'added', 1, 1800000000, 1800000600),
                    (2, 'Rascunho', 'added', 0, 1800000000, 1800000000);
         INSERT INTO record_list_entries (list_id, instance_id, added_at)
             VALUES (1, 3, 1800000100), (1, 2, 1800000200), (1, 5, 1800000300),
                    (1, 4, 1800000400), (1, 1, 1800000500), (1, 6, 1800000600),
                    (2, 1, 1800000000);",
    )
    .unwrap();
    let carousel = Carousel::new(&[LinkSource::Google, LinkSource::Amazon]);
    let from = |list, count| {
        carousel
            .read(
                CarouselSettings {
                    source: CarouselSource::List(ListId(list)),
                    count: CarouselCount::new(count).unwrap(),
                },
                &index,
                &store,
            )
            .unwrap()
    };
    let read = from(1, 12);
    assert_eq!(
        read.source,
        ReadSource::List(ListId(1), "Leituras de verão".to_owned())
    );
    assert_eq!(titles(&read), [1, 4, 2]);
    assert!(!read.shows_carousel());
    // An unpublished list gives way to the new titles.
    let draft = from(2, 4);
    assert_eq!(draft.source, ReadSource::ListGone(ListId(2)));
    assert_eq!(titles(&draft), [7, 4, 2, 1]);
}

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// The OPAC home of `store`, with the outside sources `links` turned on.
fn home(store: &Arc<ElzevirStore>, index: &Arc<TantivyIndex>, links: Vec<LinkSource>) -> String {
    opac_page(store, index, links, "/")
}

/// The OPAC page at `path` of `store`, with the outside sources `links` turned on.
fn opac_page(
    store: &Arc<ElzevirStore>,
    index: &Arc<TantivyIndex>,
    links: Vec<LinkSource>,
    path: &str,
) -> String {
    let config = WebConfig {
        cover_links: links,
        ..WebConfig::default()
    };
    let state = AppState::new(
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
        config,
    )
    .with_library_lists(Arc::clone(store) as _)
    .with_covers(Arc::clone(store) as _)
    .with_appearance(Arc::clone(store) as _)
    .with_contents(Arc::clone(store) as _);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = router(state)
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    })
}

/// The Instances the carousel links to, in order.
fn linked_titles(page: &str) -> Vec<i64> {
    page.split("class=\"carousel-link\" href=\"/record/")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0.parse().unwrap())
        .collect()
}

/// Every address the page loads a picture or script from, or keeps for a larger cover.
fn loaded(page: &str) -> Vec<&str> {
    ["src=\"", "data-large=\""]
        .into_iter()
        .flat_map(|attribute| page.split(attribute).skip(1))
        .map(|rest| rest.split_once('"').unwrap().0)
        .collect()
}

#[test]
fn the_home_draws_the_carousel_from_the_server_and_the_sources_turned_on() {
    let (_dir, store, index) = library();
    covered(&store, &index);
    let (store, index) = (Arc::new(store), Arc::new(index));
    let page = home(&store, &index, vec![LinkSource::Google, LinkSource::Amazon]);
    assert!(
        page.contains("data-carousel data-model=\"coverflow\" data-moves data-pause"),
        "{page}"
    );
    assert!(page.contains("aria-roledescription=\"carousel\""), "{page}");
    assert!(page.contains(">New on the shelves</h2>"), "{page}");
    assert!(!page.contains("recent-strip"), "{page}");
    assert_eq!(linked_titles(&page), [7, 4, 2, 1]);
    // Item 8: the title is the picture's text; item 10: where each cover is.
    assert!(page.contains("alt=\"Obra fictícia 7\""), "{page}");
    assert!(page.contains("data-position=\"Title 1 of 4\""), "{page}");
    assert!(page.contains("data-position=\"Title 4 of 4\""), "{page}");
    // Item 6: the server's own thumbnail and image, and the outside addresses at both
    // sizes, loaded without a referrer, over the sketch.
    let cover = store.covers(InstanceId(7)).unwrap()[0].id;
    assert!(
        page.contains(&format!("src=\"{}\"", cover.thumbnail_url())),
        "{page}"
    );
    assert!(
        page.contains(&format!("data-large=\"{}\"", cover.url())),
        "{page}"
    );
    assert!(page.contains("zoom=5"), "{page}");
    assert!(page.contains("zoom=1"), "{page}");
    assert!(page.contains("8571647593.01.LZZZZZZZ.jpg"), "{page}");
    assert_eq!(
        page.matches("referrerpolicy=\"no-referrer\" data-cover")
            .count(),
        4
    );
    assert_eq!(
        page.matches("class=\"cover-stack carousel-cover").count(),
        4
    );
    // Doc 03, 9.12: no picture comes from a host other than the server and the sources
    // turned on.
    for address in loaded(&page) {
        assert!(
            address.starts_with('/')
                || address.starts_with("https://books.google.com/")
                || address.starts_with("https://images-na.ssl-images-amazon.com/"),
            "{address}"
        );
    }
    // Item 5 and edge case 11: with Amazon off, 3 titles leave the text strip, and the
    // home asks Amazon for nothing.
    let strip = home(&store, &index, vec![LinkSource::Google]);
    assert!(!strip.contains("data-carousel"), "{strip}");
    assert!(strip.contains("id=\"recent-strip\""), "{strip}");
    assert!(!strip.contains("amazon"), "{strip}");
}

#[test]
fn the_home_carousel_follows_the_model_source_and_motion_the_library_set() {
    let (dir, store, index) = library();
    covered(&store, &index);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    // Added last first: 1, 4, 2, 7; 6 is hidden and 3 has no cover.
    db.execute_batch(
        "INSERT INTO record_lists (id, name, sort, published, created_at, changed_at)
             VALUES (1, 'Leituras de verão', 'added', 1, 1800000000, 1800000600);
         INSERT INTO record_list_entries (list_id, instance_id, added_at)
             VALUES (1, 7, 1800000050), (1, 3, 1800000100), (1, 2, 1800000200),
                    (1, 4, 1800000400), (1, 1, 1800000500), (1, 6, 1800000600);",
    )
    .unwrap();
    let row_version = AppearanceSettings::appearance(&store).unwrap().row_version;
    let carousel = HomeCarousel {
        model: CarouselModel::Spotlight,
        settings: CarouselSettings {
            source: CarouselSource::List(ListId(1)),
            count: CarouselCount::new(4).unwrap(),
        },
        moves: true,
    };
    AppearanceSettings::change(
        &store,
        CATALOGUER,
        AppearanceCommand::Carousel {
            carousel,
            row_version,
        },
    )
    .unwrap();
    let (store, index) = (Arc::new(store), Arc::new(index));
    let page = home(&store, &index, vec![LinkSource::Google, LinkSource::Amazon]);
    assert!(
        page.contains("data-carousel data-model=\"spotlight\" data-moves data-pause=\"Pause\" data-play=\"Play\""),
        "{page}"
    );
    assert!(page.contains(">Leituras de verão</h2>"), "{page}");
    assert_eq!(linked_titles(&page), [1, 4, 2, 7]);
    // Item 9: the Pause button comes first, before previous and next.
    let pause = page.find("data-carousel-pause>Pause</button>").unwrap();
    assert!(
        pause < page.find("data-carousel-step=\"-1\"").unwrap(),
        "{page}"
    );
    // Item 11: the buttons wait for the script.
    assert!(
        page.contains("<div class=\"carousel-controls\" hidden>"),
        "{page}"
    );
}

/// A published OPAC page `vitrine` of two Showcases: four new titles, and list 1.
fn showcase_page(dir: &tempfile::TempDir) {
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let body = r#"{"v":1,"blocks":[
        {"type":"showcase","heading":"Chegaram agora","source":{"kind":"new_titles"},"count":4},
        {"type":"showcase","heading":"Para o verão","source":{"kind":"list","list":1},"count":12}]}"#;
    db.execute(
        "INSERT INTO contents (id, kind, title, body, audience, updated_at, slug, state,
                               on_home, in_footer, format)
         VALUES (1, 'page', 'Vitrine', ?1, 'opac', 1800000000, 'vitrine', 'published', 0, 0,
                 'blocks')",
        [body],
    )
    .unwrap();
}

#[test]
fn a_showcase_draws_the_covers_of_its_source_and_leaves_out_a_list_gone() {
    // page-builder.md, item 33 and edge case 18.
    let (dir, store, index) = library();
    covered(&store, &index);
    showcase_page(&dir);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO record_lists (id, name, sort, published, created_at, changed_at)
             VALUES (1, 'Leituras de verão', 'added', 1, 1800000000, 1800000600);
         INSERT INTO record_list_entries (list_id, instance_id, added_at)
             VALUES (1, 2, 1800000200), (1, 4, 1800000400), (1, 1, 1800000500);",
    )
    .unwrap();
    let (store, index) = (Arc::new(store), Arc::new(index));
    let links = vec![LinkSource::Google, LinkSource::Amazon];
    let page = opac_page(&store, &index, links.clone(), "/page/vitrine");
    assert!(page.contains("Chegaram agora"), "{page}");
    assert!(page.contains("Para o verão"), "{page}");
    // The new titles first, four of them, then the list in its order.
    assert_eq!(linked_titles(&page), [7, 4, 2, 1, 1, 4, 2]);
    assert!(page.contains("href=\"/search?sort=newest\""), "{page}");
    assert!(page.contains("href=\"/listas/1\""), "{page}");
    assert_eq!(page.matches("data-carousel ").count(), 2, "{page}");
    // The list made private: its Showcase is left out for readers, the other stays.
    db.execute(
        "UPDATE record_lists SET published = 0, changed_at = 1800000700",
        [],
    )
    .unwrap();
    let page = opac_page(&store, &index, links, "/page/vitrine");
    assert!(page.contains("Chegaram agora"), "{page}");
    assert!(!page.contains("Para o verão"), "{page}");
    assert!(!page.contains("No titles to show"), "{page}");
    assert_eq!(linked_titles(&page), [7, 4, 2, 1]);
}

#[test]
fn the_see_all_of_new_titles_lists_the_catalog_newest_first() {
    // page-builder.md, item 33: "See all" of new titles is the OPAC search with
    // only an order, which lists every visible title in it.
    let (_dir, store, index) = library();
    covered(&store, &index);
    let (store, index) = (Arc::new(store), Arc::new(index));
    let page = opac_page(&store, &index, vec![], "/search?sort=newest");
    let mut listed: Vec<&str> = page
        .split("href=\"/record/")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0)
        .collect();
    listed.dedup();
    assert_eq!(listed, ["8", "7", "5", "4", "2", "1"], "{page}");
}

#[test]
fn a_showcase_of_a_saved_search_reads_it_as_the_opac_does() {
    // page-builder.md, item 33: a saved search, in its own sort, read as the OPAC reads
    // it; one that asks nothing the OPAC reads, or is deleted, is left out.
    let (dir, store, index) = library();
    covered(&store, &index);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let body = r#"{"v":1,"blocks":[
        {"type":"showcase","heading":"De A a Z","source":{"kind":"search","search":1},"count":4},
        {"type":"showcase","heading":"Na estante","source":{"kind":"search","search":2},"count":4}]}"#;
    db.execute(
        "INSERT INTO contents (id, kind, title, body, audience, updated_at, slug, state,
                               on_home, in_footer, format)
         VALUES (1, 'page', 'Vitrine', ?1, 'opac', 1800000000, 'vitrine', 'published', 0, 0,
                 'blocks')",
        [body],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO saved_searches (id, name, address)
             VALUES (1, 'Obras de A a Z', 'q=obra&sort=title'),
                    (2, 'Pela estante', 'sort=call-number');",
    )
    .unwrap();
    let (store, index) = (Arc::new(store), Arc::new(index));
    let links = vec![LinkSource::Google, LinkSource::Amazon];
    let page = opac_page(&store, &index, links.clone(), "/page/vitrine");
    assert!(page.contains("De A a Z"), "{page}");
    assert_eq!(linked_titles(&page), [1, 2, 4, 7]);
    // Askama writes `&` as `&#38;`.
    assert!(
        page.contains("href=\"/search?q=obra&#38;sort=title\""),
        "{page}"
    );
    // The shelf order is the staff's: the OPAC reads nothing in the second search.
    assert!(!page.contains("Na estante"), "{page}");
    db.execute("DELETE FROM saved_searches WHERE id = 1", [])
        .unwrap();
    let page = opac_page(&store, &index, links, "/page/vitrine");
    assert!(!page.contains("De A a Z"), "{page}");
    assert!(linked_titles(&page).is_empty(), "{page}");
}
