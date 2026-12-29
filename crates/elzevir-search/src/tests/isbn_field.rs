// SPDX-License-Identifier: GPL-3.0-or-later
//! The ISBN asked for by its own field, as the advanced search, SRU and Z39.50 ask.

use elzevir_app::field_search::{
    FieldQuery, FieldSearch, FieldTerm, SearchField, Truncation, WordMatch,
};
use elzevir_app::search::normalized_identifier;
use elzevir_domain::catalog::IdentifierKind;

use super::*;

/// docs/specs/catalog/search.md, item 5; audit of rules, BIB-9.
#[test]
fn the_isbn_field_finds_either_form_of_the_number_however_it_was_punctuated() {
    let index = indexed(
        [
            (1, "080442957X"),
            (2, "9780804429573 :"),
            (3, "978-85-7232-040-5"),
        ]
        .map(|(id, isbn)| SearchDocument {
            identifiers: vec![normalized_identifier(IdentifierKind::Isbn, isbn)],
            ..document(id, id, None, &[], &[])
        })
        .into(),
    );
    let found = |text: &str, truncation| -> Vec<i64> {
        let asked = FieldQuery::Term(FieldTerm {
            field: SearchField::Identifier,
            matching: WordMatch::All,
            text: text.to_owned(),
            truncation,
        });
        let mut ids: Vec<i64> = index
            .search_fields(&asked, SearchScope::Public, 0, 10)
            .unwrap()
            .hits
            .iter()
            .map(|hit| hit.instance.0)
            .collect();
        ids.sort_unstable();
        ids
    };
    for typed in ["0-8044-2957-x", "978-0-8044-2957-3", "9780804429573 :"] {
        assert_eq!(found(typed, Truncation::None), [1, 2], "{typed}");
    }
    assert_eq!(found("8572320407", Truncation::None), [3]);
    // The start of a number is no number, so it has no other form.
    assert_eq!(found("978080442957", Truncation::Right), [2]);
}
