// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of each patron's notices (docs/specs/circulation/notice-language.md).

use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::circulation_rules::RuleBook;
use elzevir_app::patrons::PatronRefusal;
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};

use super::*;

/// The OPAC offers `languages`, over the version stored.
fn offer(library: &Library, languages: &[Language]) {
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let row_version = connection
        .query_row(
            "SELECT row_version FROM appearance WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    submit(
        &library.store,
        WriteCommand::Appearance(AppearanceCommand::Languages {
            languages: OpacLanguages::of(languages).unwrap(),
            selector: LanguageSelector::Both,
            row_version,
        }),
    )
    .unwrap();
}

fn write(library: &Library, language: Option<Language>, body: Option<&str>) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetNoticeText {
            kind: NoticeTextKind::Checkout,
            language,
            text: body.map(|body| NoticeText {
                subject: "S".to_owned(),
                body: body.to_owned(),
            }),
        }),
    )
    .unwrap();
}

/// Each pending e-mail, from a library whose own language is Portuguese: the language it
/// goes in and the library's text.
fn going_out(library: &Library) -> Vec<(Language, Option<String>)> {
    let pending = library.store.pending_emails(10).unwrap();
    pending
        .into_iter()
        .map(|mut notice| {
            let language = notice.choose_language(Language::Portuguese);
            (language, notice.text.map(|text| text.body))
        })
        .collect()
}

#[test]
fn each_patron_gets_the_notice_in_their_language_while_the_library_offers_it() {
    use Language::{English, Portuguese};
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"), BOTH);
    let bia = library.patron("2", Some("bia@example.org"), BOTH);
    library.item("0001");
    library.item("0002");
    library.lend("0001", ana, "2026-12-01");
    library.lend("0002", bia, "2026-12-01");
    let choose = |patron, language| {
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::SetNoticeLanguage { patron, language }),
        )
    };
    choose(ana, Some(English)).unwrap();
    let read = |patron| library.store.patron(patron).unwrap().unwrap();
    assert_eq!(read(ana).notice_language, Some(English));
    assert_eq!(read(bia).notice_language, None);

    // Only what the OPAC offers now counts, for a notice already waiting too (item 2).
    let own = || (Portuguese, None::<String>);
    assert_eq!(going_out(&library), [own(), own()]);
    offer(&library, &[Portuguese, English]);
    assert_eq!(going_out(&library), [(English, None), own()]);

    // The library's own text goes whole until it is written in that language (item 3).
    write(&library, None, Some("Em português: {items}"));
    let main = || (Portuguese, Some("Em português: {items}".to_owned()));
    assert_eq!(going_out(&library), [main(), main()]);
    write(&library, Some(English), Some("In English: {items}"));
    let translated = || (English, Some("In English: {items}".to_owned()));
    assert_eq!(going_out(&library), [translated(), main()]);
    // Without the library's own, the other stays.
    write(&library, None, None);
    assert_eq!(going_out(&library), [translated(), own()]);

    offer(&library, &[Portuguese]);
    assert_eq!(going_out(&library), [own(), own()]);
    offer(&library, &[English, Portuguese]);
    write(&library, Some(English), None);
    assert_eq!(going_out(&library), [(English, None), own()]);

    choose(ana, None).unwrap();
    assert_eq!(read(ana).notice_language, None);
    let refused = choose(PatronId(999), Some(English));
    assert!(
        matches!(
            refused,
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(
                PatronRefusal::UnknownPatron
            )))
        ),
        "{refused:?}"
    );
}

#[test]
fn a_text_in_another_language_is_checked_like_the_librarys() {
    let library = library();
    for text in ["", "{author}"] {
        let refused = submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetNoticeText {
                kind: NoticeTextKind::Checkout,
                language: Some(Language::English),
                text: Some(NoticeText {
                    subject: "S".to_owned(),
                    body: text.to_owned(),
                }),
            }),
        );
        assert!(
            matches!(refused, Err(CommandFailed::Rejected(_))),
            "{text}: {refused:?}"
        );
    }
    let short = |text: &str| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetShortNoticeText {
                kind: NoticeTextKind::Checkout,
                language: Some(Language::English),
                text: Some(text.to_owned()),
            }),
        )
    };
    assert!(short("two\nlines").is_err());
    short("{library}: {items}").unwrap();
    let rules = library.store.notice_rules().unwrap();
    assert_eq!(rules.other_texts, []);
    assert_eq!(rules.short_texts, []);
    assert_eq!(
        rules.other_short_texts,
        [(
            Language::English,
            NoticeTextKind::Checkout,
            "{library}: {items}".to_owned()
        )]
    );
}
