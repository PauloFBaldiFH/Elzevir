// SPDX-License-Identifier: GPL-3.0-or-later
//! The images of news and pages in the store (docs/specs/interface/news-and-pages.md,
//! items 17 to 19).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::content_images::{ImageBytes, ImageId, ImageType, MAX_IMAGES, unused_before};
use elzevir_app::contents::{
    ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft, ContentError,
    ContentLibrary, ContentOutput, ContentRefusal, ContentText, ContentTitle,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const EDITOR: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture')",
        [],
    )
    .unwrap();
    for grant in [Permission::StaffInterface, Permission::NewsAndPages] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (1, ?1)",
            [grant.as_str()],
        )
        .unwrap();
    }
    (dir, store, db)
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

fn png(tail: u8) -> ImageBytes {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.push(tail);
    ImageBytes::new(bytes).unwrap()
}

fn add(store: &ElzevirStore, image: ImageBytes, second: i64) -> Result<ImageId, ContentError> {
    let command = ContentCommand::AddImage {
        image,
        author: EDITOR,
        at: at(second),
    };
    match store.change(EDITOR, command)? {
        ContentOutput::Image(id) => Ok(id),
        other => panic!("an image answers its id, not {other:?}"),
    }
}

fn forget(store: &ElzevirStore, now: Timestamp) -> usize {
    let command = ContentCommand::ForgetImages {
        uploaded_before: unused_before(now),
    };
    match store.submit(WriteCommand::Content(command)).unwrap().wait() {
        Ok(WriteOutput::Content(ContentOutput::Forgotten(removed))) => removed,
        other => panic!("expected a count, got {other:?}"),
    }
}

#[test]
fn an_image_is_kept_once_served_whole_and_audited_without_its_bytes() {
    let (_dir, store, db) = institution();
    let first = add(&store, png(1), 0).unwrap();
    assert_eq!(add(&store, png(1), 5).unwrap(), first);
    let second = add(&store, png(2), 5).unwrap();
    assert_ne!(first, second);
    let served = store.image(first).unwrap().unwrap();
    assert_eq!(served.kind, ImageType::Png);
    assert_eq!(served.bytes, png(1).bytes());
    assert!(store.image(ImageId(99)).unwrap().is_none());
    let (kind, command): (String, String) = db
        .query_row(
            "SELECT kind, command FROM audit_log WHERE kind = 'content.image' LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kind, "content.image");
    assert!(command.contains(png(1).sha256()), "{command}");
    assert!(command.len() < 200, "{command}");
}

#[test]
fn an_unused_image_goes_after_a_day_and_a_mentioned_one_stays() {
    let (_dir, store, _db) = institution();
    let used = add(&store, png(1), 0).unwrap();
    let unused = add(&store, png(2), 0).unwrap();
    let fresh = add(&store, png(3), 86_000).unwrap();
    let draft = ContentDraft {
        dates: ContentDates::listed_page(),
        title: ContentTitle::new("Horário").unwrap(),
        body: ContentBody::Markdown(
            ContentText::new(&format!("![Fachada]({})", used.url())).unwrap(),
        ),
        audience: ContentAudience::Opac,
        branch: None,
        position: None,
    };
    let create = ContentCommand::Create {
        draft,
        slug: None,
        author: EDITOR,
        at: at(0),
    };
    store.change(EDITOR, create).unwrap();
    // Before a day has passed nothing goes, mentioned or not (spec, edge case 13).
    assert_eq!(forget(&store, at(86_399)), 0);
    assert_eq!(forget(&store, at(86_401)), 1);
    assert!(store.image(unused).unwrap().is_none());
    assert!(store.image(used).unwrap().is_some());
    assert!(store.image(fresh).unwrap().is_some());
    assert_eq!(forget(&store, at(200_000)), 1);
    assert!(store.image(fresh).unwrap().is_none());
    assert!(store.image(used).unwrap().is_some());
}

#[test]
fn the_institution_keeps_at_most_ten_thousand_images() {
    let (_dir, store, db) = institution();
    db.execute_batch("BEGIN").unwrap();
    for number in 0..MAX_IMAGES {
        db.execute(
            "INSERT INTO content_images (sha256, media_type, bytes, uploaded_at)
             VALUES (printf('%064x', ?1), 'image/png', x'00', 0)",
            [i64::try_from(number).unwrap()],
        )
        .unwrap();
    }
    db.execute_batch("COMMIT").unwrap();
    assert_eq!(
        add(&store, png(1), 0),
        Err(ContentError::Refused(ContentRefusal::ImagesFull))
    );
}

#[test]
fn the_database_refuses_another_kind_of_file_and_an_empty_one() {
    let (_dir, _store, db) = institution();
    let insert = |media_type: &str, bytes: &[u8]| {
        db.execute(
            "INSERT INTO content_images (sha256, media_type, bytes, uploaded_at)
             VALUES (printf('%064x', random()), ?1, ?2, 0)",
            rusqlite::params![media_type, bytes],
        )
    };
    assert!(insert("image/svg+xml", b"<svg/>").is_err());
    assert!(insert("image/png", b"").is_err());
    assert!(insert("image/png", b"x").is_ok());
}

/// A page in blocks whose block 2 is a Hero showing `image`.
fn hero_page(image: ImageId) -> ContentDraft {
    use elzevir_app::page_document::{BlockType, PageDocument, TypedBlock};
    let text = TypedBlock {
        kind: "text".to_owned(),
        text: "Bem-vindos.".to_owned(),
        ..TypedBlock::default()
    };
    let hero = TypedBlock {
        title: "Biblioteca Vila Aurora".to_owned(),
        image: image.url(),
        ..TypedBlock::empty(BlockType::Hero)
    };
    ContentDraft {
        dates: ContentDates::listed_page(),
        title: ContentTitle::new("Início").unwrap(),
        body: ContentBody::Blocks(PageDocument::typed(&[text, hero]).unwrap()),
        audience: ContentAudience::Opac,
        branch: None,
        position: None,
    }
}

#[test]
fn a_block_image_is_kept_and_one_the_server_lacks_is_refused() {
    let (_dir, store, _db) = institution();
    let shown = add(&store, png(1), 0).unwrap();
    // A Hero's image that no longer exists is refused by its block (page-builder.md,
    // item 13; edge case 12).
    let missing = ContentCommand::Create {
        draft: hero_page(ImageId(99)),
        slug: None,
        author: EDITOR,
        at: at(0),
    };
    assert!(matches!(
        store.change(EDITOR, missing),
        Err(ContentError::Refused(ContentRefusal::MissingImage {
            block: 2
        }))
    ));
    let create = ContentCommand::Create {
        draft: hero_page(shown),
        slug: None,
        author: EDITOR,
        at: at(0),
    };
    store.change(EDITOR, create).unwrap();
    // An image used only in a block is not removed by the hourly run.
    assert_eq!(forget(&store, at(200_000)), 0);
    assert!(store.image(shown).unwrap().is_some());
}
