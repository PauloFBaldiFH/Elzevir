// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own style kept on SQLite (docs/specs/interface/library-style.md, items 11,
//! 12 and 15).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::appearance::{
    AppearanceCommand, AppearanceError, AppearanceRefusal, AppearanceSettings,
};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::content_images::ImageBytes;
use elzevir_app::contents::ContentCommand;
use elzevir_app::library_style::{MAX_FORMER_STYLES, StyleBook, StyleCommand, StyleSource};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const CHIEF: StaffId = StaffId(1);

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn library() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "chief".into(),
            password_hash: "not a hash".into(),
            permissions: [Permission::StaffInterface, Permission::OpacStyle].into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    (dir, store)
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + second).unwrap()
}

fn send(store: &ElzevirStore, command: StyleCommand) -> Result<(), AppearanceError> {
    store
        .change(CHIEF, AppearanceCommand::Style(command))
        .map(drop)
}

fn publish(source: &str, row_version: i64) -> StyleCommand {
    StyleCommand::Publish {
        source: StyleSource::new(source).unwrap(),
        row_version,
        author: CHIEF,
        at: at(row_version),
    }
}

fn draft(source: &str, row_version: i64) -> StyleCommand {
    StyleCommand::Draft {
        source: StyleSource::new(source).unwrap(),
        row_version,
    }
}

#[test]
fn a_style_is_a_draft_then_shown_then_among_the_earlier_ones() {
    let (dir, store) = library();
    let first = store.style().unwrap();
    assert_eq!((first.written(), first.row_version), (None, 1));

    send(&store, draft("page { background: #eee }", 1)).unwrap();
    let kept = store.style().unwrap();
    assert!(kept.shown.is_none());
    assert_eq!(
        kept.written().unwrap().as_str(),
        "page { background: #eee }"
    );

    send(&store, publish("page { background: #ddd }", 2)).unwrap();
    send(&store, publish("page { background: #ccc }", 3)).unwrap();
    // What was read before someone else published is refused, whatever it asks.
    for stale in [
        draft("x", 3),
        publish("x", 3),
        StyleCommand::TakeOff { row_version: 3 },
    ] {
        assert_eq!(
            send(&store, stale),
            Err(AppearanceError::Refused(AppearanceRefusal::Stale))
        );
    }
    drop(store);
    let store = open(&dir);
    let now = store.style().unwrap();
    assert_eq!(now.draft, None);
    assert_eq!(now.shown.unwrap().1.as_str(), "page { background: #ccc }");
    let former = store.former_styles().unwrap();
    assert_eq!(former.len(), 2);
    assert_eq!(
        (former[1].at, former[1].author.as_deref()),
        (at(2), Some("chief"))
    );
    let earlier = store.former_style(former[1].id).unwrap().unwrap();
    assert_eq!(earlier.as_str(), "page { background: #ddd }");

    send(&store, StyleCommand::TakeOff { row_version: 4 }).unwrap();
    assert_eq!(store.style().unwrap().shown, None);
    // An empty style is none, and is not kept among the published ones.
    send(&store, publish("  ", 5)).unwrap();
    assert_eq!(store.style().unwrap().shown, None);
    assert_eq!(store.former_styles().unwrap().len(), 2);
}

#[test]
fn only_the_latest_styles_are_kept_and_the_audit_has_no_text() {
    let (_dir, store) = library();
    let many = i64::try_from(MAX_FORMER_STYLES).unwrap() + 2;
    for version in 1..=many {
        send(
            &store,
            publish(&format!("page {{ color: {version} }}"), version),
        )
        .unwrap();
    }
    let former = store.former_styles().unwrap();
    assert_eq!(former.len(), MAX_FORMER_STYLES);
    assert_eq!(former[0].id.0, many);
    let audited: String = store
        .readers()
        .read(|connection| {
            connection.query_row(
                "SELECT group_concat(command) FROM audit_log WHERE kind = 'library_style.publish'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert!(
        audited.contains("bytes") && !audited.contains("color"),
        "{audited}"
    );
}

#[test]
fn the_images_of_a_style_stay_and_the_others_go() {
    let (_dir, store) = library();
    let image = |byte: u8| {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.push(byte);
        ImageBytes::new(bytes).unwrap()
    };
    for byte in 1..=2 {
        let logo = elzevir_app::appearance::LogoImage::new(image(byte)).unwrap();
        store
            .submit(WriteCommand::Appearance(AppearanceCommand::SetLogo {
                image: logo,
                author: CHIEF,
                at: at(0),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store
        .submit(WriteCommand::Appearance(AppearanceCommand::RemoveLogo))
        .unwrap()
        .wait()
        .unwrap();
    send(
        &store,
        publish("page { background-image: url(/media/2) }", 1),
    )
    .unwrap();
    send(&store, publish("page { background: white }", 2)).unwrap();
    store
        .submit(WriteCommand::Content(ContentCommand::ForgetImages {
            uploaded_before: at(100),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let left: Vec<i64> = store
        .readers()
        .read(|connection| {
            connection
                .prepare("SELECT id FROM content_images")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()
        })
        .unwrap();
    assert_eq!(left, [2], "an earlier style can come back, with its image");
}
