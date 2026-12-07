// SPDX-License-Identifier: GPL-3.0-or-later
//! A page of headings as the staff listing and the OPAC show it
//! (docs/specs/catalog/advanced-search.md, item 58).

use elzevir_app::advanced_search::{Mode, Row, Rows};
use elzevir_app::browse::{BROWSE_BEFORE_PARAM, BROWSE_FROM_PARAM, BrowseField, BrowsePage};
use elzevir_web_templates::{HeadingLine, HeadingsView, url_encode};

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
