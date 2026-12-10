// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's search filters for the switch: each filter the staff saw becomes a saved search,
//! its query and limits read as Koha's search addresses are
//! (docs/specs/catalog/advanced-search.md, item 57).

use std::collections::BTreeMap;

use serde_json::Value;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::koha_addresses::{KohaPlaces, KohaSearch, koha_search};
use crate::saved_searches::MAX_SEARCH_NAME;

/// A row of `search_filters` as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaSearchFilter {
    /// `search_filter_id`, Koha's key.
    pub id: u64,
    /// `name`, empty when Koha's is.
    pub name: String,
    /// `query`: JSON with Koha's `operators`, `operands` and `indexes`.
    pub query: Option<String>,
    /// `limits`: JSON with Koha's `limits`.
    pub limits: Option<String>,
    /// `opac = 1`: the OPAC shows it.
    pub opac: bool,
    /// `staff_client = 1`: the staff interface shows it.
    pub staff: bool,
}

/// Why a filter does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SearchFilterLeftover {
    /// Only the OPAC showed it, and the OPAC has no saved searches.
    OpacOnly,
    /// Neither the OPAC nor the staff interface showed it.
    Hidden,
    /// Its name is empty.
    NoName,
    /// Its query or limits are not the JSON Koha writes.
    Unreadable,
}

/// A filter to bring as a saved search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSearch {
    /// Koha's `search_filter_id`, for the report.
    pub koha_id: u64,
    /// The name, cut to [`MAX_SEARCH_NAME`] characters.
    pub name: String,
    /// Whether the name was cut.
    pub shortened: bool,
    /// The search, as Elzevir reads Koha's query and limits.
    pub search: KohaSearch,
}

/// What the switch brings of the filters, and what it leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFiltersPlan {
    /// The saved searches, in Koha's order.
    pub searches: Vec<PlannedSearch>,
    /// Filters left out, with Koha's key and name.
    pub left: Vec<(u64, String, SearchFilterLeftover)>,
}

/// Reads `search_filters` into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::SearchFilters)
        .map_or(&[][..], Vec::as_slice);
    for row in rows {
        let Some(id) = number(text(row, "search_filter_id").as_deref()) else {
            continue;
        };
        let flag = |column| text(row, column).as_deref() == Some("1");
        plan.search_filters.push(KohaSearchFilter {
            id,
            name: text(row, "name").unwrap_or_default(),
            query: text(row, "query"),
            limits: text(row, "limits"),
            opac: flag("opac"),
            staff: flag("staff_client"),
        });
    }
}

impl KohaPlan {
    /// The filters the staff saw as saved searches, `places` naming where Koha's location,
    /// collection and branch codes were imported to.
    #[must_use]
    pub fn search_filters_plan(&self, places: &KohaPlaces) -> SearchFiltersPlan {
        let mut plan = SearchFiltersPlan::default();
        for filter in &self.search_filters {
            let left = |why| (filter.id, filter.name.clone(), why);
            if !filter.staff {
                let why = if filter.opac {
                    SearchFilterLeftover::OpacOnly
                } else {
                    SearchFilterLeftover::Hidden
                };
                plan.left.push(left(why));
                continue;
            }
            if filter.name.is_empty() {
                plan.left.push(left(SearchFilterLeftover::NoName));
                continue;
            }
            let Some(pairs) = address_pairs(filter.query.as_deref(), filter.limits.as_deref())
            else {
                plan.left.push(left(SearchFilterLeftover::Unreadable));
                continue;
            };
            let shortened = filter.name.chars().count() > MAX_SEARCH_NAME;
            plan.searches.push(PlannedSearch {
                koha_id: filter.id,
                name: filter.name.chars().take(MAX_SEARCH_NAME).collect(),
                shortened,
                search: koha_search(&pairs, places, true),
            });
        }
        plan
    }
}

/// The parameters of the search address a filter stands for: `idx`, `q` and `op` from the
/// query, `limit` from the limits; `None` when either is not Koha's JSON. A missing query
/// or limits is empty.
///
/// Koha: `catalogue/search.pl` (`query_json` and `limit_json`, read back by
/// `edit_filter`).
fn address_pairs(query: Option<&str>, limits: Option<&str>) -> Option<Vec<(String, String)>> {
    let mut pairs = Vec::new();
    if let Some(query) = query {
        let query: Value = serde_json::from_str(query).ok()?;
        let query = query.as_object()?;
        for (key, name) in [("indexes", "idx"), ("operands", "q"), ("operators", "op")] {
            pairs.extend(strings(query.get(key))?.map(|value| (name.to_owned(), value)));
        }
    }
    if let Some(limits) = limits {
        let limits: Value = serde_json::from_str(limits).ok()?;
        let values = strings(limits.as_object()?.get("limits"))?;
        pairs.extend(values.map(|value| ("limit".to_owned(), value)));
    }
    Some(pairs)
}

/// The strings of a JSON array, `null` read as empty, as Perl reads `undef`; `None` when it
/// is not an array of strings and nulls. A missing array is empty.
fn strings(value: Option<&Value>) -> Option<impl Iterator<Item = String>> {
    let items = match value {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(items)) => items.as_slice(),
        Some(_) => return None,
    };
    let texts: Option<Vec<String>> = items
        .iter()
        .map(|item| match item {
            Value::String(text) => Some(text.clone()),
            Value::Null => Some(String::new()),
            _ => None,
        })
        .collect();
    texts.map(Vec::into_iter)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(
        id: u64,
        name: &str,
        query: &str,
        limits: &str,
        opac: bool,
        staff: bool,
    ) -> KohaSearchFilter {
        KohaSearchFilter {
            id,
            name: name.to_owned(),
            query: Some(query.to_owned()).filter(|query| !query.is_empty()),
            limits: Some(limits.to_owned()).filter(|limits| !limits.is_empty()),
            opac,
            staff,
        }
    }

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn staff_filters_become_the_search_their_address_is_and_the_rest_are_reported() {
        let places = KohaPlaces {
            locations: [("FICA".to_owned(), vec![3])].into(),
            ..KohaPlaces::default()
        };
        let plan = KohaPlan {
            search_filters: vec![
                filter(
                    1,
                    "Mar e Rui",
                    r#"{"operators":["AND"],"operands":["mar","Rui",""],"indexes":["ti","au",null]}"#,
                    r#"{"limits":["ln,rtrn:por","mc-loc:FICA","available"]}"#,
                    true,
                    true,
                ),
                filter(2, "Só no OPAC", r#"{"operands":["x"]}"#, "", true, false),
                filter(3, "Escondido", "", "", false, false),
                filter(4, "", "", "", false, true),
                filter(5, "Quebrado", "{not json", "", false, true),
                filter(6, "Errado", r#"{"operands":[1]}"#, "", false, true),
                filter(
                    7,
                    &"é".repeat(MAX_SEARCH_NAME + 5),
                    "",
                    r#"{"limits":["aud:j"]}"#,
                    false,
                    true,
                ),
            ],
            ..KohaPlan::default()
        };
        let read = plan.search_filters_plan(&places);
        let expected = koha_search(
            &pairs(&[
                ("idx", "ti"),
                ("idx", "au"),
                ("q", "mar"),
                ("q", "Rui"),
                ("op", "AND"),
                ("limit", "ln,rtrn:por"),
                ("limit", "mc-loc:FICA"),
                ("limit", "available"),
            ]),
            &places,
            true,
        );
        assert_eq!(read.searches.len(), 2);
        let first = &read.searches[0];
        assert_eq!(
            (first.koha_id, first.name.as_str(), first.shortened),
            (1, "Mar e Rui", false)
        );
        assert_eq!(first.search, expected);
        let written = first.search.pairs();
        for wanted in [
            ("f", "language:por"),
            ("f", "location:3"),
            ("f", "availability:available"),
        ] {
            assert!(
                written.contains(&(wanted.0.to_owned(), wanted.1.to_owned())),
                "{wanted:?} in {written:?}"
            );
        }
        let long = &read.searches[1];
        assert_eq!(long.name.chars().count(), MAX_SEARCH_NAME);
        assert!(long.shortened);
        assert_eq!(
            read.left,
            [
                (2, "Só no OPAC".to_owned(), SearchFilterLeftover::OpacOnly),
                (3, "Escondido".to_owned(), SearchFilterLeftover::Hidden),
                (4, String::new(), SearchFilterLeftover::NoName),
                (5, "Quebrado".to_owned(), SearchFilterLeftover::Unreadable),
                (6, "Errado".to_owned(), SearchFilterLeftover::Unreadable),
            ]
        );
    }
}
