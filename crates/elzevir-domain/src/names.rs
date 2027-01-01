// SPDX-License-Identifier: GPL-3.0-or-later
//! How names are put in order and compared (docs/specs/interface/interaction-patterns.md,
//! section 1.11): as somebody reads them, without regard to accents or letter case.

use std::cmp::Ordering;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// `text` trimmed, in lower case and without accents. Punctuation and the spaces inside stay.
#[must_use]
pub fn plain(text: &str) -> String {
    let text = text.trim();
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    // Lowered as a whole, so a final Greek sigma stays final on both sides.
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// The order of two names: `Ávila` is among those with A, and `da Costa` among those with D.
#[must_use]
pub fn compare(one: &str, other: &str) -> Ordering {
    if one.is_ascii() && other.is_ascii() {
        return lower(one).cmp(lower(other));
    }
    plain(one).cmp(&plain(other))
}

fn lower(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.trim().bytes().map(|byte| byte.to_ascii_lowercase())
}

/// Whether two names are one to who reads them.
#[must_use]
pub fn same(one: &str, other: &str) -> bool {
    compare(one, other).is_eq()
}

/// Whether `wanted` is the name of one of `others`. `own` is the name the entry being changed has
/// now: a register may have had two names alike since before they were refused, and saving one
/// of them again is no new repetition, unless it comes nearer to the other.
pub fn taken<S: AsRef<str>>(
    wanted: &str,
    own: Option<&str>,
    others: impl IntoIterator<Item = S>,
) -> bool {
    let own = own.map_or(Likeness::Different, |own| likeness(own, wanted));
    others
        .into_iter()
        .any(|other| likeness(other.as_ref(), wanted) > own)
}

/// How near two names are, from apart to equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Likeness {
    Different,
    /// But for accents and letter case.
    Plain,
    /// But for the case of the letters A to Z, which is how the database's own rules compare.
    Ascii,
    Equal,
}

fn likeness(one: &str, other: &str) -> Likeness {
    if one == other {
        Likeness::Equal
    } else if one.eq_ignore_ascii_case(other) {
        Likeness::Ascii
    } else if same(one, other) {
        Likeness::Plain
    } else {
        Likeness::Different
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn names_are_in_the_order_somebody_reads_them() {
        let mut names = [
            "Zanetti", "Óliver", "da Costa", "Élcio", "Ávila", "Moura", "Barros", "Alves", "avila",
            "ÁVILA", "Çelik", "Costa",
        ];
        names.sort_by(|one, other| compare(one, other).then_with(|| one.cmp(other)));
        assert_eq!(
            names,
            [
                "Alves", "avila", "ÁVILA", "Ávila", "Barros", "Çelik", "Costa", "da Costa",
                "Élcio", "Moura", "Óliver", "Zanetti"
            ]
        );
    }

    #[test]
    fn one_name_is_the_same_whatever_its_accents_and_case() {
        for (one, other) in [
            ("Cartão", "CARTAO"),
            ("Público", "publico"),
            ("Térreo", " terreo "),
            // Written with the accent apart from its letter.
            ("Jose\u{301}", "JOSÉ"),
            ("ΌΔΟΣ", "όδος"),
        ] {
            assert!(same(one, other), "{one} {other}");
        }
        for (one, other) in [("Sala 1", "Sala 2"), ("Ana-Lia", "Ana Lia"), ("", "a")] {
            assert!(!same(one, other), "{one} {other}");
        }
    }

    #[test]
    fn a_repeated_name_is_taken_and_two_old_ones_alike_stay() {
        assert!(taken("Público", None, ["Infantil", "publico"]));
        assert!(!taken("Público", None, ["Infantil"]));
        // Both are there from before: each is saved again, or gets its accents right.
        assert!(!taken("Público", Some("Público"), ["publico"]));
        assert!(!taken("PÚBLICO", Some("Público"), ["publico"]));
        // But it does not take the very name of the other, which the database refuses.
        assert!(taken("publico", Some("Público"), ["publico"]));
        assert!(taken("PUBLICO", Some("Público"), ["publico"]));
        assert!(!taken("Central", Some("Central"), ["CENTRAL"]));
        // One that had another name does not become a repetition.
        assert!(taken("Público", Some("Infantil"), ["publico"]));
    }

    proptest! {
        /// The database puts rows in order by it, so it has to be one order for every text.
        #[test]
        fn it_is_one_order(a in "\\PC{0,6}", b in "[aAáÁbB ~]{0,4}", c in "[aAáÁbB ~é]{0,4}") {
            for (one, other) in [(&a, &b), (&b, &c), (&a, &c)] {
                prop_assert_eq!(compare(one, other), plain(one).cmp(&plain(other)));
                prop_assert_eq!(compare(one, other), compare(other, one).reverse());
            }
        }
    }
}
