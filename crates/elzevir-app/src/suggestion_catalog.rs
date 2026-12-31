// SPDX-License-Identifier: GPL-3.0-or-later
//! What a purchase suggestion reads from the catalog: the fields of the record it comes
//! from, and the record the library already has (docs/specs/acquisitions/suggestions.md,
//! items 8 and 9).

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId, isbn13};
use elzevir_domain::suggestion::SuggestionStatus;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::catalog::{CatalogReader, InstanceView};
use crate::opac::{self, OpacError, OpacScope, OpacSearch};
use crate::opac_rules::OpacSight;
use crate::purchase_suggestions::{
    MAX_ISBN_CHARS, MAX_QUANTITY, MAX_TEXT_CHARS, Suggestion, SuggestionFields,
};
use crate::search::SearchIndex;

/// The first `max` characters of `text`, so a long catalog field still fits the form.
fn bounded(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The first year in `date`: four digits in a row, 1 to 9999.
fn year_of(date: &str) -> Option<u16> {
    let digits: Vec<char> = date.chars().collect();
    digits
        .windows(4)
        .filter(|window| window.iter().all(char::is_ascii_digit))
        .find_map(|window| {
            let year: String = window.iter().collect();
            year.parse::<u16>().ok().filter(|year| *year > 0)
        })
}

/// The suggestion's fields read from the Instance it is suggested from: title, first
/// contributor, publisher, place, series, first ISBN and year (item 8).
///
/// Koha: `opac/opac-suggestions.pl` with `biblionumber`, which fills the form from the
/// record.
#[must_use]
pub fn prefill(instance: &InstanceView) -> SuggestionFields {
    let text = |value: &Option<String>| value.as_deref().map(|text| bounded(text, MAX_TEXT_CHARS));
    SuggestionFields {
        title: bounded(&instance.title, MAX_TEXT_CHARS),
        author: instance
            .contributors
            .first()
            .map(|main| bounded(&main.name, MAX_TEXT_CHARS)),
        publisher: text(&instance.publisher),
        place: text(&instance.place),
        series: text(&instance.series),
        isbn: instance
            .identifiers
            .iter()
            .find(|(kind, _)| *kind == IdentifierKind::Isbn)
            .map(|(_, isbn)| bounded(isbn, MAX_ISBN_CHARS)),
        year: instance.date.as_deref().and_then(year_of),
        ..SuggestionFields::default()
    }
}

/// The purchase suggestion a subscription's renewal adds for the library itself: the
/// Instance's title, first contributor and publisher, the note staff typed and the branch
/// (docs/specs/serials/renewal-and-expiry.md, item 10).
///
/// Koha: `C4::Serials::ReNewSubscription` (`RenewSerialAddsSuggestion`)
#[must_use]
pub fn renewal_suggestion(
    instance: &InstanceView,
    branch: Option<BranchId>,
    note: Option<String>,
) -> SuggestionFields {
    let read = prefill(instance);
    SuggestionFields {
        title: read.title,
        author: read.author,
        publisher: read.publisher,
        note,
        branch,
        ..SuggestionFields::default()
    }
}

/// `text` lowercased, without accents and with every run of other characters than letters
/// and digits as one space, as the catalog's word rules compare words.
pub(crate) fn folded(text: &str) -> String {
    let plain: String = text
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `instance` is the title `fields` asks for: the same ISBN when the suggestion has
/// a valid one, otherwise the same title and, when the suggestion names one, an author
/// among its contributors.
fn same_title(fields: &SuggestionFields, instance: &InstanceView) -> bool {
    if let Some(isbn) = fields.isbn.as_deref().and_then(isbn13) {
        return instance.identifiers.iter().any(|(kind, value)| {
            *kind == IdentifierKind::Isbn && isbn13(value).as_deref() == Some(isbn.as_str())
        });
    }
    if folded(&instance.title) != folded(&fields.title) {
        return false;
    }
    fields.author.as_deref().is_none_or(|author| {
        instance
            .contributors
            .iter()
            .any(|contributor| same_author(author, &contributor.name))
    })
}

/// Whether the author a reader typed names the agent of `heading`: every word of one is a
/// word of the other, in any order, so "Machado de Assis" is "Assis, Machado de,
/// 1839-1908" and "Assis" is too, as a search for the author would find them.
fn same_author(typed: &str, heading: &str) -> bool {
    let typed = folded(typed);
    let heading = folded(heading);
    let typed: BTreeSet<&str> = typed.split(' ').filter(|word| !word.is_empty()).collect();
    let heading: BTreeSet<&str> = heading.split(' ').filter(|word| !word.is_empty()).collect();
    !typed.is_empty() && (typed.is_subset(&heading) || heading.is_subset(&typed))
}

/// The OPAC record the library already has for this suggestion, if any: looked for by ISBN
/// when it has a valid one, otherwise by title and author, among the first page of the
/// OPAC search, so a hidden Instance is never named (item 9, check 5).
///
/// Koha: `C4::Search::FindDuplicate`.
///
/// # Errors
/// [`OpacError`] when the index or the catalog fails.
pub fn find_duplicate<I, C>(
    index: &I,
    catalog: &C,
    fields: &SuggestionFields,
) -> Result<Option<InstanceId>, OpacError>
where
    I: SearchIndex + ?Sized,
    C: CatalogReader + ?Sized,
{
    let text = match (fields.isbn.as_deref().and_then(isbn13), &fields.author) {
        (Some(isbn), _) => isbn,
        (None, Some(author)) => format!("{} {author}", fields.title),
        (None, None) => fields.title.clone(),
    };
    let asked = OpacSearch {
        text: &text,
        scope: OpacScope::Catalog,
        collection: None,
        page: 1,
        refined: opac::Refined::default(),
        sight: OpacSight::Public,
    };
    let found = opac::search(index, catalog, None, &asked)?;
    for row in found.rows {
        if let Some(page) = opac::record(catalog, row.hit.instance, OpacSight::Public)?
            && same_title(fields, &page.instance)
        {
            return Ok(Some(row.hit.instance));
        }
    }
    Ok(None)
}

/// The purchase suggestion a long hold queue calls for: what the record says of the title,
/// the Items that would bring the queue down, and the queue itself in the note
/// (docs/specs/acquisitions/suggestions.md, item 12a).
#[must_use]
pub fn queue_suggestion(
    instance: &InstanceView,
    more: Option<u32>,
    note: String,
) -> SuggestionFields {
    SuggestionFields {
        quantity: more.map(|more| {
            u16::try_from(more)
                .unwrap_or(MAX_QUANTITY)
                .min(MAX_QUANTITY)
        }),
        note: Some(note),
        ..prefill(instance)
    }
}

/// The suggestion the library still works on among `made`: neither declined, nor already
/// on the shelf, nor archived.
#[must_use]
pub fn in_progress(made: &[Suggestion]) -> Option<&Suggestion> {
    made.iter().find(|suggestion| {
        !suggestion.archived
            && match suggestion.status {
                SuggestionStatus::Pending
                | SuggestionStatus::Checked
                | SuggestionStatus::Accepted
                | SuggestionStatus::Ordered => true,
                SuggestionStatus::Rejected | SuggestionStatus::Available => false,
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_come_from_the_first_four_digits() {
        assert_eq!(year_of("c2019."), Some(2019));
        assert_eq!(year_of("[19--]"), None);
        assert_eq!(year_of("2003-2005"), Some(2003));
        assert_eq!(year_of("0000"), None);
    }

    #[test]
    fn folding_ignores_accents_case_and_punctuation() {
        assert_eq!(
            folded("  Memórias  Póstumas: de Brás Cubas!"),
            "memorias postumas de bras cubas"
        );
        assert_eq!(folded("ÁGUA-VIVA"), "agua viva");
    }

    #[test]
    fn authors_match_in_any_order() {
        assert!(same_author(
            "Machado de Assis",
            "Assis, Machado de, 1839-1908"
        ));
        assert!(same_author("assis", "Assis, Machado de, 1839-1908"));
        assert!(same_author("Mendes, Carlos Alberto", "Carlos Mendes"));
        assert!(!same_author("Carla Mendes", "Mendes, Carlos"));
        assert!(!same_author(" - ", "Mendes, Carlos"));
    }
}
