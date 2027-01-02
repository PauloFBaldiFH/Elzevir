// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff catalog listing: family rows (docs/specs/catalog/listing.md).

use askama::Template;

use crate::advanced_panel::AdvancedPanel;
use crate::{
    Badge, FewerWordsLine, GridOption, HeadingsView, I18n, IncompleteMenu, MissingMark, SourceSlot,
    Suggestion, TitleHolding,
};

/// The listing page, or only its rows for the next page.
#[derive(Template)]
#[template(path = "staff_catalog.html", blocks = ["rows"])]
pub struct StaffCatalog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's CSRF token, which the page's script sends with an edit.
    pub csrf: &'a str,
    /// Whether the viewer may catalogue, and so create records (criacao.md, item 13).
    pub can_catalogue: bool,
    /// Whether the viewer may delete a Hub, a Work or an Instance from its block
    /// (docs/specs/catalog/record-bin.md, item 29).
    pub block_deleting: BlockOffer,
    /// Whether the blocks offer to be merged.
    pub block_merging: BlockOffer,
    /// Whether an open record leads to the previous and the next result
    /// (docs/specs/catalog/listing.md, item 51).
    pub browse_results: ResultWalk,
    /// Whether the viewer may lend from a pill (interface §18.2).
    pub can_circulate: bool,
    /// Where a pill asks to lend to the patron being served, while the session has a service
    /// in progress (interface §24.4, item 5). The same address for every patron.
    pub lend_served: Option<&'static str>,
    /// Whether the person may create subscriptions (docs/specs/serials/subscriptions.md,
    /// item 22.4).
    pub can_subscribe: bool,
    /// Whether the person keeps the library's lists, and so may add to them from an
    /// Instance's card or the selection (docs/specs/opac/lists.md, item 10).
    pub list_adding: ListAdding,
    /// Whether an Instance's card leads to the reading lists of the courses, for who keeps
    /// them (docs/specs/circulation/course-reserves.md, item 25a).
    pub reading_lists: ListAdding,
    /// Whether an Instance's card leads to the subjects read from a photograph
    /// (docs/specs/catalog/ai-proposals.md).
    pub photo_subjects: PhotoSubjects,
    /// Whether the person places holds from an Instance's card or the selection
    /// (docs/specs/circulation/holds.md, item 62).
    pub title_holding: TitleHolding,
    /// Whether an Instance's card leads to its bookings, for who manages them
    /// (docs/specs/circulation/bookings.md, item 19).
    pub booking: ListAdding,
    /// Whether an Instance's card leads to asking for a copy of something in it
    /// (docs/specs/circulation/article-copies.md, item 14).
    pub copying: ListAdding,
    /// The query, empty when browsing.
    pub query: &'a str,
    /// Records found, for a search.
    pub total: Option<usize>,
    /// What a scanned code was, for the page's script to open
    /// (docs/specs/catalog/barcode-scan.md, item 8).
    pub scan: Option<ScanLine>,
    /// The rows of this page.
    pub rows: Vec<FamilyLine>,
    /// Where the next page is, when there is one.
    pub next_url: Option<String>,
    /// The facets and filters strip (docs/specs/catalog/facets.md, part b), absent on a
    /// scanned code's page.
    pub strip: Option<FacetStrip>,
    /// What the batch change of Items offers, for a viewer who may catalogue
    /// (docs/specs/catalog/batch.md, item 9).
    pub batch: Option<BatchChoices>,
    /// `compact` or `full`: in the full view every family of the page opens with its
    /// blocks, read only (interface §24.5).
    pub zoom: &'static str,
    /// The authority sources' names, in the configured order, that a form row searches
    /// (docs/specs/catalog/editing.md, item 51); empty without a source.
    pub authority_sources: Vec<SourceSlot>,
    /// The message key of a notice over the listing, such as how to start a digital
    /// deposit (docs/specs/repository/deposit.md, stage 5, item 17).
    pub notice_key: Option<&'static str>,
    /// A page of headings in place of the families, when row 1 browses
    /// (docs/specs/catalog/advanced-search.md, item 58).
    pub headings: Option<HeadingsView>,
    /// A corrected search, when this one found nothing
    /// (docs/specs/catalog/advanced-search.md, item 60).
    pub suggestion: Option<Suggestion>,
    /// That the words typed found nothing, when these are the results without some of them
    /// (docs/specs/catalog/search.md, item 5d).
    pub fewer: Option<FewerWordsLine>,
    /// The Works with no Instance that the words found, over the results
    /// (docs/specs/catalog/moving.md, item 29).
    pub lone: Option<LoneWorksLine>,
}

/// The Works with no Instance that a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoneWorksLine {
    /// What they are, with how many.
    pub heading: String,
    /// The first of them.
    pub works: Vec<LoneWorkLine>,
    /// Whether there are more than the ones listed.
    pub more: bool,
}

/// One of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoneWorkLine {
    /// The page of its family, where "+ Instance" is.
    pub url: String,
    /// Its title.
    pub title: String,
    /// Its main contributor.
    pub agent: Option<String>,
}

/// Whether the blocks offer something only some of the staff may do: their deletion
/// (docs/specs/catalog/record-bin.md, item 29) or their merge
/// (docs/specs/catalog/record-merge.md, item 27).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlockOffer {
    /// Each Hub, Work and Instance has the button.
    Offered,
    /// Nothing about it shows.
    #[default]
    Hidden,
}

impl BlockOffer {
    /// Whether it is offered.
    #[must_use]
    pub const fn offered(self) -> bool {
        matches!(self, Self::Offered)
    }
}

/// Whether the listing offers adding to the library's lists (docs/specs/opac/lists.md,
/// item 10), only to staff who keep them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ListAdding {
    /// The Instance cards and the selection bar offer it.
    Offered,
    /// Nothing about the library's lists shows.
    #[default]
    Hidden,
}

impl ListAdding {
    /// Whether the controls show.
    #[must_use]
    pub const fn offered(self) -> bool {
        matches!(self, Self::Offered)
    }
}

/// Whether the cards offer subjects read from a photograph
/// (docs/specs/catalog/ai-proposals.md, "Subjects from a photograph").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PhotoSubjects {
    /// The photograph function is on, for staff who catalog.
    Offered,
    /// Nothing about it shows.
    #[default]
    Hidden,
}

impl PhotoSubjects {
    /// Whether the link shows.
    #[must_use]
    pub const fn offered(self) -> bool {
        matches!(self, Self::Offered)
    }
}

/// Whether an open record leads to the previous and the next result
/// (docs/specs/catalog/listing.md, item 51), when the library chose so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ResultWalk {
    /// The controls are there.
    Offered,
    /// Nothing about it shows.
    #[default]
    Hidden,
}

impl ResultWalk {
    /// Whether the controls show.
    #[must_use]
    pub const fn offered(self) -> bool {
        matches!(self, Self::Offered)
    }
}

/// The rows the batch change of Items chooses from, each list in name order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchChoices {
    /// Branches.
    pub branches: Vec<GridOption>,
    /// Circulation policies.
    pub policies: Vec<GridOption>,
    /// Shelving places, each with its branch's name.
    pub locations: Vec<GridOption>,
    /// Collections, each with its branch's name.
    pub collections: Vec<GridOption>,
    /// The saved lists the selection can join (lote.md, item 16).
    pub lists: Vec<GridOption>,
    /// The saved list shown, which the selection can leave (lote.md, item 20).
    pub current_list: Option<i64>,
}

/// The switch of the Items shown, a form of its own that goes back to the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnItemsSwitch {
    /// The session's token.
    pub csrf: String,
    /// The page to go back to.
    pub back: String,
    /// Whether only the Items of the session's branch are shown now.
    pub on: bool,
}

/// The strip under the search: active filters as removable chips and a menu per facet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FacetStrip {
    /// The work lists, the one shown marked (facetas.md, item 13).
    pub lists: Vec<WorkListLink>,
    /// Whether the work list shown is empty.
    pub list_empty: bool,
    /// Families matching in all; `None` on a work list, which is not counted.
    pub families: Option<usize>,
    /// The same search as a list of Items, for who may see it
    /// (docs/specs/catalog/items-as-a-list.md, item 1).
    pub items_url: Option<String>,
    /// The switch between the Items of every branch and those of the session's, in a library
    /// with more than one (docs/specs/catalog/listing.md, item 23b).
    pub own_items: Option<OwnItemsSwitch>,
    /// The change of a property in everything shown, for who may catalog
    /// (docs/specs/catalog/record-batches.md, item 26).
    pub batch_url: Option<String>,
    /// The advanced rows and filters in force, each with the address that drops it.
    pub active: Vec<ActiveFilter>,
    /// The advanced rows, the filters (`f=facet:value`) and the year range's ends as
    /// parameter names and values, carried by the search form so a new query keeps them.
    pub kept: Vec<(String, String)>,
    /// The address without any filter, when there is one.
    pub clear_url: Option<String>,
    /// One menu per facet that has values.
    pub menus: Vec<FacetMenu>,
    /// The lists the team saved, in name order (docs/specs/catalog/batch.md, item 18).
    pub saved: Vec<SavedListLink>,
    /// The saved list shown, which a cataloguer may delete (lote.md, item 20).
    pub deletable: Option<i64>,
    /// The searches the team saved, in name order
    /// (docs/specs/catalog/advanced-search.md, item 55).
    pub searches: Vec<SavedSearchLink>,
    /// The advanced search panel, over a search or browse page
    /// (docs/specs/catalog/advanced-search.md, item 14).
    pub panel: Option<AdvancedPanel>,
    /// The deposit states as segmented buttons, in the Repository scope only
    /// (docs/specs/repository/deposit.md, stage 5, item 15).
    pub deposits: Vec<DepositSegment>,
    /// The menu of what is to fill in, while the library expects something of a record
    /// (docs/specs/catalog/quality-rules.md, item 19).
    pub incomplete: Option<IncompleteMenu>,
}

/// One deposit state of the Repository scope's segmented buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepositSegment {
    /// Its name, as the interface says it.
    pub label: String,
    /// The listing with it as the deposit filter.
    pub url: String,
    /// Whether it is the deposit filter in force.
    pub current: bool,
}

/// One saved list in the strip's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedListLink {
    /// Its name.
    pub name: String,
    /// Its address.
    pub url: String,
    /// Families it holds.
    pub families: usize,
    /// Whether it is the one shown.
    pub current: bool,
}

/// One saved search in the strip's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSearchLink {
    /// Its name.
    pub name: String,
    /// The listing with its parameters and the panel open.
    pub url: String,
    /// Whether the page was opened from it.
    pub current: bool,
}

impl FacetStrip {
    /// The name of the saved list or search shown, which titles the menu.
    #[must_use]
    pub fn saved_current(&self) -> Option<&str> {
        self.saved
            .iter()
            .find(|list| list.current)
            .map(|list| list.name.as_str())
            .or_else(|| {
                self.searches
                    .iter()
                    .find(|search| search.current)
                    .map(|search| search.name.as_str())
            })
    }

    /// How many families match, as a sentence.
    #[must_use]
    pub fn families_text(&self, t: &I18n) -> Option<String> {
        self.families.map(|families| {
            t.get_numbers(
                "facet-families",
                &[("count", u64::try_from(families).unwrap_or(u64::MAX))],
            )
        })
    }
}

/// One work list as a segmented button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkListLink {
    /// Message key of its name.
    pub label_key: &'static str,
    /// Its address.
    pub url: String,
    /// Whether it is the one shown.
    pub current: bool,
}

/// One filter in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveFilter {
    /// Message key of its facet, or of an advanced row's field.
    pub facet_key: &'static str,
    /// The value, named.
    pub label: String,
    /// The listing without it.
    pub remove_url: String,
}

/// The values of one facet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetMenu {
    /// Its name in URLs.
    pub name: &'static str,
    /// Message key of its title.
    pub title_key: &'static str,
    /// Its values, most families first.
    pub options: Vec<FacetOption>,
}

/// One value of a facet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetOption {
    /// The value, named.
    pub label: String,
    /// Families that have it.
    pub families: usize,
    /// The listing with it as a filter; `None` when it is already one.
    pub add_url: Option<String>,
}

impl StaffCatalog<'_> {
    /// The search shown as the header's request continues it (`&q=…&in=…`), so the bar
    /// arrives holding row 1 and the rest of the search (advanced-search.md, item 12).
    #[must_use]
    pub fn bar_state(&self) -> String {
        let kept = self.strip.iter().flat_map(|strip| &strip.kept);
        let mut state = String::new();
        for (name, value) in std::iter::once(("q", self.query))
            .chain(kept.map(|(name, value)| (name.as_str(), value.as_str())))
            .filter(|(_, value)| !value.is_empty())
        {
            state.push('&');
            state.push_str(name);
            state.push('=');
            state.push_str(&crate::url_encode(value));
        }
        state
    }

    /// The bar's scope for this listing: the Repository scope when a deposit filter is in
    /// force (docs/specs/repository/deposit.md, stage 5, item 15), else the catalog's.
    #[must_use]
    pub fn scope(&self) -> &'static str {
        if self
            .strip
            .as_ref()
            .is_some_and(|strip| !strip.deposits.is_empty())
        {
            "repositorios"
        } else {
            "acervo"
        }
    }

    /// Whether the page is a work list with nothing in it.
    #[must_use]
    pub fn list_empty(&self) -> bool {
        self.strip.as_ref().is_some_and(|strip| strip.list_empty)
    }

    /// Whether the page is the whole catalog, by title: any other view names its order in the
    /// strip, or shows what a search found.
    #[must_use]
    pub fn by_title(&self) -> bool {
        self.total.is_none()
            && self
                .strip
                .as_ref()
                .and_then(|strip| strip.lists.first())
                .is_some_and(|whole| whole.current)
    }

    /// How many records matched, as a sentence, for a search.
    #[must_use]
    pub fn count_text(&self) -> Option<String> {
        self.total.map(|total| {
            self.t.get_numbers(
                "staff-catalog-count",
                &[("count", u64::try_from(total).unwrap_or(u64::MAX))],
            )
        })
    }
}

/// One family: a compact row that opens into its blocks
/// (docs/specs/catalog/listing.md, items 27 to 32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyLine {
    /// Its head, `h<id>` or `w<id>`: the element id and the URL fragment of its focus.
    pub head: String,
    /// The Hub's title, or the Work's.
    pub title: String,
    /// Icon of the content of its first Instance that has one.
    pub icon: &'static str,
    /// The call number shown on the compact card: the first Item's, else the
    /// classification.
    pub call_number: Option<String>,
    /// The lines under the title: other title, forms and audience of the first Work.
    pub meta: CompactMeta,
    /// Instances in all its Works.
    pub instances: usize,
    /// Whether it opens focused: the first family a search found an Instance in.
    pub open: bool,
    /// The agents shown in the authorities column, each once.
    pub authorities: Vec<AuthorityLine>,
    /// The Hub, for a Hub family.
    pub hub: Option<HubLine>,
    /// Its Works.
    pub works: Vec<WorkLine>,
}

/// Instances the compact card shows (listing.md, item 27).
pub(crate) const COMPACT_INSTANCES: usize = 2;

/// Item pills per Instance on the compact card; the canvas shows all the pills read.
pub(crate) const COMPACT_PILLS: usize = 3;

/// What the compact card says of the Work under its title (listing.md, item 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactMeta {
    /// The first other title, such as the original title.
    pub other_title: Option<String>,
    /// Genres and forms, joined with " / ".
    pub genres: Option<String>,
    /// Intended audience.
    pub audience: Option<String>,
    /// Geographic coverage, joined with " / ".
    pub coverage: Option<String>,
    /// Summary, clamped on the card.
    pub summary: Option<String>,
}

impl CompactMeta {
    /// Whether the line of forms and audience has anything to show.
    #[must_use]
    pub const fn has_line(&self) -> bool {
        self.genres.is_some() || self.audience.is_some() || self.coverage.is_some()
    }
}

impl FamilyLine {
    /// The node the record toolbar names: `bf:Hub/{id}`, else `bf:Work/{id}` of the first
    /// Work (listing.md, item 45f).
    #[must_use]
    pub fn node(&self) -> Option<String> {
        match &self.hub {
            Some(hub) => Some(format!("bf:Hub/{}", hub.id)),
            None => self
                .works
                .first()
                .map(|work| format!("bf:Work/{}", work.id)),
        }
    }

    /// The first Work's id, whose history the record toolbar opens.
    #[must_use]
    pub fn first_work(&self) -> Option<i64> {
        self.works.first().map(|work| work.id)
    }

    /// The first Instance's id: "+ Instance" copies its Work, "+ Item" opens its items
    /// unless another Instance has the focus (item 45g).
    #[must_use]
    pub fn first_instance(&self) -> Option<i64> {
        self.works
            .iter()
            .flat_map(|work| work.instances.iter())
            .map(|instance| instance.id)
            .next()
    }

    /// The first [`COMPACT_INSTANCES`] Instances, across its Works, for the compact card.
    #[must_use]
    pub fn compact_instances(&self) -> Vec<&InstanceLine> {
        self.works
            .iter()
            .flat_map(|work| work.instances.iter())
            .take(COMPACT_INSTANCES)
            .collect()
    }

    /// How many Instances the compact card leaves out.
    #[must_use]
    pub fn more_instances(&self) -> usize {
        self.instances.saturating_sub(COMPACT_INSTANCES)
    }

    /// "2 more instances", the label of the compact card's `(+2)`.
    #[must_use]
    pub fn more_instances_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-compact-more-instances",
            &[(
                "count",
                u64::try_from(self.more_instances()).unwrap_or(u64::MAX),
            )],
        )
    }

    /// The languages of its first Work, for the badge ("Work · por").
    #[must_use]
    pub fn languages(&self) -> &[String] {
        self.works
            .first()
            .map_or(&[], |work| work.languages.as_slice())
    }

    /// The subjects of its Works shown in the authorities column, each once.
    #[must_use]
    pub fn subjects(&self) -> Vec<&AuthorityLine> {
        self.authorities
            .iter()
            .filter(|line| line.subject)
            .collect()
    }

    /// "2 works, 3 instances".
    #[must_use]
    pub fn shape_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-row-shape",
            &[
                ("works", u64::try_from(self.works.len()).unwrap_or(u64::MAX)),
                (
                    "instances",
                    u64::try_from(self.instances).unwrap_or(u64::MAX),
                ),
            ],
        )
    }
}

/// An agent or a subject in the authorities column, linked to the Works that name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityLine {
    /// Position in the row, to link the cords.
    pub key: usize,
    /// Heading.
    pub name: String,
    /// Where its focused block is read (docs/specs/catalog/authorities.md).
    pub fields: Option<String>,
    /// Message key of its pill: agent or subject.
    pub pill_key: &'static str,
    /// Whether it is a subject: the row's summary lists only the agents.
    pub subject: bool,
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
}

impl AuthorityLine {
    /// Where its unlink dialog is read: beside its block's path (authorities.md, item 17).
    #[must_use]
    pub fn unlink(&self) -> Option<String> {
        self.fields
            .as_deref()
            .and_then(|fields| fields.strip_suffix("/campos"))
            .map(|path| format!("{path}/desvincular"))
    }

    /// Where its Works dialog is read: beside its block's path (authorities.md, item 28).
    #[must_use]
    pub fn works(&self) -> Option<String> {
        self.fields
            .as_deref()
            .and_then(|fields| fields.strip_suffix("/campos"))
            .map(|path| format!("{path}/obras"))
    }

    /// Where its merge dialog is read: beside its block's path (authority-merge.md,
    /// item 13).
    #[must_use]
    pub fn merge(&self) -> Option<String> {
        self.fields
            .as_deref()
            .and_then(|fields| fields.strip_suffix("/campos"))
            .map(|path| format!("{path}/fundir"))
    }

    /// Its page in the OPAC (authorities.md, item 125).
    #[must_use]
    pub fn public_page(&self) -> Option<String> {
        let of = |before: &str| {
            let id = self.fields.as_deref()?.strip_prefix(before)?;
            id.strip_suffix("/campos").map(ToOwned::to_owned)
        };
        of("/equipe/acervo/autoridade/")
            .map(|id| format!("/author/{id}"))
            .or_else(|| of("/equipe/acervo/assunto/").map(|id| format!("/subject/{id}")))
    }

    /// Its block's name in the list of cords, such as `autoridade-4` (cord-list.md,
    /// item 1).
    #[must_use]
    pub fn block(&self) -> Option<String> {
        self.fields
            .as_deref()
            .and_then(|fields| fields.strip_prefix("/equipe/acervo/"))
            .and_then(|path| path.strip_suffix("/campos"))
            .map(|path| path.replace('/', "-"))
    }
}

/// A cord from a block of the row to a Work: the node it starts at and the message key
/// of its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cord {
    /// The `data-node` of the block it starts at.
    pub node: String,
    /// Message key of its label.
    pub label_key: &'static str,
    /// The role the record gives it, which the staff canvas shows in place of the label
    /// (cord-list.md, item 15): relator terms, or the kind of subject.
    pub role: Option<String>,
    /// Whether it is a contribution whose role was not given.
    pub lacks_role: bool,
}

impl Cord {
    /// Its label on the staff canvas. The labels of a block are separated by `|`, which no
    /// role may carry.
    #[must_use]
    pub fn staff_label(&self, t: &I18n) -> String {
        if self.lacks_role {
            return t.get("cords-no-role-short");
        }
        match &self.role {
            Some(role) => role.replace('|', "/"),
            None => t.get(self.label_key),
        }
    }
}

impl WorkLine {
    /// The blocks whose cord to this Work has no role given, for `data-cord-missing`.
    #[must_use]
    pub fn without_role(&self) -> String {
        without_role(&self.cords)
    }
}

fn without_role(cords: &[Cord]) -> String {
    let nodes: Vec<&str> = cords
        .iter()
        .filter(|cord| cord.lacks_role)
        .map(|cord| cord.node.as_str())
        .collect();
    nodes.join(" ")
}

/// The Hub block of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubLine {
    /// Hub id, to link the cords.
    pub id: i64,
    /// Title.
    pub title: String,
    /// Whether its Works look like volumes of a series (docs/specs/catalog/series.md,
    /// item 4).
    pub series_warning: bool,
}

/// One Work in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkLine {
    /// Work id, to link the cords.
    pub id: i64,
    /// Preferred title.
    pub title: String,
    /// Main contributor.
    pub contributor: Option<String>,
    /// The cords to it: from the Hub, the main contributor and the subjects shown.
    pub cords: Vec<Cord>,
    /// Classification number.
    pub classification: Option<String>,
    /// Language codes.
    pub languages: Vec<String>,
    /// The subjects shown.
    pub subjects: Vec<String>,
    /// Subjects not shown.
    pub more_subjects: usize,
    /// Its Instances.
    pub instances: Vec<InstanceLine>,
    /// What the library expects of it and it misses
    /// (docs/specs/catalog/quality-rules.md, item 16).
    pub missing: Option<MissingMark>,
}

/// One Instance in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceLine {
    /// Instance id, for the link to the record.
    pub id: i64,
    /// Cords to who contributed to this edition alone (authorities.md, item 93); the one to
    /// its Work is the template's.
    pub cords: Vec<Cord>,
    /// Title.
    pub title: String,
    /// Edition statement.
    pub edition: Option<String>,
    /// Place, publisher and date, as ISBD writes them.
    pub imprint: Option<String>,
    /// Physical description: extent, details, dimensions.
    pub extent: Option<String>,
    /// Responsibility statement.
    pub responsibility: Option<String>,
    /// Series statement.
    pub series: Option<String>,
    /// First ISBN.
    pub isbn: Option<String>,
    /// Its content and carrier, each with its icon.
    pub material: Vec<Badge>,
    /// Icon of its carrier, else of its content, in `/static/elzevir-icons.svg`, shown on
    /// each item.
    pub icon: &'static str,
    /// Whether the search found it.
    pub found: bool,
    /// The address of its main cover's thumbnail, when it has one
    /// (docs/specs/catalog/covers.md, item 11).
    pub cover_image: Option<String>,
    /// The sketch of its main cover, when the server kept one (covers.md, item 29).
    pub cover_sketch: Option<String>,
    /// Items in all.
    pub items: usize,
    /// Items of other branches, where only those of one are shown (listing.md, item 23b).
    pub elsewhere: usize,
    /// Whether its Work is a serial (`bf:Serial`), so it may be subscribed to
    /// (docs/specs/serials/subscriptions.md, item 22.4).
    pub serial: bool,
    /// How many Items show each signal, in the order the listing counts them.
    pub signals: Vec<SignalCountLine>,
    /// The pills shown.
    pub pills: Vec<PillLine>,
    /// Items not shown.
    pub more_items: usize,
    /// Its digital deposit in the canvas (docs/specs/repository/deposit.md, stage 5,
    /// item 16).
    pub digital: DigitalFiles,
    /// Its "In:" lines (docs/specs/catalog/parts-and-host.md, item 19).
    pub hosts: Vec<HostLine>,
    /// How many records are its parts (parts-and-host.md, item 20).
    pub parts: usize,
    /// How many subscriptions receive it (docs/specs/serials/history-and-alerts.md,
    /// item 9).
    pub subscriptions: usize,
    /// How many order lines buy it, shown to staff who work with baskets
    /// (docs/specs/acquisitions/orders.md, item 24).
    pub orders: usize,
    /// What the library expects of it and it misses
    /// (docs/specs/catalog/quality-rules.md, item 16).
    pub missing: Option<MissingMark>,
    /// What its copies miss, or that it has none.
    pub items_missing: Option<MissingMark>,
    /// "3 missing", its Work's included, for the compact card.
    pub missing_in_all: Option<String>,
    /// How many of its Items are on loan (docs/specs/catalog/listing.md, item 45m).
    pub loans: usize,
    /// How many holds it has, those waiting at the desk included.
    pub holds: usize,
    /// The queue of the title, for an account that may open it.
    pub queue_href: Option<String>,
}

/// One "In:" line of an Instance block (docs/specs/catalog/parts-and-host.md, item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostLine {
    /// The entry's relationship text, shown in place of "In".
    pub relationship: Option<String>,
    /// The host's title, else its control numbers.
    pub title: String,
    /// The host's family on the catalog screen, when the host is a record of the catalog.
    pub href: Option<String>,
    /// The author and publication of a described host.
    pub detail: Option<String>,
    /// The place in the host.
    pub place: Option<String>,
}

/// What the canvas draws of an Instance's digital deposit (docs/specs/repository/deposit.md,
/// stage 5, item 16).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DigitalFiles {
    /// Nothing: the repository is off, or the operator may not catalogue.
    #[default]
    Hidden,
    /// No deposit yet: the Instance block offers "+ Digital files".
    Offer,
    /// A deposit: its card in the Items column, with the message key of its state.
    Deposit {
        /// The message key of the deposit's state.
        state_key: &'static str,
    },
}

impl InstanceLine {
    /// The same as [`WorkLine::without_role`], of this edition.
    #[must_use]
    pub fn without_role(&self) -> String {
        without_role(&self.cords)
    }

    /// "Parts (3)", the label of its parts button (parts-and-host.md, item 20).
    #[must_use]
    pub fn parts_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-host-parts",
            &[("count", u64::try_from(self.parts).unwrap_or(u64::MAX))],
        )
    }

    /// "Subscriptions (2)", the label of its subscriptions button (history-and-alerts.md,
    /// item 9).
    #[must_use]
    pub fn subscriptions_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-instance-subscriptions",
            &[(
                "count",
                u64::try_from(self.subscriptions).unwrap_or(u64::MAX),
            )],
        )
    }

    /// "Order lines (2)", the button that opens the record's lines
    /// (docs/specs/acquisitions/orders.md, item 24).
    #[must_use]
    pub fn orders_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-instance-orders",
            &[("count", u64::try_from(self.orders).unwrap_or(u64::MAX))],
        )
    }

    /// "2 on loan": a count, never who (docs/specs/catalog/listing.md, item 45m).
    #[must_use]
    pub fn loans_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-instance-loans",
            &[("count", u64::try_from(self.loans).unwrap_or(u64::MAX))],
        )
    }

    /// "3 holds": a count, never who.
    #[must_use]
    pub fn holds_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-instance-holds",
            &[("count", u64::try_from(self.holds).unwrap_or(u64::MAX))],
        )
    }

    /// The message key of its deposit's state, when the canvas draws its "Digital files"
    /// card (docs/specs/repository/deposit.md, stage 5, item 16).
    #[must_use]
    pub fn digital_state(&self) -> Option<&'static str> {
        match self.digital {
            DigitalFiles::Deposit { state_key } => Some(state_key),
            DigitalFiles::Hidden | DigitalFiles::Offer => None,
        }
    }

    /// Whether its block offers "+ Digital files", having no deposit yet.
    #[must_use]
    pub fn offers_digital(&self) -> bool {
        self.digital == DigitalFiles::Offer
    }

    /// What lies under its cover: the sketch of the cover, else the drawing made from its
    /// title (docs/specs/catalog/covers.md, item 29).
    #[must_use]
    pub fn drawn(&self) -> String {
        crate::backdrop(self.cover_sketch.as_deref(), &self.title)
    }

    /// Whether [`Self::drawn`] is the cover's own sketch.
    #[must_use]
    pub fn sketched(&self) -> bool {
        self.cover_sketch
            .as_deref()
            .and_then(crate::sketched_cover)
            .is_some()
    }

    /// The first [`COMPACT_PILLS`] pills, for the compact card.
    #[must_use]
    pub fn compact_pills(&self) -> &[PillLine] {
        self.pills.get(..COMPACT_PILLS).unwrap_or(&self.pills)
    }

    /// Items the compact card leaves out: the pills past [`COMPACT_PILLS`] and the rest.
    #[must_use]
    pub fn compact_more(&self) -> usize {
        self.more_items + self.pills.len().saturating_sub(COMPACT_PILLS)
    }

    /// "3 more items", the label of the compact card's `(+3)`.
    #[must_use]
    pub fn more_items_label(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-compact-more-items",
            &[(
                "count",
                u64::try_from(self.compact_more()).unwrap_or(u64::MAX),
            )],
        )
    }

    /// "4 items", the total the signal counts add up to.
    #[must_use]
    pub fn items_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-items-total",
            &[("count", u64::try_from(self.items).unwrap_or(u64::MAX))],
        )
    }

    /// "+3 in other branches", for the Items of another branch.
    #[must_use]
    pub fn elsewhere_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-items-elsewhere",
            &[("count", u64::try_from(self.elsewhere).unwrap_or(u64::MAX))],
        )
    }

    /// "+N items", for the Items not shown.
    #[must_use]
    pub fn more_items_text(&self, t: &I18n) -> String {
        t.get_numbers(
            "staff-catalog-more-items",
            &[("count", u64::try_from(self.more_items).unwrap_or(u64::MAX))],
        )
    }
}

/// How many Items of an Instance show one signal: "2 available", with its icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalCountLine {
    /// The class that colours it, as the pills of that signal.
    pub signal_class: &'static str,
    /// The icon of the signal.
    pub signal_icon: &'static str,
    /// The count in words.
    pub text: String,
}

/// One Item pill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillLine {
    /// `branch | location | call number | inventory number`, the parts it has.
    pub text: String,
    /// Barcode, shown apart at the end of the compact pill.
    pub barcode: Option<String>,
    /// CSS class of its signal.
    pub signal_class: &'static str,
    /// Message key of its signal.
    pub signal_key: &'static str,
    /// Symbol of its signal's icon in `/static/elzevir-icons.svg` (bibframe-completo.md,
    /// item 15): an indicator, or the padlock of local use.
    pub signal_icon: &'static str,
    /// The Item, for lending it from the pill.
    pub item: i64,
    /// Whether it can be lent from the pill: available and with a barcode.
    pub lendable: bool,
    /// The due date as shown, while it is on loan.
    pub due: Option<String>,
    /// Why the last checkout from the pill was refused; the box stays open.
    pub refused: Vec<String>,
}

/// The inside of one Item's pill, alone, after a checkout from it (interface §18.2).
#[derive(Template)]
#[template(path = "staff_item_pill.html")]
pub struct StaffItemPill<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Whether the person may lend (the circulation permission).
    pub can_circulate: bool,
    /// Where to ask to lend to the patron being served, during a service (interface §24.4,
    /// item 5).
    pub lend_served: Option<&'static str>,
    /// Whether the person may move the Item (the cataloguing permission).
    pub can_catalogue: bool,
    /// The Instance of the Item.
    pub instance: PillInstance,
    /// The Item.
    pub pill: PillLine,
}

/// Asks whether to lend the Item to the patron being served (interface §24.4, item 5). It
/// is the patron side's answer, given at that moment: the catalog's own pages never hold it.
#[derive(Template)]
#[template(path = "staff_lend_served.html")]
pub struct StaffLendServed<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The Instance of the Item.
    pub instance: i64,
    /// The Item.
    pub item: i64,
    /// The patron's name and card number; `None` when no service is in progress any more.
    pub patron: Option<(String, String)>,
}

/// What the pill reads of its Instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillInstance {
    /// Instance id.
    pub id: i64,
    /// Symbol of the Instance's carrier icon.
    pub icon: &'static str,
}

/// What the server found for a scanned code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanLine {
    /// `known` (open the Instance's grid) or `new-isbn` (open a new family).
    pub kind: &'static str,
    /// The Instance whose grid opens.
    pub instance: Option<i64>,
    /// The Item whose row gets the cursor, for a barcode.
    pub item: Option<i64>,
    /// The ISBN a new family starts with.
    pub isbn: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pill(item: i64) -> PillLine {
        PillLine {
            text: format!("Main | {item}"),
            barcode: None,
            signal_class: "signal-available",
            signal_key: "shelf-signal-available",
            signal_icon: "status-available",
            item,
            lendable: false,
            due: None,
            refused: Vec::new(),
        }
    }

    #[test]
    fn the_compact_card_shows_three_pills_and_counts_the_rest_the_canvas_shows() {
        let line = InstanceLine {
            id: 1,
            cords: Vec::new(),
            title: "T".to_owned(),
            edition: None,
            imprint: None,
            extent: None,
            responsibility: None,
            series: None,
            isbn: None,
            material: Vec::new(),
            icon: "content-text",
            found: false,
            cover_image: None,
            cover_sketch: None,
            items: 7,
            elsewhere: 0,
            serial: false,
            signals: Vec::new(),
            pills: (1..=5).map(pill).collect(),
            more_items: 2,
            digital: DigitalFiles::Hidden,
            hosts: Vec::new(),
            parts: 0,
            subscriptions: 0,
            orders: 0,
            missing: None,
            items_missing: None,
            missing_in_all: None,
            loans: 0,
            holds: 0,
            queue_href: None,
        };
        let shown: Vec<i64> = line.compact_pills().iter().map(|pill| pill.item).collect();
        assert_eq!(shown, [1, 2, 3]);
        assert_eq!(line.compact_more(), 4);
        let few = InstanceLine {
            pills: vec![pill(1)],
            more_items: 0,
            ..line
        };
        assert_eq!(few.compact_pills().len(), 1);
        assert_eq!(few.compact_more(), 0);
    }
}
