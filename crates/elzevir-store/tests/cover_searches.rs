// SPDX-License-Identifier: GPL-3.0-or-later
//! The searches of covers without an ISBN, in the store (docs/specs/catalog/covers.md,
//! items 30 and 31), with fictional records and images drawn here.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::cover_lookup::FoundCover;
use elzevir_app::cover_lookup::search::{SearchCandidates, Searched};
use elzevir_app::covers::{
    ArchiveIdentifier, CoverCommand, CoverLibrary, CoverOutput, CoverSource, prepare,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;

const TALES: InstanceId = InstanceId(10);
const MANUAL: InstanceId = InstanceId(20);
const NOVEL: InstanceId = InstanceId(30);
const BARE: InstanceId = InstanceId(40);

/// Four Instances: tales and a manual searchable, a novel with an ISBN, one without a
/// publisher.
fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'cataloguing');
         INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Silva, Ana Fictícia, 1950-'),
                                                       (2, 1, 'Souza, Rui Fictício');
         INSERT INTO works (id, title) VALUES (1, 'Contos de exemplo'), (2, 'Manual de exemplo'),
                                              (3, 'Romance de exemplo'), (4, 'Sem editora');
         INSERT INTO contributions (work_id, position, agent_id, is_primary)
             VALUES (1, 1, 2, 0), (1, 2, 1, 1), (2, 1, 2, 1);
         INSERT INTO instances (id, work_id, title, publisher, date)
             VALUES (10, 1, 'Contos de exemplo', 'Editora Exemplo', '1998'),
                    (20, 2, 'Manual de exemplo', 'Editora Exemplo', '[2001?]'),
                    (30, 3, 'Romance de exemplo', 'Editora Exemplo', '2005'),
                    (40, 4, 'Sem editora', NULL, '2005');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO instance_identifiers (instance_id, position, kind, value)
         VALUES (10, 1, ?1, 'not an isbn'), (30, 1, ?1, '0-306-40615-2')",
        [i64::from(IdentifierKind::Isbn.code())],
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

fn keep(store: &ElzevirStore, results: Vec<Searched>, when: Timestamp) -> usize {
    let command = CoverCommand::Searched { results, at: when };
    match store
        .submit(WriteCommand::Cover(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Cover(CoverOutput::Looked { kept }) => kept,
        other => panic!("the searches answer how many they kept, not {other:?}"),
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
fn candidates_carry_the_four_values_and_the_first_primary_agent() {
    let (_dir, store, _db) = institution();
    let listed = store.search_candidates(None, 10).unwrap();
    let instances: Vec<InstanceId> = listed.iter().map(|c| c.instance).collect();
    // Item 30: no publisher, no search; the novel is listed but has a valid ISBN.
    assert_eq!(instances, [TALES, MANUAL, NOVEL]);
    assert_eq!(
        listed[0].author.as_deref(),
        Some("Silva, Ana Fictícia, 1950-")
    );
    assert_eq!(listed[0].isbns, ["not an isbn"]);
    let now = at(1_800_000_000);
    assert!(listed[0].due(now).is_some());
    assert!(listed[1].due(now).is_some());
    assert_eq!(listed[2].due(now), None);
    assert_eq!(
        store.search_candidates(Some(TALES), 1).unwrap()[0].instance,
        MANUAL
    );
    assert!(!listed.iter().any(|c| c.instance == BARE));
}

#[test]
fn a_found_cover_is_kept_and_a_search_is_remembered_by_its_values() {
    let (_dir, store, _db) = institution();
    let now = at(1_800_000_000);
    let listed = store.search_candidates(None, 10).unwrap();
    let tales = listed[0].due(now).unwrap();
    let manual = listed[1].due(now).unwrap();
    let kept = keep(
        &store,
        vec![
            Searched {
                instance: TALES,
                fingerprint: tales.fingerprint(),
                found: Some(found(4242)),
                partial: false,
            },
            Searched {
                instance: MANUAL,
                fingerprint: manual.fingerprint(),
                found: None,
                partial: false,
            },
        ],
        now,
    );
    assert_eq!(kept, 1);
    let covers = store.covers(TALES).unwrap();
    assert_eq!(
        covers[0].source,
        CoverSource::OpenLibrary { cover_number: 4242 }
    );
    // The tales have a cover now; the manual waits 30 days.
    let listed = store.search_candidates(None, 10).unwrap();
    assert_eq!(listed[0].instance, MANUAL);
    assert_eq!(listed[0].due(at(1_800_000_100)), None);
    assert!(listed[0].due(at(1_800_000_000 + 30 * 86_400)).is_some());
    // Item 20: removing the found cover blocks the same values for good.
    store
        .change(
            StaffId(1),
            CoverCommand::Remove {
                instance: TALES,
                cover: covers[0].id,
            },
        )
        .unwrap();
    let listed = store.search_candidates(None, 10).unwrap();
    assert_eq!(listed[0].instance, TALES);
    assert!(listed[0].last.as_ref().unwrap().blocked);
    assert_eq!(listed[0].due(at(1_900_000_000)), None);
}

#[test]
fn a_changed_value_lifts_the_block_and_a_cover_sent_meanwhile_wins() {
    let (_dir, store, db) = institution();
    let now = at(1_800_000_000);
    let tales = store.search_candidates(None, 10).unwrap()[0]
        .due(now)
        .unwrap();
    keep(
        &store,
        vec![Searched {
            instance: TALES,
            fingerprint: tales.fingerprint(),
            found: None,
            partial: false,
        }],
        now,
    );
    db.execute("UPDATE cover_searches SET blocked = 1", [])
        .unwrap();
    db.execute(
        "UPDATE instances SET publisher = 'Outra Editora' WHERE id = 10",
        [],
    )
    .unwrap();
    let again = store.search_candidates(None, 10).unwrap()[0]
        .due(now)
        .unwrap();
    assert_ne!(again.fingerprint(), tales.fingerprint());
    // The library sends a cover while the search runs: the found one is not kept.
    let own = CoverCommand::Add {
        instance: TALES,
        cover: Box::new(prepare(&png()).unwrap()),
        source: CoverSource::Local,
        first: true,
        author: Some(StaffId(1)),
        at: now,
    };
    store.change(StaffId(1), own).unwrap();
    let kept = keep(
        &store,
        vec![Searched {
            instance: TALES,
            fingerprint: again.fingerprint(),
            found: Some(found(7)),
            partial: false,
        }],
        at(1_800_000_100),
    );
    assert_eq!(kept, 0);
    assert_eq!(store.covers(TALES).unwrap().len(), 1);
    let blocked: bool = db
        .query_row("SELECT blocked FROM cover_searches", [], |row| row.get(0))
        .unwrap();
    assert!(!blocked, "new values start unblocked");
    // A removed Instance is skipped.
    assert_eq!(
        keep(
            &store,
            vec![Searched {
                instance: InstanceId(99),
                fingerprint: again.fingerprint(),
                found: Some(found(8)),
                partial: false,
            }],
            now,
        ),
        0
    );
}

#[test]
fn an_archive_cover_keeps_its_identifier_and_the_database_checks_it() {
    let (_dir, store, db) = institution();
    let now = at(1_800_000_000);
    let tales = store.search_candidates(None, 10).unwrap()[0]
        .due(now)
        .unwrap();
    let identifier = ArchiveIdentifier::parse("contosdeexemplo00silv").unwrap();
    let kept = keep(
        &store,
        vec![Searched {
            instance: TALES,
            fingerprint: tales.fingerprint(),
            partial: false,
            found: Some(FoundCover::Kept {
                cover: Box::new(prepare(&png()).unwrap()),
                source: CoverSource::InternetArchive {
                    identifier: identifier.clone(),
                },
            }),
        }],
        now,
    );
    assert_eq!(kept, 1);
    let covers = store.covers(TALES).unwrap();
    assert_eq!(
        covers[0].source,
        CoverSource::InternetArchive { identifier }
    );
    for refused in [
        "UPDATE covers SET archive_identifier = 'a/../b'",
        "UPDATE covers SET archive_identifier = NULL",
        "UPDATE covers SET source = 'local'",
    ] {
        assert!(db.execute(refused, []).is_err(), "{refused}");
    }
}
