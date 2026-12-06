// SPDX-License-Identifier: GPL-3.0-or-later
//! The advanced search panel filled from the search shown
//! (docs/specs/catalog/advanced-search.md, items 13, 14 and 17).

use elzevir_app::advanced_search::{MAX_ROWS, Mode, Operator, Row, RowField};
use elzevir_app::catalog::CodeLists;
use elzevir_app::search::{Facet, FacetCounts, Sort};
use elzevir_web_templates::{AdvancedPanel, I18n, PanelChoice, PanelGroup, PanelOption, PanelRow};

use crate::facets::{self, Asked};

/// The facets the panel has a group for, in its order (item 14).
const GROUPS: [Facet; 4] = [
    Facet::Content,
    Facet::Carrier,
    Facet::Language,
    Facet::Branch,
];

/// Rows shown at least, so a panel without script can add two (item 17).
const SHOWN_ROWS: usize = 3;

/// The panel for what was `asked`, with the value counts of `counts`; `open` when the
/// address asked for it (`advanced=1`).
pub(crate) fn panel(
    asked: Asked<'_>,
    counts: &FacetCounts,
    open: bool,
    t: &I18n,
    codes: &CodeLists,
) -> AdvancedPanel {
    let groups = GROUPS
        .into_iter()
        .map(|facet| PanelGroup {
            name: facet.name(),
            title_key: facets::title_key(facet),
            options: counts
                .facets
                .iter()
                .filter(|(counted, _)| *counted == facet)
                .flat_map(|(_, values)| values)
                .map(|value| PanelOption {
                    value: format!("{}:{}", facet.name(), value.value),
                    label: facets::label(facet, &value.value, t, codes),
                    families: value.families,
                    checked: asked
                        .filters
                        .iter()
                        .any(|filter| filter.facet == facet && filter.value == value.value),
                })
                .collect(),
        })
        .collect();
    let hidden = asked
        .filters
        .iter()
        .filter(|filter| !GROUPS.contains(&filter.facet))
        .map(|filter| {
            (
                facets::FILTER_PARAM.to_owned(),
                format!("{}:{}", filter.facet.name(), filter.value),
            )
        })
        .collect();
    let year = |end: Option<u16>| end.map(|year| year.to_string()).unwrap_or_default();
    let emptied = Asked {
        query: "",
        rows: &elzevir_app::advanced_search::Rows::default(),
        filters: &[],
        years: None,
        sort: None,
    };
    AdvancedPanel {
        open,
        rows: rows(asked),
        fields: RowField::ALL
            .into_iter()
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
        year_from: year(asked.years.and_then(|years| years.from)),
        year_to: year(asked.years.and_then(|years| years.to)),
        sorts: std::iter::once(choice("", "sort-auto"))
            .chain(
                Sort::ALL
                    .into_iter()
                    .map(|sort| choice(sort.name(), sort_key(sort))),
            )
            .collect(),
        sort: asked.sort.map_or("", Sort::name),
        families: Some(counts.families),
        clear_url: format!("{}&advanced=1", emptied.url()),
        close_url: asked.url(),
    }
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
    shown
        .enumerate()
        .map(|(index, row)| PanelRow {
            suffix: if index == 0 {
                String::new()
            } else {
                (index + 1).to_string()
            },
            operator: row.operator.name(),
            field: row.field.name(),
            mode: row.mode.name(),
            text: row.text,
        })
        .collect()
}

const fn choice(value: &'static str, label_key: &'static str) -> PanelChoice {
    PanelChoice { value, label_key }
}

const fn mode_key(mode: Mode) -> &'static str {
    match mode {
        Mode::All => "search-mode-all",
        Mode::Phrase => "search-mode-phrase",
        Mode::Any => "search-mode-any",
        Mode::Start => "search-mode-start",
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
    }
}
