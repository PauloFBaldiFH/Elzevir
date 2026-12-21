// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's local covers written by the switch (docs/specs/catalog/covers.md, items 14 to
//! 16), with fictional records and images drawn here.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::covers::{CoverCommand, CoverLibrary, CoverOutput, CoverSource, prepare};
use elzevir_app::koha_migration::{
    CoverLeftover, KohaCover, KohaCoversBatch, KohaCoversMigrated, plan,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, MatchRule};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;

const CATALOGUER: StaffId = StaffId(1);
const NOVEL: InstanceId = InstanceId(10);
const ATLAS: InstanceId = InstanceId(20);

/// Three Instances that came from Koha's records 501, 502 and 503.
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
    let rule = MatchRule::KohaBiblionumber.code();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id)
         VALUES (?1, '501', 10), (?1, '502', 20), (?1, '503', 30)",
        [rule],
    )
    .unwrap();
    (dir, store, db)
}

/// A PNG whose width tells the covers apart.
fn png(width: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(width, 50, Rgb([30, 60, 90])))
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    bytes
}

fn cover(koha_id: u64, biblionumber: u64, width: u32) -> KohaCover {
    KohaCover {
        koha_id,
        biblionumber,
        cover: prepare(&png(width)).unwrap(),
    }
}

fn switch(store: &ElzevirStore, covers: Vec<KohaCover>) -> KohaCoversMigrated {
    let command = CoverCommand::MigrateKoha {
        batch: Box::new(KohaCoversBatch { covers }),
        at: Timestamp::from_second(1_796_000_000).unwrap(),
    };
    match store.change(CATALOGUER, command).unwrap() {
        CoverOutput::KohaMigrated(done) => done,
        other => panic!("the switch answers what it did, not {other:?}"),
    }
}

/// The widths of the Instance's covers, main cover first.
fn widths(store: &ElzevirStore, instance: InstanceId) -> Vec<u32> {
    store
        .covers(instance)
        .unwrap()
        .into_iter()
        .map(|cover| cover.width)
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
fn covers_come_to_the_instance_their_record_became_in_order() {
    let (_dir, store, db) = institution();
    let before = version(&db, NOVEL);
    let done = switch(
        &store,
        vec![
            cover(3, 501, 31),
            cover(9, 501, 39),
            cover(4, 502, 34),
            cover(7, 999, 37),
        ],
    );
    assert_eq!(
        done,
        KohaCoversMigrated {
            added: 3,
            instances: 2,
            replaced: 0,
            no_record: 1,
            too_many: 0,
        }
    );
    assert_eq!(widths(&store, NOVEL), [31, 39]);
    assert_eq!(widths(&store, ATLAS), [34]);
    assert!(
        store
            .covers(NOVEL)
            .unwrap()
            .iter()
            .all(|cover| cover.source == CoverSource::Local)
    );
    assert!(version(&db, NOVEL) > before);
    let keys: i64 = db
        .query_row("SELECT count(*) FROM koha_keys WHERE kind = 8", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(keys, 3);
}

#[test]
fn switching_again_replaces_koha_s_covers_and_keeps_the_library_s() {
    let (_dir, store, _db) = institution();
    switch(&store, vec![cover(3, 501, 31), cover(9, 501, 39)]);
    let own = CoverCommand::Add {
        instance: NOVEL,
        cover: Box::new(prepare(&png(55)).unwrap()),
        source: CoverSource::Local,
        first: false,
        author: Some(CATALOGUER),
        at: Timestamp::from_second(1_796_000_100).unwrap(),
    };
    store.change(CATALOGUER, own).unwrap();
    assert_eq!(widths(&store, NOVEL), [31, 39, 55]);
    let done = switch(&store, vec![cover(9, 501, 49)]);
    assert_eq!((done.added, done.replaced), (1, 2));
    // The library's cover stays and becomes the main one; Koha's come after it.
    assert_eq!(widths(&store, NOVEL), [55, 49]);
    // A switch without covers removes the ones Koha brought before.
    let done = switch(&store, Vec::new());
    assert_eq!((done.added, done.replaced), (0, 1));
    assert_eq!(widths(&store, NOVEL), [55]);
}

#[test]
fn covers_past_ten_are_left_out() {
    let (_dir, store, _db) = institution();
    let covers = (1..=12).map(|n| cover(n, 502, 20 + u32::try_from(n).unwrap()));
    let done = switch(&store, covers.collect());
    assert_eq!((done.added, done.too_many), (10, 2));
    assert_eq!(widths(&store, ATLAS).first(), Some(&21));
    assert_eq!(widths(&store, ATLAS).last(), Some(&30));
}

#[test]
fn the_switch_needs_the_cataloguing_permission() {
    let (_dir, store, db) = institution();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (2, 'bia', 'fixture');
         INSERT INTO staff_permissions VALUES (2, 'staff_interface'), (2, 'operate_desk');",
    )
    .unwrap();
    let command = CoverCommand::MigrateKoha {
        batch: Box::new(KohaCoversBatch {
            covers: vec![cover(3, 501, 31)],
        }),
        at: Timestamp::from_second(1_796_000_000).unwrap(),
    };
    assert!(store.change(StaffId(2), command).is_err());
    assert!(widths(&store, NOVEL).is_empty());
}

/// The sizes the oracle recorded for each record's `cover_images`, in Koha's order.
fn recorded_order(fixture: &str, record: u64) -> Vec<(u32, u32)> {
    let line = fixture
        .lines()
        .find_map(|line| line.strip_prefix(&format!("-- record {record} cover_images: ")))
        .unwrap();
    line.split(',')
        .map(|cover| {
            let (_, size) = cover.split_once(':').unwrap();
            let (width, height) = size.split_once('x').unwrap();
            (width.parse().unwrap(), height.parse().unwrap())
        })
        .collect()
}

#[test]
fn the_covers_come_in_the_order_koha_shows_them() {
    // covers.md, section 4: recorded on the oracle, inside a transaction undone at the end.
    let fixture = include_str!("data/koha-covers-oracle.sql");
    let plan = plan(
        fixture.as_bytes(),
        jiff::civil::date(2026, 12, 6),
        &jiff::tz::TimeZone::UTC,
    )
    .unwrap();
    let (batch, read) = plan.covers_batch();
    // Cover 4 names only the Item; cover 1 names the Item and its record, as Koha's upload
    // tool writes it, and Koha lists it with the record's.
    assert_eq!(read.left.get(&CoverLeftover::ItemOnly), Some(&1));
    assert_eq!(read.item_covers, 1);
    let (_dir, store, _db) = institution();
    store
        .change(
            CATALOGUER,
            CoverCommand::MigrateKoha {
                batch: Box::new(batch),
                at: Timestamp::from_second(1_796_000_000).unwrap(),
            },
        )
        .unwrap();
    for (record, instance) in [(501, NOVEL), (502, ATLAS), (503, InstanceId(30))] {
        let sizes: Vec<(u32, u32)> = store
            .covers(instance)
            .unwrap()
            .into_iter()
            .map(|cover| (cover.width, cover.height))
            .collect();
        assert_eq!(sizes, recorded_order(fixture, record), "record {record}");
    }
}
