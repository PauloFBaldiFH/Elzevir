// SPDX-License-Identifier: GPL-3.0-or-later
//! The facets strip of the staff listing (docs/specs/catalog/facets.md, part b): the
//! filters, range and advanced rows of a URL, the addresses that add or drop one, and
//! each value's name.

use std::collections::BTreeMap;

use elzevir_app::advanced_search::{Mode, Operator, Row, RowField, Rows};
use elzevir_app::catalog::{CodeLists, Place};
use elzevir_app::material::{CarrierKind, ContentKind};
use elzevir_app::repository::{DigitalCollectionId, DiscoveryReader, RepositoryError};
use elzevir_app::search::{DayRange, Facet, FacetCounts, FacetValue, Filter, Sort, YearRange};
use elzevir_app::search_place::SearchPlace;
use elzevir_app::worklist::{SavedList, WorkList};
use elzevir_data::vocabulary;
use elzevir_domain::catalog::{BranchId, CollectionId, SublocationId};
use elzevir_web_templates::{
    ActiveFilter, DepositSegment, FacetMenu, FacetOption, FacetStrip, I18n, SavedListLink,
    WorkListLink, url_encode,
};

use crate::advanced_panel;
use crate::concepts;
use crate::icons::{carrier_badge, content_badge};
use crate::incomplete::Missing;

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

/// The strip's views (facets.md, item 13): the whole catalog, then the search shown with
/// the records catalogued last first, the newest publications first and the most relevant
/// first; on a work list's page, the whole catalog in those orders.
fn views(asked: Option<Asked<'_>>) -> Vec<WorkListLink> {
    let sort = asked.and_then(|asked| asked.sort);
    let ordered = |order: Sort, label_key| WorkListLink {
        label_key,
        url: asked.map_or_else(
            || format!("{STAFF_LISTING}?{SORT_PARAM}={}", order.name()),
            |asked| {
                Asked {
                    sort: Some(order),
                    ..asked
                }
                .url()
            },
        ),
        current: sort == Some(order),
    };
    vec![
        WorkListLink {
            label_key: "list-all",
            url: STAFF_LISTING.to_owned(),
            current: asked.is_some()
                && !matches!(sort, Some(Sort::Newest | Sort::Date | Sort::Relevance)),
        },
        ordered(Sort::Newest, "list-newest"),
        ordered(Sort::Date, "list-published"),
        ordered(Sort::Relevance, "list-relevant"),
    ]
}

/// The strip of a work list's page: its buttons alone (facets.md, item 17).
pub(crate) fn list_strip(empty: bool) -> FacetStrip {
    FacetStrip {
        lists: views(None),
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
        Some(WorkList::Saved(list))
            if can_catalogue && strip.saved.iter().any(|list| list.current) =>
        {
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
/// The query parameters of an acquisition range's ends, staff only
/// (docs/specs/catalog/advanced-search.md, item 47).
pub(crate) const ACQUIRED_FROM_PARAM: &str = "acquired_from";
/// See [`ACQUIRED_FROM_PARAM`].
pub(crate) const ACQUIRED_TO_PARAM: &str = "acquired_to";
/// The query parameter of the order (docs/specs/catalog/advanced-search.md, item 10).
pub(crate) const SORT_PARAM: &str = "sort";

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

/// The acquisition range among a URL's parameters, the last of each end winning.
pub(crate) fn acquired_of(pairs: &[(String, String)]) -> Option<DayRange> {
    let last = |name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    DayRange::parse(last(ACQUIRED_FROM_PARAM), last(ACQUIRED_TO_PARAM))
}

/// An acquisition range's ends as URL parameters, each only when set.
fn written_days(days: Option<DayRange>) -> Vec<(&'static str, String)> {
    let Some(days) = days else {
        return Vec::new();
    };
    [
        (ACQUIRED_FROM_PARAM, days.from),
        (ACQUIRED_TO_PARAM, days.to),
    ]
    .into_iter()
    .filter_map(|(name, day)| day.map(|day| (name, DayRange::written(day))))
    .collect()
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

/// The staff catalog listing, where the staff's searches go.
pub(crate) const STAFF_LISTING: &str = "/equipe/acervo";
/// The address of the same search as a list of Items.
pub(crate) const STAFF_ITEMS: &str = "/equipe/acervo/exemplares";

/// The OPAC's search (docs/specs/catalog/advanced-search.md, item 35).
pub(crate) const OPAC_SEARCH: &str = "/search";

/// The OPAC's search in the Repository scope, whose links keep the scope
/// (docs/specs/repository/deposit.md, stage 5, item 22).
pub(crate) const OPAC_REPOSITORY: &str = "/search?escopo=repositorios";

/// What a listing asks: the search box's text, the advanced rows, the filters and the
/// range (docs/specs/catalog/advanced-search.md, items 5 and 6).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asked<'a> {
    /// The address of the search: [`STAFF_LISTING`], [`OPAC_SEARCH`] or
    /// [`OPAC_REPOSITORY`].
    pub(crate) path: &'static str,
    /// The search box's text, `q` (row 1's text).
    pub(crate) query: &'a str,
    /// The rows: row 1's field and mode, and rows 2 on.
    pub(crate) rows: &'a Rows,
    /// The filters.
    pub(crate) filters: &'a [Filter],
    /// The year range.
    pub(crate) years: Option<YearRange>,
    /// The acquisition range; always `None` in the OPAC.
    pub(crate) acquired: Option<DayRange>,
    /// The order asked for.
    pub(crate) sort: Option<Sort>,
    /// The expected property the records kept miss (quality-rules.md, item 19); always
    /// `None` in the OPAC.
    pub(crate) incomplete: Option<&'a Missing>,
}

impl Asked<'_> {
    /// Every parameter but `q`, as the search form keeps them in hidden fields.
    pub(crate) fn kept(&self) -> Vec<(String, String)> {
        self.rows
            .pairs()
            .into_iter()
            .chain(
                self.filters
                    .iter()
                    .map(|filter| (FILTER_PARAM.to_owned(), written(filter))),
            )
            .chain(
                written_years(self.years)
                    .into_iter()
                    .chain(written_days(self.acquired))
                    .map(|(name, value)| (name.to_owned(), value)),
            )
            .chain(
                self.incomplete
                    .map(|missing| (crate::incomplete::PARAM.to_owned(), missing.written())),
            )
            .chain(
                self.sort
                    .map(|sort| (SORT_PARAM.to_owned(), sort.name().to_owned())),
            )
            .collect()
    }

    /// The search's address, with every parameter.
    pub(crate) fn url(&self) -> String {
        // The Repository scope's address already has its scope.
        let joint = if self.path.contains('?') { '&' } else { '?' };
        let mut url = format!("{}{joint}q={}", self.path, url_encode(self.query));
        for (name, value) in self.kept() {
            url.push('&');
            url.push_str(&name);
            url.push('=');
            url.push_str(&url_encode(&value));
        }
        url
    }
}

/// A range as the strip's chip says it: "1950–1970", "from 1950", "until 1970".
pub(crate) fn years_label(years: YearRange, t: &I18n) -> String {
    match (years.from, years.to) {
        (Some(from), Some(to)) if from == to => from.to_string(),
        (Some(from), Some(to)) => format!("{from}–{to}"),
        (Some(from), None) => t.get_with("facet-years-from", "year", &from.to_string()),
        (None, Some(to)) => t.get_with("facet-years-until", "year", &to.to_string()),
        (None, None) => String::new(),
    }
}

/// An acquisition range as its chip says it, each day as the language writes it:
/// "01/03/2025–31/03/2025", "a partir de 01/03/2025", "até 31/03/2025".
fn days_label(days: DayRange, t: &I18n) -> String {
    let day = |day: u32| {
        jiff::civil::Date::strptime("%Y-%m-%d", DayRange::written(day)).map_or_else(
            |_| DayRange::written(day),
            |date| crate::patrons::shown(t, date),
        )
    };
    match (days.from, days.to) {
        (Some(from), Some(to)) if from == to => day(from),
        (Some(from), Some(to)) => format!("{}–{}", day(from), day(to)),
        (Some(from), None) => t.get_with("facet-years-from", "year", &day(from)),
        (None, Some(to)) => t.get_with("facet-years-until", "year", &day(to)),
        (None, None) => String::new(),
    }
}

/// A filter as its URL parameter value.
fn written(filter: &Filter) -> String {
    format!("{}:{}", filter.facet.name(), filter.value)
}

/// Whether the library offers `facet` to narrow a search: of the two about the branch of an
/// Item, the ones it chose (docs/specs/opac/branches.md, item 2). A filter of the other, from
/// an address kept, still holds.
pub(crate) fn offered(facet: Facet, t: &I18n) -> bool {
    match facet {
        Facet::Branch => t.portal().branch_facets.home(),
        Facet::BranchNow => t.portal().branch_facets.holding(),
        _ => true,
    }
}

/// The message key of a facet's title.
pub(crate) const fn title_key(facet: Facet) -> &'static str {
    match facet {
        Facet::Branch => "facet-branch",
        Facet::BranchNow => "facet-branch-now",
        Facet::Place => "facet-place",
        Facet::Content => "facet-content",
        Facet::Carrier => "facet-carrier",
        Facet::Genre => "facet-genre",
        Facet::Audience => "facet-audience",
        Facet::Supplement => "facet-supplement",
        Facet::OriginalLanguage => "facet-original-language",
        Facet::Location => "facet-location",
        Facet::Collection => "facet-collection",
        Facet::Availability => "facet-availability",
        Facet::Language => "facet-language",
        Facet::Subject => "facet-subject",
        Facet::Author => "facet-author",
        Facet::Series => "facet-series",
        Facet::Year => "facet-year",
        Facet::Deposit => "facet-deposit",
        Facet::DigitalCollection => "facet-digital-collection",
        Facet::FileFormat => "facet-file-format",
        Facet::ItemStatus => "facet-item-status",
        Facet::ItemSource => "facet-item-source",
    }
}

/// A value as a person reads it: a branch's name, a content's or carrier's label, a
/// language's name; the rest as indexed.
pub(crate) fn label(facet: Facet, value: &str, t: &I18n, codes: &CodeLists) -> String {
    let named = match facet {
        Facet::Branch | Facet::BranchNow => value
            .parse()
            .ok()
            .map(|id| codes.branch(BranchId(id)).to_owned()),
        // A place that is not on record any more has no name left (docs/specs/opac/branches.md,
        // item 6).
        Facet::Place => Some(
            SearchPlace::parse(value)
                .and_then(|place| place.name(codes))
                .map_or_else(|| t.get("search-place-unknown"), str::to_owned),
        ),
        Facet::Content => {
            ContentKind::from_name(value).map(|kind| t.get(content_badge(kind).label_key))
        }
        Facet::Carrier => {
            CarrierKind::from_name(value).map(|kind| t.get(carrier_badge(kind).label_key))
        }
        Facet::Location => value
            .parse()
            .ok()
            .and_then(|id| place_label(&codes.locations, &SublocationId(id), codes)),
        Facet::Collection => value
            .parse()
            .ok()
            .and_then(|id| place_label(&codes.collections, &CollectionId(id), codes)),
        Facet::Language | Facet::OriginalLanguage => concepts::name(t, "languages", value),
        Facet::Deposit => match value {
            "draft" => Some(t.get("desk-draft")),
            "published" => Some(t.get("desk-published")),
            "withdrawn" => Some(t.get("desk-withdrawn")),
            elzevir_app::search::ANY_DEPOSIT => Some(t.get("facet-deposit-any")),
            _ => None,
        },
        // A coded audience and a supplementary content are named by the interface
        // (advanced-search.md, items 25 and 27); a written audience stays as written.
        Facet::Audience => value
            .strip_prefix(elzevir_app::search::CODED_AUDIENCE)
            .map(|code| concept_label(t, "audience-code", "maudience", code)),
        Facet::Supplement => Some(concept_label(t, "supplement", "msupplcont", value)),
        Facet::Availability => {
            (value == elzevir_app::search::AVAILABLE).then(|| t.get("facet-available-now"))
        }
        // A digital collection is named from the repository (deposit.md, stage 5,
        // item 22); one no longer registered stays as its ID.
        Facet::DigitalCollection => u128::from_str_radix(value, 16)
            .ok()
            .and_then(|id| codes.digital_collections.get(&DigitalCollectionId(id)))
            .cloned(),
        Facet::Genre | Facet::Subject | Facet::Author | Facet::Series | Facet::Year => None,
        Facet::FileFormat => Some(t.get(crate::icons::file_format_badge(value).label_key)),
        Facet::ItemStatus => item_status(t, value),
        Facet::ItemSource => {
            let key = format!("{}-{}", title_key(facet), value.replace('_', "-"));
            t.has(&key).then(|| t.get(&key))
        }
    };
    named.unwrap_or_else(|| value.to_owned())
}

/// The name of an Item status as the facet and the desk write it, if it has one.
pub(crate) fn item_status(t: &I18n, value: &str) -> Option<String> {
    let key = format!("facet-item-status-{}", value.replace('_', "-"));
    t.has(&key).then(|| t.get(&key))
}

/// The names of the digital collections that `counts` counts and `filters` choose, read
/// from `repository`, for the labels of their values and chips (deposit.md, stage 5,
/// item 22); none without a repository or a digital collection.
///
/// # Errors
///
/// When the repository's metadata cannot be read.
pub(crate) fn digital_collection_names(
    repository: Option<&dyn DiscoveryReader>,
    counts: Option<&FacetCounts>,
    filters: &[Filter],
) -> Result<BTreeMap<DigitalCollectionId, String>, RepositoryError> {
    let counted = counts
        .into_iter()
        .flat_map(|counts| &counts.facets)
        .filter(|(facet, _)| *facet == Facet::DigitalCollection)
        .flat_map(|(_, values)| values)
        .map(|value| value.value.as_str());
    let chosen = filters
        .iter()
        .filter(|filter| filter.facet == Facet::DigitalCollection)
        .map(|filter| filter.value.as_str());
    let ids: Vec<DigitalCollectionId> = counted
        .chain(chosen)
        .filter_map(|value| u128::from_str_radix(value, 16).ok())
        .map(DigitalCollectionId)
        .collect();
    match repository {
        Some(reader) if !ids.is_empty() => reader.collection_names(&ids),
        _ => Ok(BTreeMap::new()),
    }
}

/// The registered name of a shelving place or collection, followed by its branch when
/// another branch has a place of the same name (advanced-search.md, item 30); `None` for a
/// row no longer registered.
fn place_label<Id: PartialEq>(places: &[Place<Id>], id: &Id, codes: &CodeLists) -> Option<String> {
    let place = places.iter().find(|place| &place.id == id)?;
    let shared = places
        .iter()
        .any(|other| other.name == place.name && other.branch != place.branch);
    Some(if shared {
        format!("{} ({})", place.name, codes.branch(place.branch))
    } else {
        place.name.clone()
    })
}

/// The interface's name of a concept, `prefix-code` in the messages, else the Library of
/// Congress label, else the code.
fn concept_label(t: &I18n, prefix: &str, scheme: &str, code: &str) -> String {
    let key = format!("{prefix}-{code}");
    if t.has(&key) {
        return t.get(&key);
    }
    vocabulary::scheme(scheme)
        .and_then(|scheme| scheme.concept(code))
        .map_or_else(|| code.to_owned(), |concept| concept.label.to_owned())
}

/// The menu of one facet: each value adds itself to the filters, unless it is already one
/// of them or they are full.
fn menu(
    asked: Asked<'_>,
    facet: Facet,
    values: Vec<FacetValue>,
    t: &I18n,
    codes: &CodeLists,
) -> FacetMenu {
    let filters = asked.filters;
    let full = filters.len() >= elzevir_app::search::MAX_FILTERS;
    let options = values
        .into_iter()
        .map(|value| {
            let filter = Filter {
                facet,
                value: value.value,
            };
            let add_url = (!full && !filters.contains(&filter)).then(|| {
                let mut more = filters.to_vec();
                more.push(filter.clone());
                Asked {
                    filters: &more,
                    ..asked
                }
                .url()
            });
            FacetOption {
                label: label(facet, &filter.value, t, codes),
                families: value.families,
                add_url,
            }
        })
        .collect();
    FacetMenu {
        name: facet.name(),
        title_key: title_key(facet),
        options,
    }
}

/// The facets that say something of the Item, which the list of Items puts first
/// (docs/specs/catalog/items-as-a-list.md, item 5).
const ITEM_FACETS: [Facet; 7] = [
    Facet::Availability,
    Facet::ItemStatus,
    Facet::Branch,
    Facet::BranchNow,
    Facet::Location,
    Facet::Collection,
    Facet::ItemSource,
];

/// The strip of the list of Items: the menus and the chips, without the saved lists and
/// the advanced panel, which belong to the list of titles.
pub(crate) fn item_strip(
    asked: Asked<'_>,
    counts: FacetCounts,
    t: &I18n,
    codes: &CodeLists,
) -> FacetStrip {
    let mut found: Vec<(Facet, Vec<FacetValue>)> = counts
        .facets
        .into_iter()
        .filter(|(facet, _)| Facet::ALL.contains(facet) || Facet::STAFF.contains(facet))
        .filter(|(facet, _)| offered(*facet, t))
        .collect();
    let place = |facet: &Facet| ITEM_FACETS.iter().position(|first| first == facet);
    found.sort_by_key(|(facet, _)| place(facet).unwrap_or(ITEM_FACETS.len()));
    let cleared = Asked {
        filters: &[],
        years: None,
        acquired: None,
        incomplete: None,
        ..asked
    };
    FacetStrip {
        active: chips(asked, asked.filters, t, codes),
        clear_url: (!asked.filters.is_empty()
            || asked.years.is_some()
            || asked.acquired.is_some()
            || asked.incomplete.is_some())
        .then(|| cleared.url()),
        menus: found
            .into_iter()
            .map(|(facet, values)| menu(asked, facet, values, t, codes))
            .collect(),
        ..FacetStrip::default()
    }
}

/// The strip for `counts` of what was `asked`, with the advanced search panel, shown when
/// `open`.
pub(crate) fn strip(
    asked: Asked<'_>,
    counts: FacetCounts,
    open: bool,
    t: &I18n,
    codes: &CodeLists,
) -> FacetStrip {
    let filters = asked.filters;
    let panel = advanced_panel::panel(asked, &counts, open, t, codes);
    // The deposit filter is the Repository scope, shown by its segmented buttons rather than
    // as a chip, and kept when the other filters are cleared (deposit.md, stage 5, item 15).
    let (deposit, others): (Vec<Filter>, Vec<Filter>) = filters
        .iter()
        .cloned()
        .partition(|filter| filter.facet == Facet::Deposit);
    let active = chips(asked, &others, t, codes);
    let menus = counts
        .facets
        .into_iter()
        // The repository's menus come with its scope on this screen (task 9.11, part f).
        .filter(|(facet, _)| Facet::ALL.contains(facet) && offered(*facet, t))
        .map(|(facet, values)| menu(asked, facet, values, t, codes))
        .collect();
    let cleared = Asked {
        filters: &deposit,
        years: None,
        acquired: None,
        incomplete: None,
        ..asked
    };
    let deposits = deposit_segments(asked, &deposit, &others, t, codes);
    FacetStrip {
        lists: views(Some(asked)),
        list_empty: false,
        families: Some(counts.families),
        active,
        kept: asked.kept(),
        clear_url: (!others.is_empty()
            || asked.years.is_some()
            || asked.acquired.is_some()
            || asked.incomplete.is_some())
        .then(|| cleared.url()),
        menus,
        panel: Some(panel),
        deposits,
        ..FacetStrip::default()
    }
}

/// A chip for each row the box does not show, each filter of `shown` and the range, each
/// with the address that drops it (advanced-search.md, items 15 and 37).
pub(crate) fn chips(
    asked: Asked<'_>,
    shown: &[Filter],
    t: &I18n,
    codes: &CodeLists,
) -> Vec<ActiveFilter> {
    let mut active = row_chips(asked, t);
    // Looking in every branch narrows nothing, so it is no chip.
    let everywhere = SearchPlace::Everywhere.filter();
    let shown = shown.iter().filter(|filter| **filter != everywhere);
    active.extend(shown.map(|filter| {
        let rest: Vec<Filter> = asked
            .filters
            .iter()
            .filter(|f| *f != filter)
            .cloned()
            .collect();
        ActiveFilter {
            facet_key: title_key(filter.facet),
            label: label(filter.facet, &filter.value, t, codes),
            remove_url: Asked {
                filters: &rest,
                ..asked
            }
            .url(),
        }
    }));
    if let Some(range) = asked.years {
        active.push(ActiveFilter {
            facet_key: "facet-years",
            label: years_label(range, t),
            remove_url: Asked {
                years: None,
                ..asked
            }
            .url(),
        });
    }
    if let Some(days) = asked.acquired {
        active.push(ActiveFilter {
            facet_key: "facet-acquired",
            label: days_label(days, t),
            remove_url: Asked {
                acquired: None,
                ..asked
            }
            .url(),
        });
    }
    active.extend(crate::incomplete::chip(asked, t));
    active
}

/// The values of the deposit filter: every deposit, then each state (deposit.md, stage 5,
/// item 15).
pub(crate) const DEPOSIT_STATES: [&str; 4] = [
    elzevir_app::search::ANY_DEPOSIT,
    "draft",
    "published",
    "withdrawn",
];

/// The deposit states as segmented buttons when a deposit filter is in force: every
/// deposit, then each state, each address keeping the other filters.
fn deposit_segments(
    asked: Asked<'_>,
    deposit: &[Filter],
    others: &[Filter],
    t: &I18n,
    codes: &CodeLists,
) -> Vec<DepositSegment> {
    let Some(current) = deposit.last() else {
        return Vec::new();
    };
    DEPOSIT_STATES
        .into_iter()
        .map(|value| {
            let filter = Filter {
                facet: Facet::Deposit,
                value: value.to_owned(),
            };
            let mut chosen = others.to_vec();
            chosen.push(filter);
            DepositSegment {
                label: label(Facet::Deposit, value, t, codes),
                url: Asked {
                    filters: &chosen,
                    ..asked
                }
                .url(),
                current: current.value == value,
            }
        })
        .collect()
}

/// A chip for each row the search box does not show: row 1 when its field or mode is
/// not the default, and every later row; each chip's link drops its row
/// (docs/specs/catalog/advanced-search.md, item 15).
fn row_chips(asked: Asked<'_>, t: &I18n) -> Vec<ActiveFilter> {
    let rows = asked.rows;
    let mut chips = Vec::new();
    let first = &rows.first;
    if first.has_text() && (first.field != RowField::Any || first.mode != Mode::All) {
        let emptied = Rows {
            first: Row::default(),
            later: rows.later.clone(),
        };
        chips.push(ActiveFilter {
            facet_key: field_key(first.field),
            label: row_label(first, t),
            remove_url: Asked {
                query: "",
                rows: &emptied,
                ..asked
            }
            .url(),
        });
    }
    for (index, row) in rows.later.iter().enumerate() {
        let fewer = Rows {
            first: first.clone(),
            later: rows
                .later
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, row)| row.clone())
                .collect(),
        };
        let shown = row_label(row, t);
        let label = match row.operator {
            Operator::And => shown,
            Operator::Or => t.get_with("search-row-or", "text", &shown),
            Operator::Not => t.get_with("search-row-not", "text", &shown),
        };
        chips.push(ActiveFilter {
            facet_key: field_key(row.field),
            label,
            remove_url: Asked {
                rows: &fewer,
                ..asked
            }
            .url(),
        });
    }
    chips
}

/// A row's text as its chip says it, marked with its mode.
fn row_label(row: &Row, t: &I18n) -> String {
    let key = match row.mode {
        Mode::Phrase if row.field.is_words() => "search-row-phrase",
        Mode::Any if row.field.is_words() => "search-row-any",
        Mode::Start if row.field.has_start() => "search-row-start",
        Mode::Approximate if row.field.is_words() => "search-row-approximate",
        Mode::Exact if row.field.has_exact() => "search-row-exact",
        Mode::Browse if row.field.has_browse() => "search-row-browse",
        _ => return row.text.clone(),
    };
    t.get_with(key, "text", &row.text)
}

/// The message key of a row's field.
pub(crate) const fn field_key(field: RowField) -> &'static str {
    match field {
        RowField::Any => "search-field-any",
        RowField::Title => "search-field-title",
        RowField::Author => "search-field-author",
        RowField::Person => "search-field-person",
        RowField::Organization => "search-field-organization",
        RowField::Meeting => "search-field-meeting",
        RowField::Subject => "search-field-subject",
        RowField::Series => "search-field-series",
        RowField::HostItem => "search-field-host-item",
        RowField::Publisher => "search-field-publisher",
        RowField::Place => "search-field-place",
        RowField::Note => "search-field-note",
        RowField::Identifier => "search-field-identifier",
        RowField::Classification => "search-field-classification",
        RowField::CallNumber => "search-field-call-number",
        RowField::Barcode => "search-field-barcode",
        RowField::Inventory => "search-field-inventory",
        RowField::Record => "search-field-record",
        RowField::Host => "search-field-host",
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn asked<'a>(
        query: &'a str,
        rows: &'a Rows,
        filters: &'a [Filter],
        years: Option<YearRange>,
    ) -> Asked<'a> {
        Asked {
            path: STAFF_LISTING,
            query,
            rows,
            filters,
            years,
            sort: None,
            acquired: None,
            incomplete: None,
        }
    }

    fn kept(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs(raw)
    }

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn places_are_named_with_their_branch_only_when_two_branches_share_a_name() {
        use elzevir_app::catalog::Named;
        let place = |id: i64, branch: i64, name: &str| Place {
            id: SublocationId(id),
            branch: BranchId(branch),
            name: name.to_owned(),
        };
        let codes = CodeLists {
            branches: vec![
                Named {
                    id: BranchId(1),
                    name: "Central".to_owned(),
                },
                Named {
                    id: BranchId(2),
                    name: "Leste".to_owned(),
                },
            ],
            locations: vec![
                place(4, 1, "Infantil"),
                place(5, 2, "Infantil"),
                place(6, 1, "Referência"),
            ],
            collections: vec![Place {
                id: CollectionId(7),
                branch: BranchId(1),
                name: "Doações".to_owned(),
            }],
            ..CodeLists::default()
        };
        let t = I18n::english().unwrap();
        assert_eq!(
            label(Facet::Location, "4", &t, &codes),
            "Infantil (Central)"
        );
        assert_eq!(label(Facet::Location, "5", &t, &codes), "Infantil (Leste)");
        assert_eq!(label(Facet::Location, "6", &t, &codes), "Referência");
        assert_eq!(label(Facet::Collection, "7", &t, &codes), "Doações");
        // A place no longer registered is named by its number.
        assert_eq!(label(Facet::Location, "9", &t, &codes), "9");
        assert_eq!(label(Facet::OriginalLanguage, "eng", &t, &codes), "English");
    }

    #[test]
    fn coded_audiences_and_supplements_are_named_by_the_interface() {
        let codes = CodeLists::default();
        let en = I18n::english().unwrap();
        let pt = I18n::portuguese().unwrap();
        assert_eq!(
            label(Facet::Audience, "maudience:juv", &en, &codes),
            "Juvenile"
        );
        assert_eq!(
            label(Facet::Audience, "maudience:juv", &pt, &codes),
            "Infantojuvenil"
        );
        // A written audience stays as written, even one that looks like a code.
        assert_eq!(label(Facet::Audience, "juv", &pt, &codes), "juv");
        assert_eq!(label(Facet::Supplement, "index", &pt, &codes), "Índice");
        // A code without a message takes the Library of Congress label, else the code.
        assert_eq!(label(Facet::Supplement, "unknown", &en, &codes), "unknown");
    }

    #[test]
    fn the_availability_value_is_named_available_now() {
        let codes = CodeLists::default();
        let en = I18n::english().unwrap();
        let pt = I18n::portuguese().unwrap();
        assert_eq!(
            label(Facet::Availability, "available", &en, &codes),
            "Available now"
        );
        assert_eq!(
            label(Facet::Availability, "available", &pt, &codes),
            "Disponível agora"
        );
        // A value the index never writes stays as it is.
        assert_eq!(label(Facet::Availability, "other", &en, &codes), "other");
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
            asked("dom casmurro", &Rows::default(), &filters[..1], None).url(),
            "/equipe/acervo?q=dom%20casmurro&f=language%3Apor"
        );
        // The OPAC's search keeps the same parameters at its own address (item 35).
        assert_eq!(
            Asked {
                path: OPAC_SEARCH,
                ..asked("dom casmurro", &Rows::default(), &filters[..1], None)
            }
            .url(),
            "/search?q=dom%20casmurro&f=language%3Apor"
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
            asked("x", &Rows::default(), &filters, years).url(),
            "/equipe/acervo?q=x&f=language%3Apor&year_from=1970&year_to=1990"
        );
        let rows = Rows::default();
        let ranged = strip(
            asked("x", &rows, &filters, years),
            FacetCounts::default(),
            false,
            &t,
            &codes,
        );
        assert_eq!(
            ranged.kept,
            kept(&[
                ("f", "language:por"),
                ("year_from", "1970"),
                ("year_to", "1990")
            ])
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
        let open = strip(
            asked("", &rows, &[], from),
            FacetCounts::default(),
            false,
            &t,
            &codes,
        );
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
        let rows = Rows::default();
        let strip = strip(asked("", &rows, &filters, None), counts, false, &t, &codes);
        assert_eq!(strip.kept, kept(&[("f", "language:por")]));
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
        assert_eq!(marked, [true, false, false, false]);
        assert_eq!(
            strip.lists[1].url,
            "/equipe/acervo?q=&f=language%3Apor&sort=newest"
        );
        assert_eq!(
            strip.lists[2].url,
            "/equipe/acervo?q=&f=language%3Apor&sort=date"
        );
        assert_eq!(
            strip.lists[3].url,
            "/equipe/acervo?q=&f=language%3Apor&sort=relevance"
        );
        let list = list_strip(true);
        assert_eq!(list.lists[1].url, "/equipe/acervo?sort=newest");
        assert!(!list.lists.iter().any(|link| link.current));
        assert!(list.families.is_none() && list.menus.is_empty());
    }

    #[test]
    fn advanced_rows_become_chips_that_drop_their_row_and_stay_in_every_link() {
        let t = I18n::english().unwrap();
        let codes = CodeLists::default();
        let url = pairs(&[
            ("q", "machado"),
            ("in", "author"),
            ("m", "start"),
            ("q2", "contos"),
            ("m2", "phrase"),
            ("op2", "or"),
            ("q3", "teatro"),
            ("in3", "subject"),
            ("op3", "not"),
        ]);
        let rows = Rows::from_pairs(&url, true);
        let filters = filters_of(&pairs(&[("f", "language:por")]));
        let strip = strip(
            asked("machado", &rows, &filters, None),
            FacetCounts::default(),
            false,
            &t,
            &codes,
        );
        let chips: Vec<(&str, &str)> = strip
            .active
            .iter()
            .map(|chip| (chip.facet_key, chip.label.as_str()))
            .collect();
        assert_eq!(
            chips,
            [
                ("search-field-author", "starts with machado"),
                ("search-field-any", "or “contos”"),
                ("search-field-subject", "not teatro"),
                ("facet-language", "Portuguese"),
            ]
        );
        // Dropping row 1 empties the box; dropping row 2 numbers row 3 as row 2.
        assert_eq!(
            strip.active[0].remove_url,
            "/equipe/acervo?q=&in2=any&m2=phrase&op2=or&q2=contos&in3=subject&m3=all&op3=not&q3=teatro&f=language%3Apor"
        );
        assert_eq!(
            strip.active[1].remove_url,
            "/equipe/acervo?q=machado&in=author&m=start&in2=subject&m2=all&op2=not&q2=teatro&f=language%3Apor"
        );
        // Dropping a filter keeps the rows; the form keeps them too.
        assert!(strip.active[3].remove_url.ends_with("&q3=teatro"));
        assert_eq!(strip.kept[..2], kept(&[("in", "author"), ("m", "start")]));
        assert_eq!(
            strip.clear_url.as_deref(),
            Some(
                "/equipe/acervo?q=machado&in=author&m=start&in2=any&m2=phrase&op2=or&q2=contos&in3=subject&m3=all&op3=not&q3=teatro"
            )
        );
    }
}
