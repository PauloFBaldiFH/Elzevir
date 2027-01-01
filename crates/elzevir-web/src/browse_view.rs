// SPDX-License-Identifier: GPL-3.0-or-later
//! A page of headings as the staff listing and the OPAC show it
//! (docs/specs/catalog/advanced-search.md, item 58), and the spelling suggestion (item 60).

use elzevir_app::advanced_search::{Mode, Row, Rows};
use elzevir_app::browse::{BROWSE_BEFORE_PARAM, BROWSE_FROM_PARAM, BrowseField, BrowsePage};
use elzevir_app::fewer_words::FewerWords;
use elzevir_web_templates::{FewerWordsLine, HeadingLine, HeadingsView, Suggestion, url_encode};

use crate::facets::{self, Asked};

/// `page` of `field`'s headings over the search `asked`: each heading opens the exact
/// search of the field for it (item 42) with the filters in force, which the headings of
/// the whole catalog do not narrow; "Previous" and "Next" keep `asked`.
pub(crate) fn view(page: &BrowsePage, field: BrowseField, asked: Asked<'_>) -> HeadingsView {
    let heading_url = |text: &str| {
        let rows = Rows {
            first: Row {
                field: field.row_field(),
                mode: Mode::Exact,
                text: text.to_owned(),
                ..Row::default()
            },
            later: Vec::new(),
        };
        Asked {
            query: text,
            rows: &rows,
            ..asked
        }
        .url()
    };
    let paged = |name: &str, key: &String| format!("{}&{name}={}", asked.url(), url_encode(key));
    HeadingsView {
        field_key: facets::field_key(field.row_field()),
        headings: page
            .headings
            .iter()
            .map(|heading| HeadingLine {
                text: heading.text.clone(),
                url: heading_url(&heading.text),
                instances: heading.instances,
            })
            .collect(),
        previous_url: page
            .previous
            .as_ref()
            .map(|key| paged(BROWSE_BEFORE_PARAM, key)),
        next_url: page.next.as_ref().map(|key| paged(BROWSE_FROM_PARAM, key)),
    }
}

/// The line that says what was left out of a search that found nothing whole
/// (docs/specs/catalog/search.md, item 5d).
pub(crate) fn fewer_line(fewer: FewerWords) -> FewerWordsLine {
    FewerWordsLine {
        typed: fewer.typed,
        left_out: fewer.left_out,
    }
}

/// "Did you mean …?" for the corrected rows `fixed` of the search `asked`: their words,
/// and the search with them in place of the rows typed (item 60).
pub(crate) fn suggestion(fixed: &Rows, asked: Asked<'_>) -> Suggestion {
    let text = std::iter::once(&fixed.first)
        .chain(&fixed.later)
        .filter(|row| row.has_text())
        .map(|row| row.text.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    Suggestion {
        text,
        url: Asked {
            query: &fixed.first.text,
            rows: fixed,
            ..asked
        }
        .url(),
    }
}
