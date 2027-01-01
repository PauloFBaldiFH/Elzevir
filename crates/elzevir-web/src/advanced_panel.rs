// SPDX-License-Identifier: GPL-3.0-or-later
//! The advanced search panel filled from the search shown
//! (docs/specs/catalog/advanced-search.md, items 13, 14 and 17).

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::advanced_search::{MAX_ROWS, Mode, Operator, Row, RowField};
use elzevir_app::catalog::CodeLists;
use elzevir_app::search::{DayRange, Facet, FacetCounts, FacetValue, Filter, SearchScope, Sort};
use elzevir_app::search_combination::SearchCombination;
use elzevir_app::search_place::SearchPlace;
use elzevir_web_templates::{
    AdvancedPanel, I18n, KeptFilter, PanelChoice, PanelGroup, PanelOption, PanelPlaces, PanelRow,
    PlaceOption, families_key, show_key,
};
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::catalog::CatalogParams;
use crate::facets::{self, Asked};
use crate::staff::current_session;

/// The facets the panel has a group for, in its order (item 14).
const GROUPS: [Facet; 15] = [
    Facet::Availability,
    Facet::Content,
    Facet::Carrier,
    Facet::Language,
    Facet::OriginalLanguage,
    Facet::Audience,
    Facet::Genre,
    Facet::Supplement,
    Facet::Subject,
    Facet::Author,
    Facet::Series,
    Facet::Branch,
    Facet::BranchNow,
    Facet::Location,
    Facet::Collection,
];

/// The Repository's groups after its deposit state, counted only in the Repository scope
/// (docs/specs/repository/deposit.md, stage 5, items 20 and 22).
const REPOSITORY_GROUPS: [Facet; 2] = [Facet::DigitalCollection, Facet::FileFormat];

/// The staff's own groups, after the catalog's (items 45 and 45a).
const STAFF_GROUPS: [Facet; 2] = [Facet::ItemStatus, Facet::ItemSource];

/// Where the staff panel's script counts (item 15).
const STAFF_COUNT: &str = "/equipe/acervo/contagem";

/// Where the OPAC panel's script counts (item 38).
pub(crate) const OPAC_COUNT: &str = "/search/contagem";

/// Values a group shows before its "more" list (item 14).
const SHOWN_VALUES: usize = 5;

/// Rows shown at least, so a panel without script can add two (item 17).
const SHOWN_ROWS: usize = 3;

/// The group of `facet`, with its values' counts and the chosen ones checked (item 14).
fn group(
    facet: Facet,
    asked: Asked<'_>,
    counts: &FacetCounts,
    t: &I18n,
    codes: &CodeLists,
) -> PanelGroup {
    let counted: Vec<&FacetValue> = counts
        .facets
        .iter()
        .filter(|(counted, _)| *counted == facet)
        .flat_map(|(_, values)| values)
        .collect();
    // A chosen value the counts left out still shows, checked, so the panel never
    // drops a filter of the search shown.
    let missing = asked
        .filters
        .iter()
        .filter(|filter| filter.facet == facet)
        .filter(|filter| !counted.iter().any(|value| value.value == filter.value))
        .map(|filter| (filter.value.as_str(), 0));
    let options: Vec<PanelOption> = counted
        .iter()
        .map(|value| (value.value.as_str(), value.families))
        .chain(missing)
        .map(|(value, families)| PanelOption {
            value: format!("{}:{value}", facet.name()),
            label: facets::label(facet, value, t, codes),
            families,
            checked: asked
                .filters
                .iter()
                .any(|filter| filter.facet == facet && filter.value == value),
        })
        .collect();
    // The values with most families and the chosen ones show; the rest wait in a
    // list with a filter box (item 14).
    let (options, more) = options
        .into_iter()
        .enumerate()
        .partition::<Vec<_>, _>(|(position, option)| *position < SHOWN_VALUES || option.checked);
    PanelGroup {
        name: facet.name(),
        title_key: facets::title_key(facet),
        options: options.into_iter().map(|(_, option)| option).collect(),
        more: more.into_iter().map(|(_, option)| option).collect(),
    }
}

/// The panel for what was `asked`, with the value counts of `counts`; `open` when the
/// address asked for it (`advanced=1`).
pub(crate) fn panel(
    asked: Asked<'_>,
    counts: &FacetCounts,
    open: bool,
    t: &I18n,
    codes: &CodeLists,
) -> AdvancedPanel {
    let staff = asked.path == facets::STAFF_LISTING;
    let catalog = GROUPS
        .into_iter()
        .chain(STAFF_GROUPS.into_iter().filter(|_| staff))
        .filter(|facet| {
            facets::offered(*facet, t) || asked.filters.iter().any(|filter| filter.facet == *facet)
        })
        .map(|facet| group(facet, asked, counts, t, codes));
    let repository = REPOSITORY_GROUPS
        .into_iter()
        .map(|facet| group(facet, asked, counts, t, codes));
    let groups = catalog
        .chain(deposit_group(asked, t, codes).filter(|_| staff))
        .chain(repository)
        .collect();
    let place = places(asked, staff, t, codes);
    let (action, mut hidden) = hidden_fields(asked, t, codes);
    if place.is_some() {
        let sent = format!("{}:", Facet::Place.name());
        hidden.retain(|kept| !kept.value.starts_with(&sent));
    }
    let year = |end: Option<u16>| end.map(|year| year.to_string()).unwrap_or_default();
    // Clearing keeps the Repository scope's deposit filter (deposit.md, stage 5, item 15).
    let deposit: Vec<Filter> = asked
        .filters
        .iter()
        .filter(|filter| filter.facet == Facet::Deposit)
        .cloned()
        .collect();
    let emptied = Asked {
        path: asked.path,
        query: "",
        rows: &elzevir_app::advanced_search::Rows::default(),
        filters: &deposit,
        years: None,
        sort: None,
        acquired: None,
        incomplete: None,
    };
    AdvancedPanel {
        open,
        action,
        count_url: if staff { STAFF_COUNT } else { OPAC_COUNT },
        bar: if staff { "#staff-bar" } else { "#opac-bar" },
        // The staff's Repository scope is the same listing with a deposit filter; the
        // OPAC's has a panel of its own (deposit.md, stage 5, item 22).
        scopes: if staff {
            "acervo repositorios"
        } else if asked.path == facets::OPAC_REPOSITORY {
            "repositorios"
        } else {
            "acervo"
        },
        place,
        rows: rows(asked),
        // The OPAC never offers a staff-only field (item 38).
        fields: RowField::ALL
            .into_iter()
            .filter(|field| staff || !field.is_staff_only())
            .map(|field| choice(field.name(), facets::field_key(field)))
            .collect(),
        modes: Mode::ALL
            .into_iter()
            .map(|mode| choice(mode.name(), mode_key(mode)))
            .collect(),
        operators: Operator::ALL
            .into_iter()
            .map(|operator| choice(operator.name(), operator_key(operator)))
            .collect(),
        groups,
        hidden,
        max_rows: MAX_ROWS,
        word_fields: field_names(RowField::is_words),
        start_fields: field_names(RowField::has_start),
        exact_fields: field_names(RowField::has_exact),
        browse_fields: field_names(RowField::has_browse),
        labels: script_labels(t),
        year_from: year(asked.years.and_then(|years| years.from)),
        year_to: year(asked.years.and_then(|years| years.to)),
        acquired: staff.then(|| {
            let day = |end: Option<u32>| end.map(DayRange::written).unwrap_or_default();
            let days = asked.acquired;
            (
                day(days.and_then(|days| days.from)),
                day(days.and_then(|days| days.to)),
            )
        }),
        sorts: std::iter::once(choice("", "sort-auto"))
            .chain(
                // The OPAC never offers a staff order (item 50).
                Sort::ALL
                    .into_iter()
                    .filter(|sort| staff || !sort.is_staff_only())
                    .map(|sort| choice(sort.name(), sort_key(sort))),
            )
            .collect(),
        sort: asked.sort.map_or("", Sort::name),
        families: Some(counts.families),
        clear_url: format!("{}&advanced=1", emptied.url()),
        close_url: asked.url(),
        // Filled for a cataloguer by the listing, which knows the saved searches.
        saving: None,
        last_fields: None,
    }
}

/// Fills the rows of an empty panel with the fields of `last`, waiting for their text, and
/// takes its order (item 66).
pub(crate) fn wait_for_text(panel: &mut AdvancedPanel, last: &SearchCombination) {
    let waiting = last
        .rows()
        .into_iter()
        .chain(std::iter::repeat_with(Row::default))
        .take(SHOWN_ROWS.max(last.fields().count()));
    panel.rows = waiting.enumerate().map(panel_row).collect();
    panel.sort = last.sort().map_or("", Sort::name);
}

/// Where the panel searches, and what it sends besides its controls: the filters of facets
/// it has no group for, named for their chips, and the OPAC's Repository scope, a parameter
/// of its address (deposit.md, stage 5, item 22). The OPAC never reads a deposit filter,
/// and the staff's is its group.
fn hidden_fields(asked: Asked<'_>, t: &I18n, codes: &CodeLists) -> (&'static str, Vec<KeptFilter>) {
    let (action, scope) = asked.path.split_once('?').unwrap_or((asked.path, ""));
    let scoped = scope
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| KeptFilter {
            name: name.to_owned(),
            value: value.to_owned(),
            label: String::new(),
        });
    let hidden = asked
        .filters
        .iter()
        .filter(|filter| {
            !GROUPS.contains(&filter.facet)
                && !REPOSITORY_GROUPS.contains(&filter.facet)
                && !STAFF_GROUPS.contains(&filter.facet)
                && filter.facet != Facet::Deposit
        })
        .map(|filter| KeptFilter {
            name: facets::FILTER_PARAM.to_owned(),
            value: format!("{}:{}", filter.facet.name(), filter.value),
            label: format!(
                "{}: {}",
                t.get(facets::title_key(filter.facet)),
                facets::label(filter.facet, &filter.value, t, codes)
            ),
        })
        .chain(scoped)
        .chain(asked.incomplete.map(|missing| KeptFilter {
            name: crate::incomplete::PARAM.to_owned(),
            value: missing.written(),
            label: format!("{}: {}", t.get("quality-filter"), missing.label(t)),
        }))
        .collect();
    (action, hidden)
}

/// The deposit state of the staff's Repository scope as one choice among every state and
/// each state (deposit.md, stage 5, items 15 and 22); none outside that scope. The state is
/// a filter the index never counts, so its values have no family counts.
fn deposit_group(asked: Asked<'_>, t: &I18n, codes: &CodeLists) -> Option<PanelGroup> {
    let current = asked
        .filters
        .iter()
        .rev()
        .find(|filter| filter.facet == Facet::Deposit)?;
    Some(PanelGroup {
        name: Facet::Deposit.name(),
        title_key: "advanced-deposit-state",
        options: facets::DEPOSIT_STATES
            .into_iter()
            .map(|state| PanelOption {
                value: format!("{}:{state}", Facet::Deposit.name()),
                label: facets::label(Facet::Deposit, state, t, codes),
                families: 0,
                checked: current.value == state,
            })
            .collect(),
        more: Vec::new(),
    })
}

/// Where the search may look: every branch, one of them or one of the groups the library
/// opened to the public or to the `staff`. None with one branch, nor in the Repository scope,
/// whose deposits have no Item (docs/specs/opac/branches.md, item 5).
fn places(asked: Asked<'_>, staff: bool, t: &I18n, codes: &CodeLists) -> Option<PanelPlaces> {
    let deposits = asked.path == facets::OPAC_REPOSITORY
        || asked
            .filters
            .iter()
            .any(|filter| filter.facet == Facet::Deposit);
    if codes.branches.len() < 2 || deposits {
        return None;
    }
    let chosen = SearchPlace::of(asked.filters).and_then(Result::ok);
    let sent = |place: SearchPlace| format!("{}:{}", Facet::Place.name(), place.filter().value);
    let option = |place: SearchPlace, name: &str| PlaceOption {
        value: sent(place),
        name: name.to_owned(),
        chosen: chosen == Some(place),
    };
    Some(PanelPlaces {
        // A patron whose own branch comes first says on purpose that they want every one.
        everywhere: if !staff && t.portal().own_branch_first {
            sent(SearchPlace::Everywhere)
        } else {
            String::new()
        },
        branches: codes
            .branches
            .iter()
            .filter(|branch| staff || !codes.not_public.contains(&branch.id))
            .map(|branch| option(SearchPlace::Branch(branch.id), &branch.name))
            .collect(),
        groups: codes
            .groups
            .iter()
            .filter(|group| {
                if staff {
                    group.content.staff_search
                } else {
                    group.content.public_search
                }
            })
            .map(|group| option(SearchPlace::Group(group.id), &group.content.name))
            .collect(),
    })
}

/// Row 1 (the box's text), the later rows, then empty rows up to [`SHOWN_ROWS`].
fn rows(asked: Asked<'_>) -> Vec<PanelRow> {
    let first = Row {
        text: asked.query.to_owned(),
        ..asked.rows.first.clone()
    };
    let shown = std::iter::once(&first)
        .chain(&asked.rows.later)
        .map(Row::clone)
        .chain(std::iter::repeat_with(Row::default))
        .take(SHOWN_ROWS.max(asked.rows.later.len() + 1).min(MAX_ROWS));
    shown.enumerate().map(panel_row).collect()
}

/// A row as the panel draws it, by its place.
fn panel_row((index, row): (usize, Row)) -> PanelRow {
    PanelRow {
        suffix: if index == 0 {
            String::new()
        } else {
            (index + 1).to_string()
        },
        operator: row.operator.name(),
        field: row.field.name(),
        mode: row.mode.name(),
        text: row.text,
    }
}

/// The names of the fields `chosen` picks, space separated.
fn field_names(chosen: fn(RowField) -> bool) -> String {
    RowField::ALL
        .into_iter()
        .filter(|field| chosen(*field))
        .map(RowField::name)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The messages the script fills in to draw chips, as the strip's server side draws them.
fn script_labels(t: &I18n) -> Vec<(&'static str, String)> {
    let text = |key| t.get_with(key, "text", "{text}");
    let year = |key| t.get_with(key, "year", "{year}");
    vec![
        ("row-phrase", text("search-row-phrase")),
        ("row-any", text("search-row-any")),
        ("row-start", text("search-row-start")),
        ("row-approximate", text("search-row-approximate")),
        ("row-exact", text("search-row-exact")),
        ("row-browse", text("search-row-browse")),
        ("row-or", text("search-row-or")),
        ("row-not", text("search-row-not")),
        ("years", t.get("facet-years")),
        ("acquired", t.get("facet-acquired")),
        ("clear", t.get("facet-clear")),
        ("bar-field", t.get_with("bar-field", "field", "{field}")),
        ("years-from", year("facet-years-from")),
        ("years-until", year("facet-years-until")),
    ]
}

const fn choice(value: &'static str, label_key: &'static str) -> PanelChoice {
    PanelChoice { value, label_key }
}

/// Localized mode shared by the search panel and the guided preview.
pub(crate) const fn mode_key(mode: Mode) -> &'static str {
    match mode {
        Mode::All => "search-mode-all",
        Mode::Phrase => "search-mode-phrase",
        Mode::Any => "search-mode-any",
        Mode::Start => "search-mode-start",
        Mode::Approximate => "search-mode-approximate",
        Mode::Exact => "search-mode-exact",
        Mode::Browse => "search-mode-browse",
    }
}

const fn operator_key(operator: Operator) -> &'static str {
    match operator {
        Operator::And => "search-op-and",
        Operator::Or => "search-op-or",
        Operator::Not => "search-op-not",
    }
}

const fn sort_key(sort: Sort) -> &'static str {
    match sort {
        Sort::Relevance => "sort-relevance",
        Sort::Title => "sort-title",
        Sort::TitleDesc => "sort-title-desc",
        Sort::Author => "sort-author",
        Sort::AuthorDesc => "sort-author-desc",
        Sort::Date => "sort-date",
        Sort::DateAsc => "sort-date-asc",
        Sort::Newest => "sort-newest",
        Sort::CallNumber => "sort-call-number",
        Sort::CallNumberDesc => "sort-call-number-desc",
        Sort::Acquired => "sort-acquired",
        Sort::AcquiredDesc => "sort-acquired-desc",
    }
}

/// `GET /equipe/acervo/contagem?…`: the family total and the value counts of the search
/// the panel holds, with the same parameters as the listing, for the panel's live count
/// (item 15), and the phone sheet's button (item 18). JSON: `{"families": 8,
/// "families_text": "8 families", "show_text": "Show 8 families", "facets":
/// {"language": {"por": 6}}}`.
pub(crate) async fn count(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let index = std::sync::Arc::clone(&state.inner.opac.index);
    let reading = state.clone();
    let counted = tokio::task::spawn_blocking(move || {
        let params =
            CatalogParams::from_pairs(&pairs, reading.has_repository()).narrowed(&reading)?;
        index
            .facets(&params.asked(), SearchScope::Staff)
            .map_err(drop)
    })
    .await;
    let Ok(Ok(counts)) = counted else {
        return (StatusCode::SERVICE_UNAVAILABLE, "index unavailable").into_response();
    };
    count_answer(&state.inner.i18n, &counts, false)
}

/// The live count's answer for `counts`: the family total with its texts and each value's
/// families (items 15 and 38), as works to the `public`.
pub(crate) fn count_answer(t: &I18n, counts: &FacetCounts, public: bool) -> Response {
    let facets: Map<String, Value> = counts
        .facets
        .iter()
        .map(|(facet, values)| {
            let values: Map<String, Value> = values
                .iter()
                .map(|value| (value.value.clone(), json!(value.families)))
                .collect();
            (facet.name().to_owned(), Value::Object(values))
        })
        .collect();
    let number = [("count", u64::try_from(counts.families).unwrap_or(u64::MAX))];
    let families_text = t.get_numbers(families_key(public), &number);
    let show_text = t.get_numbers(show_key(public), &number);
    Json(json!({
        "families": counts.families,
        "families_text": families_text,
        "show_text": show_text,
        "facets": facets,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use elzevir_app::advanced_search::Rows;

    use super::*;

    #[test]
    fn a_long_group_shows_its_top_values_and_the_chosen_ones_and_lists_the_rest() {
        let t = I18n::english().unwrap();
        let codes = CodeLists::default();
        let languages = ["por", "eng", "spa", "fre", "ger", "ita", "lat", "jpn"];
        let counts = FacetCounts {
            families: 40,
            facets: vec![(
                Facet::Language,
                languages
                    .iter()
                    .zip((1..=8).rev())
                    .map(|(value, families)| FacetValue {
                        value: (*value).to_owned(),
                        families,
                    })
                    .collect(),
            )],
        };
        let rows = Rows::default();
        let filters = [Filter {
            facet: Facet::Language,
            value: "jpn".to_owned(),
        }];
        let asked = Asked {
            path: facets::STAFF_LISTING,
            query: "",
            rows: &rows,
            filters: &filters,
            years: None,
            sort: None,
            acquired: None,
            incomplete: None,
        };
        let shown = panel(asked, &counts, true, &t, &codes);
        let group = shown
            .groups
            .iter()
            .find(|group| group.name == "language")
            .unwrap();
        let values = |options: &[PanelOption]| -> Vec<String> {
            options.iter().map(|option| option.value.clone()).collect()
        };
        // The five with most families, then the chosen one wherever it ranks.
        assert_eq!(
            values(&group.options),
            [
                "language:por",
                "language:eng",
                "language:spa",
                "language:fre",
                "language:ger",
                "language:jpn"
            ]
        );
        assert_eq!(values(&group.more), ["language:ita", "language:lat"]);
        assert_eq!(group.chosen(), 1);
    }

    #[test]
    fn only_the_staff_panel_offers_the_deposit_state_and_clearing_keeps_it() {
        // deposit.md, stage 5, item 22.
        let t = I18n::english().unwrap();
        let codes = CodeLists::default();
        let counts = FacetCounts {
            families: 1,
            facets: vec![(
                Facet::FileFormat,
                vec![FacetValue {
                    value: "pdf".to_owned(),
                    families: 1,
                }],
            )],
        };
        let rows = Rows::default();
        let filters = [Filter {
            facet: Facet::Deposit,
            value: "draft".to_owned(),
        }];
        let asked = |path| Asked {
            path,
            query: "",
            rows: &rows,
            filters: &filters,
            years: None,
            sort: None,
            acquired: None,
            incomplete: None,
        };
        let staff = panel(asked(facets::STAFF_LISTING), &counts, true, &t, &codes);
        let names: Vec<&str> = staff
            .groups
            .iter()
            .filter(|group| !group.options.is_empty())
            .map(|group| group.name)
            .collect();
        assert_eq!(names, ["deposit", "file_format"]);
        let state = staff
            .groups
            .iter()
            .find(|group| group.name == "deposit")
            .unwrap();
        assert!(state.single());
        assert_eq!(state.chosen(), 1);
        assert!(staff.hidden.is_empty());
        assert!(
            staff.clear_url.contains("f=deposit%3Adraft"),
            "{}",
            staff.clear_url
        );
        let opac = panel(asked(facets::OPAC_SEARCH), &counts, true, &t, &codes);
        assert!(opac.groups.iter().all(|group| group.name != "deposit"));
        assert!(opac.hidden.is_empty());
    }
}
