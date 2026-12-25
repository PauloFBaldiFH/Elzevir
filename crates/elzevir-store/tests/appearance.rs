// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name, logo, accent, background and icon in the store
//! (docs/specs/interface/appearance.md, items 1 to 8 and 15 to 21), and the home carousel (docs/specs/opac/cover-carousel.md, items 14 to
//! 16).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::appearance::{
    Accent, AppearanceCommand, AppearanceError, AppearanceOutput, AppearanceRefusal,
    AppearanceSettings, LibraryName, LogoImage,
};
use elzevir_app::backdrop::{
    Backdrop, Background, BackgroundChoice, BackgroundImage, IconImage, OwnBackground,
};
use elzevir_app::carousel::{
    CarouselCount, CarouselModel, CarouselSettings, CarouselSource, HomeCarousel,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::content_images::{ImageBytes, ImageId, unused_before};
use elzevir_app::contents::{ContentCommand, ContentLibrary, ContentOutput};
use elzevir_app::record_lists::ListId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::discovery::{Discovery, LibraryDescription};
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::written_forms::{AmountForm, DateForm, TimeForm, WrittenForms};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const ADMIN: StaffId = StaffId(1);
const CLERK: StaffId = StaffId(2);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash)
         VALUES (1, 'ana', 'fixture'), (2, 'bia', 'fixture')",
    )
    .unwrap();
    for (staff, grant) in [
        (ADMIN, Permission::StaffInterface),
        (ADMIN, Permission::OpacAppearance),
        (CLERK, Permission::StaffInterface),
        (CLERK, Permission::NewsAndPages),
    ] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (?1, ?2)",
            rusqlite::params![staff.0, grant.as_str()],
        )
        .unwrap();
    }
    (dir, store, db)
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

fn logo(tail: u8) -> LogoImage {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.push(tail);
    LogoImage::new(ImageBytes::new(bytes).unwrap()).unwrap()
}

fn set_logo(store: &ElzevirStore, tail: u8, second: i64) -> ImageId {
    let command = AppearanceCommand::SetLogo {
        image: logo(tail),
        author: ADMIN,
        at: at(second),
    };
    match AppearanceSettings::change(store, ADMIN, command).unwrap() {
        AppearanceOutput::Image(id) => id,
        AppearanceOutput::Done => panic!("an image answers its id"),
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

fn name(typed: &str) -> Option<LibraryName> {
    LibraryName::new(typed).unwrap()
}

#[test]
fn a_new_institution_has_no_name_no_logo_and_the_default_accent() {
    let (_dir, store, _db) = institution();
    let appearance = store.appearance().unwrap();
    assert_eq!(appearance.name, None);
    assert_eq!(appearance.logo, None);
    assert_eq!(appearance.accent, Accent::Teal);
}

#[test]
fn saving_needs_the_version_read_and_administration() {
    let (_dir, store, db) = institution();
    let read = store.appearance().unwrap();
    let save = |typed: &str, accent, row_version| AppearanceCommand::Save {
        name: name(typed),
        accent,
        row_version,
    };
    AppearanceSettings::change(
        &store,
        ADMIN,
        save(
            "Biblioteca Pública Exemplo",
            Accent::Indigo,
            read.row_version,
        ),
    )
    .unwrap();
    let saved = store.appearance().unwrap();
    assert_eq!(
        saved.name.as_ref().map(LibraryName::as_str),
        Some("Biblioteca Pública Exemplo")
    );
    assert_eq!(saved.accent, Accent::Indigo);
    // A second person who read the first version is refused (edge case 3).
    assert_eq!(
        AppearanceSettings::change(&store, ADMIN, save("Outra", Accent::Rose, read.row_version)),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    // The news and pages permission is not enough (edge case 6).
    assert!(matches!(
        AppearanceSettings::change(&store, CLERK, save("", Accent::Teal, saved.row_version)),
        Err(AppearanceError::Unavailable(_))
    ));
    // An empty name brings Elzevir's name back (edge case 1).
    AppearanceSettings::change(&store, ADMIN, save("", Accent::Teal, saved.row_version)).unwrap();
    assert_eq!(store.appearance().unwrap().name, None);
    let kinds: Vec<String> = db
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'appearance.%' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["appearance.save", "appearance.save"]);
}

#[test]
fn the_logo_is_kept_by_the_hourly_run_and_a_replaced_one_goes() {
    let (_dir, store, db) = institution();
    let first = set_logo(&store, 1, 0);
    assert_eq!(store.appearance().unwrap().logo, Some(first));
    assert!(store.image(first).unwrap().is_some());
    // Two days later no text mentions it, and it stays (edge case 4).
    assert_eq!(forget(&store, at(2 * 86_400)), 0);
    let second = set_logo(&store, 2, 2 * 86_400);
    assert_ne!(first, second);
    assert_eq!(forget(&store, at(2 * 86_400 + 60)), 1);
    assert!(store.image(first).unwrap().is_none());
    assert!(store.image(second).unwrap().is_some());
    // The audit keeps the image's digest and size, not its bytes.
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'appearance.logo' ORDER BY seq LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(payload.contains("sha256") && !payload.contains("IHDR"));
    AppearanceSettings::change(&store, ADMIN, AppearanceCommand::RemoveLogo).unwrap();
    assert_eq!(store.appearance().unwrap().logo, None);
}

#[test]
fn the_switch_sets_the_name_and_leaves_the_rest() {
    let (_dir, store, _db) = institution();
    set_logo(&store, 1, 0);
    let before = store.appearance().unwrap();
    let koha = LibraryName::from_koha("Biblioteca<br>Exemplo").unwrap();
    store
        .submit(WriteCommand::Appearance(
            AppearanceCommand::MigrateKohaName(koha),
        ))
        .unwrap()
        .wait()
        .unwrap();
    let after = store.appearance().unwrap();
    assert_eq!(
        after.name.as_ref().map(LibraryName::as_str),
        Some("Biblioteca Exemplo")
    );
    assert_eq!(after.logo, before.logo);
    assert_eq!(after.accent, before.accent);
}

/// Library list 1 published, library list 2 not, and list 3 a patron's
/// (docs/specs/opac/cover-carousel.md, items 14 to 16).
fn lists(db: &rusqlite::Connection) {
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (1, 'FIC0001', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO record_lists (id, patron_id, name, sort, published, created_at, changed_at)
             VALUES (1, NULL, 'Leituras de verão', 'added', 1, 1796000000, 1796000000),
                    (2, NULL, 'Rascunho', 'added', 0, 1796000000, 1796000000),
                    (3, 1, 'Minha lista', 'added', 0, 1796000000, 1796000000);",
    )
    .unwrap();
}

fn carousel(list: Option<i64>, count: u8) -> HomeCarousel {
    HomeCarousel {
        model: CarouselModel::Coverflow,
        settings: CarouselSettings {
            source: list.map_or(CarouselSource::NewTitles, |list| {
                CarouselSource::List(ListId(list))
            }),
            count: CarouselCount::new(count).unwrap(),
        },
        moves: true,
    }
}

#[test]
fn the_carousel_is_saved_over_the_version_read_and_needs_a_published_library_list() {
    let (_dir, store, db) = institution();
    lists(&db);
    let before = store.appearance().unwrap();
    assert_eq!(before.carousel, HomeCarousel::default());
    let save = |carousel, row_version| {
        AppearanceSettings::change(
            &store,
            ADMIN,
            AppearanceCommand::Carousel {
                carousel,
                row_version,
            },
        )
    };
    for list in [2, 3, 99] {
        assert_eq!(
            save(carousel(Some(list), 8), before.row_version),
            Err(AppearanceError::Refused(AppearanceRefusal::UnknownList(
                ListId(list)
            )))
        );
    }
    assert_eq!(
        save(carousel(Some(1), 8), before.row_version),
        Ok(AppearanceOutput::Done)
    );
    let after = store.appearance().unwrap();
    assert_eq!(after.carousel, carousel(Some(1), 8));
    assert_eq!(after.row_version, before.row_version + 1);
    // The name and the accent stay as they were.
    assert_eq!((after.name, after.accent), (before.name, before.accent));
    assert_eq!(
        save(carousel(None, 4), before.row_version),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    // Only an administrator changes it.
    assert!(matches!(
        AppearanceSettings::change(
            &store,
            CLERK,
            AppearanceCommand::Carousel {
                carousel: carousel(None, 4),
                row_version: after.row_version,
            },
        ),
        Err(AppearanceError::Unavailable(_))
    ));
    // Deleting the list brings back the new titles, with the other choices kept.
    db.execute("DELETE FROM record_lists WHERE id = 1", [])
        .unwrap();
    assert_eq!(store.appearance().unwrap().carousel, carousel(None, 8));
    let kinds: Vec<String> = db
        .prepare("SELECT kind FROM audit_log WHERE kind = 'appearance.carousel'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds.len(), 1);
}

/// docs/specs/opac/language.md, item 15.
#[test]
fn the_languages_are_saved_over_the_version_read() {
    let (_dir, store, db) = institution();
    let before = store.appearance().unwrap();
    assert_eq!(before.languages, None);
    assert_eq!(before.language_selector, LanguageSelector::Both);
    let both = OpacLanguages::of(&[Language::Portuguese, Language::English]).unwrap();
    let save = |actor, row_version| {
        AppearanceSettings::change(
            &store,
            actor,
            AppearanceCommand::Languages {
                languages: both.clone(),
                selector: LanguageSelector::Footer,
                row_version,
            },
        )
    };
    assert!(matches!(
        save(CLERK, before.row_version),
        Err(AppearanceError::Unavailable(_))
    ));
    assert_eq!(save(ADMIN, before.row_version), Ok(AppearanceOutput::Done));
    let after = store.appearance().unwrap();
    assert_eq!(after.languages, Some(both.clone()));
    assert_eq!(after.language_selector, LanguageSelector::Footer);
    assert_eq!(after.row_version, before.row_version + 1);
    assert_eq!((after.name, after.accent), (before.name, before.accent));
    assert_eq!(
        save(ADMIN, before.row_version),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    for sql in [
        "UPDATE appearance SET opac_languages = ''",
        "UPDATE appearance SET language_selector = 'side'",
        "UPDATE appearance SET language_selector = NULL",
    ] {
        assert!(db.execute(sql, []).is_err(), "{sql}");
    }
}

/// docs/specs/opac/written-forms.md, items 3 and 6.
#[test]
fn the_written_forms_are_saved_over_the_version_read() {
    let (_dir, store, db) = institution();
    let before = store.appearance().unwrap();
    assert_eq!(before.forms, WrittenForms::default());
    let forms = |date, time, amount| WrittenForms { date, time, amount };
    let save = |actor, forms, row_version| {
        AppearanceSettings::change(
            &store,
            actor,
            AppearanceCommand::Forms { forms, row_version },
        )
    };
    let american = forms(
        DateForm::MonthDayYear,
        TimeForm::Hours12,
        AmountForm::CommaPoint,
    );
    assert!(matches!(
        save(CLERK, american, before.row_version),
        Err(AppearanceError::Unavailable(_))
    ));
    assert_eq!(
        save(ADMIN, american, before.row_version),
        Ok(AppearanceOutput::Done)
    );
    assert_eq!(store.appearance().unwrap().forms, american);
    assert_eq!(
        save(ADMIN, WrittenForms::default(), before.row_version),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    // The database takes every form there is, and no other.
    for date in DateForm::ALL {
        for amount in AmountForm::ALL {
            let chosen = forms(date, TimeForm::Hours24, amount);
            let version = store.appearance().unwrap().row_version;
            assert_eq!(save(ADMIN, chosen, version), Ok(AppearanceOutput::Done));
            assert_eq!(store.appearance().unwrap().forms, chosen);
        }
    }
    for sql in [
        "UPDATE appearance SET date_form = 'metric'",
        "UPDATE appearance SET time_form = NULL",
        "UPDATE appearance SET amount_form = ''",
    ] {
        assert!(db.execute(sql, []).is_err(), "{sql}");
    }
}

/// docs/specs/opac/found-by-search-engines.md, items 10 to 12.
#[test]
fn what_search_engines_are_told_is_saved_over_the_version_read() {
    let (_dir, store, db) = institution();
    let before = store.appearance().unwrap();
    assert_eq!(before.discovery, Discovery::default());
    assert!(before.discovery.engines);
    let hidden = Discovery {
        engines: false,
        description: LibraryDescription::new("A biblioteca do bairro.").unwrap(),
    };
    let save = |actor, discovery: &Discovery, row_version| {
        let discovery = discovery.clone();
        let command = AppearanceCommand::Discovery {
            discovery,
            row_version,
        };
        AppearanceSettings::change(&store, actor, command)
    };
    assert!(matches!(
        save(CLERK, &hidden, before.row_version),
        Err(AppearanceError::Unavailable(_))
    ));
    assert_eq!(
        save(ADMIN, &hidden, before.row_version),
        Ok(AppearanceOutput::Done)
    );
    assert_eq!(store.appearance().unwrap().discovery, hidden);
    assert_eq!(
        save(ADMIN, &Discovery::default(), before.row_version),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    for sql in [
        "UPDATE appearance SET search_engines = 2",
        "UPDATE appearance SET description = ''",
        "UPDATE appearance SET description = printf('%.*c', 301, 'x')",
    ] {
        assert!(db.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn the_database_refuses_a_carousel_out_of_its_limits() {
    let (_dir, _store, db) = institution();
    for sql in [
        "UPDATE appearance SET carousel_count = 3",
        "UPDATE appearance SET carousel_count = 25",
        "UPDATE appearance SET carousel_model = 'carousel3d'",
        "UPDATE appearance SET carousel_moves = 2",
    ] {
        assert!(db.execute(sql, []).is_err(), "{sql}");
    }
}

/// A plain picture of 700 by 600 pixels, told apart by its `shade`.
fn picture(shade: u8) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::GrayImage::from_pixel(700, 600, image::Luma([shade]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn choose(
    store: &ElzevirStore,
    choice: BackgroundChoice,
    row_version: i64,
) -> Result<AppearanceOutput, AppearanceError> {
    let command = AppearanceCommand::Background {
        choice,
        row_version,
    };
    AppearanceSettings::change(store, ADMIN, command)
}

fn sent(store: &ElzevirStore, command: AppearanceCommand) -> ImageId {
    match AppearanceSettings::change(store, ADMIN, command).unwrap() {
        AppearanceOutput::Image(id) => id,
        AppearanceOutput::Done => panic!("an image answers its id"),
    }
}

fn set_background(store: &ElzevirStore, shade: u8, second: i64) -> ImageId {
    let image = BackgroundImage::from_upload(&picture(shade)).unwrap();
    let command = AppearanceCommand::SetBackgroundImage {
        image,
        author: ADMIN,
        at: at(second),
    };
    sent(store, command)
}

#[test]
fn a_background_is_a_drawing_or_the_kept_image() {
    let (_dir, store, db) = institution();
    let read = store.appearance().unwrap();
    assert_eq!(read.background, Background::default());
    // There is no image to choose yet (edge case 16).
    assert_eq!(
        choose(&store, BackgroundChoice::Own, read.row_version),
        Err(AppearanceError::Refused(
            AppearanceRefusal::NoBackgroundImage
        ))
    );
    for drawing in Backdrop::ALL {
        let version = store.appearance().unwrap().row_version;
        choose(&store, BackgroundChoice::Drawing(drawing), version).unwrap();
        assert_eq!(store.appearance().unwrap().background.drawing, drawing);
    }
    let waves = BackgroundChoice::Drawing(Backdrop::Waves);
    assert_eq!(
        choose(&store, waves, read.row_version),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    let version = store.appearance().unwrap().row_version;
    choose(&store, waves, version).unwrap();
    // Sending an image chooses it, and a drawing chosen after keeps the image.
    let image = set_background(&store, 1, 0);
    let kept = |shown| Background {
        drawing: Backdrop::Waves,
        own: Some(OwnBackground { image, shown }),
    };
    let sent = store.appearance().unwrap();
    assert_eq!(sent.background, kept(true));
    choose(&store, waves, sent.row_version).unwrap();
    assert_eq!(store.appearance().unwrap().background, kept(false));
    choose(&store, BackgroundChoice::Own, sent.row_version + 1).unwrap();
    assert_eq!(store.appearance().unwrap().background, kept(true));
    // Without the image, the last drawing comes back (edge case 17).
    AppearanceSettings::change(&store, ADMIN, AppearanceCommand::RemoveBackgroundImage).unwrap();
    assert_eq!(
        store.appearance().unwrap().background,
        Background {
            drawing: Backdrop::Waves,
            own: None
        }
    );
    assert!(matches!(
        AppearanceSettings::change(&store, CLERK, AppearanceCommand::RemoveIcon),
        Err(AppearanceError::Unavailable(_))
    ));
    for sql in [
        "UPDATE appearance SET background = 'comic'",
        "UPDATE appearance SET background_image_shown = 1",
        "UPDATE appearance SET background_image_id = 99; PRAGMA foreign_key_check",
    ] {
        db.pragma_update(None, "foreign_keys", true).unwrap();
        assert!(db.execute_batch(sql).is_err(), "{sql}");
    }
}

#[test]
fn the_hourly_run_keeps_the_background_and_the_icon() {
    let (_dir, store, db) = institution();
    let logo = set_logo(&store, 1, 0);
    let background = set_background(&store, 1, 0);
    let icon = sent(
        &store,
        AppearanceCommand::SetIcon {
            image: IconImage::from_upload(&picture(9)).unwrap(),
            author: ADMIN,
            at: at(0),
        },
    );
    assert_eq!(store.appearance().unwrap().icon, Some(icon));
    // Even while a drawing is chosen (edge case 19).
    let version = store.appearance().unwrap().row_version;
    choose(&store, BackgroundChoice::Drawing(Backdrop::Hills), version).unwrap();
    assert_eq!(forget(&store, at(2 * 86_400)), 0);
    let other = set_background(&store, 2, 2 * 86_400);
    AppearanceSettings::change(&store, ADMIN, AppearanceCommand::RemoveIcon).unwrap();
    assert_eq!(store.appearance().unwrap().icon, None);
    assert_eq!(forget(&store, at(2 * 86_400 + 60)), 2);
    assert!(store.image(background).unwrap().is_none());
    assert!(store.image(icon).unwrap().is_none());
    assert!(store.image(other).unwrap().is_some());
    assert!(store.image(logo).unwrap().is_some());
    // The audit names the images by digest and size, never by their bytes.
    let payloads: Vec<String> = db
        .prepare(
            "SELECT command FROM audit_log
             WHERE kind IN ('appearance.background_image', 'appearance.icon')",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(payloads.len(), 3);
    for payload in payloads {
        assert!(
            payload.contains("sha256") && payload.len() < 200,
            "{payload}"
        );
    }
}

/// Applies the migration of the carousel's default again, as an upgrade does.
fn upgrade(db: &rusqlite::Connection) {
    db.execute_batch(include_str!("../src/appearance_carousel_default.sql"))
        .unwrap();
}

#[test]
fn a_library_that_never_chose_a_carousel_gets_the_new_default() {
    let (_dir, store, db) = institution();
    let fresh = store.appearance().unwrap().carousel;
    assert_eq!(fresh, HomeCarousel::default());
    assert_eq!(fresh.model, CarouselModel::Coverflow);
    assert!(fresh.moves);
    // An older database, whose row still has the old default; twice, as tests repeat it.
    db.execute(
        "UPDATE appearance SET carousel_model = 'strip', carousel_moves = 0",
        [],
    )
    .unwrap();
    for _ in 0..2 {
        upgrade(&db);
        assert_eq!(store.appearance().unwrap().carousel, fresh);
    }
}

#[test]
fn a_saved_carousel_stays_even_when_it_is_the_old_default() {
    let (_dir, store, db) = institution();
    let old = HomeCarousel {
        model: CarouselModel::Strip,
        moves: false,
        ..HomeCarousel::default()
    };
    AppearanceSettings::change(
        &store,
        ADMIN,
        AppearanceCommand::Carousel {
            carousel: old,
            row_version: store.appearance().unwrap().row_version,
        },
    )
    .unwrap();
    upgrade(&db);
    assert_eq!(store.appearance().unwrap().carousel, old);
}

/// docs/specs/opac/full-text.md, item 10.
#[test]
fn the_ways_to_the_full_text_are_saved_over_the_version_read() {
    use elzevir_app::full_text::{FullText, Proxy, Resolver};
    use elzevir_app::material::ContentKind;

    let (_dir, store, _db) = institution();
    let before = store.appearance().unwrap();
    assert_eq!(before.full_text, FullText::default());
    let kinds = vec![ContentKind::Serial, ContentKind::Dataset];
    let ways = FullText {
        proxy: Proxy::typed("https://p.example/?u={url}", "a.example b.example").unwrap(),
        resolver: Resolver::typed("https://r.example/", "Texto", kinds).unwrap(),
    };
    let save = |actor, full_text: &FullText, row_version| {
        let full_text = full_text.clone();
        let command = AppearanceCommand::FullText {
            full_text,
            row_version,
        };
        AppearanceSettings::change(&store, actor, command)
    };
    assert!(save(CLERK, &ways, before.row_version).is_err());
    assert_eq!(
        save(ADMIN, &ways, before.row_version),
        Ok(AppearanceOutput::Done)
    );
    assert_eq!(store.appearance().unwrap().full_text, ways);
    assert_eq!(
        save(ADMIN, &FullText::default(), before.row_version),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
}
