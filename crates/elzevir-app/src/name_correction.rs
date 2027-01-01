// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a heading is the correction of another one, and where its name parts are then
//! (docs/specs/catalog/marc21-mapping.md, §7, item 4a).
use std::collections::BTreeSet;

use elzevir_domain::call_number::folded;

use crate::catalog::NamePart;

/// Whether two names have a word or a date in common: the correction of a name keeps one,
/// and another person's name put in its place has none.
#[must_use]
pub fn share_a_word(was: &str, now: &str) -> bool {
    let words = |name: &str| -> BTreeSet<String> {
        folded(name)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.chars().count() > 2)
            .map(str::to_owned)
            .collect()
    };
    !words(was).is_disjoint(&words(now))
}

/// The parts of the heading `was`, where they start in `now`: the dates of a person and the
/// unit of an organization stay apart from the name when a letter of it is corrected. A
/// part whose beginning was itself rewritten is not found again, and has none.
#[must_use]
pub fn moved_parts(was: &str, parts: &[NamePart], now: &str) -> Vec<NamePart> {
    let old: Vec<char> = was.chars().collect();
    let new: Vec<char> = now.chars().collect();
    let same = |pairs: &mut dyn Iterator<Item = (&char, &char)>| {
        pairs.take_while(|(old, new)| old == new).count()
    };
    let before = same(&mut old.iter().zip(&new));
    let after = same(&mut old.iter().rev().zip(new.iter().rev()));
    parts
        .iter()
        .filter_map(|part| {
            let to_the_end = old.len().checked_sub(part.start)?;
            let start = if part.start < before {
                part.start
            } else if to_the_end < after {
                new.len().checked_sub(to_the_end)?
            } else {
                return None;
            };
            Some(NamePart { start, ..*part })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::NamePartKind;

    use super::*;

    fn starts(was: &str, part: &str, now: &str) -> Option<String> {
        let start = was.chars().count() - part.chars().count();
        let parts = [NamePart {
            kind: NamePartKind::Date,
            start,
        }];
        moved_parts(was, &parts, now)
            .first()
            .map(|part| now.chars().skip(part.start).collect())
    }

    #[test]
    fn a_part_is_found_again_when_the_name_before_it_or_its_own_end_is_corrected() {
        let found = |was, part, now| starts(was, part, now);
        assert_eq!(
            found(
                "Lemos, Teodora, 1950-",
                "1950-",
                "Lemos, Teodora Maria, 1950-"
            )
            .as_deref(),
            Some("1950-")
        );
        assert_eq!(
            found(
                "Lemos, Teodora, 1950-",
                "1950-",
                "Lemos, Teodora, 1950-2020"
            )
            .as_deref(),
            Some("1950-2020")
        );
        // The date was taken away, or begins otherwise: nothing is guessed.
        assert_eq!(
            found("Lemos, Teodora, 1950-", "1950-", "Lemos, Teodora"),
            None
        );
        assert_eq!(
            found("Lemos, Teodora, 1950-", "1950-", "Lemos, Teodora, 2050-x"),
            None
        );
    }
}
