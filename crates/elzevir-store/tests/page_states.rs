// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts, windows and where pages are linked, in the store
//! (docs/specs/interface/page-builder.md, items 3 to 7).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::contents::{
    ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft, ContentError,
    ContentId, ContentLibrary, ContentOutput, ContentReader, ContentRefusal, ContentText,
    ContentTitle, PageLinks, PageState,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::{Date, date};

const EDITOR: StaffId = StaffId(1);
const OPAC: ContentReader = ContentReader::Opac { patron: None };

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

fn page(state: PageState, first: Option<Date>, last: Option<Date>) -> ContentDraft {
    ContentDraft {
        dates: ContentDates::page(state, first, last, PageLinks::default()).unwrap(),
        title: ContentTitle::new("Clube de leitura").unwrap(),
        body: ContentBody::Markdown(ContentText::new("Encontros na última quinta-feira.").unwrap()),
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

fn set_state(
    store: &ElzevirStore,
    id: ContentId,
    row_version: i64,
    state: PageState,
) -> Result<ContentOutput, ContentError> {
    store.change(
        EDITOR,
        ContentCommand::SetPageState {
            id,
            row_version,
            state,
        },
    )
}

fn seen(store: &ElzevirStore, today: Date) -> Vec<ContentId> {
    store
        .visible(OPAC, today)
        .unwrap()
        .into_iter()
        .map(|content| content.id)
        .collect()
}

#[test]
fn a_draft_is_seen_once_published_and_hidden_again_when_returned_to_draft() {
    let (_dir, store, db) = institution();
    let today = date(2026, 12, 6);
    let id = create(&store, page(PageState::Draft, None, None));
    assert!(seen(&store, today).is_empty());
    assert!(matches!(
        set_state(&store, id, 1, PageState::Published),
        Ok(ContentOutput::Done)
    ));
    assert_eq!(seen(&store, today), [id]);
    let stored = store.content(id).unwrap().unwrap();
    assert_eq!(stored.row_version, 2);
    // Only the state changed.
    assert_eq!(
        stored.draft.dates,
        ContentDates::page(PageState::Published, None, None, PageLinks::default()).unwrap()
    );
    // A version that changed meanwhile is refused.
    assert_eq!(
        set_state(&store, id, 1, PageState::Draft).unwrap_err(),
        ContentError::Refused(ContentRefusal::Stale)
    );
    set_state(&store, id, 2, PageState::Draft).unwrap();
    assert!(seen(&store, today).is_empty());
    let audited: Vec<String> = db
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'content.%' ORDER BY rowid")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        audited,
        ["content.save", "content.publish", "content.unpublish"]
    );
}

#[test]
fn a_published_page_is_seen_only_within_its_window() {
    let (_dir, store, _db) = institution();
    let (first, last) = (date(2026, 12, 10), date(2026, 12, 20));
    let id = create(&store, page(PageState::Published, Some(first), Some(last)));
    assert!(seen(&store, date(2026, 12, 9)).is_empty());
    assert_eq!(seen(&store, first), [id]);
    assert_eq!(seen(&store, last), [id]);
    assert!(seen(&store, date(2026, 12, 21)).is_empty());
    let stored = store.content(id).unwrap().unwrap();
    assert_eq!(
        stored.draft.dates,
        ContentDates::page(
            PageState::Published,
            Some(first),
            Some(last),
            PageLinks::default()
        )
        .unwrap()
    );
}

#[test]
fn only_a_page_has_a_state_to_change() {
    let (_dir, store, _db) = institution();
    let mut news = page(PageState::Draft, None, None);
    news.dates = ContentDates::news(date(2026, 12, 1), None).unwrap();
    let id = create(&store, news);
    assert_eq!(
        set_state(&store, id, 1, PageState::Published).unwrap_err(),
        ContentError::Refused(ContentRefusal::NotFound)
    );
    assert_eq!(
        set_state(&store, ContentId(99), 1, PageState::Published).unwrap_err(),
        ContentError::Refused(ContentRefusal::NotFound)
    );
}

#[test]
fn where_a_page_is_linked_is_kept() {
    let (_dir, store, _db) = institution();
    let mut draft = page(PageState::Published, None, None);
    let links = PageLinks {
        home: false,
        footer: true,
    };
    draft.dates = ContentDates::page(PageState::Published, None, None, links).unwrap();
    let id = create(&store, draft);
    let stored = store.content(id).unwrap().unwrap();
    assert_eq!(stored.draft.dates.links(), links);
}
