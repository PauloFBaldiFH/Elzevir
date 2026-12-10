// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a page, in the store (docs/specs/interface/page-builder.md, item 35).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::content_images::{ImageBytes, ImageId, unused_before};
use elzevir_app::contents::{
    ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft, ContentId,
    ContentLibrary, ContentOutput, ContentText, ContentTitle, PageLinks, PageState,
};
use elzevir_app::page_document::{PageDocument, TypedBlock};
use elzevir_app::page_history::{KEPT_VERSIONS, VersionId};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;

const ANA: StaffId = StaffId(1);
const BETO: StaffId = StaffId(2);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    for (id, login) in [(1, "ana"), (2, "beto")] {
        db.execute(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (?1, ?2, 'fixture')",
            rusqlite::params![id, login],
        )
        .unwrap();
        for grant in [Permission::StaffInterface, Permission::NewsAndPages] {
            db.execute(
                "INSERT INTO staff_permissions VALUES (?1, ?2)",
                rusqlite::params![id, grant.as_str()],
            )
            .unwrap();
        }
    }
    (dir, store, db)
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

fn page() -> ContentDates {
    ContentDates::page(PageState::Published, None, None, PageLinks::default()).unwrap()
}

fn markdown(text: &str) -> ContentBody {
    ContentBody::Markdown(ContentText::new(text).unwrap())
}

fn draft(dates: ContentDates, title: &str, body: ContentBody) -> ContentDraft {
    ContentDraft {
        dates,
        title: ContentTitle::new(title).unwrap(),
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
        author: ANA,
        at: at(0),
    };
    match store.change(ANA, command).unwrap() {
        ContentOutput::Created(id) => id,
        other => panic!("{other:?}"),
    }
}

fn save(store: &ElzevirStore, id: ContentId, who: StaffId, draft: ContentDraft, second: i64) {
    let row_version = store.content(id).unwrap().unwrap().row_version;
    let command = ContentCommand::Update {
        id,
        row_version,
        draft,
        slug: None,
        author: who,
        at: at(second),
    };
    store.change(who, command).unwrap();
}

fn kept(db: &rusqlite::Connection, id: ContentId) -> i64 {
    db.query_row(
        "SELECT count(*) FROM content_versions WHERE page_id = ?1",
        [id.0],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn each_save_keeps_what_the_page_said_before_with_its_author_and_time() {
    let (_dir, store, _db) = institution();
    let id = create(&store, draft(page(), "Horário", markdown("Das 8h às 18h.")));
    let blocks = PageDocument::typed(&[TypedBlock {
        kind: "text".to_owned(),
        text: "Das 9h às 17h.".to_owned(),
        ..TypedBlock::default()
    }])
    .unwrap();
    save(
        &store,
        id,
        BETO,
        draft(
            page(),
            "Horário de funcionamento",
            ContentBody::Blocks(blocks.clone()),
        ),
        60,
    );
    save(
        &store,
        id,
        ANA,
        draft(page(), "Horário de verão", markdown("Fechado.")),
        120,
    );

    let lines = store.versions(id).unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].id > lines[1].id, "newest first");
    assert_eq!(lines[0].author.as_deref(), Some("beto"));
    assert_eq!(lines[0].saved_at, at(60));
    assert_eq!(lines[1].author.as_deref(), Some("ana"));
    assert_eq!(lines[1].saved_at, at(0));

    let newest = store.version(id, lines[0].id).unwrap().unwrap();
    assert_eq!(newest.title.as_str(), "Horário de funcionamento");
    assert_eq!(newest.body, ContentBody::Blocks(blocks));
    let oldest = store.version(id, lines[1].id).unwrap().unwrap();
    assert_eq!(oldest.title.as_str(), "Horário");
    assert_eq!(oldest.body, markdown("Das 8h às 18h."));

    // A version is read only through its own page.
    let other = create(&store, draft(page(), "Regras", markdown("Sem comida.")));
    assert_eq!(store.version(other, lines[0].id).unwrap(), None);
    assert_eq!(store.version(id, VersionId(9_999)).unwrap(), None);
}

#[test]
fn a_save_that_leaves_the_words_keeps_nothing_and_news_keep_no_history() {
    let (_dir, store, db) = institution();
    let id = create(&store, draft(page(), "Horário", markdown("Das 8h às 18h.")));
    let draft_page =
        ContentDates::page(PageState::Draft, None, None, PageLinks::default()).unwrap();
    save(
        &store,
        id,
        BETO,
        draft(draft_page, "Horário", markdown("Das 8h às 18h.")),
        60,
    );
    assert_eq!(kept(&db, id), 0);

    let news = ContentDates::news(date(2026, 12, 1), None).unwrap();
    let item = create(
        &store,
        draft(news, "Feriado", markdown("Fechado na segunda.")),
    );
    save(
        &store,
        item,
        ANA,
        draft(news, "Feriado", markdown("Fechado na terça.")),
        60,
    );
    assert_eq!(kept(&db, item), 0);
}

#[test]
fn a_page_keeps_its_last_twenty_versions_and_loses_them_when_removed() {
    let (_dir, store, db) = institution();
    let id = create(&store, draft(page(), "Horário", markdown("versão 0")));
    for n in 1..=25 {
        save(
            &store,
            id,
            ANA,
            draft(page(), "Horário", markdown(&format!("versão {n}"))),
            n,
        );
    }
    let lines = store.versions(id).unwrap();
    assert_eq!(lines.len(), KEPT_VERSIONS);
    let oldest = store
        .version(id, lines[KEPT_VERSIONS - 1].id)
        .unwrap()
        .unwrap();
    assert_eq!(oldest.body, markdown("versão 5"), "the oldest went first");
    let newest = store.version(id, lines[0].id).unwrap().unwrap();
    assert_eq!(newest.body, markdown("versão 24"));

    let row_version = store.content(id).unwrap().unwrap().row_version;
    store
        .change(ANA, ContentCommand::Remove { id, row_version })
        .unwrap();
    assert_eq!(kept(&db, id), 0);
}

#[test]
fn an_image_only_an_earlier_version_names_is_not_forgotten() {
    let (_dir, store, db) = institution();
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.push(1);
    let image = match store
        .change(
            ANA,
            ContentCommand::AddImage {
                image: ImageBytes::new(bytes).unwrap(),
                author: ANA,
                at: at(0),
            },
        )
        .unwrap()
    {
        ContentOutput::Image(ImageId(image)) => image,
        other => panic!("{other:?}"),
    };
    let id = create(
        &store,
        draft(
            page(),
            "Fachada",
            markdown(&format!("![Fachada](/media/{image})")),
        ),
    );
    save(
        &store,
        id,
        ANA,
        draft(page(), "Fachada", markdown("Sem foto.")),
        60,
    );

    let command = ContentCommand::ForgetImages {
        uploaded_before: unused_before(at(30 * 86_400)),
    };
    match store.submit(WriteCommand::Content(command)).unwrap().wait() {
        Ok(WriteOutput::Content(ContentOutput::Forgotten(removed))) => assert_eq!(removed, 0),
        other => panic!("{other:?}"),
    }
    let left: i64 = db
        .query_row("SELECT count(*) FROM content_images", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 1);
}
