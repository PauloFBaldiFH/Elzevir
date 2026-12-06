// SPDX-License-Identifier: GPL-3.0-or-later
//! News and pages in the store (docs/specs/interface/news-and-pages.md, items 1 to 7).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::contents::{
    ContentAudience, ContentCommand, ContentDates, ContentDraft, ContentError, ContentId,
    ContentLibrary, ContentOutput, ContentRefusal, ContentText, ContentTitle, MAX_CONTENTS,
    Position,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;

const EDITOR: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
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

fn branch(store: &ElzevirStore, name: &str) -> BranchId {
    let created = store
        .submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: name.to_owned(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = created else {
        panic!("expected a branch, got {created:?}")
    };
    branch
}

fn draft(title: &str, dates: ContentDates) -> ContentDraft {
    ContentDraft {
        dates,
        title: ContentTitle::new(title).unwrap(),
        text: ContentText::new("Fechados de **24 a 26**.").unwrap(),
        audience: ContentAudience::Opac,
        branch: None,
        position: None,
    }
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

fn create(store: &ElzevirStore, draft: ContentDraft) -> Result<ContentId, ContentError> {
    let command = ContentCommand::Create {
        draft,
        author: EDITOR,
        at: at(0),
    };
    match store.change(EDITOR, command)? {
        ContentOutput::Created(id) => Ok(id),
        ContentOutput::Done => panic!("a creation answers its id"),
    }
}

fn news(day: i8) -> ContentDates {
    ContentDates::news(date(2026, 12, day), Some(date(2026, 12, 31))).unwrap()
}

#[test]
fn a_content_is_kept_whole_read_in_order_and_audited() {
    let (_dir, store, db) = institution();
    let main = branch(&store, "Biblioteca Central");
    let mut pinned = draft("Horário", ContentDates::Page);
    pinned.position = Some(Position::new(1).unwrap());
    pinned.audience = ContentAudience::Both;
    pinned.branch = Some(main);
    let page = create(&store, pinned.clone()).unwrap();
    let older = create(&store, draft("Inventário", news(1))).unwrap();
    let newer = create(&store, draft("Fim de ano", news(5))).unwrap();
    let stored = store.content(page).unwrap().unwrap();
    assert_eq!(stored.draft, pinned);
    assert_eq!(stored.author.as_deref(), Some("ana"));
    assert_eq!(stored.updated_at, at(0));
    assert_eq!(stored.row_version, 1);
    let listed: Vec<ContentId> = store
        .contents()
        .unwrap()
        .into_iter()
        .map(|content| content.id)
        .collect();
    assert_eq!(listed, [page, newer, older]);
    let audited: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'content.save'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audited, 3);
}

#[test]
fn an_edit_needs_the_version_it_read_and_a_removal_too() {
    let (_dir, store, _db) = institution();
    let id = create(&store, draft("Horário", news(1))).unwrap();
    let update = |row_version, title: &str| ContentCommand::Update {
        id,
        row_version,
        draft: draft(title, ContentDates::Page),
        author: EDITOR,
        at: at(60),
    };
    assert_eq!(
        store.change(EDITOR, update(1, "Horário de verão")),
        Ok(ContentOutput::Done)
    );
    let stored = store.content(id).unwrap().unwrap();
    assert_eq!(stored.row_version, 2);
    assert_eq!(stored.draft.title.as_str(), "Horário de verão");
    assert_eq!(stored.draft.dates, ContentDates::Page);
    assert_eq!(stored.updated_at, at(60));
    assert_eq!(
        store.change(EDITOR, update(1, "Outro")),
        Err(ContentError::Refused(ContentRefusal::Stale))
    );
    let remove = |row_version| ContentCommand::Remove { id, row_version };
    assert_eq!(
        store.change(EDITOR, remove(1)),
        Err(ContentError::Refused(ContentRefusal::Stale))
    );
    assert_eq!(store.change(EDITOR, remove(2)), Ok(ContentOutput::Done));
    assert_eq!(store.content(id).unwrap(), None);
    assert_eq!(
        store.change(EDITOR, remove(2)),
        Err(ContentError::Refused(ContentRefusal::NotFound))
    );
}

#[test]
fn an_unknown_branch_is_refused_and_a_used_branch_cannot_go() {
    let (_dir, store, db) = institution();
    let mut elsewhere = draft("Horário", ContentDates::Page);
    elsewhere.branch = Some(BranchId(99));
    assert_eq!(
        create(&store, elsewhere),
        Err(ContentError::Refused(ContentRefusal::UnknownBranch))
    );
    let main = branch(&store, "Biblioteca Central");
    let mut here = draft("Horário", ContentDates::Page);
    here.branch = Some(main);
    create(&store, here).unwrap();
    assert!(
        db.execute("DELETE FROM branches WHERE id = ?1", [main.0])
            .is_err()
    );
}

#[test]
fn the_institution_keeps_at_most_five_thousand_contents() {
    let (_dir, store, db) = institution();
    let room = i64::try_from(MAX_CONTENTS).unwrap() - 1;
    db.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         INSERT INTO contents (kind, title, body, audience, updated_at)
         SELECT 'page', 'Página ' || i, 'x', 'opac', 0 FROM n",
        [room],
    )
    .unwrap();
    create(&store, draft("Última", ContentDates::Page)).unwrap();
    assert_eq!(
        create(&store, draft("Demais", ContentDates::Page)),
        Err(ContentError::Refused(ContentRefusal::Full))
    );
}

#[test]
fn the_database_refuses_days_on_a_page_and_a_news_item_without_its_day() {
    let (_dir, _store, db) = institution();
    for (kind, published) in [("page", Some("2026-12-05")), ("news", None)] {
        let inserted = db.execute(
            "INSERT INTO contents (kind, title, body, audience, published_on, updated_at)
             VALUES (?1, 't', 'x', 'opac', ?2, 0)",
            rusqlite::params![kind, published],
        );
        assert!(inserted.is_err(), "{kind}");
    }
}
