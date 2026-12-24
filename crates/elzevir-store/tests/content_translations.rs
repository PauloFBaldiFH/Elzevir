// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of the contents in other languages, in the store
//! (docs/specs/opac/language.md, items 16 to 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::content_images::{ImageBytes, unused_before};
use elzevir_app::content_translations::ContentTranslation;
use elzevir_app::contents::{
    BlockPlace, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentError, ContentId, ContentLibrary, ContentOutput, ContentReader, ContentRefusal,
    ContentText, ContentTitle,
};
use elzevir_app::page_document::{PageDocument, TypedBlock};
use elzevir_app::page_search::PageSearchDocuments;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::language::Language;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;

const ANA: StaffId = StaffId(1);
const CAT: StaffId = StaffId(2);
const ENGLISH: Language = Language::English;

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    for (id, login, grant) in [
        (1, "ana", Permission::NewsAndPages),
        (2, "cat", Permission::Cataloguing),
    ] {
        db.execute(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (?1, ?2, 'fixture')",
            rusqlite::params![id, login],
        )
        .unwrap();
        for grant in [Permission::StaffInterface, grant] {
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

fn markdown(text: &str) -> ContentBody {
    ContentBody::Markdown(ContentText::new(text).unwrap())
}

fn blocks(text: &str) -> ContentBody {
    ContentBody::Blocks(
        PageDocument::typed(&[TypedBlock {
            kind: "text".to_owned(),
            text: text.to_owned(),
            ..TypedBlock::default()
        }])
        .unwrap(),
    )
}

fn draft(dates: ContentDates, title: &str, text: &str) -> ContentDraft {
    ContentDraft {
        dates,
        title: ContentTitle::new(title).unwrap(),
        body: markdown(text),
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

fn translate(
    store: &ElzevirStore,
    id: ContentId,
    row_version: i64,
    title: &str,
    body: ContentBody,
    second: i64,
) -> Result<ContentOutput, ContentError> {
    store.change(
        ANA,
        ContentCommand::Translate {
            id,
            language: ENGLISH,
            row_version,
            said: ContentTranslation {
                title: ContentTitle::new(title).unwrap(),
                body,
            },
            author: ANA,
            at: at(second),
        },
    )
}

/// The titles of the published pages, as whoever reads `language` sees them in the OPAC.
fn titles(store: &ElzevirStore, language: Language) -> Vec<String> {
    let reader = ContentReader::Opac { patron: None };
    let seen = store.visible(reader, date(2026, 12, 24)).unwrap();
    store
        .said_in(language, seen)
        .unwrap()
        .iter()
        .map(|content| content.draft.title.as_str().to_owned())
        .collect()
}

#[test]
fn each_language_reads_its_text_and_the_own_one_where_there_is_none() {
    let (_dir, store, _db) = institution();
    let hours = create(
        &store,
        draft(ContentDates::listed_page(), "Horário", "Das 8 às 18."),
    );
    create(
        &store,
        draft(ContentDates::listed_page(), "Regras", "Silêncio."),
    );
    translate(&store, hours, 0, "When we open", blocks("From 8 to 18."), 5).unwrap();
    assert_eq!(titles(&store, Language::Portuguese), ["Horário", "Regras"]);
    // Pages go by title, the one each reader sees.
    assert_eq!(titles(&store, ENGLISH), ["Regras", "When we open"]);
    let texts = store.translations(hours).unwrap();
    let [text] = texts.as_slice() else {
        panic!("{texts:?}");
    };
    assert_eq!(text.said.body, blocks("From 8 to 18."));
    assert_eq!(text.author.as_deref(), Some("ana"));
    assert_eq!((text.updated_at, text.row_version), (at(5), 1));
    // The own text saved later leaves it to be read over.
    let behind = |store: &ElzevirStore| store.written_languages().unwrap()[&hours][0].behind;
    assert!(!behind(&store));
    store
        .change(
            ANA,
            ContentCommand::Update {
                id: hours,
                row_version: 1,
                draft: draft(ContentDates::listed_page(), "Horário", "Das 9 às 18."),
                slug: None,
                author: ANA,
                at: at(9),
            },
        )
        .unwrap();
    assert!(behind(&store));
    translate(&store, hours, 1, "Hours", markdown("From 9 to 18."), 12).unwrap();
    assert!(!behind(&store));
    assert_eq!(titles(&store, ENGLISH), ["Hours", "Regras"]);
}

#[test]
fn a_translation_is_refused_when_stale_missing_or_in_a_form_its_place_does_not_take() {
    let (_dir, store, _db) = institution();
    let entry = create(
        &store,
        draft(
            ContentDates::Block(BlockPlace::OpacSignIn),
            "Entrada",
            "Peça ajuda.",
        ),
    );
    let refused = |result: Result<ContentOutput, ContentError>| match result {
        Err(ContentError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    let write = |id, row_version, body| translate(&store, id, row_version, "Help", body, 1);
    assert_eq!(
        refused(write(ContentId(99), 0, markdown("Ask."))),
        ContentRefusal::NotFound
    );
    assert_eq!(
        refused(write(entry, 0, blocks("Ask."))),
        ContentRefusal::BlocksNotHere
    );
    // Somebody took away, or wrote, the text meanwhile.
    assert_eq!(
        refused(write(entry, 1, markdown("Ask."))),
        ContentRefusal::Stale
    );
    write(entry, 0, markdown("Ask.")).unwrap();
    assert_eq!(
        refused(write(entry, 0, markdown("Ask us."))),
        ContentRefusal::Stale
    );
    let remove = |row_version| {
        store.change(
            ANA,
            ContentCommand::RemoveTranslation {
                id: entry,
                language: ENGLISH,
                row_version,
            },
        )
    };
    assert_eq!(refused(remove(7)), ContentRefusal::Stale);
    remove(1).unwrap();
    assert_eq!(refused(remove(1)), ContentRefusal::NotFound);
    assert!(store.translations(entry).unwrap().is_empty());
    // Only whoever writes news and pages.
    let command = ContentCommand::Translate {
        id: entry,
        language: ENGLISH,
        row_version: 0,
        said: ContentTranslation {
            title: ContentTitle::new("Help").unwrap(),
            body: markdown("Ask."),
        },
        author: CAT,
        at: at(2),
    };
    assert!(store.change(CAT, command).is_err());
    assert!(store.translations(entry).unwrap().is_empty());
}

#[test]
fn a_text_goes_with_its_content_and_keeps_the_images_it_shows() {
    let (_dir, store, db) = institution();
    let id = create(
        &store,
        draft(ContentDates::listed_page(), "Mapa", "Veja o mapa."),
    );
    let png = b"\x89PNG\r\n\x1a\nmap".to_vec();
    let added = store.change(
        ANA,
        ContentCommand::AddImage {
            image: ImageBytes::new(png).unwrap(),
            author: ANA,
            at: at(0),
        },
    );
    let Ok(ContentOutput::Image(image)) = added else {
        panic!("{added:?}");
    };
    let text = format!("![Map]({})", image.url());
    translate(&store, id, 0, "Map", markdown(&text), 1).unwrap();
    let forget = || {
        let uploaded_before = unused_before(at(10 * 24 * 60 * 60));
        store.change(ANA, ContentCommand::ForgetImages { uploaded_before })
    };
    assert_eq!(forget().unwrap(), ContentOutput::Forgotten(0));
    assert!(store.image(image).unwrap().is_some());
    store
        .change(ANA, ContentCommand::Remove { id, row_version: 1 })
        .unwrap();
    let left: i64 = db
        .query_row("SELECT count(*) FROM content_translations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(forget().unwrap(), ContentOutput::Forgotten(1));
}

#[test]
fn a_published_page_is_found_by_the_words_of_every_language() {
    let (_dir, store, _db) = institution();
    let id = create(
        &store,
        draft(ContentDates::listed_page(), "Horário", "Das 8 às 18."),
    );
    translate(&store, id, 0, "Hours", blocks("Open on Saturdays."), 1).unwrap();
    let documents = store.page_search_documents().unwrap();
    let [page] = documents.as_slice() else {
        panic!("{documents:?}");
    };
    assert_eq!(page.title, "Horário");
    for words in ["Das 8 às 18.", "Hours", "Open on Saturdays."] {
        assert!(page.text.contains(words), "{}", page.text);
    }
}
