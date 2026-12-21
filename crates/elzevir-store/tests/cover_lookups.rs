// SPDX-License-Identifier: GPL-3.0-or-later
//! The lookups of covers in outside sources, in the store (docs/specs/catalog/covers.md,
//! items 20 to 27), with fictional records and images drawn here.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::cover_lookup::{CoverCandidates, CoverLink, FoundCover, Looked};
use elzevir_app::cover_sketch::CoverSketch;
use elzevir_app::covers::{
    CoverCommand, CoverError, CoverLibrary, CoverOutput, CoverRefusal, CoverSource, CoverTally,
    ShownCover, prepare,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;

const NOVEL: InstanceId = InstanceId(10);
const ATLAS: InstanceId = InstanceId(20);
const POSTER: InstanceId = InstanceId(30);

/// Three Instances: two with ISBNs, one without.
fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'cataloguing');
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas'),
                                              (3, 'A fictional poster');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional novel'),
                                                          (20, 2, 'A fictional atlas'),
                                                          (30, 3, 'A fictional poster');",
    )
    .unwrap();
    let isbn = i64::from(IdentifierKind::Isbn.code());
    db.execute(
        "INSERT INTO instance_identifiers (instance_id, position, kind, value)
         VALUES (10, 1, ?1, 'not an isbn'), (10, 2, ?1, '0-306-40615-2'),
                (20, 1, ?1, '8571647593')",
        [isbn],
    )
    .unwrap();
    (dir, store, db)
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(100, 160, Rgb([30, 60, 90])))
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    bytes
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

fn keep(store: &ElzevirStore, results: Vec<Looked>, when: Timestamp) -> usize {
    let command = CoverCommand::Looked { results, at: when };
    match store
        .submit(WriteCommand::Cover(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Cover(CoverOutput::Looked { kept }) => kept,
        other => panic!("the lookups answer how many they kept, not {other:?}"),
    }
}

fn found(number: i64) -> FoundCover {
    FoundCover::Kept {
        cover: Box::new(prepare(&png()).unwrap()),
        source: CoverSource::OpenLibrary {
            cover_number: number,
        },
    }
}

#[test]
fn candidates_are_instances_with_isbns_and_no_cover() {
    let (_dir, store, _db) = institution();
    let listed = store.candidates(None, 10).unwrap();
    let instances: Vec<InstanceId> = listed.iter().map(|c| c.instance).collect();
    assert_eq!(instances, [NOVEL, ATLAS]);
    assert_eq!(listed[0].isbns, ["not an isbn", "0-306-40615-2"]);
    assert_eq!(
        listed[0].due(at(1_800_000_000)).as_deref(),
        Some("0306406152")
    );
    assert_eq!(
        store.candidates(Some(NOVEL), 10).unwrap()[0].instance,
        ATLAS
    );
    assert_eq!(store.candidates(None, 1).unwrap().len(), 1);
    assert!(store.candidates(Some(ATLAS), 10).unwrap().is_empty());
    assert!(!instances.contains(&POSTER));
}

#[test]
fn a_found_cover_is_kept_and_a_miss_is_remembered() {
    let (_dir, store, _db) = institution();
    let now = at(1_800_000_000);
    let kept = keep(
        &store,
        vec![
            Looked {
                instance: NOVEL,
                isbn: "0306406152".to_owned(),
                found: Some(found(1_162_784)),
                partial: false,
            },
            Looked {
                instance: ATLAS,
                isbn: "8571647593".to_owned(),
                found: None,
                partial: false,
            },
            // An Instance removed while the run looked is skipped.
            Looked {
                instance: InstanceId(99),
                isbn: "8571647593".to_owned(),
                found: None,
                partial: false,
            },
        ],
        now,
    );
    assert_eq!(kept, 1);
    let covers = store.covers(NOVEL).unwrap();
    assert_eq!(
        covers[0].source,
        CoverSource::OpenLibrary {
            cover_number: 1_162_784
        }
    );
    // The novel has a cover now; the atlas waits 30 days.
    let listed = store.candidates(None, 10).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].instance, ATLAS);
    assert_eq!(listed[0].due(now), None);
    assert_eq!(
        listed[0].due(at(1_800_000_000 + 30 * 86_400)).as_deref(),
        Some("8571647593")
    );
}

#[test]
fn a_cover_the_library_sent_meanwhile_wins_and_a_removed_one_never_returns() {
    let (_dir, store, _db) = institution();
    let own = CoverCommand::Add {
        instance: ATLAS,
        cover: Box::new(prepare(&png()).unwrap()),
        source: CoverSource::Local,
        first: false,
        author: Some(StaffId(1)),
        at: at(1_800_000_000),
    };
    store.change(StaffId(1), own).unwrap();
    let results = |instance| {
        vec![Looked {
            instance,
            isbn: if instance == NOVEL {
                "0306406152"
            } else {
                "8571647593"
            }
            .to_owned(),
            found: Some(found(7)),
            partial: false,
        }]
    };
    assert_eq!(keep(&store, results(ATLAS), at(1_800_000_100)), 0);
    assert_eq!(store.covers(ATLAS).unwrap()[0].source, CoverSource::Local);
    assert_eq!(keep(&store, results(NOVEL), at(1_800_000_100)), 1);
    let cover = store.covers(NOVEL).unwrap()[0].id;
    store
        .change(
            StaffId(1),
            CoverCommand::Remove {
                instance: NOVEL,
                cover,
            },
        )
        .unwrap();
    let listed = store.candidates(None, 10).unwrap();
    assert_eq!(listed[0].instance, NOVEL);
    assert!(listed[0].last.as_ref().unwrap().blocked);
    assert_eq!(listed[0].due(at(1_900_000_000)), None);
    // Looking up again by the same ISBN keeps the block; a new ISBN lifts it.
    keep(
        &store,
        vec![Looked {
            instance: NOVEL,
            isbn: "0306406152".to_owned(),
            found: None,
            partial: false,
        }],
        at(1_900_000_000),
    );
    assert!(
        store.candidates(None, 10).unwrap()[0]
            .last
            .as_ref()
            .unwrap()
            .blocked
    );
    keep(
        &store,
        vec![Looked {
            instance: NOVEL,
            isbn: "9791090636071".to_owned(),
            found: None,
            partial: false,
        }],
        at(1_900_000_000),
    );
    assert!(
        !store.candidates(None, 10).unwrap()[0]
            .last
            .as_ref()
            .unwrap()
            .blocked
    );
}

fn google() -> CoverLink {
    CoverLink::google(
        "https://books.google.com/books/content?id=Fict10n&printsec=frontcover&img=1&zoom=5",
    )
    .unwrap()
}

fn looked(instance: InstanceId, isbn: &str, found: Option<FoundCover>) -> Vec<Looked> {
    vec![Looked {
        instance,
        isbn: isbn.to_owned(),
        found,
        partial: false,
    }]
}

fn version(db: &rusqlite::Connection, instance: InstanceId) -> i64 {
    db.query_row(
        "SELECT row_version FROM instances WHERE id = ?1",
        [instance.0],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn an_outside_address_shows_until_a_kept_cover_comes() {
    let (_dir, store, db) = institution();
    let before = version(&db, ATLAS);
    let link = google();
    let kept = keep(
        &store,
        looked(ATLAS, "8571647593", Some(FoundCover::Link(link.clone()))),
        at(1_800_000_000),
    );
    assert_eq!(kept, 1);
    assert_eq!(version(&db, ATLAS), before + 1);
    assert_eq!(store.link(ATLAS).unwrap(), Some(link.clone()));
    let shown = store.main_covers(&[NOVEL, ATLAS]).unwrap();
    assert_eq!(shown.get(&ATLAS), Some(&ShownCover::Outside(link.clone())));
    assert_eq!(shown.get(&NOVEL), None);
    // The Instance is looked up again after 30 days (item 27) ...
    let listed = store.candidates(Some(NOVEL), 10).unwrap();
    assert_eq!(listed[0].instance, ATLAS);
    assert_eq!(listed[0].due(at(1_800_000_100)), None);
    assert!(listed[0].due(at(1_800_000_000 + 30 * 86_400)).is_some());
    // ... and the same address again changes nothing; one the source no longer has is
    // dropped.
    keep(
        &store,
        looked(ATLAS, "8571647593", Some(FoundCover::Link(link))),
        at(1_802_600_000),
    );
    assert_eq!(version(&db, ATLAS), before + 1);
    keep(&store, looked(ATLAS, "8571647593", None), at(1_805_200_000));
    assert_eq!(store.link(ATLAS).unwrap(), None);
    assert_eq!(version(&db, ATLAS), before + 2);
    // Edge case 20: a cover the library sends replaces the address.
    keep(
        &store,
        looked(ATLAS, "8571647593", Some(FoundCover::Link(google()))),
        at(1_807_800_000),
    );
    let own = CoverCommand::Add {
        instance: ATLAS,
        cover: Box::new(prepare(&png()).unwrap()),
        source: CoverSource::Local,
        first: true,
        author: Some(StaffId(1)),
        at: at(1_807_800_100),
    };
    let CoverOutput::Added(id) = store.change(StaffId(1), own).unwrap() else {
        panic!("a new cover");
    };
    assert_eq!(store.link(ATLAS).unwrap(), None);
    assert_eq!(
        store.main_covers(&[ATLAS]).unwrap().get(&ATLAS),
        Some(&ShownCover::Kept(
            id,
            Some(prepare(&png()).unwrap().sketch().clone())
        ))
    );
}

#[test]
fn a_new_sketch_of_the_same_address_is_kept() {
    let (_dir, store, db) = institution();
    keep(
        &store,
        looked(ATLAS, "8571647593", Some(FoundCover::Link(google()))),
        at(1_800_000_000),
    );
    let before = version(&db, ATLAS);
    let sketch = CoverSketch::parse(&"3a7".repeat(54)).unwrap();
    let sketched = google().with_sketch(Some(sketch.clone()));
    keep(
        &store,
        looked(
            ATLAS,
            "8571647593",
            Some(FoundCover::Link(sketched.clone())),
        ),
        at(1_802_600_000),
    );
    assert_eq!(version(&db, ATLAS), before + 1);
    assert_eq!(store.link(ATLAS).unwrap(), Some(sketched));
    let shown = store.main_covers(&[ATLAS]).unwrap();
    assert_eq!(shown.get(&ATLAS).unwrap().sketch(), Some(&sketch));
    // The database refuses a sketch that is not one.
    let refused = db.execute(
        "UPDATE cover_links SET sketch = '\"/><script>' WHERE instance_id = ?1",
        [ATLAS.0],
    );
    assert!(refused.is_err());
}

#[test]
fn removing_an_outside_address_blocks_its_isbn() {
    let (_dir, store, db) = institution();
    keep(
        &store,
        looked(
            ATLAS,
            "8571647593",
            Some(FoundCover::Link(CoverLink::amazon("8571647593").unwrap())),
        ),
        at(1_800_000_000),
    );
    let before = version(&db, ATLAS);
    store
        .change(StaffId(1), CoverCommand::RemoveLink { instance: ATLAS })
        .unwrap();
    assert_eq!(store.link(ATLAS).unwrap(), None);
    assert_eq!(version(&db, ATLAS), before + 1);
    let listed = store.candidates(Some(NOVEL), 10).unwrap();
    assert!(listed[0].last.as_ref().unwrap().blocked);
    assert_eq!(listed[0].due(at(1_900_000_000)), None);
    // Nothing left to remove.
    assert_eq!(
        store.change(StaffId(1), CoverCommand::RemoveLink { instance: ATLAS }),
        Err(CoverError::Refused(CoverRefusal::UnknownCover))
    );
    // The table refuses an address on another host, whatever the code says.
    assert!(
        db.execute(
            "INSERT INTO cover_links (instance_id, source, address, found_at)
             VALUES (10, 'google', 'https://elsewhere.example/x', 0)",
            [],
        )
        .is_err()
    );
}

#[test]
fn a_partial_miss_keeps_the_address_and_is_asked_again_the_next_day() {
    let (_dir, store, _db) = institution();
    let start = 1_800_000_000;
    let link = Some(FoundCover::Link(google()));
    keep(&store, looked(ATLAS, "8571647593", link), at(start));
    // Edge case 31: a month later Google does not answer, and Amazon has nothing.
    let mut miss = looked(ATLAS, "8571647593", None);
    miss[0].partial = true;
    let month = start + 30 * 86_400;
    keep(&store, miss, at(month));
    assert_eq!(store.link(ATLAS).unwrap(), Some(google()));
    let atlas = store.candidates(Some(NOVEL), 1).unwrap().remove(0);
    assert_eq!(atlas.due(at(month + 3_600)), None);
    assert!(atlas.due(at(month + 86_400)).is_some());
    // When every source answers and none has it, the address goes (item 27).
    keep(
        &store,
        looked(ATLAS, "8571647593", None),
        at(month + 86_400),
    );
    assert_eq!(store.link(ATLAS).unwrap(), None);
}

#[test]
fn covers_are_counted_by_the_source_shown() {
    let (_dir, store, _db) = institution();
    let when = at(1_800_000_000);
    assert_eq!(
        store.tally().unwrap(),
        CoverTally {
            without: 3,
            ..CoverTally::default()
        }
    );
    keep(&store, looked(NOVEL, "0306406152", Some(found(7))), when);
    let amazon = CoverLink::amazon("8571647593").unwrap();
    let link = Some(FoundCover::Link(amazon));
    keep(&store, looked(ATLAS, "8571647593", link), when);
    let counted = CoverTally {
        open_library: 1,
        amazon: 1,
        without: 1,
        ..CoverTally::default()
    };
    assert_eq!(store.tally().unwrap(), counted);
    // A cover the library sends shows before the address, so the Instance counts as local.
    let own = CoverCommand::Add {
        instance: ATLAS,
        cover: Box::new(prepare(&png()).unwrap()),
        source: CoverSource::Local,
        first: true,
        author: Some(StaffId(1)),
        at: when,
    };
    store.change(StaffId(1), own).unwrap();
    let counted = CoverTally {
        local: 1,
        amazon: 0,
        ..counted
    };
    assert_eq!(store.tally().unwrap(), counted);
}
