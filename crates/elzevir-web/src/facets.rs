// SPDX-License-Identifier: GPL-3.0-or-later
//! The facets strip of the staff listing (docs/specs/catalog/facets.md, part b): the
//! filters of a URL, the addresses that add or drop one, and each value's name.

use elzevir_app::catalog::CodeLists;
use elzevir_app::material::{CarrierKind, ContentKind};
use elzevir_app::search::{Facet, FacetCounts, Filter, YearRange};
use elzevir_app::worklist::{SavedList, WorkList};
use elzevir_data::vocabulary;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    ActiveFilter, FacetMenu, FacetOption, FacetStrip, I18n, SavedListLink, WorkListLink, url_encode,
};

use crate::icons::{carrier_badge, content_badge};

/// The query parameter of a filter, written `facet:value`.
pub(crate) const FILTER_PARAM: &str = "f";

/// The filters among a URL's `f=facet:value` parameters (facetas.md, item 4).
pub(crate) fn filters_of(pairs: &[(String, String)]) -> Vec<Filter> {
    Filter::parse(
        pairs
            .iter()
            .filter(|(name, _)| name == FILTER_PARAM)
            .filter_map(|(_, value)| value.split_once(':')),
    )
}

/// The query parameter of a work list (facetas.md, item 14).
pub(crate) const LIST_PARAM: &str = "list";

/// The address of a work list's page.
pub(crate) fn list_url(list: WorkList) -> String {
    format!("/equipe/acervo?{LIST_PARAM}={}", list.name())
}

/// The work lists' buttons, `current` marked; "whole catalog" outside a list.
fn lists(current: Option<WorkList>) -> Vec<WorkListLink> {
    let whole = WorkListLink {
        label_key: "list-all",
        url: "/equipe/acervo".to_owned(),
        current: current.is_none(),
    };
    let fixed = WorkList::ALL.into_iter().filter_map(|list| {
        let label_key = match list {
            WorkList::Recent => "list-recent",
            WorkList::ImportedToday => "list-imported-today",
            // Saved lists have their own menu, not a button.
            WorkList::Saved(_) => return None,
        };
        Some(WorkListLink {
            label_key,
            url: list_url(list),
            current: current == Some(list),
        })
    });
    std::iter::once(whole).chain(fixed).collect()
}

/// The strip of a work list's page: its buttons alone (facetas.md, item 17).
pub(crate) fn list_strip(list: WorkList, empty: bool) -> FacetStrip {
    FacetStrip {
        lists: lists(Some(list)),
        list_empty: empty,
        ..FacetStrip::default()
    }
}

/// `strip` with the menu of the saved lists, `current` marked; a cataloguer may delete
/// the one shown (docs/specs/catalog/batch.md, items 18 and 20).
pub(crate) fn with_saved(
    strip: &mut FacetStrip,
    saved: &[SavedList],
    current: Option<WorkList>,
    can_catalogue: bool,
) {
    strip.saved = saved
        .iter()
        .map(|list| SavedListLink {
            name: list.name.clone(),
            url: list_url(WorkList::Saved(list.id)),
            families: list.families,
            current: current == Some(WorkList::Saved(list.id)),
        })
        .collect();
    strip.deletable = match current {
        Some(WorkList::Saved(list)) if can_catalogue && strip.saved_current().is_some() => {
            Some(list.0)
        }
        _ => None,
    };
}

/// The query parameters of a year range's ends (docs/specs/catalog/advanced-search.md,
/// item 5).
pub(crate) const YEAR_FROM_PARAM: &str = "year_from";
/// See [`YEAR_FROM_PARAM`].
pub(crate) const YEAR_TO_PARAM: &str = "year_to";

/// The year range among a URL's parameters, the last of each end winning.
pub(crate) fn years_of(pairs: &[(String, String)]) -> Option<YearRange> {
    let last = |name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    YearRange::parse(last(YEAR_FROM_PARAM), last(YEAR_TO_PARAM))
}

/// A range's ends as URL parameters, each only when set.
fn written_years(years: Option<YearRange>) -> Vec<(&'static str, String)> {
    let Some(years) = years else {
        return Vec::new();
    };
    [(YEAR_FROM_PARAM, years.from), (YEAR_TO_PARAM, years.to)]
        .into_iter()
        .filter_map(|(name, year)| year.map(|year| (name, year.to_string())))
        .collect()
}

/// The listing address for `query`, `filters` and `years`.
pub(crate) fn listing_url(query: &str, filters: &[Filter], years: Option<YearRange>) -> String {
    let mut url = format!("/equipe/acervo?q={}", url_encode(query));
    let pairs = filters
        .iter()
        .map(|filter| (FILTER_PARAM, written(filter)))
        .chain(written_years(years));
    for (name, value) in pairs {
        url.push('&');
        url.push_str(name);
        url.push('=');
        url.push_str(&url_encode(&value));
    }
    url
}

/// A range as the strip's chip says it: "1950–1970", "from 1950", "until 1970".
fn years_label(years: YearRange, t: &I18n) -> String {
    match (years.from, years.to) {
        (Some(from), Some(to)) if from == to => from.to_string(),
        (Some(from), Some(to)) => format!("{from}–{to}"),
        (Some(from), None) => t.get_with("facet-years-from", "year", &from.to_string()),
        (None, Some(to)) => t.get_with("facet-years-until", "year", &to.to_string()),
        (None, None) => String::new(),
    }
}

/// A filter as its URL parameter value.
fn written(filter: &Filter) -> String {
    format!("{}:{}", filter.facet.name(), filter.value)
}

/// The message key of a facet's title.
const fn title_key(facet: Facet) -> &'static str {
    match facet {
        Facet::Branch => "facet-branch",
        Facet::Content => "facet-content",
        Facet::Carrier => "facet-carrier",
        Facet::Genre => "facet-genre",
        Facet::Audience => "facet-audience",
        Facet::Language => "facet-language",
        Facet::Subject => "facet-subject",
        Facet::Year => "facet-year",
    }
}

/// A value as a person reads it: a branch's name, a content's or carrier's label, a
/// language's name; the rest as indexed.
fn label(facet: Facet, value: &str, t: &I18n, codes: &CodeLists) -> String {
    let named = match facet {
        Facet::Branch => value
            .parse()
            .ok()
            .map(|id| codes.branch(BranchId(id)).to_owned()),
        Facet::Content => {
            ContentKind::from_name(value).map(|kind| t.get(content_badge(kind).label_key))
        }
        Facet::Carrier => {
            CarrierKind::from_name(value).map(|kind| t.get(carrier_badge(kind).label_key))
        }
        Facet::Language => vocabulary::scheme("languages")
            .and_then(|scheme| scheme.concept(value))
            .map(|concept| concept.label.to_owned()),
        Facet::Genre | Facet::Audience | Facet::Subject | Facet::Year => None,
    };
    named.unwrap_or_else(|| value.to_owned())
}

/// The strip for `counts` of `query` under `filters` and `years`.
pub(crate) fn strip(
    query: &str,
    filters: &[Filter],
    years: Option<YearRange>,
    counts: FacetCounts,
    t: &I18n,
    codes: &CodeLists,
) -> FacetStrip {
    let mut active: Vec<ActiveFilter> = filters
        .iter()
        .map(|filter| {
            let rest: Vec<Filter> = filters.iter().filter(|f| *f != filter).cloned().collect();
            ActiveFilter {
                facet_key: title_key(filter.facet),
                label: label(filter.facet, &filter.value, t, codes),
                remove_url: listing_url(query, &rest, years),
            }
        })
        .collect();
    if let Some(range) = years {
        active.push(ActiveFilter {
            facet_key: "facet-years",
            label: years_label(range, t),
            remove_url: listing_url(query, filters, None),
        });
    }
    let full = filters.len() >= elzevir_app::search::MAX_FILTERS;
    let menus = counts
        .facets
        .into_iter()
        .map(|(facet, values)| FacetMenu {
            name: facet.name(),
            title_key: title_key(facet),
            options: values
                .into_iter()
                .map(|value| {
                    let filter = Filter {
                        facet,
                        value: value.value,
                    };
                    let add_url = (!full && !filters.contains(&filter)).then(|| {
                        let mut more = filters.to_vec();
                        more.push(filter.clone());
                        listing_url(query, &more, years)
                    });
                    FacetOption {
                        label: label(facet, &filter.value, t, codes),
                        families: value.families,
                        add_url,
                    }
                })
                .collect(),
        })
        .collect();
    FacetStrip {
        lists: lists(None),
        list_empty: false,
        families: Some(counts.families),
        active,
        kept: filters
            .iter()
            .map(|filter| (FILTER_PARAM, written(filter)))
            .chain(written_years(years))
            .collect(),
        clear_url: (!filters.is_empty() || years.is_some()).then(|| listing_url(query, &[], None)),
        menus,
        ..FacetStrip::default()
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::search::FacetValue;

    use super::*;

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn filters_come_from_f_parameters_and_go_back_into_urls() {
        let filters = filters_of(&pairs(&[
            ("q", "dom"),
            ("f", "language:por"),
            ("f", "subject:Brasil: história"),
            ("f", "nocolon"),
            ("f", "itemtype:BK"),
        ]));
        assert_eq!(filters.len(), 2);
        assert_eq!(filters[1].value, "Brasil: história");
        assert_eq!(
            listing_url("dom casmurro", &filters[..1], None),
            "/equipe/acervo?q=dom%20casmurro&f=language%3Apor"
        );
    }

    #[test]
    fn a_year_range_comes_from_the_url_and_becomes_one_chip() {
        let t = I18n::english().unwrap();
        let codes = CodeLists::default();
        let years = years_of(&pairs(&[
            ("year_from", "1990"),
            ("year_to", "abcd"),
            ("year_to", "1970"),
        ]));
        assert_eq!(
            years,
            Some(YearRange {
                from: Some(1970),
                to: Some(1990)
            })
        );
        assert_eq!(years_of(&pairs(&[("year_from", "999")])), None);
        let filters = filters_of(&pairs(&[("f", "language:por")]));
        assert_eq!(
            listing_url("x", &filters, years),
            "/equipe/acervo?q=x&f=language%3Apor&year_from=1970&year_to=1990"
        );
        let ranged = strip("x", &filters, years, FacetCounts::default(), &t, &codes);
        assert_eq!(
            ranged.kept,
            [
                ("f", "language:por".to_owned()),
                ("year_from", "1970".to_owned()),
                ("year_to", "1990".to_owned())
            ]
        );
        let range = &ranged.active[1];
        assert_eq!(
            (range.facet_key, range.label.as_str()),
            ("facet-years", "1970–1990")
        );
        assert_eq!(range.remove_url, "/equipe/acervo?q=x&f=language%3Apor");
        assert_eq!(
            ranged.active[0].remove_url,
            "/equipe/acervo?q=x&year_from=1970&year_to=1990"
        );
        let from = YearRange::parse(Some("1950"), None);
        let open = strip("", &[], from, FacetCounts::default(), &t, &codes);
        assert_eq!(open.active[0].label, "from 1950");
        assert_eq!(open.clear_url.as_deref(), Some("/equipe/acervo?q="));
    }

    #[test]
    fn the_strip_names_values_and_links_each_change() {
        let t = I18n::english().unwrap();
        let codes = CodeLists::default();
        let filters = filters_of(&pairs(&[("f", "language:por")]));
        let counts = FacetCounts {
            families: 3,
            facets: vec![(
                Facet::Language,
                vec![
                    FacetValue {
                        value: "por".to_owned(),
                        families: 3,
                    },
                    FacetValue {
                        value: "eng".to_owned(),
                        families: 1,
                    },
                ],
            )],
        };
        let strip = strip("", &filters, None, counts, &t, &codes);
        assert_eq!(strip.kept, [("f", "language:por".to_owned())]);
        assert_eq!(strip.active[0].label, "Portuguese");
        assert_eq!(strip.active[0].remove_url, "/equipe/acervo?q=");
        assert_eq!(strip.clear_url.as_deref(), Some("/equipe/acervo?q="));
        let options = &strip.menus[0].options;
        assert_eq!(options[0].add_url, None);
        assert_eq!(
            options[1].add_url.as_deref(),
            Some("/equipe/acervo?q=&f=language%3Apor&f=language%3Aeng")
        );
        assert_eq!(options[1].label, "English");
        let marked: Vec<_> = strip.lists.iter().map(|list| list.current).collect();
        assert_eq!(marked, [true, false, false]);
        let list = list_strip(WorkList::Recent, true);
        assert_eq!(list.lists[1].url, "/equipe/acervo?list=recent");
        assert!(list.lists[1].current && list.families.is_none() && list.menus.is_empty());
    }
}
