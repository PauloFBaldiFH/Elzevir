// SPDX-License-Identifier: GPL-3.0-or-later
//! "You searched for X; see Y": the line above the OPAC's results when the words typed are
//! a variant form of a name or subject (docs/specs/opac/search-and-record.md, items 26 to
//! 30; evolution roadmap item `W2-31`).

use elzevir_app::advanced_search::{Mode, RowField, Rows};
use elzevir_app::authority_search::{AuthorityClass, AuthorityLookup, SeeReference};
use elzevir_app::search::{Facet, Filter, SearchIndex, SearchQuery, SearchScope};
use elzevir_web_templates::{I18n, SeeLine, url_encode};

use crate::facets::{FILTER_PARAM, OPAC_SEARCH};

/// A heading to see, with how many titles the public finds under it.
pub(crate) struct Seen {
    reference: SeeReference,
    titles: usize,
}

/// The classes a search of `rows` may name: none unless it is one row that asks for all
/// its words (item 28).
fn classes(rows: &Rows) -> &'static [AuthorityClass] {
    if !rows.later.is_empty() || rows.first.mode != Mode::All || !rows.first.has_text() {
        return &[];
    }
    match rows.first.field {
        RowField::Any => &[AuthorityClass::Agent, AuthorityClass::Subject],
        RowField::Author => &[AuthorityClass::Agent],
        RowField::Subject => &[AuthorityClass::Subject],
        _ => &[],
    }
}

const fn facet(class: AuthorityClass) -> Facet {
    match class {
        AuthorityClass::Agent => Facet::Author,
        AuthorityClass::Subject => Facet::Subject,
    }
}

/// The headings to see for the search of `rows`, without those no public title carries.
/// The search goes on without them when an index cannot be read (item 30).
pub(crate) fn seen(
    lookup: &dyn AuthorityLookup,
    index: &dyn SearchIndex,
    rows: &Rows,
) -> Vec<Seen> {
    let classes = classes(rows);
    if classes.is_empty() {
        return Vec::new();
    }
    let references = lookup.see(classes, &rows.first.text).unwrap_or_default();
    let seen: Vec<Seen> = references
        .into_iter()
        .filter_map(|reference| {
            let filters = [Filter {
                facet: facet(reference.class),
                value: reference.heading.clone(),
            }];
            let query = SearchQuery {
                filters: &filters,
                ..SearchQuery::words("")
            };
            let titles = index
                .search(&query, SearchScope::Public, 0, 1)
                .map_or(0, |found| found.total);
            (titles > 0).then_some(Seen { reference, titles })
        })
        .collect();
    if seen.iter().all(|seen| seen.reference.adopted) {
        return Vec::new();
    }
    seen
}

/// The lines of `seen` for what was `typed`.
pub(crate) fn lines(t: &I18n, typed: &str, seen: &[Seen]) -> Vec<SeeLine> {
    seen.iter()
        .map(|Seen { reference, titles }| SeeLine {
            said: t.get_with(
                if reference.adopted {
                    "see-reference-adopted"
                } else {
                    "see-reference"
                },
                "typed",
                typed,
            ),
            heading: reference.heading.clone(),
            url: format!(
                "{OPAC_SEARCH}?{FILTER_PARAM}={}",
                url_encode(&format!(
                    "{}:{}",
                    facet(reference.class).name(),
                    reference.heading
                ))
            ),
            titles: t.get_numbers(
                match reference.class {
                    AuthorityClass::Agent => "see-reference-agent",
                    AuthorityClass::Subject => "see-reference-subject",
                },
                &[("count", u64::try_from(*titles).unwrap_or(u64::MAX))],
            ),
        })
        .collect()
}
