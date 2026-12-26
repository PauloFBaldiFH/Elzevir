// SPDX-License-Identifier: GPL-3.0-or-later
//! A Work whose audience starts at an age the patron does not have yet (evolution roadmap
//! item W2-29; docs/specs/circulation/checkout.md, items 23d to 23f).

use super::hold_end::choose;
use super::on_site::{AT, lend, reading_room};
use super::*;

/// A library whose title has this audience, and a patron born on this day.
fn title_for(dir: &tempfile::TempDir, audience: Option<&str>, born: Option<&str>) -> Library {
    let library = reading_room(dir, "5");
    library.rules(&[("reservesallowed", ""), ("onshelfholds", "1")]);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute("UPDATE works SET audience = ?1", [audience])
        .unwrap();
    connection
        .execute("UPDATE patrons SET date_of_birth = ?1", [born])
        .unwrap();
    library
}

fn decide(library: &Library, answer: &'static str) {
    choose(
        library,
        ChoiceKey::YoungerThanAudience,
        ChoiceValue::Option(OptionName(answer)),
    );
}

fn hold(library: &Library, by_patron: bool) -> Result<HoldPlaced, HoldRefused> {
    let asked = (HoldLevel::Record, library.central);
    library.hold_asked(library.patron, "0003", asked, by_patron)
}

/// Whether the refusal is only of the age, 16, as the library chose.
fn only_the_age(young: &elzevir_domain::checkout::TooYoung) -> bool {
    young.from == 16 && matches!(young.origin, Source::Institution { .. })
}

#[test]
fn a_younger_patron_borrows_and_holds_as_the_library_chose() {
    let dir = tempfile::tempdir().unwrap();
    // The checkout is the day before the patron's sixteenth birthday.
    let library = title_for(
        &dir,
        Some("Não recomendado para menores de 16 anos"),
        Some("2010-11-13"),
    );
    // Koha's default: nothing is said.
    assert_eq!(lend(&library, "0001", AT, false).unwrap().alerts, []);

    decide(&library, "confirmation");
    let Err(CheckoutRefusal::NeedsConfirmation(asked)) = lend(&library, "0002", AT, false) else {
        panic!("lent without asking");
    };
    assert!(
        matches!(&asked[..], [Confirm::TooYoung(young)] if only_the_age(young)),
        "{asked:?}"
    );
    library.lend("0002", AT, true).unwrap();

    decide(&library, "block");
    let Err(CheckoutRefusal::Impossible(refused)) = library.lend("0003", AT, true) else {
        panic!("lent to a younger patron");
    };
    assert!(
        matches!(&refused[..], [Impossible::TooYoung(young)] if only_the_age(young)),
        "{refused:?}"
    );
    // On the birthday the title is theirs.
    lend(&library, "0003", "2026-11-13T10:00:00-03:00", false).unwrap();
}

#[test]
fn a_hold_is_refused_while_the_library_minds_the_age() {
    let dir = tempfile::tempdir().unwrap();
    let library = title_for(&dir, Some("16+"), Some("2015-01-01"));
    for answer in ["confirmation", "block"] {
        decide(&library, answer);
        for by_patron in [true, false] {
            assert_eq!(
                hold(&library, by_patron).map(|placed| placed.priority),
                Err(HoldRefused::Rules(HoldRefusal::TooYoung { from: 16 })),
                "{answer}"
            );
        }
    }
    decide(&library, "noblock");
    assert_eq!(hold(&library, true).map(|placed| placed.priority), Ok(1));
}

#[test]
fn without_an_age_on_either_side_nothing_is_asked() {
    for (audience, born) in [
        (None, Some("2020-01-01")),
        (Some("Livre"), Some("2020-01-01")),
        (Some("Até 10 anos"), Some("2020-01-01")),
        (Some("18 anos"), None),
        (Some("18 anos"), Some("1980-01-01")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = title_for(&dir, audience, born);
        decide(&library, "block");
        let lent = lend(&library, "0001", AT, false);
        assert_eq!(lent.unwrap().alerts, [], "{audience:?} {born:?}");
        assert_eq!(
            hold(&library, true).map(|placed| placed.priority),
            Ok(1),
            "{audience:?} {born:?}"
        );
    }
}
