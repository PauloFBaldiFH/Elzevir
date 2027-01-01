// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::field_search::SearchField;
use elzevir_app::listing::sort_key;

use super::*;
use crate::tests::{document, indexed};

/// An Instance titled `title` by `author`.
fn book(instance: i64, title: &str, author: &str) -> SearchDocument {
    let mut document = document(instance, instance, None, &["por"], &["Central"]);
    title.clone_into(&mut document.title);
    title.clone_into(&mut document.work_title);
    document.title_key = sort_key(title);
    document.contributors = vec![author.to_owned()];
    document
}

fn nearest(index: &TantivyIndex, field: SearchField, word: &str) -> Option<String> {
    index.nearest_word(field, word).unwrap()
}

#[test]
fn a_word_the_field_does_not_hold_becomes_the_nearest_one_most_records_hold() {
    let index = indexed(vec![
        book(1, "Ventos do norte", "Machado, Ana"),
        book(2, "Vento sul", "Machado, Rui"),
        book(3, "Vento leste", "Macedo, Íris"),
        book(4, "Canto do vento", "Lima, Clara"),
        book(5, "Educação de papel", "Ramos, Bia"),
    ]);
    // One typing error in a word of five letters; "vento" is held by more records than
    // "ventos".
    assert_eq!(
        nearest(&index, SearchField::Title, "vemto").as_deref(),
        Some("vento")
    );
    // The written form keeps its accents.
    assert_eq!(
        nearest(&index, SearchField::Title, "educasao").as_deref(),
        Some("educação")
    );
    // A word the field holds, in any case or accent, stays.
    assert_eq!(nearest(&index, SearchField::Title, "Vento"), None);
    assert_eq!(nearest(&index, SearchField::Title, "educacao"), None);
    // Each field has its own words; the search box has them all.
    assert_eq!(
        nearest(&index, SearchField::Contributor, "machdo").as_deref(),
        Some("machado")
    );
    assert_eq!(nearest(&index, SearchField::Title, "machdo"), None);
    assert_eq!(
        nearest(&index, SearchField::Any, "machdo").as_deref(),
        Some("machado")
    );
    // Short words, words with digits, codes and words too far stay.
    assert_eq!(nearest(&index, SearchField::Title, "sol"), None);
    assert_eq!(nearest(&index, SearchField::Title, "vent0"), None);
    assert_eq!(nearest(&index, SearchField::Identifier, "vemto"), None);
    assert_eq!(nearest(&index, SearchField::Title, "xyzzyx"), None);
}

#[test]
fn the_terms_hold_each_word_folded_and_written_under_its_field_and_any() {
    let terms = terms(&book(1, "Ação!", "Sá, Íris"));
    for expected in [
        "title\u{1f}acao",
        "title\u{1f}acao\u{1f}\u{1f}\u{1f}ação",
        "any\u{1f}acao\u{1f}\u{1f}\u{1f}ação",
        "author\u{1f}iris\u{1f}\u{1f}\u{1f}íris",
        "any\u{1f}sa",
    ] {
        assert!(
            terms.iter().any(|term| term == expected),
            "{expected}: {terms:?}"
        );
    }
}
