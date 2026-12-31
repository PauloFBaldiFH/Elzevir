// SPDX-License-Identifier: GPL-3.0-or-later
//! The age of a Work's audience against Koha's own code, recorded by
//! `tools/koha-parity/audience_age.pl` (docs/specs/circulation/checkout.md, items 23d to
//! 23f), with the choice the switch from Koha gives for its two preferences.

use jiff::civil::date;

use super::*;
use crate::audience::{starting_age, younger_than};
use crate::checkout::{CheckoutFacts, Confirm, FamilyDebt, Impossible, ItemFacts, check_checkout};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-audience-age-oracle.tsv");

/// The fields of the lines of a `kind`.
fn lines(kind: &str) -> impl Iterator<Item = Vec<&'static str>> {
    ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields[0] == kind)
}

/// Koha: `C4::Circulation::GetAgeRestriction`, with the markers FSK, PEGI, AGE and K.
#[test]
fn a_classification_gives_the_age_koha_reads_after_its_marker() {
    let mut compared = 0;
    for fields in lines("text") {
        let [_, text, koha] = fields[..] else {
            panic!("{fields:?}");
        };
        compared += 1;
        let ours = starting_age(text).map_or("none".to_owned(), |age| age.to_string());
        match text {
            // Written without a system of classification: Koha has no marker for it.
            "16 anos" => assert_eq!((koha, ours.as_str()), ("none", "16")),
            // Only "K16" is read: apart from the number, a "K" may be any letter.
            "k 16" => assert_eq!((koha, ours.as_str()), ("16", "none")),
            _ => assert_eq!(ours, koha, "{text}"),
        }
    }
    assert_eq!(compared, 18);
}

/// Koha: `C4::Circulation::CanBookBeIssued` (`AGE_RESTRICTION`) and
/// `C4::Reserves::CanItemBeReserved` (`ageRestricted`), in a library whose framework maps
/// the age to a field; without the mapping Koha lends to nobody younger and still takes
/// the hold, which here is refused.
#[test]
fn a_younger_patron_is_refused_or_asked_about_as_in_koha() {
    let today = date(2026, 6, 15);
    let mut compared = 0;
    for fields in lines("checkout") {
        let [
            _,
            marker,
            may_override,
            age,
            impossible,
            confirm,
            unmapped,
            hold,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        compared += 1;
        let marker = if marker == "none" { "" } else { marker };
        let row = CirculationRow {
            younger_than_audience: Some(YoungerThanAudience::from_koha(
                marker,
                may_override == "1",
            )),
            row_version: 7,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        // The day before the birthday, on the birthday, or no date of birth.
        let born = match age {
            "11" => Some(date(2014, 6, 16)),
            "12" => Some(date(2014, 6, 15)),
            _ => None,
        };
        let younger = younger_than("PEGI 12", born, today);
        let facts = CheckoutFacts {
            suspended: None,
            overdue: 0,
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts::default(),
            too_many: None,
            held_for_another: None,
            title_on_loan: false,
            apart: None,
            younger_than: younger,
            previous_loan: None,
            parts: None,
            pieces_missing: None,
        };
        let check = check_checkout(&facts, &policy.checkout());
        let refused = check.impossible.iter().flat_map(Impossible::koha_keys);
        let asked = check.confirm.iter().map(Confirm::koha_key);
        assert_eq!(koha_list(refused.copied()), impossible, "{fields:?}");
        assert_eq!(koha_list(asked), confirm, "{fields:?}");
        let minds = policy.younger_than_audience().value != YoungerThanAudience::Allow;
        assert_eq!(unmapped, "OK");
        assert_eq!(
            hold == "ageRestricted",
            minds && younger.is_some(),
            "{fields:?}"
        );
    }
    assert_eq!(compared, 12);
}

/// The names joined as the recording has them.
fn koha_list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.collect();
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(",")
    }
}
