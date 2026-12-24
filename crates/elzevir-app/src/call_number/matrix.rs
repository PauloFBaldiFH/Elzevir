// SPDX-License-Identifier: GPL-3.0-or-later
//! Every classification system with every notation a profile offers, and every language whose
//! articles are left out (docs/specs/catalog/call-number-validation.md, CN-19). The author
//! table is invented; the Cutter of the Library of Congress is read by hand in sheet G 63.

use elzevir_domain::call_number::AuthorTable;
use elzevir_domain::catalog::AgentKind;

use super::tests::{agent, record};
use super::{Mark, Method, Profile, TableDigits};
use crate::catalog::NewRecord;

/// The class of each system: signs, letters, points and zeroes stay as recorded.
const SYSTEMS: [(&str, &str); 4] = [
    ("ddc", "028.5"),
    ("udc", "821.134.3(81)-31"),
    ("lcc", "QA76.73"),
    ("local-cdb", "B869.3"),
];

/// Each notation for `Assis, Machado de`, `Dom Casmurro`. Table rows: `Assi 848`, `Do 729`.
const NOTATIONS: [(Method, TableDigits, Mark, &str); 9] = [
    (Method::Table, TableDigits::Original, Mark::None, "A848"),
    (Method::Table, TableDigits::Original, Mark::One, "A848d"),
    (Method::Table, TableDigits::Original, Mark::Three, "A848dom"),
    (Method::Table, TableDigits::PhaThree, Mark::One, "A848d"),
    (Method::Table, TableDigits::PhaTwo, Mark::One, "A84d"),
    (Method::Title, TableDigits::Original, Mark::One, "D729"),
    (Method::Title, TableDigits::PhaTwo, Mark::One, "D72"),
    (Method::Letters, TableDigits::Original, Mark::None, "ASS"),
    // Initial vowel, `s` is 8; expansion, `s` is 7.
    (Method::Lc, TableDigits::Original, Mark::None, "A87"),
];

fn table() -> AuthorTable {
    AuthorTable::parse("Assi 848\nDo 729\n").unwrap().0
}

fn book() -> NewRecord {
    let author = agent(AgentKind::Person, "Assis, Machado de", true);
    record(vec![author], None)
}

fn number(profile: &Profile, book: &NewRecord) -> String {
    let prepared = profile.prepare(book, Some(&table()), "").unwrap();
    prepared.compose("", "", "").unwrap()
}

#[test]
fn every_system_takes_every_notation() {
    for (scheme, class) in SYSTEMS {
        let mut book = book();
        book.classification = Some(class.to_owned());
        book.classification_scheme = Some(scheme.to_owned());
        for (method, digits, mark, notation) in NOTATIONS {
            let profile = Profile {
                scheme: scheme.to_owned(),
                method,
                digits,
                mark,
                layout: "{class};{notation}".to_owned(),
                ..Profile::default()
            };
            // Only the first Cutter after a class of the Library of Congress has a point.
            let point = if scheme == "lcc" && method == Method::Lc {
                "."
            } else {
                ""
            };
            assert_eq!(
                number(&profile, &book),
                format!("{class} {point}{notation}"),
                "{scheme} {method:?} {digits:?} {mark:?}"
            );
        }
        let bare = Profile {
            scheme: scheme.to_owned(),
            method: Method::None,
            layout: "{class}".to_owned(),
            ..Profile::default()
        };
        assert_eq!(number(&bare, &book), class);
    }
}

#[test]
fn the_article_of_each_language_is_left_out_of_the_mark() {
    let profile = Profile {
        mark: Mark::Three,
        layout: "{notation}".to_owned(),
        ..Profile::default()
    };
    for (language, title, notation) in [
        ("por", "Os sertões", "A848ser"),
        ("eng", "The river", "A848riv"),
        ("spa", "Los ríos", "A848rio"),
        ("fre", "L’étranger", "A848etr"),
        ("ger", "Das Boot", "A848boo"),
        // The same word is no article in another language, nor when none is known.
        ("eng", "Os sertões", "A848oss"),
        ("", "The river", "A848the"),
    ] {
        let mut book = book();
        book.instance.title = title.to_owned();
        book.languages = [language]
            .into_iter()
            .filter(|code| !code.is_empty())
            .map(str::to_owned)
            .collect();
        assert_eq!(number(&profile, &book), notation, "{language} {title}");
    }
}
