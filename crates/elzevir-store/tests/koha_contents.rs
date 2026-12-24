// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news, pages and blocks through the real store
//! (docs/specs/interface/news-and-pages.md, items 20 to 24; appearance.md, item 13), with
//! fictional contents.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use base64::Engine as _;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::contents::{
    BlockPlace, ContentCommand, ContentKind, ContentLibrary, ContentOutput, ContentReader,
    ContentRefusal, MAX_CONTENTS, Position,
};
use elzevir_app::koha_migration::{ContentLeftover, KohaContentsMigrated, KohaPlan, plan};
use elzevir_app::page_address::PageSlug;
use elzevir_app::patrons::PatronCommand;
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn png(seed: u8) -> String {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[seed; 32]);
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A superlibrarian `ana`, a branch, a news item of that branch by `ana` with an image,
/// a page with the same image and another one, and an OPAC block that stays behind.
fn dump() -> String {
    let (one, two) = (png(1), png(2));
    format!(
        "CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `flags` int, `userid` varchar(75));
INSERT INTO `borrowers` VALUES (7,'X1','Fictícia','CTR','ADU',1,'ana');
CREATE TABLE `additional_contents` (`id` int, `category` varchar(20), `location` varchar(255),
  `branchcode` varchar(10), `published_on` date, `expirationdate` date, `number` int,
  `borrowernumber` int);
INSERT INTO `additional_contents` VALUES
  (11,'news','opac_only','CTR','2026-12-01',NULL,1,7),
  (12,'pages','staff_and_opac',NULL,'2026-01-01',NULL,NULL,NULL),
  (13,'html_customizations','opacheader',NULL,NULL,NULL,NULL,NULL);
CREATE TABLE `additional_contents_localizations` (`id` int, `additional_content_id` int,
  `title` varchar(250), `content` mediumtext, `lang` varchar(50));
INSERT INTO `additional_contents_localizations` VALUES
  (1,11,'Reforma','<p>Nova fachada: <img src=\"data:image/png;base64,{one}\" alt=\"Fachada\"></p>','default'),
  (2,12,'Regras','<p><img src=\"data:image/png;base64,{one}\"><img src=\"data:image/png;base64,{two}\"></p><h1>Prazos</h1>','default'),
  (3,13,'','<p>Topo</p>','default');
"
    )
}

fn the_plan() -> KohaPlan {
    plan(
        dump().as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn store() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    (dir, store)
}

/// The branches and staff the contents need, as the switch writes them first.
fn people(store: &ElzevirStore, plan: &KohaPlan) {
    for batch in plan.batches() {
        store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(
                batch,
            ))))
            .unwrap()
            .wait()
            .unwrap();
    }
    store
        .submit(WriteCommand::Staff(StaffCommand::MigrateKoha(Box::new(
            plan.staff_accounts.clone(),
        ))))
        .unwrap()
        .wait()
        .unwrap();
}

fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<KohaContentsMigrated, CommandFailed<WriteRefusal>> {
    migrate_on(store, plan, date(2026, 12, 6))
}

fn migrate_on(
    store: &ElzevirStore,
    plan: &KohaPlan,
    day: jiff::civil::Date,
) -> Result<KohaContentsMigrated, CommandFailed<WriteRefusal>> {
    let (batch, _) = plan.contents_batch("pt-BR", day);
    let answer = store
        .submit(WriteCommand::Content(ContentCommand::MigrateKoha {
            batch: Box::new(batch),
            at: Timestamp::from_second(1_765_000_000).unwrap(),
        }))
        .unwrap()
        .wait()?;
    match answer {
        WriteOutput::Content(ContentOutput::KohaMigrated(done)) => Ok(done),
        other => panic!("not a contents migration: {other:?}"),
    }
}

#[test]
fn news_and_pages_arrive_with_their_images_kept_once() {
    let (_dir, store) = store();
    let plan = the_plan();
    people(&store, &plan);
    let done = migrate(&store, &plan).unwrap();
    assert_eq!(
        done,
        KohaContentsMigrated {
            news: 1,
            pages: 1,
            blocks: 0,
            replaced: 0,
            images_added: 2,
            images_known: 1,
            ..KohaContentsMigrated::default()
        }
    );
    let contents = store.contents().unwrap();
    assert_eq!(contents.len(), 2);
    let news = contents
        .iter()
        .find(|c| c.draft.title.as_str() == "Reforma")
        .unwrap();
    assert_eq!(
        news.draft.body.stored(),
        "Nova fachada: ![Fachada](/media/1)"
    );
    assert_eq!(news.author.as_deref(), Some("ana"));
    assert!(news.draft.branch.is_some());
    assert_eq!(news.draft.position.map(Position::get), Some(1));
    let page = contents
        .iter()
        .find(|c| c.draft.title.as_str() == "Regras")
        .unwrap();
    assert_eq!(
        page.draft.body.stored(),
        "![](/media/1)![](/media/2)\n\n# Prazos"
    );
    assert_eq!(page.author, None);
    // A page gets its address from its title, and Koha's ids lead to both contents
    // (page-builder.md, items 36 and 37).
    assert_eq!(page.slug.as_ref().map(PageSlug::as_str), Some("regras"));
    assert_eq!(news.slug, None);
    assert_eq!(store.koha_content(12).unwrap(), Some(page.id));
    assert_eq!(store.koha_content(11).unwrap(), Some(news.id));
    assert_eq!(store.koha_content(99).unwrap(), None);
    assert_eq!(
        store
            .image(elzevir_app::content_images::ImageId(2))
            .unwrap()
            .unwrap()
            .bytes
            .len(),
        40
    );
    // The branch's news is for its patrons; the page shows to every reader.
    let shown = store
        .visible(ContentReader::Opac { patron: None }, date(2026, 12, 6))
        .unwrap();
    let titles: Vec<&str> = shown.iter().map(|c| c.draft.title.as_str()).collect();
    assert_eq!(titles, ["Regras"]);
}

#[test]
fn switching_again_replaces_what_came_from_koha_and_keeps_the_library_s_own() {
    let (_dir, store) = store();
    let plan = the_plan();
    people(&store, &plan);
    migrate(&store, &plan).unwrap();
    let again = migrate(&store, &plan).unwrap();
    assert_eq!(again.replaced, 2);
    assert_eq!((again.images_added, again.images_known), (0, 3));
    let contents = store.contents().unwrap();
    assert_eq!(contents.len(), 2);
    // The page that came again takes the same address, since the one it replaces went.
    let slugs: Vec<&str> = contents
        .iter()
        .filter_map(|content| content.slug.as_ref().map(PageSlug::as_str))
        .collect();
    assert_eq!(slugs, ["regras"]);
}

#[test]
fn a_switch_past_the_limit_writes_nothing() {
    let (dir, store) = store();
    let plan = the_plan();
    people(&store, &plan);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    for page in 0..MAX_CONTENTS - 1 {
        db.execute(
            "INSERT INTO contents (kind, title, body, audience, updated_at, slug, state,
                                   on_home, in_footer)
             VALUES ('page', 'Própria', 'Texto', 'opac', 0, ?1, 'published', 1, 0)",
            [format!("propria-{page}")],
        )
        .unwrap();
    }
    let refused = migrate(&store, &plan).unwrap_err();
    assert!(matches!(
        refused,
        CommandFailed::Rejected(WriteRefusal::Content(ContentRefusal::Full))
    ));
    let images: i64 = db
        .query_row("SELECT count(*) FROM content_images", [], |row| row.get(0))
        .unwrap();
    assert_eq!(images, 0);
}

/// The orders Koha gave on the oracle, from the fixture's comments, by Koha id.
fn recorded(fixture: &str, place: &str) -> Vec<u64> {
    let line = fixture
        .lines()
        .find_map(|line| line.strip_prefix(&format!("-- {place}: ")))
        .unwrap();
    // The fixture's news a to k are Koha ids 196 to 206.
    line.split(',')
        .map(|letter| 196 + u64::from(letter.bytes().next().unwrap() - b'a'))
        .collect()
}

#[test]
fn the_news_show_in_the_order_koha_shows_them_on_the_same_day() {
    let fixture = include_str!("data/koha-contents-oracle.sql");
    let plan = plan(
        fixture.as_bytes(),
        date(2026, 12, 5),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let (dir, store) = store();
    people(&store, &plan);
    migrate(&store, &plan).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let koha_id = |id: i64| -> u64 {
        db.query_row(
            "SELECT koha_key FROM koha_keys WHERE kind = 7 AND local_id = ?1",
            [id],
            |row| row.get::<_, String>(0),
        )
        .unwrap()
        .parse()
        .unwrap()
    };
    let patron: i64 = db
        .query_row(
            "SELECT id FROM patrons WHERE cardnumber = 'F0001'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let shown = |reader| -> Vec<u64> {
        store
            .visible(reader, date(2026, 12, 5))
            .unwrap()
            .iter()
            .filter(|content| content.draft.dates.kind() == ContentKind::News)
            .map(|content| koha_id(content.id.0))
            .collect()
    };
    assert_eq!(
        shown(ContentReader::Opac { patron: None }),
        recorded(fixture, "opac")
    );
    assert_eq!(
        shown(ContentReader::Opac {
            patron: Some(PatronId(patron))
        }),
        recorded(fixture, "opac MAIN")
    );
    assert_eq!(shown(ContentReader::Staff), recorded(fixture, "staff"));
}

/// The blocks Koha showed on the oracle for `location` and `reader`, from the fixture's
/// comments, by Koha id.
fn recorded_blocks(fixture: &str, location: &str) -> Vec<u64> {
    let line = fixture
        .lines()
        .find_map(|line| line.strip_prefix(&format!("-- {location}:")))
        .unwrap();
    // The fixture's blocks a to o are Koha ids 207 to 221.
    line.split(',')
        .map(str::trim)
        .filter(|letter| !letter.is_empty())
        .map(|letter| 207 + u64::from(letter.bytes().next().unwrap() - b'a'))
        .collect()
}

/// The Koha id the content `id` came from.
fn koha_key(db: &rusqlite::Connection, id: i64) -> u64 {
    db.query_row(
        "SELECT koha_key FROM koha_keys WHERE kind = 7 AND local_id = ?1",
        [id],
        |row| row.get::<_, String>(0),
    )
    .unwrap()
    .parse()
    .unwrap()
}

/// The fixture's patron of MAIN.
fn fixture_patron(db: &rusqlite::Connection) -> i64 {
    db.query_row(
        "SELECT id FROM patrons WHERE cardnumber = 'F0001'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn the_blocks_show_where_and_in_the_order_koha_shows_them_on_the_same_day() {
    let fixture = include_str!("data/koha-blocks-oracle.sql");
    let day = date(2026, 12, 6);
    let plan = plan(
        fixture.as_bytes(),
        day,
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let (_, read) = plan.contents_batch("pt-BR", day);
    let left = |location: &str, why| {
        read.left
            .get(&("html_customizations".to_owned(), location.to_owned(), why))
            .copied()
    };
    // d is for tomorrow and g expired yesterday; n has no place; i is a branch's footer.
    assert_eq!(
        left("OpacMainUserBlock", ContentLeftover::NotShownToday),
        Some(1)
    );
    assert_eq!(
        left("OpacNavBottom", ContentLeftover::NotShownToday),
        Some(1)
    );
    assert_eq!(left("opacheader", ContentLeftover::NoPlace), Some(1));
    assert_eq!(left("opaccredits", ContentLeftover::BranchBlock), Some(1));
    let (dir, store) = store();
    people(&store, &plan);
    let done = migrate_on(&store, &plan, day).unwrap();
    assert_eq!(done.blocks, 11);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let koha_id = |id: i64| koha_key(&db, id);
    let patron = fixture_patron(&db);
    let location_of = |koha: u64| -> &str {
        &plan
            .contents
            .iter()
            .find(|row| row.id == koha)
            .unwrap()
            .location
    };
    // Each of Koha's locations is a part of an Elzevir place, in Koha's order.
    let shown = |place, patron: Option<i64>, location: &str| -> Vec<u64> {
        store
            .blocks(place, patron.map(PatronId))
            .unwrap()
            .iter()
            .map(|block| koha_id(block.id.0))
            .filter(|koha| location_of(*koha) == location)
            .collect()
    };
    for location in [
        "OpacMainUserBlock",
        "OpacNav",
        "OpacNavBottom",
        "OpacNavRight",
    ] {
        assert_eq!(
            shown(BlockPlace::OpacHome, None, location),
            recorded_blocks(fixture, location),
            "{location}"
        );
        assert_eq!(
            shown(BlockPlace::OpacHome, Some(patron), location),
            recorded_blocks(fixture, &format!("{location} MAIN")),
            "{location} MAIN"
        );
    }
    for (place, location) in [
        (BlockPlace::OpacFooter, "opaccredits"),
        (BlockPlace::OpacSignIn, "OpacLoginInstructions"),
        (BlockPlace::StaffSignIn, "StaffLoginInstructions"),
    ] {
        assert_eq!(
            shown(place, Some(patron), location),
            recorded_blocks(fixture, location),
            "{location}"
        );
    }
    // The staff home shows every branch's blocks, as Koha does for a librarian of MAIN.
    assert_eq!(
        shown(BlockPlace::StaffHome, None, "IntranetmainUserblock"),
        recorded_blocks(fixture, "IntranetmainUserblock MAIN")
    );
    // Blocks are never news or pages.
    assert!(
        store
            .visible(ContentReader::Opac { patron: None }, day)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_text_in_another_language_arrives_with_its_images_and_a_second_run_replaces_it() {
    // docs/specs/opac/language.md, item 25.
    let (_dir, store) = store();
    let one = png(1);
    let dump = dump().replace(
        "  (3,13,",
        &format!(
            "  (4,11,'Renovation','<p>New front <img src=\"data:image/png;base64,{one}\" \
             alt=\"Front\"></p>','en'),\n  (3,13,"
        ),
    );
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    people(&store, &plan);
    for replaced in [0, 2] {
        let done = migrate(&store, &plan).unwrap();
        assert_eq!((done.translations, done.replaced), (1, replaced));
        let news = store.koha_content(11).unwrap().unwrap();
        let written = store.translations(news).unwrap();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].language, Language::English);
        assert_eq!(written[0].said.title.as_str(), "Renovation");
        assert_eq!(
            written[0].said.body.stored(),
            "New front ![Front](/media/1)"
        );
        assert_eq!(written[0].author.as_deref(), Some("ana"));
        let page = store.koha_content(12).unwrap().unwrap();
        assert_eq!(store.translations(page).unwrap(), []);
    }
}
