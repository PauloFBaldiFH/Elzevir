// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's codes written in more than one way. Its database compares text without regard to
//! case, accents or spaces at the end (`utf8mb4_unicode_ci`), so an Item with the type
//! `liv` has the type `LIV` there; here the two would be different
//! (docs/specs/migration/koha-cutover.md, item 4a).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// What a code names.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum CodeKind {
    /// `branches.branchcode`.
    Branch,
    /// `categories.categorycode`.
    Category,
    /// `itemtypes.itemtype`.
    ItemType,
    /// An authorised value of `LOC`.
    Location,
    /// An authorised value of `CCODE`.
    Collection,
}

/// How many values of each kind were written another way.
pub type Respelled = BTreeMap<CodeKind, u64>;

/// The codes of the tables that declare them, by what Koha's database compares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spellings(BTreeMap<(CodeKind, String), String>);

impl Spellings {
    /// Notes that the table of `kind` declares `code`.
    pub fn declare(&mut self, kind: CodeKind, code: &str) {
        let code = code.trim();
        if !code.is_empty() {
            self.0
                .entry((kind, compared(code)))
                .or_insert_with(|| code.to_owned());
        }
    }

    /// Notes an authorised value of `category`, when it is a location or a collection.
    pub fn declare_value(&mut self, category: &str, code: &str) {
        match category.trim() {
            "LOC" => self.declare(CodeKind::Location, code),
            "CCODE" => self.declare(CodeKind::Collection, code),
            _ => {}
        }
    }

    /// The code as its table writes it; `None` when `code` is already so, or is in no table.
    #[must_use]
    pub fn corrected(&self, kind: CodeKind, code: &str) -> Option<&str> {
        let code = code.trim();
        if code.is_empty() {
            return None;
        }
        self.0
            .get(&(kind, compared(code)))
            .map(String::as_str)
            .filter(|declared| *declared != code)
    }
}

/// A text as Koha's database compares it.
fn compared(text: &str) -> String {
    text.trim_end()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_found_in_any_case_with_accents_and_spaces_at_the_end() {
        let mut spellings = Spellings::default();
        spellings.declare(CodeKind::ItemType, "LIV");
        spellings.declare(CodeKind::Branch, "São");
        let corrected = |kind, code| spellings.corrected(kind, code);
        assert_eq!(corrected(CodeKind::ItemType, "liv"), Some("LIV"));
        assert_eq!(corrected(CodeKind::ItemType, "Liv "), Some("LIV"));
        assert_eq!(corrected(CodeKind::Branch, "SAO"), Some("São"));
        // As the table writes it, of another kind, or of no table: nothing to correct.
        assert_eq!(corrected(CodeKind::ItemType, "LIV"), None);
        assert_eq!(corrected(CodeKind::ItemType, "LIV "), None);
        assert_eq!(corrected(CodeKind::Branch, "liv"), None);
        assert_eq!(corrected(CodeKind::ItemType, "DVD"), None);
        assert_eq!(corrected(CodeKind::ItemType, ""), None);
    }

    #[test]
    fn only_locations_and_collections_are_read_from_the_authorised_values() {
        let mut spellings = Spellings::default();
        spellings.declare_value("LOC", "GER");
        spellings.declare_value("CCODE", "FIC");
        spellings.declare_value("LOST", "1");
        assert_eq!(
            spellings.corrected(CodeKind::Location, "ger"),
            Some("GER")
        );
        assert_eq!(
            spellings.corrected(CodeKind::Collection, "fic"),
            Some("FIC")
        );
        assert_eq!(spellings.corrected(CodeKind::Location, "fic"), None);
    }
}
