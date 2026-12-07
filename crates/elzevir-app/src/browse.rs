// SPDX-License-Identifier: GPL-3.0-or-later
//! Browsing a field's headings in alphabetical order (docs/specs/catalog/advanced-search.md,
//! items 58 and 59): the "Browse" mode of row 1 lists headings instead of searching.

use crate::advanced_search::{Mode, RowField, Rows};

/// Headings on one page (item 58).
pub const BROWSE_PAGE: usize = 20;

/// Longest browse key read from an address, in bytes; a heading's key is its text folded,
/// and no row holds more than [`crate::search::MAX_QUERY_CHARS`] characters.
pub const MAX_BROWSE_KEY_BYTES: usize = 1_024;

/// A field whose headings can be browsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowseField {
    /// Titles, the series' among them, as the title field searches them.
    Title,
    /// Contributors' names.
    Author,
    /// Subjects.
    Subject,
    /// Series titles.
    Series,
}

impl BrowseField {
    /// Every field, in the order the panel lists them.
    pub const ALL: [Self; 4] = [Self::Title, Self::Author, Self::Subject, Self::Series];

    /// The name its headings carry in the index, the exact mode's name (item 42).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::Subject => "subject",
            Self::Series => "series",
        }
    }

    /// The row field browsed, `None` for one without headings.
    #[must_use]
    pub const fn of(field: RowField) -> Option<Self> {
        match field {
            RowField::Title => Some(Self::Title),
            RowField::Author => Some(Self::Author),
            RowField::Subject => Some(Self::Subject),
            RowField::Series => Some(Self::Series),
            _ => None,
        }
    }

    /// The row field that searches a heading.
    #[must_use]
    pub const fn row_field(self) -> RowField {
        match self {
            Self::Title => RowField::Title,
            Self::Author => RowField::Author,
            Self::Subject => RowField::Subject,
            Self::Series => RowField::Series,
        }
    }
}

/// The parameter of the key a "Next" page starts at.
pub const BROWSE_FROM_PARAM: &str = "browse_from";

/// The parameter of the key a "Previous" page ends before.
pub const BROWSE_BEFORE_PARAM: &str = "browse_before";

/// What a request browses: row 1's field when its mode is "Browse" and the field has
/// headings, from the key a "Next" or "Previous" link carries, else from row 1's text
/// (item 58). A key longer than [`MAX_BROWSE_KEY_BYTES`] is ignored.
#[must_use]
pub fn browsed(rows: &Rows, pairs: &[(String, String)]) -> Option<(BrowseField, BrowseFrom)> {
    if rows.first.mode != Mode::Browse {
        return None;
    }
    let field = BrowseField::of(rows.first.field)?;
    let key = |name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .filter(|value| value.len() <= MAX_BROWSE_KEY_BYTES)
    };
    let from = key(BROWSE_BEFORE_PARAM)
        .map(BrowseFrom::Before)
        .or_else(|| key(BROWSE_FROM_PARAM).map(BrowseFrom::At))
        .unwrap_or_else(|| BrowseFrom::At(rows.first.text.clone()));
    Some((field, from))
}

/// Where a page starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseFrom {
    /// At the first heading whose key is this or after it: the typed text, folded, or the
    /// key a "Next" carries.
    At(String),
    /// The headings just before this key, for "Previous".
    Before(String),
}

/// One heading of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// The form most Instances carry.
    pub text: String,
    /// Its key: the text without accents, case or punctuation.
    pub key: String,
    /// The Instances that carry it, in any form.
    pub instances: usize,
}

/// One page of headings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowsePage {
    /// The headings, in key order.
    pub headings: Vec<Heading>,
    /// The key before which the previous page lies, when a heading lies before this page.
    pub previous: Option<String>,
    /// The key the next page starts at, when there is one.
    pub next: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browsed_fields_are_the_named_ones_with_headings() {
        for field in BrowseField::ALL {
            assert_eq!(BrowseField::of(field.row_field()), Some(field));
            assert_eq!(field.name(), field.row_field().name());
        }
        assert_eq!(BrowseField::of(RowField::Note), None);
        assert_eq!(BrowseField::of(RowField::Any), None);
    }

    fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
        values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn row_one_browses_from_its_text_or_the_key_a_link_carries() {
        let asked = pairs(&[("q", " Machado "), ("in", "author"), ("m", "browse")]);
        let rows = Rows::from_pairs(&asked, true);
        assert_eq!(
            browsed(&rows, &asked),
            Some((BrowseField::Author, BrowseFrom::At("Machado".to_owned())))
        );
        let mut next = asked.clone();
        next.push((BROWSE_FROM_PARAM.to_owned(), "machado de assis".to_owned()));
        assert_eq!(
            browsed(&rows, &next),
            Some((
                BrowseField::Author,
                BrowseFrom::At("machado de assis".to_owned())
            ))
        );
        next.push((BROWSE_BEFORE_PARAM.to_owned(), "lima".to_owned()));
        assert_eq!(
            browsed(&rows, &next),
            Some((BrowseField::Author, BrowseFrom::Before("lima".to_owned())))
        );
        // A key past the limit is ignored.
        let long = "a".repeat(MAX_BROWSE_KEY_BYTES + 1);
        let mut overlong = asked.clone();
        overlong.push((BROWSE_FROM_PARAM.to_owned(), long));
        assert_eq!(
            browsed(&rows, &overlong),
            Some((BrowseField::Author, BrowseFrom::At("Machado".to_owned())))
        );
        // Another mode, a field without headings, or a later row does not browse.
        for other in [
            pairs(&[("q", "x"), ("in", "author"), ("m", "exact")]),
            pairs(&[("q", "x"), ("in", "note"), ("m", "browse")]),
            pairs(&[("q", "x"), ("q2", "y"), ("in2", "title"), ("m2", "browse")]),
        ] {
            assert_eq!(browsed(&Rows::from_pairs(&other, true), &other), None);
        }
    }
}
