// SPDX-License-Identifier: GPL-3.0-or-later
//! Catalog search: what goes into the index, and the indexer that follows the effect
//! outbox (docs/specs/catalog/search.md).
//!
//! The index is built from the model, never from MARC (vision A.1): the indexer reads an
//! Instance through [`CatalogReader`] and turns it into a [`SearchDocument`].

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::catalog::{AgentKind, HubId, IdentifierKind, InstanceId, WorkId};
pub use elzevir_domain::search_order::Sort;

use crate::catalog::{CatalogReadError, CatalogReader, InstanceView, ItemView};
use crate::field_search::FieldQuery;
use crate::material::Material;
use crate::opac_rules::OpacSight;
use crate::parallelism::Parallelism;
use crate::repository::{DepositState, DiscoveryReader, PublishedDeposit};

/// Effect kind asking the index to rebuild one Instance's document after commit.
pub const REINDEX_INSTANCE: &str = "catalog.reindex_instance";

/// One effect from the outbox, as the indexer understands it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Rebuild (or remove, if it no longer exists) this Instance's document.
    ReindexInstance(InstanceId),
    /// Rebuild (or remove) this purchase suggestion's document in the acquisitions index
    /// (docs/specs/acquisitions/suggestions.md, item 25); the catalog's indexer skips it.
    ReindexSuggestion(crate::purchase_suggestions::SuggestionId),
    /// Rebuild (or remove) this vendor's document in the acquisitions index
    /// (docs/specs/acquisitions/vendors.md, item 24); the catalog's indexer skips it.
    ReindexVendor(crate::vendors::VendorId),
    /// Rebuild (or remove) this order line's document in the acquisitions index
    /// (docs/specs/acquisitions/orders.md, item 23); the catalog's indexer skips it.
    ReindexOrderLine(crate::order_lines::LineId),
    /// Rebuild (or remove) this invoice's document in the acquisitions index
    /// (docs/specs/acquisitions/receiving.md, item 10); the catalog's indexer skips it.
    ReindexInvoice(crate::invoices::InvoiceId),
    /// Rebuild (or remove) this subscription's document in the subscriptions' index
    /// (docs/specs/serials/subscriptions.md, item 20.1); the catalog skips it.
    ReindexSubscription(crate::subscriptions::SubscriptionId),
    /// Rebuild (or remove) this agent's or subject's document in the authorities' index
    /// (docs/specs/catalog/editing.md, item 45a); the catalog skips it.
    ReindexAuthority(crate::authority_unlink::LinkedAuthority),
    /// Read this Work again in the index of the Works with no Instance
    /// (docs/specs/catalog/moving.md, item 28); the catalog skips it.
    ReindexLoneWork(WorkId),
    /// Rebuild the pages' index from the stored pages
    /// (docs/specs/interface/page-builder.md, item 34); the catalog skips it.
    ReindexPages,
    /// Rebuild the index of the titles of packages without a record
    /// (docs/specs/acquisitions/electronic-resources.md, item 72); the catalog skips it.
    ReindexLooseTitles,
    /// An effect for another worker (notices, caches); the indexer skips it.
    Other,
}

/// An effect with its place in the outbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoggedEffect {
    /// Its id in the outbox; ids grow with commit order.
    pub id: i64,
    /// What it asks for.
    pub effect: Effect,
}

/// Port: the committed effects, in order.
pub trait EffectLog: Send + Sync {
    /// Up to `limit` effects with an id greater than `cursor`, by id.
    ///
    /// # Errors
    ///
    /// When storage fails or an effect payload cannot be read.
    fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError>;
}

/// The outbox could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot read the effect outbox: {0}")]
pub struct EffectLogError(pub String);

/// Who finds a document (docs/specs/catalog/opac-visibility.md, items 7 and 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finders {
    /// The staff and the public.
    Everyone,
    /// The staff alone: the public does not see the Instance, or has its own document.
    Staff,
    /// The staff, and the patrons the rules do not hold for: a rule hides the Instance
    /// from the public, or the public has its own document (item 27).
    StaffAndExempt,
    /// The public alone: the staff has a fuller document of the same Instance, with the
    /// Items the public does not see.
    Public,
    /// The staff, and whoever is at a computer that shows the records hidden by their own
    /// flag (item 31): no rule hides an Item of this one.
    StaffAndInside,
    /// The staff, and an exempt patron at such a computer: the document names Items that
    /// rules hide.
    StaffAndInsideExempt,
    /// Whoever else is at such a computer: the same Instance, from its visible Items.
    Inside,
}

impl Finders {
    /// Who finds the one document of `instance`.
    const fn of_instance(instance: &InstanceView) -> Self {
        if instance.hidden_by_rule {
            Self::StaffAndExempt
        } else {
            Self::of(instance.opac_hidden)
        }
    }

    /// Who finds the one document of an Instance, `hidden` by its own flag or not.
    #[must_use]
    pub const fn of(hidden: bool) -> Self {
        if hidden {
            Self::StaffAndInside
        } else {
            Self::Everyone
        }
    }
}

/// Everything the index knows about one Instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDocument {
    /// Visible repository metadata, loaded once per outbox batch.
    pub repository: Option<PublishedDeposit>,
    /// The state of the Instance's deposit, hidden Instances included, for the staff's
    /// filter (docs/specs/repository/deposit.md, stage 5, item 20).
    pub deposit: Option<DepositState>,
    /// The Instance; one document per Instance.
    pub instance: InstanceId,
    /// Its Work.
    pub work: WorkId,
    /// The Work's Hub, if any.
    pub hub: Option<HubId>,
    /// The Instance's title.
    pub title: String,
    /// The Work's preferred title.
    pub work_title: String,
    /// Where the Work's title stands in a list, without its initial article
    /// ([title order](../../../docs/specs/catalog/title-order.md)).
    pub title_key: String,
    /// The other titles of the Work and of the Instance: variant, parallel, abbreviated.
    pub other_titles: Vec<String>,
    /// The first contributor (the main entry when the record has one).
    pub main_contributor: Option<String>,
    /// Every contributor heading, in order.
    pub contributors: Vec<String>,
    /// The series the Instance belongs to, by title without numbering, for the series
    /// facet (docs/specs/catalog/advanced-search.md, item 40).
    pub series_headings: Vec<String>,
    /// The series statement and the titles of the Work's series
    /// (docs/specs/catalog/advanced-search.md, item 21).
    pub series: Vec<String>,
    /// The titles of the Instance's hosts (docs/specs/catalog/parts-and-host.md, item 25).
    pub host_titles: Vec<String>,
    /// The Instances its linked hosts are, by either field (item 25).
    pub host_records: Vec<InstanceId>,
    /// The headings of the contributors and subjects that are persons or families.
    pub persons: Vec<String>,
    /// The headings of the contributors and subjects that are organizations.
    pub organizations: Vec<String>,
    /// The headings of the contributors and subjects that are meetings.
    pub meetings: Vec<String>,
    /// Every subject heading, in order.
    pub subjects: Vec<String>,
    /// The variant forms and search-only terms of the contributors' agents: searched as
    /// contributors, never shown or faceted (docs/specs/catalog/authority-merge.md, item 9;
    /// authorities.md, item 57).
    pub contributor_variants: Vec<String>,
    /// The variant forms and search-only terms of the subjects: searched as subjects, never
    /// faceted (the same items).
    pub subject_variants: Vec<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Place of publication, as written.
    pub place: Option<String>,
    /// The Work's summary.
    pub summary: Option<String>,
    /// The notes: general, contents and local, then the typed notes, in order.
    pub notes: Vec<String>,
    /// What the OPAC shows under "More details", as words: it weighs less than the rest
    /// (docs/specs/catalog/search.md, item 2a).
    pub details: Vec<String>,
    /// Date of publication, as written.
    pub date: Option<String>,
    /// The content and carrier its description gives.
    pub material: Material,
    /// Classification number of the Work, such as `869.3`.
    pub classification: Option<String>,
    /// Identifiers, normalized for exact match (ISBN and ISSN without hyphens).
    pub identifiers: Vec<String>,
    /// Its cancelled and wrong numbers, normalized likewise
    /// (docs/specs/catalog/cancelled-numbers.md, item 5).
    pub cancelled_numbers: Vec<String>,
    /// Call numbers of the Items, distinct, in Item order.
    pub call_numbers: Vec<String>,
    /// The shelf key of the first Item's call number, for the call number order
    /// (docs/specs/catalog/advanced-search.md, item 49).
    pub shelf_key: Option<String>,
    /// Shelving locations of the Items, distinct, in Item order.
    pub locations: Vec<String>,
    /// Barcodes of the Items.
    pub barcodes: Vec<String>,
    /// Inventory numbers (tombos) of the Items.
    pub inventory_numbers: Vec<String>,
    /// Language codes of the Work.
    pub languages: Vec<String>,
    /// The home branches of the Items, by number, distinct.
    pub branches: Vec<String>,
    /// The branches the Items are at now, by number, distinct.
    pub branches_now: Vec<String>,
    /// The labels of the Work's genres and forms.
    pub genres: Vec<String>,
    /// The Work's target audiences: as written (`521`), then each coded one as
    /// [`CODED_AUDIENCE`] and its code (docs/specs/catalog/advanced-search.md, item 25).
    pub audiences: Vec<String>,
    /// The codes of the Work's supplementary contents (`msupplcont`, item 27).
    pub supplements: Vec<String>,
    /// The codes of the languages of the Work's original (item 29).
    pub original_languages: Vec<String>,
    /// The collections of the Items, by number, distinct (item 30).
    pub collections: Vec<String>,
    /// At least one Item can be lent now, or the Instance can be opened online now
    /// (item 32; docs/specs/opac/search-and-record.md, item 24).
    pub available: bool,
    /// Every status an Item has now, distinct, in [`ITEM_STATUSES`] order (item 45).
    pub item_statuses: Vec<&'static str>,
    /// How the library came to have the Items, distinct (item 45a); an Item whose source is
    /// not known has none.
    pub item_sources: Vec<&'static str>,
    /// The Items' acquisition days that read as dates, as `yyyymmdd` numbers, distinct
    /// and in order (items 47 and 48).
    pub acquired: Vec<u32>,
    /// The year of publication, read from the date.
    pub year: Option<String>,
    /// Who finds it.
    pub finders: Finders,
    /// Where the cover it shows comes from, if it has one from a source
    /// (docs/specs/opac/cover-carousel.md, item 1).
    pub cover: Option<crate::carousel::CoverOrigin>,
    /// At least one Item is neither lost nor withdrawn (item 1).
    pub usable: bool,
}

/// The one value of [`Facet::Availability`]: an Instance with an Item that can be lent now,
/// or with online access (docs/specs/catalog/advanced-search.md, item 32).
pub const AVAILABLE: &str = "available";

/// The values of [`Facet::ItemStatus`], in the order the panel lists them
/// (docs/specs/catalog/advanced-search.md, item 45).
pub const ITEM_STATUSES: [&str; 8] = [
    "on_loan",
    "in_transit",
    "on_hold_shelf",
    "lost",
    "withdrawn",
    "damaged",
    "restricted",
    "not_for_loan",
];

/// An Item's acquisition date as a `yyyymmdd` number, when it reads as a calendar date
/// written `YYYY-MM-DD`; free text from an older system reads as none
/// (docs/specs/catalog/advanced-search.md, item 47).
#[must_use]
pub fn acquisition_day(text: &str) -> Option<u32> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let shaped = bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, byte)| {
            if at == 4 || at == 7 {
                *byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    if !shaped {
        return None;
    }
    let year = text.get(0..4)?.parse::<i16>().ok()?;
    let month = text.get(5..7)?.parse::<i8>().ok()?;
    let day = text.get(8..10)?.parse::<i8>().ok()?;
    let date = jiff::civil::Date::new(year, month, day).ok()?;
    let year = u32::try_from(date.year()).ok()?;
    let month = u32::try_from(date.month()).ok()?;
    let day = u32::try_from(date.day()).ok()?;
    Some(year * 10_000 + month * 100 + day)
}

/// What starts an audience facet value that is a `maudience` code rather than a written
/// audience (docs/specs/catalog/advanced-search.md, item 25).
pub const CODED_AUDIENCE: &str = "maudience:";

/// Who searches: the public catalogue leaves out hidden Instances, the staff finds them
/// all (docs/specs/catalog/opac-visibility.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchScope {
    /// The OPAC.
    Public,
    /// The OPAC for a patron the rules do not hold for (item 26): the records and Items
    /// that rules hide are found, a record hidden by its own flag is not.
    Exempt,
    /// The OPAC at a computer that shows the records hidden by their own flag (item 31).
    Inside,
    /// The OPAC for an exempt patron at such a computer.
    InsideExempt,
    /// The staff screens.
    Staff,
}

/// Port: what the database says the public may not see, for the changes the index may
/// not hold yet (docs/specs/catalog/opac-visibility.md, item 7). The store implements it.
///
/// The index carries the hidden flag of each document for a cheap filter, but it is
/// written after the change commits. The database is the source of truth: every public
/// query also leaves out what this port names.
pub trait OpacVisibility: Send + Sync {
    /// The Instances hidden from the OPAC among those with an outbox effect after
    /// `cursor`, whose index document may still say they are public, and those that had an
    /// Item hidden, whose document may still name it. With a long backlog (a new or
    /// rebuilt index), every Instance hidden from the OPAC or with a hidden Item, which is
    /// cheaper to read than the backlog. For [`OpacSight::Exempt`], only those hidden by
    /// their own flag; for [`OpacSight::Inside`], all but those; for
    /// [`OpacSight::InsideExempt`], none.
    ///
    /// # Errors
    ///
    /// When the database cannot be read.
    fn hidden_after(&self, cursor: i64, sight: OpacSight) -> Result<Vec<InstanceId>, SearchError>;
}

/// Builds the documents of one Instance (docs/specs/catalog/opac-visibility.md, item 12):
/// one for everyone, or, when the public sees the Instance without some of its Items, the
/// staff's, with every Item, and the public's, from the visible Items alone. A record hidden
/// by its own flag has the same two for the computers of item 31. Pure.
#[must_use]
pub fn documents_of(instance: &InstanceView, items: &[ItemView]) -> Vec<SearchDocument> {
    let mut whole = document_of(instance, items);
    let flagged = instance.opac_hidden;
    if instance.hidden_by_rule || !items.iter().any(|item| item.opac_hidden) {
        return vec![whole];
    }
    let (full, reduced) = if flagged {
        (Finders::StaffAndInsideExempt, Finders::Inside)
    } else {
        (Finders::StaffAndExempt, Finders::Public)
    };
    whole.finders = full;
    let visible: Vec<ItemView> = items
        .iter()
        .filter(|item| !item.opac_hidden)
        .cloned()
        .collect();
    let mut public = document_of(instance, &visible);
    public.finders = reduced;
    vec![whole, public]
}

/// The headings of `linked`, without who they name.
fn headings<Kind>(linked: &[(Kind, String)]) -> Vec<String> {
    linked.iter().map(|(_, heading)| heading.clone()).collect()
}

/// Where the Items are today, which the search by location follows (temporary-places.md,
/// item 14).
fn locations(items: &[ItemView]) -> Vec<String> {
    numbers((items.iter().filter_map(ItemView::searched_location)).map(|location| location.0))
}

/// Builds the document of one Instance with these Items. Pure.
#[must_use]
pub fn document_of(instance: &InstanceView, items: &[ItemView]) -> SearchDocument {
    SearchDocument {
        repository: None,
        deposit: None,
        instance: instance.id,
        work: instance.work,
        hub: instance.hub,
        title: instance.title.clone(),
        work_title: instance.work_title.clone(),
        title_key: instance.title_key.clone(),
        // The series is searched as a title, as in Koha's title index, so a search for
        // the series' name finds its volumes; so are the earlier and later titles of a
        // serial that changed its name.
        other_titles: instance
            .other_titles
            .iter()
            .chain(&instance.series)
            .chain(&instance.series_titles)
            .chain(&instance.chain_titles)
            .cloned()
            .collect(),
        series: instance
            .series
            .iter()
            .chain(&instance.series_titles)
            .cloned()
            .collect(),
        series_headings: series_headings(instance),
        host_titles: instance.hosts.titles.clone(),
        host_records: instance.hosts.records.clone(),
        persons: names(instance, &[AgentKind::Person, AgentKind::Family]),
        organizations: names(instance, &[AgentKind::Organization]),
        meetings: names(instance, &[AgentKind::Meeting]),
        main_contributor: instance.contributors.first().map(|main| main.name.clone()),
        contributors: (instance.contributors.iter())
            .map(|contributor| contributor.name.clone())
            .collect(),
        contributor_variants: instance.contributor_variants.clone(),
        subjects: headings(&instance.subjects),
        subject_variants: instance.subject_variants.clone(),
        publisher: instance.publisher.clone(),
        place: instance.place.clone(),
        summary: instance.summary.clone(),
        notes: instance
            .notes
            .iter()
            .map(|(_, text)| text.clone())
            .chain(instance.typed_notes.iter().map(|note| note.text.clone()))
            .chain(instance.content_warnings.iter().cloned())
            .chain(instance.other_summaries.iter().cloned())
            .collect(),
        details: (instance.edition.iter().chain(&instance.physical))
            .filter_map(|text| crate::description::descriptive_words(text))
            .chain(crate::description::detail_texts(&instance.details))
            .collect(),
        date: instance.date.clone(),
        material: instance.material,
        classification: instance.classification.clone(),
        identifiers: instance
            .identifiers
            .iter()
            .map(|(kind, value)| normalized_identifier(*kind, value))
            .collect(),
        cancelled_numbers: instance
            .cancelled_numbers
            .iter()
            .map(|(kind, value)| normalized_identifier(*kind, value))
            .collect(),
        call_numbers: distinct(items.iter().filter_map(|item| item.call_number.as_deref())),
        shelf_key: shelf_key(items),
        // The shelving place's number: a facet named by its registered name (item 30).
        locations: locations(items),
        barcodes: items
            .iter()
            .filter_map(|item| item.barcode.clone())
            .collect(),
        inventory_numbers: distinct(
            items
                .iter()
                .filter_map(|item| item.inventory_number.as_deref()),
        ),
        languages: instance.languages.clone(),
        branches: numbers(items.iter().map(|item| item.home_branch.0)),
        branches_now: numbers(items.iter().map(|item| item.holding_branch.0)),
        genres: instance.genres.clone(),
        audiences: audiences(instance),
        supplements: instance.supplements.clone(),
        original_languages: instance.original_languages.clone(),
        available: items.iter().any(|item| item.state().is_available())
            || crate::description::has_online_access(&instance.electronic_locations),
        item_statuses: item_statuses(items),
        item_sources: item_sources(items),
        acquired: acquired_days(items),
        collections: numbers(
            items
                .iter()
                .filter_map(|item| item.collection.map(|id| id.0)),
        ),
        year: instance.date.as_deref().and_then(year_of),
        finders: Finders::of_instance(instance),
        cover: instance.cover,
        // A copy on loan, on hold or in transit still counts: a reader can place a hold.
        usable: items
            .iter()
            .any(|item| item.status.lost == 0 && item.status.withdrawn == 0),
    }
}

/// The Work's target audiences: as written, then each coded one after [`CODED_AUDIENCE`]
/// (docs/specs/catalog/advanced-search.md, item 25).
fn audiences(instance: &InstanceView) -> Vec<String> {
    instance
        .audience
        .iter()
        .cloned()
        .chain(
            instance
                .audience_codes
                .iter()
                .map(|code| format!("{CODED_AUDIENCE}{code}")),
        )
        .collect()
}

/// The shelf key of the first Item with a call number (item 49).
fn shelf_key(items: &[ItemView]) -> Option<String> {
    items
        .iter()
        .find_map(|item| item.call_number.as_deref())
        .filter(|call_number| !call_number.trim().is_empty())
        .map(elzevir_domain::inventory::shelf_key)
}

/// The Items' acquisition days that read as dates, each once, in order.
fn acquired_days(items: &[ItemView]) -> Vec<u32> {
    items
        .iter()
        .filter_map(|item| item.acquired_on.as_deref().and_then(acquisition_day))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The statuses the Items have, each once, in [`ITEM_STATUSES`] order.
fn item_statuses(items: &[ItemView]) -> Vec<&'static str> {
    let had: BTreeSet<&'static str> = items.iter().flat_map(ItemView::statuses).collect();
    ITEM_STATUSES
        .into_iter()
        .filter(|status| had.contains(status))
        .collect()
}

/// How the library came to have the Items, each source once, in [`ItemSource::ALL`] order.
fn item_sources(items: &[ItemView]) -> Vec<&'static str> {
    ItemSource::ALL
        .into_iter()
        .filter(|source| items.iter().any(|item| item.source == Some(*source)))
        .map(ItemSource::as_str)
        .collect()
}

/// Row numbers as facet values, distinct, in number order.
fn numbers(rows: impl Iterator<Item = i64>) -> Vec<String> {
    rows.collect::<BTreeSet<_>>()
        .into_iter()
        .map(|number| number.to_string())
        .collect()
}

/// The series of an Instance as its facet names them: the titles of the Work's series,
/// or else the series statement without the numbering after ` ; `, as Koha's series
/// facet reads `440 $a` and `490 $a` (docs/specs/catalog/advanced-search.md, item 40).
fn series_headings(instance: &InstanceView) -> Vec<String> {
    if !instance.series_titles.is_empty() {
        return instance.series_titles.clone();
    }
    instance
        .series
        .iter()
        .filter_map(|statement| {
            let title = statement.split(" ; ").next().unwrap_or(statement).trim();
            (!title.is_empty()).then(|| title.to_owned())
        })
        .collect()
}

/// The headings of the contributors, then of the subjects, whose agent is one of `kinds`,
/// as Koha's name indexes hold `1XX`, `6XX` and `7XX` alike
/// (docs/specs/catalog/advanced-search.md, item 21).
fn names(instance: &InstanceView, kinds: &[AgentKind]) -> Vec<String> {
    let contributors = instance
        .contributors
        .iter()
        .filter(|contributor| kinds.contains(&contributor.kind));
    let subjects = instance
        .subjects
        .iter()
        .filter(|(kind, _)| kind.agent().is_some_and(|agent| kinds.contains(&agent)));
    contributors
        .map(|contributor| contributor.name.clone())
        .chain(subjects.map(|(_, heading)| heading.clone()))
        .collect()
}

/// The first run of four digits in `date` that is a year from 1000 to 2999, so
/// `c1998`, `[2001?]` and `1987-1990` give `1998`, `2001` and `1987`.
#[must_use]
pub fn year_of(date: &str) -> Option<String> {
    let bytes = date.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let run = bytes
            .get(start..)
            .unwrap_or_default()
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if run == 4 && matches!(bytes.get(start), Some(b'1' | b'2')) {
            return date.get(start..start + 4).map(str::to_owned);
        }
        start += run.max(1);
    }
    None
}

/// ISBN and ISSN lose hyphens, spaces and any other sign and get an upper-case `X`, so
/// `85-7232-040-x`, `857232040X :` and `857232040X` meet; other identifiers are kept as they are.
#[must_use]
pub fn normalized_identifier(kind: IdentifierKind, value: &str) -> String {
    match kind {
        IdentifierKind::Isbn | IdentifierKind::Issn => value
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect(),
        _ => value.to_owned(),
    }
}

/// The number in `typed` after the word "ISBN" or "ISSN", written as on a back cover (`ISBN
/// 978-85-...`, `ISBN-13: 978...`); `None` when there is no such word or what follows is no
/// number (docs/specs/catalog/search.md, item 5b).
#[must_use]
pub fn number_without_label(typed: &str) -> Option<&str> {
    let typed = typed.trim();
    let (label, rest) = typed.split_at_checked(4)?;
    if !label.eq_ignore_ascii_case("isbn") && !label.eq_ignore_ascii_case("issn") {
        return None;
    }
    let signs = [' ', ':', '.', '-', '\u{2013}', '\u{a0}'];
    // "-13" and "-10" say which form of the ISBN follows.
    let rest = ["-13", "-10", "13", "10"]
        .iter()
        .find_map(|form| {
            rest.strip_prefix(form)
                .filter(|rest| rest.starts_with([' ', ':']))
        })
        .unwrap_or(rest)
        .trim_start_matches(signs);
    let digits = rest.bytes().filter(u8::is_ascii_digit).count();
    let number = rest
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | 'x' | 'X'));
    (number && digits >= 7).then_some(rest)
}

/// The other form of the ISBN that `typed` is, ten digits for thirteen and thirteen for ten;
/// `None` when it is no valid ISBN or has no other form.
#[must_use]
pub fn other_isbn(typed: &str) -> Option<String> {
    let bare = normalized_identifier(IdentifierKind::Isbn, typed);
    let full = crate::listing::scanned_isbn(&bare)?;
    if bare == full {
        elzevir_domain::catalog::isbn10(&full)
    } else {
        Some(full)
    }
}

fn distinct<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    values
        .filter(|value| seen.insert(*value))
        .map(str::to_owned)
        .collect()
}

/// One change to the index, committed together with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexBatch {
    /// Documents to add; they replace every document of their Instances, which may have
    /// two ([`documents_of`]).
    pub upserts: Vec<SearchDocument>,
    /// Instances whose documents go away.
    pub removals: Vec<InstanceId>,
    /// The last outbox id this batch covers; saved with the commit.
    pub cursor: i64,
    /// The Instances whose last change could not be read; saved with the commit.
    pub unread: Vec<InstanceId>,
}

/// A way to narrow the listing (docs/specs/catalog/facets.md, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Facet {
    /// The home branch of an Item.
    Branch,
    /// The branch an Item is at now (docs/specs/opac/branches.md, item 2).
    BranchNow,
    /// Where the search looks, a branch or a group of them (docs/specs/opac/branches.md,
    /// item 5): a filter alone, with no list of its values.
    Place,
    /// The content (`bf:content`).
    Content,
    /// The carrier (`bf:carrier`).
    Carrier,
    /// A genre or form of the Work.
    Genre,
    /// The Work's target audience.
    Audience,
    /// A supplementary content of the Work, by its `msupplcont` code.
    Supplement,
    /// A language of the Work.
    Language,
    /// A language of the Work's original (`041 $h`).
    OriginalLanguage,
    /// The shelving place of an Item, by its number.
    Location,
    /// The collection of an Item, by its number.
    Collection,
    /// Whether an Item can be lent now: its one value is [`AVAILABLE`].
    Availability,
    /// A subject of the Work.
    Subject,
    /// A contributor of the Instance or its Work, by heading (Koha's `au` facet).
    Author,
    /// A series the Instance belongs to, by title, without its numbering (Koha's `se`
    /// facet).
    Series,
    /// The year of publication.
    Year,
    /// The state of the Instance's digital deposit: `draft`, `published` or `withdrawn`,
    /// and `any` for every deposit. A filter only, never counted; the OPAC turns every
    /// value into `published` (docs/specs/repository/deposit.md, stage 5, items 5 and 15).
    Deposit,
    /// A digital collection of a published deposit, by its 32-digit ID (stage 5, item 6).
    DigitalCollection,
    /// The format of a current public file of a published deposit ([`file_format`]).
    FileFormat,
    /// A status an Item has now, one of [`ITEM_STATUSES`]: staff only, the OPAC never
    /// reads or counts it (docs/specs/catalog/advanced-search.md, item 45).
    ItemStatus,
    /// How the library came to have an Item, one of [`ItemSource::ALL`]: staff only
    /// (docs/specs/catalog/advanced-search.md, item 45a).
    ItemSource,
}

impl Facet {
    /// The facets counted only in a repository search, one with a [`Facet::Deposit`]
    /// filter (docs/specs/repository/deposit.md, stage 5, item 6).
    pub const REPOSITORY: [Self; 2] = [Self::DigitalCollection, Self::FileFormat];

    /// The facets counted only for the staff (docs/specs/catalog/advanced-search.md,
    /// item 45).
    pub const STAFF: [Self; 2] = [Self::ItemStatus, Self::ItemSource];

    /// Every facet a filter may name: the listing's, the staff's, then the repository's.
    pub const EVERY: [Self; 22] = [
        Self::Availability,
        Self::ItemStatus,
        Self::ItemSource,
        Self::Branch,
        Self::BranchNow,
        Self::Place,
        Self::Location,
        Self::Collection,
        Self::Content,
        Self::Carrier,
        Self::Genre,
        Self::Audience,
        Self::Supplement,
        Self::Language,
        Self::OriginalLanguage,
        Self::Subject,
        Self::Author,
        Self::Series,
        Self::Year,
        Self::Deposit,
        Self::DigitalCollection,
        Self::FileFormat,
    ];

    /// Every facet of the listing, in the order it shows them.
    pub const ALL: [Self; 16] = [
        Self::Availability,
        Self::Branch,
        Self::BranchNow,
        Self::Location,
        Self::Collection,
        Self::Content,
        Self::Carrier,
        Self::Genre,
        Self::Audience,
        Self::Supplement,
        Self::Language,
        Self::OriginalLanguage,
        Self::Subject,
        Self::Author,
        Self::Series,
        Self::Year,
    ];

    /// The stable name, used in URLs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::BranchNow => "branch_now",
            Self::Place => "place",
            Self::Content => "content",
            Self::Carrier => "carrier",
            Self::Genre => "genre",
            Self::Audience => "audience",
            Self::Supplement => "supplement",
            Self::Language => "language",
            Self::OriginalLanguage => "original_language",
            Self::Location => "location",
            Self::Collection => "collection",
            Self::Availability => "availability",
            Self::Subject => "subject",
            Self::Author => "author",
            Self::Series => "series",
            Self::Year => "year",
            Self::Deposit => "deposit",
            Self::DigitalCollection => "digital_collection",
            Self::FileFormat => "file_format",
            Self::ItemStatus => "item_status",
            Self::ItemSource => "item_source",
        }
    }

    /// Whether it asks about the deposits of the digital repository.
    #[must_use]
    pub fn is_of_repository(self) -> bool {
        self == Self::Deposit || Self::REPOSITORY.contains(&self)
    }

    /// The facet called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|facet| facet.name() == name)
    }
}

/// The value of [`Facet::Deposit`] that every deposit has, whatever its state.
pub const ANY_DEPOSIT: &str = "any";

/// The format group of a media type, as the repository filter offers them
/// (docs/specs/repository/deposit.md, stage 5, item 22): `pdf`, `image`, `audio`,
/// `video`, `spreadsheet`, `text` or `other`. Parameters and case are ignored.
#[must_use]
pub fn file_format(media_type: &str) -> &'static str {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let (kind, subtype) = essence.split_once('/').unwrap_or((essence.as_str(), ""));
    match (kind, subtype) {
        ("application", "pdf") => "pdf",
        ("image", _) => "image",
        ("audio", _) => "audio",
        ("video", _) => "video",
        ("text", "csv" | "tab-separated-values")
        | (
            "application",
            "vnd.ms-excel"
            | "vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "vnd.oasis.opendocument.spreadsheet",
        ) => "spreadsheet",
        ("text", _)
        | (
            "application",
            "msword"
            | "vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "vnd.oasis.opendocument.text"
            | "rtf"
            | "epub+zip",
        ) => "text",
        _ => "other",
    }
}

/// Values a facet returns at most (item 3).
pub const FACET_VALUES: usize = 20;

/// Filters a request keeps at most (item 4).
pub const MAX_FILTERS: usize = 16;

/// Longest filter value kept, in characters (item 4).
pub const MAX_FILTER_CHARS: usize = 200;

/// One filter: a facet and a value, compared whole.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Filter {
    /// The facet.
    pub facet: Facet,
    /// The value, as the index holds it.
    pub value: String,
}

impl Filter {
    /// The filters of `pairs` (facet name, value) that are known and fit: unknown facets,
    /// empty or too long values and those past [`MAX_FILTERS`] are left out, and repeats
    /// are kept once.
    pub fn parse<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Self> {
        let mut filters: Vec<Self> = Vec::new();
        for (name, value) in pairs {
            let value = value.trim();
            let Some(facet) = Facet::from_name(name) else {
                continue;
            };
            if value.is_empty() || value.chars().count() > MAX_FILTER_CHARS {
                continue;
            }
            let filter = Self {
                facet,
                value: value.to_owned(),
            };
            if !filters.contains(&filter) {
                filters.push(filter);
            }
            if filters.len() == MAX_FILTERS {
                break;
            }
        }
        filters
    }
}

/// The first and last year a range keeps (docs/specs/catalog/advanced-search.md, item 3).
pub const YEARS: std::ops::RangeInclusive<u16> = 1000..=2999;

/// Years of publication, both ends included; an end left out is open
/// (docs/specs/catalog/advanced-search.md, item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct YearRange {
    /// The first year kept, if any.
    pub from: Option<u16>,
    /// The last year kept, if any.
    pub to: Option<u16>,
}

impl YearRange {
    /// The range `from`..`to` as typed: each end a year in [`YEARS`] or ignored, the ends
    /// swapped when the start comes after the end; `None` when neither end is a year.
    #[must_use]
    pub fn parse(from: Option<&str>, to: Option<&str>) -> Option<Self> {
        let year = |text: Option<&str>| {
            let text = text?.trim();
            if text.len() != 4 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            text.parse::<u16>().ok().filter(|year| YEARS.contains(year))
        };
        match (year(from), year(to)) {
            (None, None) => None,
            (Some(from), Some(to)) if from > to => Some(Self {
                from: Some(to),
                to: Some(from),
            }),
            (from, to) => Some(Self { from, to }),
        }
    }

    /// Whether `year` is in the range.
    #[must_use]
    pub fn contains(self, year: u16) -> bool {
        self.from.is_none_or(|from| from <= year) && self.to.is_none_or(|to| year <= to)
    }
}

/// Acquisition days, both ends included, each a `yyyymmdd` number; an end left out is
/// open (docs/specs/catalog/advanced-search.md, item 47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DayRange {
    /// The first day kept, if any.
    pub from: Option<u32>,
    /// The last day kept, if any.
    pub to: Option<u32>,
}

impl DayRange {
    /// The range `from`..`to` as typed (`YYYY-MM-DD`): an end that is not a calendar date
    /// is ignored, the ends are swapped when the start comes after the end; `None` when
    /// neither end is a date.
    #[must_use]
    pub fn parse(from: Option<&str>, to: Option<&str>) -> Option<Self> {
        let day = |text: Option<&str>| text.and_then(acquisition_day);
        match (day(from), day(to)) {
            (None, None) => None,
            (Some(from), Some(to)) if from > to => Some(Self {
                from: Some(to),
                to: Some(from),
            }),
            (from, to) => Some(Self { from, to }),
        }
    }

    /// An end as typed: `20250324` gives `2025-03-24`.
    #[must_use]
    pub fn written(day: u32) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            day / 10_000,
            day / 100 % 100,
            day % 100
        )
    }
}

/// What to look for: words typed, advanced rows, filters and a range of years; with no
/// words or rows, everything that passes the filters and the range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchQuery<'a> {
    /// What a person typed.
    pub text: &'a str,
    /// The rows of an advanced search, joined; they and `text` must both hold
    /// (docs/specs/catalog/advanced-search.md, item 11).
    pub rows: Option<&'a FieldQuery>,
    /// Filters: values of one facet are alternatives, facets must all hold
    /// (docs/specs/catalog/advanced-search.md, item 1).
    pub filters: &'a [Filter],
    /// The years of publication kept, if limited.
    pub years: Option<YearRange>,
    /// The Items' acquisition days kept, if limited; staff only (item 47).
    pub acquired: Option<DayRange>,
    /// The order asked for; `None` is relevance with words or rows and title without.
    pub sort: Option<Sort>,
    /// The Instances kept, whatever else is asked, when the database says which: those that
    /// miss what the library expects (docs/specs/catalog/quality-rules.md, items 19 and 20).
    /// Staff only.
    pub within: Option<&'a [InstanceId]>,
}

impl<'a> SearchQuery<'a> {
    /// Words alone, without filters.
    #[must_use]
    pub const fn words(text: &'a str) -> Self {
        Self {
            text,
            rows: None,
            filters: &[],
            years: None,
            acquired: None,
            sort: None,
            within: None,
        }
    }

    /// The order the hits come in: the one asked for, or relevance with words or rows and
    /// title without (docs/specs/catalog/advanced-search.md, item 10).
    #[must_use]
    pub fn order(&self) -> Sort {
        self.sort.unwrap_or(if self.has_words() {
            Sort::Relevance
        } else {
            Sort::Title
        })
    }

    /// Whether the query has words or rows to rank by.
    #[must_use]
    pub fn has_words(&self) -> bool {
        !self.text.trim().is_empty() || self.rows.is_some()
    }

    /// Whether the query asks for nothing: no words, no rows, no filter and no range.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.text.trim().is_empty()
            && self.rows.is_none()
            && self.filters.is_empty()
            && self.years.is_none()
            && self.acquired.is_none()
            && self.within.is_none()
    }
}

/// One value of a facet and the families that have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetValue {
    /// The value, as the index holds it.
    pub value: String,
    /// Families with at least one matching Instance that has it.
    pub families: usize,
}

/// The facets of what a query matches, counted by family (item 2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FacetCounts {
    /// Families matching in all.
    pub families: usize,
    /// The values of each facet that has any, in [`Facet::ALL`] order.
    pub facets: Vec<(Facet, Vec<FacetValue>)>,
}

/// One search result.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// The Instance found.
    pub instance: InstanceId,
    /// Its Work.
    pub work: WorkId,
    /// Its Hub, if any.
    pub hub: Option<HubId>,
    /// Relevance; higher is better.
    pub score: f32,
    /// The Instance's title, as stored in the index.
    pub title: String,
    /// The first contributor.
    pub main_contributor: Option<String>,
    /// Date of publication.
    pub date: Option<String>,
    /// The content and carrier its description gives.
    pub material: Material,
    /// The first call number of its Items.
    pub call_number: Option<String>,
}

/// One page of results.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResults {
    /// How many Instances match in all.
    pub total: usize,
    /// The requested page, best first.
    pub hits: Vec<SearchHit>,
}

/// Port: the full-text index.
pub trait SearchIndex: Send + Sync {
    /// The last outbox id already in the index (0 for a new index).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn cursor(&self) -> Result<i64, SearchError>;

    /// The Instances whose last change could not be read, as the last batch said
    /// (docs/specs/catalog/search.md, item 11c). The index answers for them with what it
    /// had before, or not at all.
    fn unread(&self) -> Vec<InstanceId> {
        Vec::new()
    }

    /// Applies `batch` and commits it with its cursor, atomically: after a crash the index
    /// holds either the whole batch and its cursor, or neither.
    ///
    /// # Errors
    ///
    /// When the index cannot be written.
    fn apply(&self, batch: IndexBatch) -> Result<(), SearchError>;

    /// The Instances matching `query`, best first, skipping `offset` and returning at most
    /// `limit`, with the total count. With no words, every Instance that passes the
    /// filters matches, in Instance order.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn search(
        &self,
        query: &SearchQuery<'_>,
        scope: SearchScope,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError>;

    /// Every Instance `query` finds, in no order
    /// (docs/specs/catalog/items-as-a-list.md, item 3). An index that can name them
    /// without reading each document does so.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn matching(
        &self,
        query: &SearchQuery<'_>,
        scope: SearchScope,
    ) -> Result<Vec<InstanceId>, SearchError> {
        let found = self.search(query, scope, 0, usize::MAX)?;
        Ok(found.hits.into_iter().map(|hit| hit.instance).collect())
    }

    /// The Instances of `instances` that `scope` sees, skipping `offset` and returning at
    /// most `limit`, with how many it sees in all: in `sort`, or in the order of
    /// `instances` when `sort` is `None` (docs/specs/opac/lists.md, items 3 and 5).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn among(
        &self,
        instances: &[InstanceId],
        scope: SearchScope,
        sort: Option<Sort>,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError>;

    /// The facets of what `query` matches, counted by family, at most [`FACET_VALUES`]
    /// values each besides the filters of `query`.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn facets(
        &self,
        query: &SearchQuery<'_>,
        scope: SearchScope,
    ) -> Result<FacetCounts, SearchError>;

    /// One page of `field`'s headings from `from`, each with the Instances `scope` sees
    /// that carry it (docs/specs/catalog/advanced-search.md, item 58); none where the
    /// index keeps no headings.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn browse(
        &self,
        _field: crate::browse::BrowseField,
        _from: &crate::browse::BrowseFrom,
        _scope: SearchScope,
    ) -> Result<crate::browse::BrowsePage, SearchError> {
        Ok(crate::browse::BrowsePage::default())
    }

    /// The word nearest `word` among those `field` holds, in its written form, when the
    /// field does not hold `word` (docs/specs/catalog/advanced-search.md, item 60); `None`
    /// to keep the word, and where the index keeps no spellings.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn nearest_word(
        &self,
        _field: crate::field_search::SearchField,
        _word: &str,
    ) -> Result<Option<String>, SearchError> {
        Ok(None)
    }

    /// The first [`CarouselPick::limit`] Instances of the pick that the OPAC shows, with
    /// a cover of one of its origins and a usable copy, in the pick's order
    /// (docs/specs/opac/cover-carousel.md, items 1 to 4); none where the index keeps no
    /// covers, so the home shows its text strip (item 5).
    ///
    /// [`CarouselPick::limit`]: crate::carousel::CarouselPick::limit
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn carousel(
        &self,
        _pick: &crate::carousel::CarouselPick<'_>,
    ) -> Result<Vec<SearchHit>, SearchError> {
        Ok(Vec::new())
    }
}

/// The index failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("search index: {0}")]
pub struct SearchError(pub String);

/// Settings of one indexing run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexOptions {
    /// How documents are built.
    pub parallelism: Parallelism,
    /// Outbox effects read and committed together.
    pub batch: NonZeroUsize,
}

impl Default for IndexOptions {
    fn default() -> Self {
        Self {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(8192).unwrap_or(NonZeroUsize::MIN),
        }
    }
}

/// What an indexing run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndexReport {
    /// Outbox effects read.
    pub effects: u64,
    /// Documents written.
    pub indexed: u64,
    /// Documents removed because their Instance no longer exists.
    pub removed: u64,
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IndexError {
    /// The public repository projection could not be read.
    #[error(transparent)]
    Repository(#[from] crate::repository::RepositoryError),
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// The catalog could not be read.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
    /// The index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// How many Instances may be left behind because they cannot be read. More than these is not
/// a damaged record but a database this version does not understand, and the run stops.
pub const MOST_UNREAD: usize = 100;

/// Brings the index up to the end of the outbox.
///
/// An Instance that cannot be read does not hold the others: it is left behind, by number,
/// and tried again with every later batch (docs/specs/catalog/search.md, item 11c).
///
/// Effects are read in outbox order, from the cursor saved in the index. Each batch reads
/// its Instances (in parallel when `options` say so), builds their documents and commits
/// them with the new cursor. Running it twice is harmless: the second run finds nothing.
///
/// # Errors
///
/// [`IndexError`] when the outbox, the catalog or the index fails.
pub fn index_pending<L, C, I>(
    log: &L,
    catalog: &C,
    index: &I,
    options: &IndexOptions,
) -> Result<IndexReport, IndexError>
where
    L: EffectLog + ?Sized,
    C: CatalogReader + DiscoveryReader + ?Sized,
    I: SearchIndex + ?Sized,
{
    index_pending_until(log, catalog, index, options, || false)
}

/// Indexes pending effects until the outbox is empty or `should_stop` returns true.
/// The check runs before each batch. Cancellation leaves completed batches and their
/// cursors committed and returns their report.
///
/// # Errors
///
/// [`IndexError`] when the outbox, the catalog or the index fails.
pub fn index_pending_until<L, C, I>(
    log: &L,
    catalog: &C,
    index: &I,
    options: &IndexOptions,
    mut should_stop: impl FnMut() -> bool,
) -> Result<IndexReport, IndexError>
where
    L: EffectLog + ?Sized,
    C: CatalogReader + DiscoveryReader + ?Sized,
    I: SearchIndex + ?Sized,
{
    let mut report = IndexReport::default();
    while !should_stop() {
        let cursor = index.cursor()?;
        let effects = log.after(cursor, options.batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        report.effects = report.effects.saturating_add(len(effects.len()));
        let mut seen = BTreeSet::new();
        let instances: Vec<InstanceId> = effects
            .iter()
            .filter_map(|logged| match logged.effect {
                Effect::ReindexInstance(instance) => Some(instance),
                Effect::ReindexSubscription(_)
                | Effect::ReindexSuggestion(_)
                | Effect::ReindexVendor(_)
                | Effect::ReindexOrderLine(_)
                | Effect::ReindexInvoice(_)
                | Effect::ReindexAuthority(_)
                | Effect::ReindexLoneWork(_)
                | Effect::ReindexPages
                | Effect::ReindexLooseTitles
                | Effect::Other => None,
            })
            .chain(index.unread())
            .filter(|instance| seen.insert(*instance))
            .collect();
        let mut deposits = catalog.published_deposits(&instances)?;
        let mut states = catalog.deposit_states(&instances)?;
        let online = catalog.read_online(&instances)?;
        let built = options
            .parallelism
            .map(instances, |instance| build(catalog, instance));
        let mut batch = IndexBatch {
            upserts: Vec::new(),
            removals: Vec::new(),
            cursor: last,
            unread: Vec::new(),
        };
        for (instance, document) in built {
            // Once more, alone, before giving it up: what failed may have been the moment.
            match document.or_else(|_| build(catalog, instance).1) {
                Err(cause) if batch.unread.len() == MOST_UNREAD => return Err(cause.into()),
                Err(_) => batch.unread.push(instance),
                Ok(Some(mut documents)) => {
                    let deposit = states.remove(&instance);
                    let repository = deposits.remove(&instance).filter(|_| {
                        documents
                            .iter()
                            .any(|document| document.finders != Finders::Staff)
                    });
                    for document in &mut documents {
                        document.deposit = deposit;
                        document.available |= online.contains(&instance);
                        document.repository.clone_from(&repository);
                    }
                    report.indexed = report.indexed.saturating_add(1);
                    batch.upserts.append(&mut documents);
                }
                Ok(None) => batch.removals.push(instance),
            }
        }
        report.removed = report.removed.saturating_add(len(batch.removals.len()));
        index.apply(batch)?;
    }
    Ok(report)
}

/// Indexes alongside a writer that is still adding to the outbox, as the server's indexer
/// does: a run every `pause`, so each commits what came in meanwhile, and a last run once
/// `done` is disconnected (its sender dropped), which leaves the outbox fully indexed.
/// An import that builds its index this way ends about when its last record is stored,
/// instead of starting the index then (task 9.9).
///
/// # Errors
///
/// [`IndexError`] when the outbox, the catalog or the index fails. What was committed
/// before stays, with its cursor, so a later run goes on from there.
pub fn index_alongside<L, C, I>(
    log: &L,
    catalog: &C,
    index: &I,
    options: &IndexOptions,
    done: &Receiver<()>,
    pause: Duration,
) -> Result<IndexReport, IndexError>
where
    L: EffectLog + ?Sized,
    C: CatalogReader + DiscoveryReader + ?Sized,
    I: SearchIndex + ?Sized,
{
    let mut report = IndexReport::default();
    loop {
        // Read before the run: a run that starts after the writer finished sees everything.
        let finished = matches!(
            done.recv_timeout(pause),
            Err(RecvTimeoutError::Disconnected)
        );
        let run = index_pending(log, catalog, index, options)?;
        report.effects = report.effects.saturating_add(run.effects);
        report.indexed = report.indexed.saturating_add(run.indexed);
        report.removed = report.removed.saturating_add(run.removed);
        if finished {
            return Ok(report);
        }
    }
}

type Built = (
    InstanceId,
    Result<Option<Vec<SearchDocument>>, CatalogReadError>,
);

fn build<C: CatalogReader + ?Sized>(catalog: &C, instance: InstanceId) -> Built {
    let documents = catalog.instance(instance).and_then(|view| {
        view.map(|view| Ok(documents_of(&view, &catalog.items(instance)?)))
            .transpose()
    });
    (instance, documents)
}

fn len(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn a_sort_is_read_by_name_and_defaults_to_relevance_only_with_words() {
        for sort in Sort::ALL {
            assert_eq!(Sort::from_name(sort.name()), Some(sort));
        }
        assert_eq!(Sort::from_name("price"), None);
        assert_eq!(SearchQuery::words("dom").order(), Sort::Relevance);
        assert_eq!(SearchQuery::words(" ").order(), Sort::Title);
        let asked = SearchQuery {
            sort: Some(Sort::Date),
            ..SearchQuery::words("dom")
        };
        assert_eq!(asked.order(), Sort::Date);
    }

    #[test]
    fn acquisition_days_read_calendar_dates_only() {
        // docs/specs/catalog/advanced-search.md, item 47.
        assert_eq!(acquisition_day("2025-03-24"), Some(20_250_324));
        assert_eq!(acquisition_day(" 2024-02-29 "), Some(20_240_229));
        for unread in [
            "2025-02-29",
            "2025-13-01",
            "2025-3-24",
            "24/03/2025",
            "comprado",
            "",
        ] {
            assert_eq!(acquisition_day(unread), None, "{unread}");
        }
        let range = |from, to| DayRange::parse(from, to);
        assert_eq!(
            range(Some("2026-01-15"), Some("2025-03-24")),
            Some(DayRange {
                from: Some(20_250_324),
                to: Some(20_260_115)
            })
        );
        assert_eq!(
            range(Some("x"), Some("2025-03-24")),
            Some(DayRange {
                from: None,
                to: Some(20_250_324)
            })
        );
        assert_eq!(range(Some(""), None), None);
        assert_eq!(DayRange::written(20_250_304), "2025-03-04");
    }

    #[test]
    fn a_year_range_reads_open_ends_swapped_ends_and_ignores_what_is_not_a_year() {
        let range = |from, to| YearRange::parse(from, to);
        assert_eq!(
            range(Some("1950"), Some("1970")),
            Some(YearRange {
                from: Some(1950),
                to: Some(1970)
            })
        );
        assert_eq!(
            range(Some("1970"), Some(" 1950 ")),
            Some(YearRange {
                from: Some(1950),
                to: Some(1970)
            })
        );
        assert_eq!(
            range(Some("1950"), Some("")),
            Some(YearRange {
                from: Some(1950),
                to: None
            })
        );
        assert_eq!(
            range(Some("19a0"), Some("2001")),
            Some(YearRange {
                from: None,
                to: Some(2001)
            })
        );
        for invalid in ["999", "0999", "3000", "12345", "-195", "+1950", ""] {
            assert_eq!(range(Some(invalid), None), None, "{invalid}");
        }
        assert_eq!(range(None, None), None);
        let open = range(None, Some("2000")).unwrap();
        assert!(open.contains(1000) && open.contains(2000) && !open.contains(2001));
    }

    /// An outbox, a catalog holding only `existing`, and an index that records batches.
    struct Fake {
        effects: Vec<LoggedEffect>,
        existing: Vec<InstanceId>,
        batches: Mutex<Vec<IndexBatch>>,
        /// The Instances the catalog fails to read.
        damaged: Mutex<Vec<InstanceId>>,
    }

    impl EffectLog for Fake {
        fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
            Ok(self
                .effects
                .iter()
                .filter(|logged| logged.id > cursor)
                .take(limit)
                .copied()
                .collect())
        }
    }

    impl DiscoveryReader for Fake {
        fn published_deposits(
            &self,
            _: &[InstanceId],
        ) -> crate::repository::Result<std::collections::BTreeMap<InstanceId, PublishedDeposit>>
        {
            Ok(std::collections::BTreeMap::new())
        }
        fn deposit_states(
            &self,
            _: &[InstanceId],
        ) -> crate::repository::Result<std::collections::BTreeMap<InstanceId, DepositState>>
        {
            Ok(std::collections::BTreeMap::new())
        }
        fn collection_names(
            &self,
            _: &[crate::repository::DigitalCollectionId],
        ) -> crate::repository::Result<
            std::collections::BTreeMap<crate::repository::DigitalCollectionId, String>,
        > {
            Ok(std::collections::BTreeMap::new())
        }
    }
    impl CatalogReader for Fake {
        fn instance(&self, id: InstanceId) -> Result<Option<InstanceView>, CatalogReadError> {
            if self.damaged.lock().unwrap().contains(&id) {
                return Err(CatalogReadError("invalid text".to_owned()));
            }
            Ok(self.existing.contains(&id).then(|| InstanceView {
                id,
                work: WorkId(id.0),
                work_title: format!("Work {}", id.0),
                title_key: format!("work {}", id.0),
                title: format!("Title {}", id.0),
                ..crate::catalog::tests_support::plain_instance()
            }))
        }

        fn withdrawn(&self, _: InstanceId) -> Result<bool, CatalogReadError> {
            Ok(false)
        }

        fn standing(&self, id: InstanceId) -> Result<InstanceId, CatalogReadError> {
            Ok(id)
        }

        fn items(&self, _: InstanceId) -> Result<Vec<ItemView>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn public_version(&self, _: InstanceId) -> Result<Option<i64>, CatalogReadError> {
            Ok(None)
        }

        fn work_title(&self, _: WorkId) -> Result<Option<String>, CatalogReadError> {
            Ok(None)
        }

        fn item_statuses(
            &self,
            _: &[InstanceId],
            _: OpacSight,
        ) -> Result<Vec<crate::catalog::CopyNow>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn online_access(
            &self,
            _: &[InstanceId],
        ) -> Result<std::collections::BTreeMap<InstanceId, String>, CatalogReadError> {
            Ok(std::collections::BTreeMap::new())
        }

        fn codes(&self) -> Result<crate::catalog::CodeLists, CatalogReadError> {
            Ok(crate::catalog::CodeLists::default())
        }

        fn moving_item(
            &self,
            _: elzevir_domain::catalog::ItemId,
        ) -> Result<Option<crate::item_move::MovingItem>, CatalogReadError> {
            Ok(None)
        }

        fn moving_instance(
            &self,
            _: InstanceId,
        ) -> Result<Option<crate::instance_move::MovingInstance>, CatalogReadError> {
            Ok(None)
        }

        fn moving_work(
            &self,
            _: WorkId,
        ) -> Result<Option<crate::work_move::MovingWork>, CatalogReadError> {
            Ok(None)
        }

        fn move_work(
            &self,
            _: WorkId,
        ) -> Result<Option<crate::instance_move::MoveWork>, CatalogReadError> {
            Ok(None)
        }

        fn deletion_preview(
            &self,
            _: elzevir_domain::statement::EntityRef,
        ) -> Result<Option<crate::block_deletion::DeletionPreview>, CatalogReadError> {
            Ok(None)
        }

        fn merge_preview(
            &self,
            _: elzevir_domain::statement::EntityRef,
            _: elzevir_domain::statement::EntityRef,
        ) -> Result<Option<crate::record_merge::MergePreview>, CatalogReadError> {
            Ok(None)
        }

        fn deletions(
            &self,
            _: &crate::bin_listing::BinQuery,
        ) -> Result<crate::bin_listing::BinPage, CatalogReadError> {
            Ok(crate::bin_listing::BinPage::default())
        }

        fn past_deletions(&self, _: jiff::civil::Date) -> Result<Vec<i64>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn deletion(
            &self,
            _: i64,
        ) -> Result<Option<crate::bin_listing::BinDeletion>, CatalogReadError> {
            Ok(None)
        }

        fn described(
            &self,
            _: elzevir_domain::statement::EntityRef,
        ) -> Result<Option<crate::bin_listing::DescribedBlock>, CatalogReadError> {
            Ok(None)
        }

        fn series_hub(
            &self,
            _: HubId,
        ) -> Result<Option<crate::hub_series::SeriesHub>, CatalogReadError> {
            Ok(None)
        }

        fn recent_instances(
            &self,
            _: usize,
        ) -> Result<Vec<crate::catalog::RecentInstance>, CatalogReadError> {
            Ok(Vec::new())
        }
    }

    impl SearchIndex for Fake {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self
                .batches
                .lock()
                .map_err(|e| SearchError(e.to_string()))?
                .last()
                .map_or(0, |batch| batch.cursor))
        }

        fn unread(&self) -> Vec<InstanceId> {
            let batches = self.batches.lock().unwrap();
            batches
                .last()
                .map_or_else(Vec::new, |batch| batch.unread.clone())
        }

        fn apply(&self, batch: IndexBatch) -> Result<(), SearchError> {
            self.batches
                .lock()
                .map_err(|e| SearchError(e.to_string()))?
                .push(batch);
            Ok(())
        }

        fn search(
            &self,
            _: &SearchQuery<'_>,
            _: SearchScope,
            _: usize,
            _: usize,
        ) -> Result<SearchResults, SearchError> {
            Ok(SearchResults {
                total: 0,
                hits: Vec::new(),
            })
        }

        fn among(
            &self,
            _: &[InstanceId],
            _: SearchScope,
            _: Option<Sort>,
            _: usize,
            _: usize,
        ) -> Result<SearchResults, SearchError> {
            Ok(SearchResults {
                total: 0,
                hits: Vec::new(),
            })
        }

        fn facets(&self, _: &SearchQuery<'_>, _: SearchScope) -> Result<FacetCounts, SearchError> {
            Ok(FacetCounts::default())
        }
    }

    fn reindex(id: i64, instance: i64) -> LoggedEffect {
        LoggedEffect {
            id,
            effect: Effect::ReindexInstance(InstanceId(instance)),
        }
    }

    /// docs/specs/catalog/search.md, item 11c.
    #[test]
    fn a_record_that_cannot_be_read_does_not_hold_the_others() {
        let mut fake = Fake {
            effects: vec![reindex(1, 1), reindex(2, 2), reindex(3, 3)],
            existing: vec![InstanceId(1), InstanceId(2), InstanceId(3)],
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::new(vec![InstanceId(2)]),
        };
        let options = IndexOptions {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(100).unwrap(),
        };
        let last = |fake: &Fake| {
            let batches = fake.batches.lock().unwrap();
            let batch = batches.last().unwrap().clone();
            let indexed: Vec<i64> = batch.upserts.iter().map(|d| d.instance.0).collect();
            (batch.cursor, indexed, batch.removals, batch.unread)
        };
        let report = index_pending(&fake, &fake, &fake, &options).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (3, 2, 0));
        // What the index had of the second stays: it is neither replaced nor removed.
        let left = vec![InstanceId(2)];
        assert_eq!(last(&fake), (3, vec![1, 3], Vec::new(), left.clone()));

        // Another change goes in, and the second is tried again with it.
        fake.effects.push(reindex(4, 1));
        index_pending(&fake, &fake, &fake, &options).unwrap();
        assert_eq!(last(&fake), (4, vec![1], Vec::new(), left));

        // It can be read again: the next change brings it, though nobody touched it.
        fake.damaged.lock().unwrap().clear();
        fake.effects.push(reindex(5, 3));
        index_pending(&fake, &fake, &fake, &options).unwrap();
        assert_eq!(last(&fake), (5, vec![3, 2], Vec::new(), Vec::new()));
    }

    #[test]
    fn too_many_records_that_cannot_be_read_stop_the_run() {
        let numbers = 1..=i64::try_from(MOST_UNREAD).unwrap() + 1;
        let all: Vec<InstanceId> = numbers.clone().map(InstanceId).collect();
        let fake = Fake {
            effects: numbers.map(|n| reindex(n, n)).collect(),
            existing: all.clone(),
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::new(all),
        };
        let options = IndexOptions {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(1000).unwrap(),
        };
        let stopped = index_pending(&fake, &fake, &fake, &options);
        assert!(matches!(stopped, Err(IndexError::Catalog(_))));
        assert_eq!(fake.cursor().unwrap(), 0);
    }

    #[test]
    fn names_and_series_reach_their_own_fields() {
        use elzevir_domain::catalog::SubjectKind;
        let fake = Fake {
            effects: Vec::new(),
            existing: vec![InstanceId(1)],
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::default(),
        };
        let mut view = fake.instance(InstanceId(1)).unwrap().unwrap();
        let agent = |kind: AgentKind, heading: &str| {
            crate::catalog::Contributor::new(kind, heading.to_owned())
        };
        let subject = |kind: SubjectKind, heading: &str| (kind, heading.to_owned());
        view.contributors = vec![
            agent(AgentKind::Person, "Lima, Teodora"),
            agent(AgentKind::Organization, "Sociedade dos Faroleiros"),
            agent(AgentKind::Family, "Prado (Família)"),
        ];
        view.subjects = vec![
            subject(SubjectKind::Topic, "Faróis"),
            subject(SubjectKind::Person, "Souza, Inês"),
            subject(SubjectKind::Meeting, "Encontro de Marinheiros"),
        ];
        view.series = Some("Coleção Farol ; 2".to_owned());
        view.series_titles = vec!["Coleção Farol".to_owned()];
        let document = document_of(&view, &[]);
        assert_eq!(
            document.persons,
            ["Lima, Teodora", "Prado (Família)", "Souza, Inês"]
        );
        assert_eq!(document.organizations, ["Sociedade dos Faroleiros"]);
        assert_eq!(document.meetings, ["Encontro de Marinheiros"]);
        assert_eq!(document.series, ["Coleção Farol ; 2", "Coleção Farol"]);
        // Author stays the contributors only; the series stays among the titles.
        assert_eq!(document.contributors.len(), 3);
        assert_eq!(document.other_titles, document.series);
        // The series facet names the series by its title, without the numbering.
        assert_eq!(document.series_headings, ["Coleção Farol"]);
        // An untraced series statement gives its title, cut before ` ; `.
        view.series_titles = Vec::new();
        assert_eq!(document_of(&view, &[]).series_headings, ["Coleção Farol"]);
        view.series = Some(" ; 3".to_owned());
        assert!(document_of(&view, &[]).series_headings.is_empty());
        // A written audience first, then each coded one with its prefix.
        view.audience = Some("Ensino médio.".to_owned());
        view.audience_codes = vec!["juv".to_owned()];
        view.supplements = vec!["bibliography".to_owned()];
        let document = document_of(&view, &[]);
        assert_eq!(document.audiences, ["Ensino médio.", "maudience:juv"]);
        assert_eq!(document.supplements, ["bibliography"]);
    }

    #[test]
    fn an_instance_with_online_access_is_available_without_items() {
        use crate::description::{ElectronicLocation, LocationKind};
        let fake = Fake {
            effects: Vec::new(),
            existing: vec![InstanceId(1)],
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::default(),
        };
        let view = fake.instance(InstanceId(1)).unwrap().unwrap();
        let at = |address: &str, kind| ElectronicLocation {
            address: address.to_owned(),
            kind,
        };
        let online = InstanceView {
            electronic_locations: vec![at("https://example.org/book", LocationKind::Resource)],
            ..view.clone()
        };
        assert!(document_of(&online, &[]).available);
        // A related resource, or an address that cannot be a link, opens nothing.
        for kind in [
            LocationKind::Related { notes: Vec::new() },
            LocationKind::Resource,
        ] {
            let address = if kind == LocationKind::Resource {
                "javascript:alert(1)"
            } else {
                "https://example.org/contents"
            };
            let none = InstanceView {
                electronic_locations: vec![at(address, kind)],
                ..view.clone()
            };
            assert!(!document_of(&none, &[]).available);
        }
    }

    #[test]
    fn an_instance_is_available_while_one_item_can_be_lent_now() {
        use crate::catalog::{ItemStatus, Movement};
        use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
        let fake = Fake {
            effects: Vec::new(),
            existing: vec![InstanceId(1)],
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::default(),
        };
        let view = fake.instance(InstanceId(1)).unwrap().unwrap();
        let shelved = ItemView {
            holding_branch: BranchId(1),
            id: ItemId(1),
            barcode: None,
            inventory_number: None,
            home_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            status: ItemStatus::default(),
            due: None,
            movement: Movement::Shelved,
            acquired_on: None,
            source: None,
            opac_hidden: false,
            courses: Vec::new(),
            taken: Vec::new(),
        };
        let on_loan = ItemView {
            due: Some(crate::catalog::LoanedUntil::Unread),
            ..shelved.clone()
        };
        let in_transit = ItemView {
            movement: Movement::InTransit,
            ..shelved.clone()
        };
        let waiting = ItemView {
            movement: Movement::OnHoldShelf,
            ..shelved.clone()
        };
        let damaged = ItemView {
            status: ItemStatus {
                damaged: 1,
                ..ItemStatus::default()
            },
            ..shelved.clone()
        };
        assert!(document_of(&view, std::slice::from_ref(&shelved)).available);
        assert!(!document_of(&view, &[]).available);
        for item in [&on_loan, &in_transit, &waiting, &damaged] {
            assert!(!document_of(&view, std::slice::from_ref(item)).available);
        }
        // One Item on the shelf is enough, whatever the others do.
        assert!(document_of(&view, &[on_loan.clone(), damaged.clone(), shelved.clone()]).available);
        // Each status of each Item counts, in the panel's order (item 45): a damaged Item
        // on loan is both.
        let lent_damaged = ItemView {
            due: on_loan.due,
            acquired_on: Some("2025-03-24".to_owned()),
            opac_hidden: false,
            ..damaged.clone()
        };
        let lost = ItemView {
            status: ItemStatus {
                lost: 2,
                not_for_loan: -1,
                ..ItemStatus::default()
            },
            acquired_on: Some("comprado em 1999".to_owned()),
            opac_hidden: false,
            ..waiting
        };
        assert_eq!(lent_damaged.statuses(), ["on_loan", "damaged"]);
        let document = document_of(&view, &[lost, in_transit, lent_damaged, shelved.clone()]);
        assert_eq!(
            document.item_statuses,
            [
                "on_loan",
                "in_transit",
                "on_hold_shelf",
                "lost",
                "damaged",
                "not_for_loan"
            ]
        );
        assert_eq!(document.acquired, [20_250_324]);
        assert_eq!(document.shelf_key, None);
        // The call number order reads the first Item that has a call number (item 49).
        let shelved_at = |call_number: &str| ItemView {
            call_number: Some(call_number.to_owned()),
            ..shelved.clone()
        };
        let document = document_of(
            &view,
            &[
                shelved.clone(),
                shelved_at("869.3 A848d"),
                shelved_at("82 L732c"),
            ],
        );
        assert_eq!(
            document.shelf_key,
            Some(elzevir_domain::inventory::shelf_key("869.3 A848d"))
        );
    }

    #[test]
    fn batches_follow_the_outbox_once_per_instance() {
        let fake = Fake {
            effects: vec![
                reindex(1, 10),
                LoggedEffect {
                    id: 2,
                    effect: Effect::Other,
                },
                reindex(3, 10),
                reindex(4, 11),
                reindex(7, 12),
            ],
            existing: vec![InstanceId(10), InstanceId(12)],
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::default(),
        };
        let options = IndexOptions {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(3).unwrap_or(NonZeroUsize::MIN),
        };
        let report = index_pending(&fake, &fake, &fake, &options).unwrap_or_default();
        assert_eq!(
            report,
            IndexReport {
                effects: 5,
                indexed: 2,
                removed: 1
            }
        );
        let batches = fake.batches.into_inner().unwrap_or_default();
        let summary: Vec<_> = batches
            .iter()
            .map(|batch| {
                (
                    batch.cursor,
                    batch
                        .upserts
                        .iter()
                        .map(|d| d.instance.0)
                        .collect::<Vec<_>>(),
                    batch.removals.iter().map(|i| i.0).collect::<Vec<_>>(),
                )
            })
            .collect();
        // First batch: effects 1-3 (Instance 10 twice, built once); then 4 and 7.
        assert_eq!(summary, [(3, vec![10], vec![]), (7, vec![12], vec![11])]);
    }

    /// An outbox that a writer fills in stages: each time a reader finds it caught up, the
    /// next stage arrives.
    struct Growing {
        stages: Vec<Vec<LoggedEffect>>,
        shown: Mutex<usize>,
    }

    impl EffectLog for Growing {
        fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
            let mut shown = self
                .shown
                .lock()
                .map_err(|e| EffectLogError(e.to_string()))?;
            let visible: Vec<LoggedEffect> = self.stages[..*shown]
                .iter()
                .flatten()
                .filter(|logged| logged.id > cursor)
                .take(limit)
                .copied()
                .collect();
            if visible.is_empty() && *shown < self.stages.len() {
                *shown += 1;
            }
            Ok(visible)
        }
    }

    #[test]
    fn indexing_alongside_a_writer_ends_with_everything_it_wrote() {
        let catalog = Fake {
            effects: Vec::new(),
            existing: vec![InstanceId(10), InstanceId(11), InstanceId(12)],
            batches: Mutex::new(Vec::new()),
            damaged: Mutex::default(),
        };
        let log = Growing {
            stages: vec![
                vec![reindex(1, 10), reindex(2, 10)],
                vec![reindex(3, 11)],
                vec![reindex(4, 12)],
            ],
            shown: Mutex::new(1),
        };
        let (wake, done) = std::sync::mpsc::channel();
        // Two runs while the writer works, then the last one once it is done. The pause is
        // never reached: every wait ends with a wake or with the writer gone.
        wake.send(()).unwrap();
        wake.send(()).unwrap();
        drop(wake);
        let options = IndexOptions::default();
        let report = index_alongside(
            &log,
            &catalog,
            &catalog,
            &options,
            &done,
            Duration::from_hours(1),
        )
        .unwrap();
        assert_eq!(
            report,
            IndexReport {
                effects: 4,
                indexed: 3,
                removed: 0
            }
        );
        let batches = catalog.batches.into_inner().unwrap();
        let commits: Vec<_> = batches
            .iter()
            .map(|batch| {
                let instances: Vec<i64> = batch.upserts.iter().map(|d| d.instance.0).collect();
                (batch.cursor, instances)
            })
            .collect();
        assert_eq!(commits, [(2, vec![10]), (3, vec![11]), (4, vec![12])]);
    }

    #[test]
    fn the_year_is_the_first_four_digits_that_make_one() {
        assert_eq!(year_of("c1998").as_deref(), Some("1998"));
        assert_eq!(year_of("[2001?]").as_deref(), Some("2001"));
        assert_eq!(year_of("1987-1990").as_deref(), Some("1987"));
        assert_eq!(year_of("19--"), None);
        assert_eq!(year_of("12345 3021 0999"), None);
        assert_eq!(year_of("n. 345, 2010").as_deref(), Some("2010"));
        assert_eq!(year_of(""), None);
    }

    #[test]
    fn filters_keep_known_facets_and_fitting_values_once() {
        let long = "x".repeat(MAX_FILTER_CHARS + 1);
        let filters = Filter::parse([
            ("language", " por "),
            ("itemtype", "BK"),
            ("language", "por"),
            ("year", ""),
            ("subject", long.as_str()),
            ("year", "1998"),
        ]);
        assert_eq!(
            filters,
            [
                Filter {
                    facet: Facet::Language,
                    value: "por".to_owned()
                },
                Filter {
                    facet: Facet::Year,
                    value: "1998".to_owned()
                },
            ]
        );
        let many: Vec<String> = (0..40).map(|n| n.to_string()).collect();
        let pairs = many.iter().map(|value| ("year", value.as_str()));
        assert_eq!(Filter::parse(pairs).len(), MAX_FILTERS);
        for facet in Facet::EVERY {
            assert_eq!(Facet::from_name(facet.name()), Some(facet));
        }
        assert!(Facet::REPOSITORY.iter().all(|f| !Facet::ALL.contains(f)));
    }

    #[test]
    fn media_types_fall_into_the_repository_format_groups() {
        let groups = [
            ("application/pdf", "pdf"),
            ("Image/PNG", "image"),
            ("audio/mpeg", "audio"),
            ("video/mp4", "video"),
            ("text/csv; charset=utf-8", "spreadsheet"),
            (
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "spreadsheet",
            ),
            ("text/plain", "text"),
            ("application/epub+zip", "text"),
            ("application/octet-stream", "other"),
            ("", "other"),
        ];
        for (media_type, group) in groups {
            assert_eq!(file_format(media_type), group, "{media_type}");
        }
    }

    #[test]
    fn isbn_and_issn_are_compared_without_hyphens() {
        assert_eq!(
            normalized_identifier(IdentifierKind::Isbn, "85-7232-040-x"),
            "857232040X"
        );
        assert_eq!(
            normalized_identifier(IdentifierKind::Issn, "0378-5955"),
            "03785955"
        );
        // As it stands before the price in an AACR2 record.
        assert_eq!(
            normalized_identifier(IdentifierKind::Isbn, "8571642842 :"),
            "8571642842"
        );
        assert_eq!(
            normalized_identifier(IdentifierKind::Lccn, "2001-123"),
            "2001-123"
        );
    }
}
