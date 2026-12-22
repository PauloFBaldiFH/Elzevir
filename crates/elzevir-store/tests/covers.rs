// SPDX-License-Identifier: GPL-3.0-or-later
//! The covers of Instances in the store (docs/specs/catalog/covers.md, items 1 to 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::covers::{
    CoverCommand, CoverError, CoverFormat, CoverId, CoverLibrary, CoverOutput, CoverRefusal,
    CoverSize, CoverSource, MAX_COVERS, ShownCover, prepare,
};
use elzevir_app::opac_rules::Hiding;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;

const CATALOGUER: StaffId = StaffId(1);
const READER_DESK: StaffId = StaffId(2);
const NOVEL: InstanceId = InstanceId(10);
const ATLAS: InstanceId = InstanceId(20);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_accounts (id, login, password_hash) VALUES (2, 'bia', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'cataloguing'),
                                             (2, 'staff_interface'), (2, 'operate_desk');
         INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional novel'),
                                                          (20, 2, 'A fictional atlas');",
    )
    .unwrap();
    assert_eq!(Permission::Cataloguing.as_str(), "cataloguing");
    (dir, store, db)
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(width, height, Rgb([30, 60, 90])))
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    bytes
}

fn add_as(
    store: &ElzevirStore,
    actor: StaffId,
    instance: InstanceId,
    first: bool,
) -> Result<CoverId, CoverError> {
    let command = CoverCommand::Add {
        instance,
        cover: Box::new(prepare(&png(366, 534)).unwrap()),
        source: CoverSource::Local,
        first,
        author: Some(actor),
        at: Timestamp::from_second(1_796_000_000).unwrap(),
    };
    match store.change(actor, command)? {
        CoverOutput::Added(id) => Ok(id),
        other => {
            panic!("a new cover answers its id, not {other:?}")
        }
    }
}

fn add(store: &ElzevirStore, instance: InstanceId, first: bool) -> CoverId {
    add_as(store, CATALOGUER, instance, first).unwrap()
}

fn order(store: &ElzevirStore, instance: InstanceId) -> Vec<CoverId> {
    store
        .covers(instance)
        .unwrap()
        .into_iter()
        .map(|cover| cover.id)
        .collect()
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
fn covers_keep_their_order_and_the_first_is_the_main_one() {
    let (_dir, store, db) = institution();
    let before = version(&db, NOVEL);
    let first = add(&store, NOVEL, false);
    let second = add(&store, NOVEL, false);
    let main = add(&store, NOVEL, true);
    assert_eq!(order(&store, NOVEL), [main, first, second]);
    // Edge case 7: "Make main" on the third gives 3, 1, 2.
    store
        .change(
            CATALOGUER,
            CoverCommand::MakeMain {
                instance: NOVEL,
                cover: second,
            },
        )
        .unwrap();
    assert_eq!(order(&store, NOVEL), [second, main, first]);
    store
        .change(
            CATALOGUER,
            CoverCommand::Remove {
                instance: NOVEL,
                cover: main,
            },
        )
        .unwrap();
    assert_eq!(order(&store, NOVEL), [second, first]);
    // Item 13: the RDF export reads the same order.
    assert_eq!(
        elzevir_app::export::RecordSource::cover_ids(&store, NOVEL).unwrap(),
        [second, first]
    );
    // Item 7: every change raises the version the OPAC's cache is keyed by.
    assert_eq!(version(&db, NOVEL), before + 5);
    let atlas = add(&store, ATLAS, false);
    let mains = store.main_covers(&[NOVEL, ATLAS, InstanceId(99)]).unwrap();
    // Item 29: each main cover comes with the sketch kept beside it.
    let sketch = prepare(&png(366, 534)).unwrap().sketch().clone();
    assert_eq!(
        mains.get(&NOVEL),
        Some(&ShownCover::Kept(second, Some(sketch.clone())))
    );
    assert_eq!(
        mains.get(&ATLAS),
        Some(&ShownCover::Kept(atlas, Some(sketch)))
    );
    assert_eq!(mains.len(), 2);
    let summary = &store.covers(NOVEL).unwrap()[0];
    assert_eq!((summary.width, summary.height), (366, 534));
    assert_eq!(summary.source, CoverSource::Local);
}

#[test]
fn both_sizes_are_served_with_the_instance_s_opac_flag() {
    let (_dir, store, db) = institution();
    let cover = add(&store, NOVEL, false);
    let (image, hidden) = store.file(cover, CoverSize::Image).unwrap().unwrap();
    assert_eq!(image.format, CoverFormat::Png);
    assert_eq!(hidden, None);
    assert_eq!(image::load_from_memory(&image.bytes).unwrap().height(), 534);
    let (thumbnail, _) = store.file(cover, CoverSize::Thumbnail).unwrap().unwrap();
    assert_eq!(
        image::load_from_memory(&thumbnail.bytes).unwrap().height(),
        200
    );
    db.execute("UPDATE instances SET opac_hidden = 1 WHERE id = 10", [])
        .unwrap();
    assert_eq!(
        store.file(cover, CoverSize::Image).unwrap().unwrap().1,
        Some(Hiding::Flag)
    );
    assert_eq!(store.file(CoverId(999), CoverSize::Image).unwrap(), None);
}

#[test]
fn the_eleventh_cover_another_instance_s_cover_and_a_missing_instance_are_refused() {
    let (_dir, store, _db) = institution();
    for _ in 0..MAX_COVERS {
        add(&store, NOVEL, false);
    }
    assert_eq!(
        add_as(&store, CATALOGUER, NOVEL, false),
        Err(CoverError::Refused(CoverRefusal::Full))
    );
    let atlas = add(&store, ATLAS, false);
    assert_eq!(
        store.change(
            CATALOGUER,
            CoverCommand::Remove {
                instance: NOVEL,
                cover: atlas,
            },
        ),
        Err(CoverError::Refused(CoverRefusal::UnknownCover))
    );
    assert_eq!(
        add_as(&store, CATALOGUER, InstanceId(99), false),
        Err(CoverError::Refused(CoverRefusal::UnknownInstance))
    );
    // Removing one lets a new one in (edge case 6).
    let first = order(&store, NOVEL)[0];
    store
        .change(
            CATALOGUER,
            CoverCommand::Remove {
                instance: NOVEL,
                cover: first,
            },
        )
        .unwrap();
    assert!(add_as(&store, CATALOGUER, NOVEL, true).is_ok());
}

#[test]
fn sending_a_cover_needs_the_cataloguing_permission_and_logs_no_bytes() {
    let (_dir, store, db) = institution();
    assert!(matches!(
        add_as(&store, READER_DESK, NOVEL, false),
        Err(CoverError::Unavailable(_))
    ));
    assert!(order(&store, NOVEL).is_empty());
    add(&store, NOVEL, false);
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'covers.add'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(payload["instance"], 10);
    assert_eq!(payload["sha256"].as_str().unwrap().len(), 64);
    assert!(payload.get("cover").is_none());
}

#[test]
fn removing_an_instance_removes_its_covers() {
    let (_dir, store, db) = institution();
    add(&store, ATLAS, false);
    db.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM instances WHERE id = 20;")
        .unwrap();
    assert!(order(&store, ATLAS).is_empty());
    let kept: i64 = db
        .query_row("SELECT count(*) FROM covers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(kept, 0);
}
