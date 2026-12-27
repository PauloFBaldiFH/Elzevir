// SPDX-License-Identifier: GPL-3.0-or-later
//! The terms of a request to another library against what Koha shows, recorded on the oracle
//! by `tools/koha-parity/interlibrary_terms.pl`
//! (docs/specs/circulation/interlibrary-loan.md, item 79).

#![expect(
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_domain::interlibrary_terms::{Accepted, Terms};

const RECORDED: &str = include_str!("data/koha-interlibrary-terms-oracle.tsv");

/// The answers of the list `YES_NO` of the recording.
const LIST: &str = "Yes\nNo";

/// What each preference of the recording says of a copy and of a loan: the text and the
/// answers, as this library writes them. Of a kind left out, or of a preference Koha reads
/// as nothing, there is no text.
fn written(preference: &str) -> [(&'static str, &'static str); 2] {
    let all = ("for all", LIST);
    let nothing = ("", "");
    match preference {
        "nothing" | "broken" | "article alone" => [nothing, nothing],
        "all" => [all, all],
        // The mark that leaves a kind out does nothing under `all`.
        "all left out" => [("for all", ""), ("for all", "")],
        "all, article" => [("for articles", LIST), all],
        "all, article without a list" => [("for articles", ""), all],
        "all, article without text" => [("", LIST), all],
        "all, article left out" => [nothing, all],
        "all, book left out" => [all, nothing],
        other => panic!("{other} was not recorded"),
    }
}

#[test]
fn the_terms_shown_are_the_ones_koha_shows() {
    let mut seen = 0;
    for line in RECORDED.lines().filter(|line| line.starts_with("terms\t")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [_, preference, kind, accepted, shown, text, list] = fields[..] else {
            panic!("{line}");
        };
        let [copy, loan] = written(preference);
        let (said, answers) = if kind == "article" { copy } else { loan };
        let terms = Terms::written(said, answers);
        seen += 1;
        // Koha shows a page with the list alone here; nothing is asked (item 79).
        if preference == "all, article without text" && kind == "article" && accepted == "no" {
            assert_eq!((shown, text, terms), ("yes", "-", None), "{line}");
            continue;
        }
        let given = |terms: &Terms| Accepted {
            text: terms.text().to_owned(),
            answer: terms
                .answers()
                .first()
                .map_or("1", String::as_str)
                .to_owned(),
        };
        // Once accepted, it is not asked again.
        let asked =
            terms.filter(|terms| accepted == "no" || terms.accepted_by(&given(terms)).is_none());
        assert_eq!(asked.is_some(), shown == "yes", "{line}");
        if let Some(asked) = asked {
            assert_eq!(asked.text(), text, "{line}");
            assert_eq!(!asked.answers().is_empty(), list == "YES_NO", "{line}");
        }
    }
    assert_eq!(seen, 40);
}
