// SPDX-License-Identifier: GPL-3.0-or-later
//! The advanced search panel of the staff catalog and the OPAC
//! (docs/specs/catalog/advanced-search.md, items 13, 14, 17 and 38): one form with the
//! rows, the filter groups, the year range and the sort, which searches everything it
//! holds.

use crate::I18n;

/// The panel, filled from the search shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdvancedPanel {
    /// Whether it opens shown (`advanced=1` in the address).
    pub open: bool,
    /// Where it searches: the staff listing or the OPAC's search (item 38).
    pub action: &'static str,
    /// Where its script asks for the live count (items 15 and 38).
    pub count_url: &'static str,
    /// The header bar whose box is row 1, as a CSS selector (item 12).
    pub bar: &'static str,
    /// The bar's scopes, space separated, in which its box is row 1.
    pub scopes: &'static str,
    /// The rows: row 1 and the later rows, then empty rows up to three.
    pub rows: Vec<PanelRow>,
    /// The fields a row may search.
    pub fields: Vec<PanelChoice>,
    /// The match modes.
    pub modes: Vec<PanelChoice>,
    /// The operators of rows 2 on.
    pub operators: Vec<PanelChoice>,
    /// Where to search, in a network (docs/specs/opac/branches.md, item 5).
    pub place: Option<PanelPlaces>,
    /// The filter groups with their values and counts.
    pub groups: Vec<PanelGroup>,
    /// Filters of facets the panel has no group for, kept as hidden fields.
    pub hidden: Vec<KeptFilter>,
    /// The most rows a search has, for the script's "+ Add row".
    pub max_rows: usize,
    /// The fields searched by words, space separated, for the script's chip labels.
    pub word_fields: String,
    /// The fields offering "Starts with", space separated.
    pub start_fields: String,
    /// The fields offering "Exact field", space separated (item 42).
    pub exact_fields: String,
    /// The fields whose headings row 1 can browse, space separated (item 58).
    pub browse_fields: String,
    /// The script's message templates as `data-` attribute names and texts, with
    /// `{text}` or `{year}` where the value goes (item 15).
    pub labels: Vec<(&'static str, String)>,
    /// The range's start as typed back, empty when open.
    pub year_from: String,
    /// The range's end as typed back, empty when open.
    pub year_to: String,
    /// The acquisition range's ends as typed back (`YYYY-MM-DD`, empty when open); `None`
    /// in the OPAC, which has no such range (docs/specs/catalog/advanced-search.md,
    /// item 47).
    pub acquired: Option<(String, String)>,
    /// The orders, the first being the default.
    pub sorts: Vec<PanelChoice>,
    /// The order chosen, empty for the default.
    pub sort: &'static str,
    /// Families the search shown matches.
    pub families: Option<usize>,
    /// The panel emptied and open.
    pub clear_url: String,
    /// The search shown, with the panel closed.
    pub close_url: String,
    /// "Save search" for a cataloguer on the staff listing; `None` elsewhere
    /// (docs/specs/catalog/advanced-search.md, items 54 and 55).
    pub saving: Option<PanelSaving>,
    /// The fields the staff account last searched by, offered while the panel searches
    /// nothing; `None` elsewhere (docs/specs/catalog/advanced-search.md, item 66).
    pub last_fields: Option<LastFields>,
}

/// How the families found are said: to the public, a family is a work
/// (docs/specs/catalog/facets.md, item 2a).
#[must_use]
pub const fn families_key(public: bool) -> &'static str {
    if public {
        "facet-works"
    } else {
        "facet-families"
    }
}

/// The same for the button that shows them.
#[must_use]
pub const fn show_key(public: bool) -> &'static str {
    if public {
        "advanced-show-works"
    } else {
        "advanced-show"
    }
}

/// The link that brings the fields of an account's last search into the empty panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastFields {
    /// The panel with those fields, waiting for their text.
    pub url: String,
    /// The fields' names, in the order of the rows.
    pub names: String,
}

/// The panel's "Save search" menu and its form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelSaving {
    /// Where the form posts.
    pub action: &'static str,
    /// The page's anti-forgery token.
    pub csrf: String,
    /// The search shown as address parameters, which the form saves.
    pub address: String,
    /// The saved search the page was opened from, which the form can update, rename or
    /// delete.
    pub current: Option<(i64, String)>,
    /// Why the last change was refused, as a Fluent key.
    pub error_key: Option<&'static str>,
}

impl PanelSaving {
    /// The name the box starts with: the open saved search's.
    #[must_use]
    pub fn name(&self) -> &str {
        self.current.as_ref().map_or("", |(_, name)| name.as_str())
    }
}

impl AdvancedPanel {
    /// Whether it is the OPAC's: its list shows records, so its counts say what they count
    /// (docs/specs/catalog/facets.md, item 2a).
    #[must_use]
    pub fn is_public(&self) -> bool {
        self.bar == "#opac-bar"
    }

    /// The families the search shown matches, as the panel's count says it.
    #[must_use]
    pub fn families_text(&self, t: &I18n) -> Option<String> {
        self.families.map(|families| {
            t.get_numbers(
                families_key(self.is_public()),
                &[("count", u64::try_from(families).unwrap_or(u64::MAX))],
            )
        })
    }
}

impl AdvancedPanel {
    /// The phone sheet's button: "Show 8 families" (item 18).
    #[must_use]
    pub fn show_text(&self, t: &I18n) -> Option<String> {
        self.families.map(|families| {
            t.get_numbers(
                show_key(self.is_public()),
                &[("count", u64::try_from(families).unwrap_or(u64::MAX))],
            )
        })
    }
}

impl PanelGroup {
    /// How many of its values are chosen, for its badge on the phone (item 18).
    #[must_use]
    pub fn chosen(&self) -> usize {
        // Every deposit is the Repository scope itself, not a choice to count.
        self.options
            .iter()
            .filter(|option| option.checked && option.value != ANY_DEPOSIT)
            .count()
    }

    /// Whether one value is chosen among them, as radio buttons: the staff's deposit state
    /// (docs/specs/repository/deposit.md, stage 5, item 22), which also has no counts and
    /// stays when the filters are cleared, as the strip's segmented buttons do (item 15).
    #[must_use]
    pub fn single(&self) -> bool {
        self.name == "deposit"
    }

    /// Whether the group is one checkbox rather than a menu: availability, whose one
    /// value is "Available now" (item 34).
    #[must_use]
    pub fn toggle(&self) -> bool {
        self.name == "availability"
    }
}

/// The deposit filter's value that keeps every deposit, the staff's Repository scope
/// without a state (docs/specs/repository/deposit.md, stage 5, item 15).
const ANY_DEPOSIT: &str = "deposit:any";

/// The places a search may be kept to, as the options of a select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelPlaces {
    /// What is sent for every branch: nothing, or that it is on purpose.
    pub everywhere: String,
    /// The branches.
    pub branches: Vec<PlaceOption>,
    /// The groups the library lets be searched.
    pub groups: Vec<PlaceOption>,
}

/// One place of the select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceOption {
    /// The value sent.
    pub value: String,
    /// Its name.
    pub name: String,
    /// Whether the search is there now.
    pub chosen: bool,
}

/// A filter the panel keeps without a group, named for its chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptFilter {
    /// The parameter name.
    pub name: String,
    /// The parameter value, `facet:value`.
    pub value: String,
    /// The chip's text: the facet's title and the value's name.
    pub label: String,
}

/// One option of a select: its value and the message key of its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelChoice {
    /// The value sent.
    pub value: &'static str,
    /// The message key of its label.
    pub label_key: &'static str,
}

/// One row as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRow {
    /// The parameter suffix: empty for row 1, else its number from 2.
    pub suffix: String,
    /// The operator's name (unused on row 1).
    pub operator: &'static str,
    /// The field's name.
    pub field: &'static str,
    /// The mode's name.
    pub mode: &'static str,
    /// The text.
    pub text: String,
}

impl PanelRow {
    /// Whether this is row 1, which has no operator.
    #[must_use]
    pub fn is_first(&self) -> bool {
        self.suffix.is_empty()
    }
}

/// One filter group: a facet's values as checkboxes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelGroup {
    /// The facet's name.
    pub name: &'static str,
    /// The message key of its title.
    pub title_key: &'static str,
    /// The values shown: those with most families and the chosen ones.
    pub options: Vec<PanelOption>,
    /// The other values counted, in a list with a filter box.
    pub more: Vec<PanelOption>,
}

/// One value of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelOption {
    /// The filter as sent, `facet:value`.
    pub value: String,
    /// The value, named.
    pub label: String,
    /// Families that have it, counted without the group's own filters.
    pub families: usize,
    /// Whether it is chosen.
    pub checked: bool,
}
