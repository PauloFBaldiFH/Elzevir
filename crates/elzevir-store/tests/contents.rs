// SPDX-License-Identifier: GPL-3.0-or-later
//! News, pages and blocks in the store (docs/specs/interface/news-and-pages.md, items 1 to
//! 7; appearance.md, items 10 and 11).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::contents::{
    BlockPlace, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentError, ContentId, ContentLibrary, ContentOutput, ContentReader, ContentRefusal,
    ContentText, ContentTitle, MAX_CONTENTS, Position,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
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
        body: ContentBody::Markdown(ContentText::new("Fechados de **24 a 26**.").unwrap()),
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
        slug: None,
        author: EDITOR,
        at: at(0),
    };
    match store.change(EDITOR, command)? {
        ContentOutput::Created(id) => Ok(id),
        other => panic!("a creation answers its id, not {other:?}"),
    }
}

fn news(day: i8) -> ContentDates {
    ContentDates::news(date(2026, 12, day), Some(date(2026, 12, 31))).unwrap()
}

#[test]
fn a_content_is_kept_whole_read_in_order_and_audited() {
    let (_dir, store, db) = institution();
    let main = branch(&store, "Biblioteca Central");
    let mut pinned = draft("Horário", ContentDates::listed_page());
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
        draft: draft(title, ContentDates::listed_page()),
        slug: None,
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
    assert_eq!(stored.draft.dates, ContentDates::listed_page());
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
    let mut elsewhere = draft("Horário", ContentDates::listed_page());
    elsewhere.branch = Some(BranchId(99));
    assert_eq!(
        create(&store, elsewhere),
        Err(ContentError::Refused(ContentRefusal::UnknownBranch))
    );
    let main = branch(&store, "Biblioteca Central");
    let mut here = draft("Horário", ContentDates::listed_page());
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
         INSERT INTO contents (kind, title, body, audience, updated_at, slug, state, on_home,
                               in_footer)
         SELECT 'page', 'Página ' || i, 'x', 'opac', 0, 'pagina-' || i, 'published', 1, 0
         FROM n",
        [room],
    )
    .unwrap();
    create(&store, draft("Última", ContentDates::listed_page())).unwrap();
    assert_eq!(
        create(&store, draft("Demais", ContentDates::listed_page())),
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

/// A fictional patron of `branch`.
fn patron(db: &rusqlite::Connection, branch: BranchId) -> PatronId {
    db.execute(
        "INSERT OR IGNORE INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12)",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
         VALUES (?1, 'Silva', ?2, 1, '2026-01-01', '2027-01-01')",
        rusqlite::params![format!("card-{}", branch.0), branch.0],
    )
    .unwrap();
    PatronId(db.last_insert_rowid())
}

fn titles(store: &ElzevirStore, reader: ContentReader, day: i8) -> Vec<String> {
    store
        .visible(reader, date(2026, 12, day))
        .unwrap()
        .into_iter()
        .map(|content| content.draft.title.as_str().to_owned())
        .collect()
}

#[test]
fn each_reader_sees_its_audience_its_branch_and_what_is_published() {
    let (_dir, store, db) = institution();
    let central = branch(&store, "Biblioteca Central");
    let district = branch(&store, "Biblioteca do Bairro");
    let mut everyone = draft("Recesso", news(5));
    everyone.audience = ContentAudience::Both;
    create(&store, everyone).unwrap();
    let mut local = draft("Feira no Bairro", news(1));
    local.branch = Some(district);
    create(&store, local).unwrap();
    let mut staff = draft("Inventário", news(1));
    staff.audience = ContentAudience::Staff;
    staff.branch = Some(central);
    create(&store, staff).unwrap();
    create(&store, draft("Regras", ContentDates::listed_page())).unwrap();
    let ended = ContentDates::news(date(2026, 11, 1), Some(date(2026, 11, 30))).unwrap();
    create(&store, draft("Novembro", ended)).unwrap();

    let anyone = ContentReader::Opac { patron: None };
    assert_eq!(titles(&store, anyone, 5), ["Recesso", "Regras"]);
    // Scheduled until the 5th, expired after the 31st (spec, edge case 2).
    assert_eq!(titles(&store, anyone, 4), ["Regras"]);
    assert_eq!(titles(&store, anyone, 31), ["Recesso", "Regras"]);
    let district_reader = ContentReader::Opac {
        patron: Some(patron(&db, district)),
    };
    assert_eq!(
        titles(&store, district_reader, 5),
        ["Recesso", "Feira no Bairro", "Regras"]
    );
    // A patron of another branch does not see the district's news (edge case 6).
    let central_reader = ContentReader::Opac {
        patron: Some(patron(&db, central)),
    };
    assert_eq!(titles(&store, central_reader, 5), ["Recesso", "Regras"]);
    // The staff see their contents of every branch, and none for the OPAC only.
    assert_eq!(
        titles(&store, ContentReader::Staff, 5),
        ["Recesso", "Inventário"]
    );
    // A patron who is gone sees only the contents for every branch.
    let gone = ContentReader::Opac {
        patron: Some(PatronId(999)),
    };
    assert_eq!(titles(&store, gone, 5), ["Recesso", "Regras"]);
}

fn block_titles(store: &ElzevirStore, place: BlockPlace, patron: Option<PatronId>) -> Vec<String> {
    store
        .blocks(place, patron)
        .unwrap()
        .into_iter()
        .map(|content| content.draft.title.as_str().to_owned())
        .collect()
}

#[test]
fn a_block_shows_only_in_its_place_with_its_place_s_branches() {
    let (_dir, store, db) = institution();
    let central = branch(&store, "Biblioteca Central");
    let district = branch(&store, "Biblioteca do Bairro");
    let block = |title, place| draft(title, ContentDates::Block(place));
    create(&store, block("Boas-vindas", BlockPlace::OpacHome)).unwrap();
    let mut local = block("Feira", BlockPlace::OpacHome);
    local.branch = Some(district);
    create(&store, local).unwrap();
    let mut first = block("Primeiro", BlockPlace::OpacHome);
    first.position = Some(Position::new(1).unwrap());
    create(&store, first).unwrap();
    // The form's audience does not matter: the place decides it.
    let mut footer = block("Endereço", BlockPlace::OpacFooter);
    footer.audience = ContentAudience::Staff;
    let footer = create(&store, footer).unwrap();
    let mut staff = block("Plantão", BlockPlace::StaffHome);
    staff.branch = Some(central);
    create(&store, staff).unwrap();

    assert_eq!(
        block_titles(&store, BlockPlace::OpacHome, None),
        ["Primeiro", "Boas-vindas"]
    );
    // A branch's block is for its patrons (edge case 10).
    assert_eq!(
        block_titles(&store, BlockPlace::OpacHome, Some(patron(&db, district))),
        ["Primeiro", "Boas-vindas", "Feira"]
    );
    assert_eq!(
        block_titles(&store, BlockPlace::OpacHome, Some(patron(&db, central))),
        ["Primeiro", "Boas-vindas"]
    );
    // The staff home shows every branch's blocks.
    assert_eq!(
        block_titles(&store, BlockPlace::StaffHome, None),
        ["Plantão"]
    );
    assert_eq!(
        block_titles(&store, BlockPlace::OpacFooter, None),
        ["Endereço"]
    );
    assert!(block_titles(&store, BlockPlace::StaffSignIn, None).is_empty());
    let stored = store.content(footer).unwrap().unwrap();
    assert_eq!(stored.draft.audience, ContentAudience::Opac);
    assert_eq!(
        stored.draft.dates,
        ContentDates::Block(BlockPlace::OpacFooter)
    );
    // Blocks are never news or pages, on either side.
    assert!(titles(&store, ContentReader::Opac { patron: None }, 5).is_empty());
    assert!(titles(&store, ContentReader::Staff, 5).is_empty());
}

#[test]
fn the_routing_slip_shows_the_blocks_for_every_branch_and_the_slip_s_branch() {
    let (_dir, store, _db) = institution();
    let central = branch(&store, "Biblioteca Central");
    let district = branch(&store, "Biblioteca do Bairro");
    let block = |title, branch| {
        let mut block = draft(title, ContentDates::Block(BlockPlace::RoutingSlip));
        block.branch = branch;
        block
    };
    let every = create(&store, block("Prazo", None)).unwrap();
    create(&store, block("Central", Some(central))).unwrap();
    create(&store, block("Bairro", Some(district))).unwrap();
    let titles_of = |branch| -> Vec<String> {
        store
            .branch_blocks(BlockPlace::RoutingSlip, branch)
            .unwrap()
            .into_iter()
            .map(|content| content.draft.title.as_str().to_owned())
            .collect()
    };
    assert_eq!(titles_of(central), ["Prazo", "Central"]);
    assert_eq!(titles_of(district), ["Prazo", "Bairro"]);
    // Read without a branch, the place shows only the blocks for every branch.
    assert_eq!(
        block_titles(&store, BlockPlace::RoutingSlip, None),
        ["Prazo"]
    );
    // The slip belongs to the staff interface, whatever the form sent.
    let stored = store.content(every).unwrap().unwrap();
    assert_eq!(stored.draft.audience, ContentAudience::Staff);
}

#[test]
fn the_database_refuses_a_block_without_its_place_or_on_the_wrong_side() {
    let (_dir, _store, db) = institution();
    for (kind, audience, place) in [
        ("block", "opac", None),
        ("page", "opac", Some("opac_home")),
        ("block", "opac", Some("staff_home")),
        ("block", "both", Some("opac_footer")),
        ("block", "opac", Some("sidebar")),
        ("block", "opac", Some("staff_routing_slip")),
    ] {
        let inserted = db.execute(
            "INSERT INTO contents (kind, title, body, audience, place, updated_at)
             VALUES (?1, 't', 'x', ?2, ?3, 0)",
            rusqlite::params![kind, audience, place],
        );
        assert!(inserted.is_err(), "{kind} {audience} {place:?}");
    }
}
