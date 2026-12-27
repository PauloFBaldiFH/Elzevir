// SPDX-License-Identifier: GPL-3.0-or-later
//! "You searched for X; see Y": the line above the OPAC's results when the words typed are
//! a variant form of a name or subject (docs/specs/opac/search-and-record.md, items 26 to
//! 30; evolution roadmap item `W2-31`), and the broader, narrower and related headings when
//! they are a heading (item 27a).

use elzevir_app::advanced_search::{Mode, RowField, Rows};
use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_relatives::Relative;
use elzevir_app::authority_search::{AuthorityClass, AuthorityLookup, SeeReference};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::search::{Facet, Filter, SearchIndex, SearchQuery, SearchScope};
use elzevir_web_templates::{I18n, SeeLine, url_encode};

use crate::AppState;
use crate::facets::{FILTER_PARAM, OPAC_SEARCH};

/// A heading to see, with how many titles the public finds under it.
pub(crate) struct Seen {
    reference: SeeReference,
    /// The Fluent key of what it is to the words typed.
    said: &'static str,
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
fn seen(lookup: &dyn AuthorityLookup, index: &dyn SearchIndex, rows: &Rows) -> Vec<Seen> {
    let classes = classes(rows);
    if classes.is_empty() {
        return Vec::new();
    }
    let references = lookup.see(classes, &rows.first.text).unwrap_or_default();
    let seen: Vec<Seen> = references
        .into_iter()
        .filter_map(|reference| {
            let said = if reference.adopted {
                "see-reference-adopted"
            } else {
                "see-reference"
            };
            with_titles(index, reference, said)
        })
        .collect();
    if seen.iter().all(|seen| seen.reference.adopted) {
        return Vec::new();
    }
    seen
}

/// The lines above the results: the headings to see for a variant form and, while the
/// library shows the tree of terms, those around the heading typed (item 27a).
pub(crate) fn above(
    state: &AppState,
    lookup: &dyn AuthorityLookup,
    index: &dyn SearchIndex,
    rows: &Rows,
) -> Vec<Seen> {
    let mut all = seen(lookup, index, rows);
    if state.technical().authority_hierarchy().value {
        let authorities = &*state.inner.staff_ports.authorities;
        all.extend(relatives((lookup, authorities), index, rows));
    }
    all
}

/// How many headings of each relation the results name at most.
const RELATIVES_SHOWN: usize = 10;

/// `reference` with how many titles the public finds under it, when there is any.
fn with_titles(
    index: &dyn SearchIndex,
    reference: SeeReference,
    said: &'static str,
) -> Option<Seen> {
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
    (titles > 0).then_some(Seen {
        reference,
        said,
        titles,
    })
}

/// The broader, narrower and related headings of the one typed, without those no public
/// title carries (item 27a).
fn relatives(
    (lookup, authorities): (&dyn AuthorityLookup, &dyn AuthorityReader),
    index: &dyn SearchIndex,
    rows: &Rows,
) -> Vec<Seen> {
    let classes = classes(rows);
    if classes.is_empty() {
        return Vec::new();
    }
    let mut seen: Vec<Seen> = Vec::new();
    for headed in lookup.headed(classes, &rows.first.text).unwrap_or_default() {
        let found = authorities.relatives(headed).unwrap_or_default();
        let each = [
            ("see-broader", found.broader),
            ("see-narrower", found.narrower),
            ("see-related", found.related),
        ];
        for (said, all) in each {
            for one in all.into_iter().take(RELATIVES_SHOWN) {
                let reference = named(one);
                // An agent and the subject of the same name lead to the same authority.
                let known = |seen: &Seen| {
                    seen.said == said
                        && (seen.reference.class, &seen.reference.heading)
                            == (reference.class, &reference.heading)
                };
                if !seen.iter().any(known) {
                    seen.extend(with_titles(index, reference, said));
                }
            }
        }
    }
    seen
}

fn named(relative: Relative) -> SeeReference {
    SeeReference {
        class: match relative.authority {
            LinkedAuthority::Agent(_) => AuthorityClass::Agent,
            LinkedAuthority::Subject(_) => AuthorityClass::Subject,
        },
        heading: relative.heading,
        adopted: true,
    }
}

/// The lines of `seen` for what was `typed`.
pub(crate) fn lines(t: &I18n, typed: &str, seen: &[Seen]) -> Vec<SeeLine> {
    seen.iter()
        .map(
            |Seen {
                 reference,
                 said,
                 titles,
             }| SeeLine {
                said: t.get_with(said, "typed", typed),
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
            },
        )
        .collect()
}
