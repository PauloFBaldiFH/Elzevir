// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages' search index fed from the store (docs/specs/interface/page-builder.md,
//! item 34): each change to the contents leaves one effect, and only published OPAC pages
//! are indexed, by their title and the texts readers see.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;

use elzevir_app::contents::{
    BlockPlace, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentId, ContentLibrary, ContentOutput, ContentText, ContentTitle, PageLinks, PageState,
};
use elzevir_app::page_document::PageDocument;
use elzevir_app::page_search::{PageIndex, index_pages_until};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_search::PagesIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;

const EDITOR: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore) {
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
    (dir, store)
}

fn markdown(text: &str) -> ContentBody {
    ContentBody::Markdown(ContentText::new(text).unwrap())
}

fn page(state: PageState) -> ContentDates {
    ContentDates::page(state, None, None, PageLinks::default()).unwrap()
}

fn create(
    store: &ElzevirStore,
    title: &str,
    dates: ContentDates,
    audience: ContentAudience,
    body: ContentBody,
) -> ContentId {
    let draft = ContentDraft {
        dates,
        title: ContentTitle::new(title).unwrap(),
        body,
        audience,
        branch: None,
        position: None,
    };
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

fn indexed(store: &ElzevirStore, index: &PagesIndex) {
    let batch = NonZeroUsize::new(100).unwrap();
    index_pages_until(store, store, index, batch, || false).unwrap();
}

fn found(index: &PagesIndex, text: &str) -> Vec<i64> {
    index
        .find_pages(text)
        .unwrap()
        .into_iter()
        .map(|id| id.0)
        .collect()
}

#[test]
fn only_published_opac_pages_are_found_by_what_readers_see() {
    let (_dir, store) = institution();
    let opac = ContentAudience::Opac;
    let hours = create(
        &store,
        "Horário",
        page(PageState::Published),
        opac,
        markdown("Aberta de **segunda** a sexta."),
    );
    let document = PageDocument::from_json(
        r#"{"v":1,"blocks":[{"type":"hero","title":"Sala de estudo","subtitle":"Mesas e tomadas","tone":"dark","height":"compact","buttons":[{"label":"Reservar mesa","to":{"kind":"path","path":"/reserva-secreta"}}]}]}"#,
    )
    .unwrap();
    let room = create(
        &store,
        "Espaços",
        page(PageState::Published),
        ContentAudience::Both,
        ContentBody::Blocks(document),
    );
    create(
        &store,
        "Rascunho de segunda",
        page(PageState::Draft),
        opac,
        markdown("x"),
    );
    create(
        &store,
        "Plantão de segunda",
        page(PageState::Published),
        ContentAudience::Staff,
        markdown("x"),
    );
    create(
        &store,
        "Recesso de segunda",
        ContentDates::news(date(2026, 1, 1), None).unwrap(),
        opac,
        markdown("x"),
    );
    create(
        &store,
        "Entrada",
        ContentDates::Block(BlockPlace::OpacHome),
        opac,
        markdown("Bem-vindos, segunda-feira."),
    );
    // A new index is filled from storage, without the outbox.
    let index = PagesIndex::in_memory().unwrap();
    indexed(&store, &index);
    assert_eq!(found(&index, "segunda"), [hours.0]);
    assert_eq!(found(&index, "mesas reservar"), [room.0]);
    // The address a button leads to is not something readers read.
    assert_eq!(found(&index, "secreta"), Vec::<i64>::new());
    // A page returned to draft leaves the index once the indexer reads its change.
    let stored = store.content(hours).unwrap().unwrap();
    store
        .change(
            EDITOR,
            ContentCommand::SetPageState {
                id: hours,
                row_version: stored.row_version,
                state: PageState::Draft,
            },
        )
        .unwrap();
    assert_eq!(found(&index, "segunda"), [hours.0]);
    indexed(&store, &index);
    assert_eq!(found(&index, "segunda"), Vec::<i64>::new());
    assert!(index.cursor().unwrap().unwrap() > 0);
}
