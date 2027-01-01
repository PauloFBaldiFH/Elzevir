// SPDX-License-Identifier: GPL-3.0-or-later
//! What is typed in the search box, before it is read as words and codes
//! (docs/specs/catalog/search.md, items 5b and 5c).

use std::borrow::Cow;

use elzevir_app::search::number_without_label;

/// `text` without the word "ISBN" or "ISSN" before a number, and without the quotation mark
/// that has no pair: only two of them make a phrase, and one alone stopped the words from
/// being completed.
pub(crate) fn searched_text(text: &str) -> Cow<'_, str> {
    let text = number_without_label(text).unwrap_or(text);
    if text.matches('"').count().is_multiple_of(2) {
        return Cow::Borrowed(text);
    }
    match text.rsplit_once('"') {
        Some((before, after)) => Cow::Owned(format!("{before} {after}")),
        None => Cow::Borrowed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quotation_mark_with_no_pair_goes_away() {
        assert_eq!(searched_text("\"vidas sec"), " vidas sec");
        assert_eq!(
            searched_text("\"vidas secas\" guia\""),
            "\"vidas secas\" guia "
        );
        assert!(matches!(searched_text("\"vidas secas\""), Cow::Borrowed(_)));
        assert!(matches!(searched_text("vidas secas"), Cow::Borrowed(_)));
    }
}
