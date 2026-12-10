// SPDX-License-Identifier: GPL-3.0-or-later
//! The address names of pages in the store (docs/specs/interface/page-builder.md, items 1,
//! 2 and 6).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::contents::{
    ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft, ContentError,
    ContentId, ContentLibrary, ContentOutput, ContentRefusal, ContentText, ContentTitle,
};
use elzevir_app::page_address::PageSlug;
use elzevir_app::staff::{Permission, StaffId};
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

fn draft(title: &str, dates: ContentDates) -> ContentDraft {
    ContentDraft {
        dates,
        title: ContentTitle::new(title).unwrap(),
        body: ContentBody::Markdown(ContentText::new("Aberta de segunda a sexta.").unwrap()),
        audience: ContentAudience::Opac,
        branch: None,
        position: None,
    }
}

fn at() -> Timestamp {
    Timestamp::from_second(1_796_000_000).unwrap()
}

fn slug(typed: &str) -> PageSlug {
    PageSlug::new(typed).unwrap()
}

fn create(
    store: &ElzevirStore,
    title: &str,
    typed: Option<PageSlug>,
) -> Result<ContentId, ContentError> {
    let command = ContentCommand::Create {
        draft: draft(title, ContentDates::listed_page()),
        slug: typed,
        author: EDITOR,
        at: at(),
    };
    match store.change(EDITOR, command)? {
        ContentOutput::Created(id) => Ok(id),
        other => panic!("a creation answers its id, not {other:?}"),
    }
}

fn rename(
    store: &ElzevirStore,
    id: ContentId,
    title: &str,
    typed: Option<PageSlug>,
) -> Result<ContentOutput, ContentError> {
    let row_version = store.content(id).unwrap().unwrap().row_version;
    store.change(
        EDITOR,
        ContentCommand::Update {
            id,
            row_version,
            draft: draft(title, ContentDates::listed_page()),
            slug: typed,
            author: EDITOR,
            at: at(),
        },
    )
}

fn name_of(store: &ElzevirStore, id: ContentId) -> Option<String> {
    store
        .content(id)
        .unwrap()
        .unwrap()
        .slug
        .map(|slug| slug.as_str().to_owned())
}

#[test]
fn a_page_gets_its_name_from_its_title_and_news_get_none() {
    let (_dir, store) = institution();
    let first = create(&store, "Horário de funcionamento", None).unwrap();
    let second = create(&store, "Horário de funcionamento", None).unwrap();
    let year = create(&store, "2026", None).unwrap();
    assert_eq!(
        name_of(&store, first).as_deref(),
        Some("horario-de-funcionamento")
    );
    assert_eq!(
        name_of(&store, second).as_deref(),
        Some("horario-de-funcionamento-2")
    );
    assert_eq!(name_of(&store, year), Some(format!("page-{}", year.0)));
    let news = store
        .change(
            EDITOR,
            ContentCommand::Create {
                draft: draft(
                    "Recesso",
                    ContentDates::news(date(2026, 12, 1), None).unwrap(),
                ),
                slug: Some(slug("recesso")),
                author: EDITOR,
                at: at(),
            },
        )
        .unwrap();
    let ContentOutput::Created(news) = news else {
        panic!("expected an id, got {news:?}")
    };
    assert_eq!(name_of(&store, news), None);
}

#[test]
fn a_typed_name_another_page_has_is_refused() {
    let (_dir, store) = institution();
    let rules = create(&store, "Regras", Some(slug("regras"))).unwrap();
    assert_eq!(
        create(&store, "Outras regras", Some(slug("regras"))),
        Err(ContentError::Refused(ContentRefusal::SlugTaken))
    );
    let other = create(&store, "Outras regras", None).unwrap();
    assert_eq!(
        rename(&store, other, "Outras regras", Some(slug("regras"))),
        Err(ContentError::Refused(ContentRefusal::SlugTaken))
    );
    // A page may keep or type its own name again.
    assert_eq!(
        rename(&store, rules, "Regras", Some(slug("regras"))),
        Ok(ContentOutput::Done)
    );
    assert_eq!(
        rename(&store, rules, "Regras novas", None),
        Ok(ContentOutput::Done)
    );
    assert_eq!(name_of(&store, rules).as_deref(), Some("regras"));
}

#[test]
fn a_renamed_page_keeps_its_former_name_until_another_page_takes_it() {
    let (_dir, store) = institution();
    let rules = create(&store, "Regras", None).unwrap();
    rename(&store, rules, "Regras", Some(slug("regras-de-emprestimo"))).unwrap();
    assert_eq!(store.former_page("regras").unwrap(), Some(rules));
    assert_eq!(store.former_page("regras-de-emprestimo").unwrap(), None);
    // A name made from a title never takes a former name.
    let generated = create(&store, "Regras", None).unwrap();
    assert_eq!(name_of(&store, generated).as_deref(), Some("regras-2"));
    // A name typed by hand does, and the former name moves to that page.
    let typed = create(&store, "Regras gerais", Some(slug("regras"))).unwrap();
    assert_eq!(name_of(&store, typed).as_deref(), Some("regras"));
    assert_eq!(store.former_page("regras").unwrap(), None);
    // Going back to a former name of its own takes it out of the former names.
    rename(&store, generated, "Regras", Some(slug("regras-antigas"))).unwrap();
    rename(&store, generated, "Regras", Some(slug("regras-2"))).unwrap();
    assert_eq!(store.former_page("regras-2").unwrap(), None);
    assert_eq!(
        store.former_page("regras-antigas").unwrap(),
        Some(generated)
    );
}

#[test]
fn removing_a_page_removes_its_former_names() {
    let (_dir, store) = institution();
    let page = create(&store, "Agenda", None).unwrap();
    rename(&store, page, "Agenda", Some(slug("agenda-cultural"))).unwrap();
    assert_eq!(store.former_page("agenda").unwrap(), Some(page));
    let row_version = store.content(page).unwrap().unwrap().row_version;
    store
        .change(
            EDITOR,
            ContentCommand::Remove {
                id: page,
                row_version,
            },
        )
        .unwrap();
    assert_eq!(store.former_page("agenda").unwrap(), None);
    // The freed names can be given again.
    let again = create(&store, "Agenda", None).unwrap();
    assert_eq!(name_of(&store, again).as_deref(), Some("agenda"));
}
