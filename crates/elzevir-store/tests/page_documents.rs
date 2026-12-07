// SPDX-License-Identifier: GPL-3.0-or-later
//! Pages written as blocks, in the store (docs/specs/interface/page-builder.md, items 10,
//! 11 and 17).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::contents::{
    BlockPlace, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentFormat, ContentId, ContentLibrary, ContentOutput, ContentText, ContentTitle, PageLinks,
    PageState,
};
use elzevir_app::page_document::{PageDocument, TypedBlock};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;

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

fn text(text: &str) -> TypedBlock {
    TypedBlock {
        kind: "text".to_owned(),
        text: text.to_owned(),
        ..TypedBlock::default()
    }
}

fn draft(dates: ContentDates, body: ContentBody) -> ContentDraft {
    ContentDraft {
        dates,
        title: ContentTitle::new("Horário de funcionamento").unwrap(),
        body,
        audience: ContentAudience::Opac,
        branch: None,
        position: None,
    }
}

fn create(store: &ElzevirStore, draft: ContentDraft) -> ContentId {
    let command = ContentCommand::Create {
        draft,
        slug: None,
        author: EDITOR,
        at: Timestamp::from_second(1_796_000_000).unwrap(),
    };
    match store.change(EDITOR, command).unwrap() {
        ContentOutput::Created(id) => id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_page_in_blocks_is_kept_as_its_document_and_read_back() {
    let (_dir, store, db) = institution();
    let page = ContentDates::page(PageState::Published, None, None, PageLinks::default()).unwrap();
    let document =
        PageDocument::typed(&[text("## Semana"), text("Segunda a sexta, das 8h às 18h.")]).unwrap();
    let id = create(&store, draft(page, ContentBody::Blocks(document.clone())));
    let stored = store.content(id).unwrap().unwrap();
    assert_eq!(stored.draft.body, ContentBody::Blocks(document));
    let (format, body): (String, String) = db
        .query_row(
            "SELECT format, body FROM contents WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(format, "blocks");
    assert!(
        body.starts_with(r#"{"v":1,"blocks":[{"type":"text""#),
        "{body}"
    );
    // Rewritten in Markdown, it is Markdown again.
    let markdown = ContentBody::Markdown(ContentText::new("Fechada aos domingos.").unwrap());
    store
        .change(
            EDITOR,
            ContentCommand::Update {
                id,
                row_version: 1,
                draft: draft(page, markdown.clone()),
                slug: None,
                author: EDITOR,
                at: Timestamp::from_second(1_796_000_100).unwrap(),
            },
        )
        .unwrap();
    let stored = store.content(id).unwrap().unwrap();
    assert_eq!(stored.draft.body, markdown);
    assert_eq!(stored.draft.body.format(), ContentFormat::Markdown);
}

#[test]
fn the_database_takes_blocks_only_for_a_page_and_only_as_json() {
    let (_dir, store, db) = institution();
    let news = ContentDates::news(date(2026, 12, 1), None).unwrap();
    let id = create(
        &store,
        draft(
            news,
            ContentBody::Markdown(ContentText::new("Recesso.").unwrap()),
        ),
    );
    // A news item written before blocks stays Markdown.
    let format: String = db
        .query_row("SELECT format FROM contents WHERE id = ?1", [id.0], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(format, "markdown");
    let blocks = r#"{"v":1,"blocks":[{"type":"text","text":"x"}]}"#;
    assert!(
        db.execute(
            "UPDATE contents SET format = 'blocks', body = ?2 WHERE id = ?1",
            rusqlite::params![id.0, blocks],
        )
        .is_err()
    );
    let page = create(
        &store,
        draft(
            ContentDates::listed_page(),
            ContentBody::Markdown(ContentText::new("x").unwrap()),
        ),
    );
    for (format, body) in [("blocks", "not json"), ("html", "<p>x</p>")] {
        assert!(
            db.execute(
                "UPDATE contents SET format = ?2, body = ?3 WHERE id = ?1",
                rusqlite::params![page.0, format, body],
            )
            .is_err(),
            "{format}"
        );
    }
    db.execute(
        "UPDATE contents SET format = 'blocks', body = ?2 WHERE id = ?1",
        rusqlite::params![page.0, blocks],
    )
    .unwrap();
    assert!(matches!(
        store.content(page).unwrap().unwrap().draft.body,
        ContentBody::Blocks(_)
    ));
}

#[test]
fn the_database_takes_blocks_in_the_home_areas_and_the_footer_only() {
    // docs/specs/interface/page-builder.md, item 32 (migration 145).
    let (_dir, store, db) = institution();
    let blocks = r#"{"v":1,"blocks":[{"type":"text","text":"x"}]}"#;
    for (place, takes) in [
        (BlockPlace::OpacHome, true),
        (BlockPlace::StaffHome, true),
        (BlockPlace::OpacFooter, true),
        (BlockPlace::OpacSignIn, false),
        (BlockPlace::StaffSignIn, false),
    ] {
        let mut entry = draft(
            ContentDates::Block(place),
            ContentBody::Markdown(ContentText::new("x").unwrap()),
        );
        entry.audience = place.audience();
        let id = create(&store, entry);
        let changed = db.execute(
            "UPDATE contents SET format = 'blocks', body = ?2 WHERE id = ?1",
            rusqlite::params![id.0, blocks],
        );
        assert_eq!(changed.is_ok(), takes, "{place:?}");
    }
}
