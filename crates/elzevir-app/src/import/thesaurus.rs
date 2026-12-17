// SPDX-License-Identifier: GPL-3.0-or-later
//! One versioned header thesaurus for sheet suggestions and inspection
//! (ADR 0015, decision 8). A match is lexical evidence only: it never
//! decides a column by itself.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Version of the thesaurus data and its normalization.
pub const VERSION: u8 = 1;

const ENTRIES: &str = include_str!("../../data/import-header-thesaurus.tsv");

/// Labels longer than this are not compared.
const MAX_LABEL_BYTES: usize = 128;

/// Comparison form of a header: Unicode decomposition without marks,
/// lowercase, every other character than a letter or digit as a space, and
/// spaces collapsed.
#[must_use]
pub fn normalize(label: &str) -> String {
    let folded: String = label
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One thesaurus line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// BCP 47 language tag of the alias.
    pub language: &'static str,
    /// The alias as written in the thesaurus.
    pub alias: &'static str,
    /// Qualified native destination.
    pub target: &'static str,
}

/// Every entry, in file order. Comment and blank lines are skipped; a
/// malformed line is skipped too, and the unit tests keep the file free of
/// them.
pub fn entries() -> impl Iterator<Item = Entry> {
    ENTRIES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let entry = Entry {
                language: fields.next()?,
                alias: fields.next()?,
                target: fields.next()?,
            };
            fields.next().is_none().then_some(entry)
        })
}

/// The destination whose alias has the same normalized form as `label`.
#[must_use]
pub fn lookup(label: &str) -> Option<&'static str> {
    if label.len() > MAX_LABEL_BYTES {
        return None;
    }
    let wanted = normalize(label);
    if wanted.is_empty() {
        return None;
    }
    entries()
        .find(|entry| normalize(entry.alias) == wanted)
        .map(|entry| entry.target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn every_line_parses_and_no_normalized_alias_is_repeated() {
        let lines = ENTRIES
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .count();
        let parsed: Vec<_> = entries().collect();
        assert_eq!(parsed.len(), lines, "a thesaurus line is malformed");
        let mut seen = BTreeMap::new();
        for entry in parsed {
            assert!(
                ["pt", "en", "es", "fr"].contains(&entry.language),
                "unexpected language tag {}",
                entry.language
            );
            assert!(
                seen.insert(normalize(entry.alias), entry.target).is_none(),
                "alias {} is repeated after normalization",
                entry.alias
            );
        }
    }

    #[test]
    fn spelling_variants_meet_in_one_form() {
        for label in ["Título", "TITULO", " título ", "titulo"] {
            assert_eq!(lookup(label), Some("Work.title"), "{label}");
        }
        assert_eq!(lookup("Código-de-barras"), Some("Item.catalog.barcode"));
        assert_eq!(lookup("code_a_barres"), Some("Item.catalog.barcode"));
        assert_eq!(lookup("Edición"), Some("Instance.editionStatement"));
        assert_eq!(lookup("subtitle"), None);
        assert_eq!(lookup("   "), None);
    }
}
