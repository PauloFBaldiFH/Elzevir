// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's search addresses read as Elzevir's searches, so bookmarks, printed QR codes and
//! links from other sites keep working after a switch (docs/specs/catalog/advanced-search.md,
//! items 51 to 53). One pure translation serves the OPAC's and the staff's redirects and the
//! switch of saved searches.

use elzevir_domain::part_order::PartOrder;
use std::collections::BTreeMap;

use crate::advanced_search::{MAX_ROWS, Mode, Operator, Row, RowField, Rows};
use crate::marc_mapping::{Content, audience, biography, literary_form, nature_of_contents};
use crate::opac::MAX_QUERY_CHARS;
use crate::search::{AVAILABLE, CODED_AUDIENCE, Facet, Filter, Sort, YearRange};

/// The places the switch brought from Koha's codes, each code with every local row it
/// became: a shelving location's code names one place per branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaPlaces {
    /// Branch codes (`branchcode`).
    pub branches: BTreeMap<String, Vec<i64>>,
    /// Shelving location codes (`LOC`).
    pub locations: BTreeMap<String, Vec<i64>>,
    /// Collection codes (`CCODE`).
    pub collections: BTreeMap<String, Vec<i64>>,
    /// Item type codes (`itemtypes`), each with its circulation policy.
    pub item_types: BTreeMap<String, Vec<i64>>,
}

/// A Koha search as Elzevir asks it: the rows, the filters, the years and the order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaSearch {
    /// The rows, in Koha's order.
    pub rows: Rows,
    /// The filters, each facet's values alternatives.
    pub filters: Vec<Filter>,
    /// The years of publication.
    pub years: Option<YearRange>,
    /// The order.
    pub sort: Option<Sort>,
}

impl KohaSearch {
    /// The address parameters of the search, as the OPAC and the staff listing read them.
    #[must_use]
    pub fn pairs(&self) -> Vec<(String, String)> {
        let mut pairs = vec![("q".to_owned(), self.rows.first.text.clone())];
        pairs.extend(self.rows.pairs());
        pairs.extend(self.filters.iter().map(|filter| {
            (
                "f".to_owned(),
                format!("{}:{}", filter.facet.name(), filter.value),
            )
        }));
        if let Some(years) = self.years {
            let ends = [("year_from", years.from), ("year_to", years.to)];
            pairs.extend(
                ends.into_iter().filter_map(|(name, year)| {
                    year.map(|year| (name.to_owned(), year.to_string()))
                }),
            );
        }
        if let Some(sort) = self.sort {
            pairs.push(("sort".to_owned(), sort.name().to_owned()));
        }
        pairs
    }
}

/// Koha's `opac-search.pl` or `catalogue/search.pl` parameters as an Elzevir search:
/// `idx`, `q` and `op` become rows, `limit` and `limit-yr` filters and years, `sort_by`
/// the order. What has no equivalent is dropped; for the OPAC (`staff` false) a staff-only
/// field reads as any field and a staff-only order is dropped.
///
/// Koha: `opac/opac-search.pl` and `C4::Search::buildQuery` (the operator before an
/// operand joins it to the operands with text before it; empty operands are skipped).
#[must_use]
pub fn koha_search(pairs: &[(String, String)], places: &KohaPlaces, staff: bool) -> KohaSearch {
    let all = |name: &str| -> Vec<&str> {
        pairs
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    };
    let rows = rows(&all("idx"), &all("q"), &all("op"), staff);
    let unwanted = all("nolimit");
    let mut years = all("limit-yr").last().and_then(|text| years_of(text));
    let mut facets: Vec<(&'static str, String)> = Vec::new();
    for limit in all("limit")
        .into_iter()
        .filter(|limit| !unwanted.contains(limit))
    {
        if let Some(range) = limit.strip_prefix("yr,st-numeric=") {
            years = years.or_else(|| years_of(range));
            continue;
        }
        facets.extend(limit_filters(limit, places));
    }
    let filters = Filter::parse(facets.iter().map(|(name, value)| (*name, value.as_str())));
    let sort = all("sort_by")
        .first()
        .and_then(|name| koha_sort(name))
        .filter(|sort| staff || !sort.is_staff_only());
    KohaSearch {
        rows,
        filters,
        years,
        sort,
    }
}

/// The rows of Koha's operands with their indexes and the operators between them.
fn rows(indexes: &[&str], operands: &[&str], operators: &[&str], staff: bool) -> Rows {
    let mut found: Vec<Row> = Vec::new();
    for (position, operand) in operands.iter().enumerate() {
        let text: String = operand.trim().chars().take(MAX_QUERY_CHARS).collect();
        if text.is_empty() {
            continue;
        }
        let (field, mode) = index(indexes.get(position).copied().unwrap_or_default(), staff);
        let operator = position
            .checked_sub(1)
            .and_then(|before| operators.get(before))
            .and_then(|name| Operator::from_name(&name.trim().to_lowercase()))
            .unwrap_or_default();
        found.push(Row {
            operator: if found.is_empty() {
                Operator::And
            } else {
                operator
            },
            field,
            mode,
            text,
        });
        if found.len() == MAX_ROWS {
            break;
        }
    }
    let mut found = found.into_iter();
    Rows {
        first: found.next().unwrap_or_default(),
        later: found.collect(),
    }
}

/// The field and mode of a Koha index such as `ti,phr`: the name before the first comma,
/// the qualifiers after it.
fn index(index: &str, staff: bool) -> (RowField, Mode) {
    let mut parts = index.split(',').map(str::trim);
    let name = parts.next().unwrap_or_default();
    let field = match name {
        "ti" | "title" => RowField::Title,
        "au" | "author" => RowField::Author,
        "pn" => RowField::Person,
        "cpn" => RowField::Organization,
        "cfn" => RowField::Meeting,
        "se" => RowField::Series,
        "su" => RowField::Subject,
        "pb" => RowField::Publisher,
        "pl" => RowField::Place,
        "nt" => RowField::Note,
        "nb" | "ns" | "ident" => RowField::Identifier,
        "callnum" => RowField::CallNumber,
        "bc" if staff => RowField::Barcode,
        _ => RowField::Any,
    };
    let mode = parts
        .find_map(|qualifier| match qualifier {
            "phr" => Some(Mode::Phrase),
            "ext" => Some(Mode::Exact),
            "wrdl" => Some(Mode::All),
            _ => None,
        })
        .unwrap_or_default();
    (field, mode)
}

/// `1990`, `1990-2000`, `-2000` or `1990-` as a range of years.
fn years_of(text: &str) -> Option<YearRange> {
    match text.trim().split_once('-') {
        Some((from, to)) => YearRange::parse(Some(from), Some(to)),
        None => YearRange::parse(Some(text), Some(text)),
    }
}

/// The filters of one Koha `limit`, such as `ln,rtrn:por` or `mc-loc:REF`; none for a
/// limit without an equivalent.
fn limit_filters(limit: &str, places: &KohaPlaces) -> Vec<(&'static str, String)> {
    if limit.trim() == "available" {
        return vec![(Facet::Availability.name(), AVAILABLE.to_owned())];
    }
    let Some((index, value)) = limit.split_once(':') else {
        return Vec::new();
    };
    let name = index.split(',').next().unwrap_or_default().trim();
    let value = value.trim();
    let code = value
        .as_bytes()
        .first()
        .copied()
        .filter(|_| value.len() == 1);
    let genre = |term: Option<&str>| {
        term.and_then(|term| elzevir_data::vocabulary::genre_forms().concept(term))
            .map(|concept| vec![(Facet::Genre.name(), concept.label.to_owned())])
            .unwrap_or_default()
    };
    let rows_of = |codes: &BTreeMap<String, Vec<i64>>, facet: Facet| {
        codes
            .get(value)
            .into_iter()
            .flatten()
            .map(|id| (facet.name(), id.to_string()))
            .collect()
    };
    match name {
        "ln" | "language" => vec![(Facet::Language.name(), value.to_owned())],
        "language-original" => vec![(Facet::OriginalLanguage.name(), value.to_owned())],
        "aud" => code
            .and_then(audience)
            .map(|concept| vec![(Facet::Audience.name(), format!("{CODED_AUDIENCE}{concept}"))])
            .unwrap_or_default(),
        "fic" => genre(code.and_then(literary_form)),
        "bio" => genre(code.and_then(biography)),
        "ctype" => match code.and_then(nature_of_contents) {
            Some(Content::Supplement(concept)) => {
                vec![(Facet::Supplement.name(), concept.to_owned())]
            }
            Some(Content::Genre(term)) => genre(Some(term)),
            None => Vec::new(),
        },
        "loc" | "mc-loc" | "location" => rows_of(&places.locations, Facet::Location),
        "ccode" | "mc-ccode" => rows_of(&places.collections, Facet::Collection),
        "branch" | "mc-branch" | "homebranch" => rows_of(&places.branches, Facet::Branch),
        "holdingbranch" => rows_of(&places.branches, Facet::BranchNow),
        _ => Vec::new(),
    }
}

/// The order Koha's searches start in, by its two preferences, for the staff or on the OPAC
/// (docs/specs/catalog/advanced-search.md, item 10a). The date added, the staff's on the
/// OPAC, is there the order of cataloging, newest first; the oldest first, the call number
/// and the number of checkouts have no public order and give `None`.
#[must_use]
pub fn koha_starting_order(field: &str, direction: &str, staff: bool) -> Option<Sort> {
    let order = koha_sort(&format!("{}_{}", field.trim(), direction.trim()))?;
    match order {
        Sort::AcquiredDesc if !staff => Some(Sort::Newest),
        order => Some(order).filter(|order| staff || !order.is_staff_only()),
    }
}

/// The order of a host's parts, by Koha's two preferences
/// (docs/specs/catalog/parts-and-host.md, item 20a). Koha's search has no order for
/// `biblionumber`, so there the records follow their numbers.
#[must_use]
pub fn koha_part_order(field: &str, direction: &str) -> Option<PartOrder> {
    let descends = match direction.trim() {
        "asc" | "az" => false,
        "dsc" | "za" => true,
        _ => return None,
    };
    let (up, down) = match field.trim() {
        "title" => (PartOrder::Title, PartOrder::TitleDesc),
        "author" => (PartOrder::Author, PartOrder::AuthorDesc),
        "pubdate" => (PartOrder::DateAsc, PartOrder::Date),
        "call_number" => (PartOrder::CallNumber, PartOrder::CallNumberDesc),
        "acqdate" => (PartOrder::Acquired, PartOrder::AcquiredDesc),
        "biblionumber" => (PartOrder::Oldest, PartOrder::Newest),
        _ => return None,
    };
    Some(if descends { down } else { up })
}

/// The order of a Koha `sort_by` value; `None` for one Elzevir does not have (popularity).
fn koha_sort(name: &str) -> Option<Sort> {
    Some(match name.trim() {
        relevance if relevance.starts_with("relevance") => Sort::Relevance,
        "title_az" | "title_asc" => Sort::Title,
        "title_za" | "title_dsc" => Sort::TitleDesc,
        "author_az" | "author_asc" => Sort::Author,
        "author_za" | "author_dsc" => Sort::AuthorDesc,
        "pubdate_dsc" => Sort::Date,
        "pubdate_asc" => Sort::DateAsc,
        "call_number_asc" => Sort::CallNumber,
        "call_number_dsc" => Sort::CallNumberDesc,
        "acqdate_asc" => Sort::Acquired,
        "acqdate_dsc" => Sort::AcquiredDesc,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
