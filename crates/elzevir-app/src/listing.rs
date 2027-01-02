// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff listing: the catalog as family rows, a page at a time
//! (docs/specs/catalog/listing.md, UI spec §2 and §8).
//!
//! A family is a Hub with all its Works, or a Work outside any Hub. The store reads whole
//! families through [`CatalogListing`]; this module decides what a row shows.

use std::num::NonZeroUsize;

use elzevir_domain::catalog::{
    AgentId, AgentKind, BranchId, HubId, IdentifierKind, InstanceId, ItemId, SubjectId,
    SubjectKind, SublocationId, WorkId, isbn13,
};
use elzevir_domain::course_rule::CourseRule;
use elzevir_domain::initial_articles;
use elzevir_domain::temporary_place::{TemporaryPlace, place_on};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::catalog::{CatalogReadError, ItemView, LoanedUntil, ShelfSignal};
use crate::editing::is_issn;
use crate::material::Material;
use crate::opac::MAX_QUERY_CHARS;
use crate::opac_rules::{Hiding, OpacSight};
use crate::search::{SearchError, SearchIndex, SearchQuery, SearchScope, normalized_identifier};

/// Families per page.
pub const PAGE_SIZE: NonZeroUsize = match NonZeroUsize::new(30) {
    Some(size) => size,
    None => NonZeroUsize::MIN,
};

/// Item pills read per Instance, as many as the canvas shows; the rest is counted as "+N".
/// The compact card shows only the first few of them.
pub const PILLS_PER_INSTANCE: usize = 12;

/// Subjects shown per Work; the rest is counted as "+N".
pub const SUBJECTS_PER_WORK: usize = 3;

/// The key families are sorted by: the title lower-cased, without accents, punctuation
/// or repeated spaces, so `Ética`, `ética` and `[Etica]` sort together.
#[must_use]
pub fn sort_key(title: &str) -> String {
    let mut key = String::with_capacity(title.len());
    let mut space = false;
    for c in title.nfd().filter(|c| !is_combining_mark(*c)) {
        if c.is_alphanumeric() {
            if space && !key.is_empty() {
                key.push(' ');
            }
            space = false;
            key.extend(c.to_lowercase());
        } else {
            space = true;
        }
    }
    key
}

/// The key a title is put in order by: [`sort_key`] of the title without its initial
/// article (docs/specs/catalog/title-order.md). `nonsort` is how many characters somebody
/// said to ignore; without it the articles of the first of `languages` with a list decide.
#[must_use]
pub fn filing_key<L: AsRef<str>>(title: &str, nonsort: Option<u8>, languages: &[L]) -> String {
    sort_key(initial_articles::filed(title, nonsort, languages))
}

/// The count a Hub keeps for its `title` (title-order.md, item 8): the one its uniform
/// title brought, else the article of the first of `languages`, those of the Work that
/// makes the Hub, when that Work has the same title. The language of a translation says
/// nothing of the original.
#[must_use]
pub fn hub_nonsort<L: AsRef<str>>(
    title: &str,
    uniform: Option<u8>,
    work_title: &str,
    languages: &[L],
) -> Option<u8> {
    let same = begins_with(work_title, title);
    initial_articles::skipped(title, uniform, if same { languages } else { &[] })
}

/// Whether `whole` is `start`, alone or followed by other words, as [`sort_key`] reads both.
#[must_use]
pub fn begins_with(whole: &str, start: &str) -> bool {
    let start = sort_key(start);
    !start.is_empty()
        && sort_key(whole)
            .strip_prefix(&start)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// What a family is built around.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum FamilyHead {
    /// A Hub and all its Works.
    Hub(HubId),
    /// A Work outside any Hub.
    Work(WorkId),
}

impl FamilyHead {
    /// The family as the listing writes it: `h` and the Hub's id, or `w` and the Work's.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Hub(hub) => format!("h{}", hub.0),
            Self::Work(work) => format!("w{}", work.0),
        }
    }

    /// Reads a [`name`](Self::name); `None` when it is malformed.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let digits = name.get(1..)?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let id: i64 = digits.parse().ok()?;
        match name.get(..1)? {
            "h" => Some(Self::Hub(HubId(id))),
            "w" => Some(Self::Work(WorkId(id))),
            _ => None,
        }
    }
}

/// Where a family sits in the listing: families are ordered by `sort_key`, then by head
/// (Hubs before Works, then by id), so the order is total and a page can start after any
/// family.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FamilyCursor {
    /// [`filing_key`] of the Hub's or the Work's title.
    pub sort_key: String,
    /// The family.
    pub head: FamilyHead,
}

/// Longest cursor token read; a longer one is refused (an explicit input limit).
pub const MAX_TOKEN_CHARS: usize = 2048;

impl FamilyCursor {
    /// The cursor as text for a URL: `h` or `w`, the id, `.` and the sort key.
    #[must_use]
    pub fn token(&self) -> String {
        let (kind, id) = match self.head {
            FamilyHead::Hub(hub) => ('h', hub.0),
            FamilyHead::Work(work) => ('w', work.0),
        };
        format!("{kind}{id}.{}", self.sort_key)
    }

    /// Reads a [`token`](Self::token); `None` when it is malformed or too long.
    #[must_use]
    pub fn from_token(token: &str) -> Option<Self> {
        if token.chars().count() > MAX_TOKEN_CHARS {
            return None;
        }
        let (head, sort_key) = token.split_once('.')?;
        let kind = head.chars().next()?;
        let id: i64 = head.get(1..)?.parse().ok()?;
        let head = match kind {
            'h' => FamilyHead::Hub(HubId(id)),
            'w' => FamilyHead::Work(WorkId(id)),
            _ => return None,
        };
        Some(Self {
            sort_key: sort_key.to_owned(),
            head,
        })
    }
}

/// One family as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    /// Its place in the listing.
    pub cursor: FamilyCursor,
    /// The Hub's title, for a Hub family.
    pub hub_title: Option<String>,
    /// Its Works, in id order (one for a Work family).
    pub works: Vec<FamilyWork>,
}

/// One Work of a family as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyWork {
    /// The Work.
    pub id: WorkId,
    /// Preferred title.
    pub title: String,
    /// The main entry, else the first contributor, with its kind of agent.
    pub main_contributor: Option<(AgentKind, String)>,
    /// The main contributor's agent, which its authority block edits.
    pub main_agent: Option<AgentId>,
    /// Whether the main contributor is the Work's main entry, rather than its first
    /// contributor (authorities.md, item 21): only a main entry is "written by".
    pub main_entry: bool,
    /// The main contributor's roles, as [`ShownAgent::roles`].
    pub main_roles: Vec<String>,
    /// Its other contributors, each agent once, in contribution order.
    pub other_agents: Vec<ShownAgent>,
    /// Classification number.
    pub classification: Option<String>,
    /// Language codes, in order.
    pub languages: Vec<String>,
    /// Its other titles (`bf:title` variant titles), such as the original title.
    pub other_titles: Vec<String>,
    /// Its genres and forms (`bf:genreForm`), as labels.
    pub genres: Vec<String>,
    /// Its intended audience, as written.
    pub audience: Option<String>,
    /// Its summary.
    pub summary: Option<String>,
    /// Its geographic coverage (`bf:geographicCoverage`), as labels.
    pub coverage: Vec<String>,
    /// Subjects, in order.
    pub subjects: Vec<ShownSubject>,
    /// Its Instances, in id order.
    pub instances: Vec<FamilyInstance>,
}

/// A contributor of a Work besides its main one, as the authorities column shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownAgent {
    /// The agent.
    pub id: AgentId,
    /// What kind of agent it is.
    pub kind: AgentKind,
    /// Its heading.
    pub heading: String,
    /// The relator terms of its contributions, as catalogued, each once, in order; empty
    /// when none was given (cord-list.md, item 15).
    pub roles: Vec<String>,
}

/// A subject of a Work as the listing shows it, and as the authorities column edits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownSubject {
    /// The subject.
    pub id: SubjectId,
    /// What it names.
    pub kind: SubjectKind,
    /// Its heading.
    pub heading: String,
}

/// One Instance of a family as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyInstance {
    /// The Instance.
    pub id: InstanceId,
    /// Its record's version, for the fragment cache.
    pub version: i64,
    /// Title as on the publication.
    pub title: String,
    /// Edition statement.
    pub edition: Option<String>,
    /// Place of publication.
    pub place: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Date of publication.
    pub date: Option<String>,
    /// Physical description as ISBD writes it: extent, details, dimensions.
    pub extent: Option<String>,
    /// Responsibility statement (`bf:responsibilityStatement`).
    pub responsibility: Option<String>,
    /// Series statement.
    pub series: Option<String>,
    /// The first ISBN, as written.
    pub isbn: Option<String>,
    /// The content and carrier its description gives.
    pub material: Material,
    /// Who contributed to this edition alone, in order; only the staff canvas shows them
    /// (authorities.md, item 93).
    pub agents: Vec<ShownAgent>,
    /// Its places of publication (item 101), on the same canvas.
    pub places: Vec<ShownSubject>,
    /// Its Items, in creation order.
    pub items: Vec<ItemView>,
    /// How many more it has in other branches, where only the Items of one were asked for
    /// ([`OwnItems`]).
    pub elsewhere: usize,
    /// Hidden from the public catalogue by its own flag.
    pub opac_hidden: bool,
    /// Hidden from the public catalogue because the rules hide every Item it has.
    pub hidden_by_rule: bool,
}

impl FamilyInstance {
    /// Whether the OPAC canvas shows it to `sight` (docs/specs/catalog/
    /// opac-visibility.md, item 26).
    #[must_use]
    pub const fn is_seen(&self, sight: OpacSight) -> bool {
        sight.sees_instance(Hiding::of(self.opac_hidden, self.hidden_by_rule))
    }
}

/// Port: reading families for the listing. The store implements it.
pub trait CatalogListing: Send + Sync {
    /// Up to `limit` families after `after` (from the first when `None`), in listing
    /// order.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn families_after(
        &self,
        after: Option<&FamilyCursor>,
        limit: NonZeroUsize,
    ) -> Result<Vec<Family>, CatalogReadError>;

    /// The families of these heads, in the given order. Heads that do not exist, and
    /// Works that belong to a Hub, are left out.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn families(&self, heads: &[FamilyHead]) -> Result<Vec<Family>, CatalogReadError>;

    /// The Works of `hub`, in listing order, each with the Instances that `sight` sees in
    /// the OPAC. Lighter than [`CatalogListing::families`]: the OPAC canvas
    /// reads it to choose which Works of a large Hub to draw.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn members_seen(
        &self,
        hub: HubId,
        sight: OpacSight,
    ) -> Result<Vec<(WorkId, Vec<InstanceId>)>, CatalogReadError> {
        let families = self.families(&[FamilyHead::Hub(hub)])?;
        Ok(families
            .into_iter()
            .flat_map(|family| family.works)
            .map(|work| {
                let shown = work
                    .instances
                    .iter()
                    .filter(|instance| instance.is_seen(sight))
                    .map(|instance| instance.id)
                    .collect();
                (work.id, shown)
            })
            .collect())
    }

    /// The family of `head` with only the Works in `works`, in listing order. `None`
    /// when the head does not exist.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn family_with(
        &self,
        head: FamilyHead,
        works: &[WorkId],
    ) -> Result<Option<Family>, CatalogReadError> {
        let mut family = self.families(&[head])?.into_iter().next();
        if let Some(family) = &mut family {
            family.works.retain(|work| works.contains(&work.id));
        }
        Ok(family)
    }

    /// Whose code this is, read straight from the catalog
    /// (docs/specs/catalog/barcode-scan.md, item 11). `None` when nothing has it.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn scanned(&self, code: ScanCode<'_>) -> Result<Option<Scanned>, CatalogReadError>;
}

/// The families of a listing with the Items of one branch, each Instance counting the ones it
/// has elsewhere (docs/specs/catalog/listing.md, item 23b). No family is left out.
pub struct OwnItems<'a> {
    /// The listing with every Item.
    pub listing: &'a dyn CatalogListing,
    /// The branch.
    pub branch: BranchId,
}

impl OwnItems<'_> {
    fn of_branch(&self, mut families: Vec<Family>) -> Vec<Family> {
        let works = families.iter_mut().flat_map(|family| &mut family.works);
        for instance in works.flat_map(|work| &mut work.instances) {
            let all = instance.items.len();
            instance
                .items
                .retain(|item| item.home_branch == self.branch);
            instance.elsewhere = all - instance.items.len();
        }
        families
    }
}

impl CatalogListing for OwnItems<'_> {
    fn families_after(
        &self,
        after: Option<&FamilyCursor>,
        limit: NonZeroUsize,
    ) -> Result<Vec<Family>, CatalogReadError> {
        let families = self.listing.families_after(after, limit)?;
        Ok(self.of_branch(families))
    }

    fn families(&self, heads: &[FamilyHead]) -> Result<Vec<Family>, CatalogReadError> {
        Ok(self.of_branch(self.listing.families(heads)?))
    }

    fn scanned(&self, code: ScanCode<'_>) -> Result<Option<Scanned>, CatalogReadError> {
        self.listing.scanned(code)
    }
}

/// A code looked up in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanCode<'a> {
    /// An Item's barcode, as written.
    Barcode(&'a str),
    /// An ISBN as its 13-digit match key.
    Isbn(&'a str),
    /// An ISSN as its match key.
    Issn(&'a str),
    /// The control number a source gave to a record copied from it.
    Source {
        /// The source.
        origin: &'a str,
        /// The format of the record and the agency that gave the number.
        system: &'a str,
        /// The number.
        number: &'a str,
    },
}

/// The owner of a scanned code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scanned {
    /// The family it belongs to.
    pub head: FamilyHead,
    /// The Instance.
    pub instance: InstanceId,
    /// The Item, for a barcode.
    pub item: Option<ItemId>,
}

/// What the text typed or scanned in the search field is (bipe.md, item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    /// A stored barcode or ISBN: its owner.
    Known(Scanned),
    /// A valid ISBN the catalog does not have, as 13 digits.
    NewIsbn(String),
    /// Anything else: a text search.
    Text,
}

/// Longest text taken for a code (bipe.md, item 3).
pub const MAX_CODE_CHARS: usize = 64;

/// The ISBN in `text` as 13 digits, when `text` is nothing but a valid ISBN (digits,
/// hyphens and `X`, with the right check digit).
#[must_use]
pub fn scanned_isbn(text: &str) -> Option<String> {
    let text = text.trim();
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | 'X' | 'x'));
    plain.then(|| isbn13(text)).flatten()
}

/// A number that names a publication, typed or read by itself (barcode-scan.md, item 5a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicationNumber {
    /// An ISBN, as 13 digits.
    Isbn(String),
    /// An ISSN, as eight characters without the hyphen.
    Issn(String),
}

impl PublicationNumber {
    /// The number that `text` is, with or without hyphens and spaces, when its check digit is
    /// right; `None` for any other text. The one place this rule lives.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let plain = normalized_identifier(IdentifierKind::Issn, text.trim());
        if let Some(isbn) = scanned_isbn(&plain) {
            return Some(Self::Isbn(isbn));
        }
        is_issn(&plain).then_some(Self::Issn(plain))
    }

    /// Whether an identifier of a record is this number.
    #[must_use]
    pub fn is(&self, kind: IdentifierKind, value: &str) -> bool {
        match self {
            Self::Isbn(isbn) => {
                kind == IdentifierKind::Isbn && isbn13(value).as_ref() == Some(isbn)
            }
            Self::Issn(issn) => {
                kind == IdentifierKind::Issn && normalized_identifier(kind, value) == *issn
            }
        }
    }
}

/// Decides what `query` is: a barcode first, then an ISBN, else text (bipe.md, items 3
/// to 5). The one place this rule lives.
///
/// # Errors
///
/// When storage fails.
pub fn scan<L: CatalogListing + ?Sized>(
    listing: &L,
    query: &str,
) -> Result<Scan, CatalogReadError> {
    let code = query.trim();
    let is_code = !code.is_empty()
        && code.chars().count() <= MAX_CODE_CHARS
        && !code.chars().any(char::is_whitespace);
    if !is_code {
        return Ok(Scan::Text);
    }
    if let Some(owner) = listing.scanned(ScanCode::Barcode(code))? {
        return Ok(Scan::Known(owner));
    }
    let Some(isbn) = scanned_isbn(code) else {
        return Ok(Scan::Text);
    };
    Ok(match listing.scanned(ScanCode::Isbn(&isbn))? {
        Some(owner) => Scan::Known(owner),
        None => Scan::NewIsbn(isbn),
    })
}

/// The page of a scanned code: its family alone, with the Instance marked as found
/// (bipe.md, item 6). Empty if the family went away in between.
///
/// # Errors
///
/// When storage fails.
pub fn scanned_page<L: CatalogListing + ?Sized>(
    listing: &L,
    query: &str,
    owner: &Scanned,
) -> Result<SearchPage, CatalogReadError> {
    let rows: Vec<FamilyRow> = listing
        .families(&[owner.head])?
        .into_iter()
        .map(|family| row(family, &[owner.instance]))
        .collect();
    Ok(SearchPage {
        query: query.trim().to_owned(),
        total: rows.len(),
        rows,
        next: None,
    })
}

/// One page of the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingPage {
    /// The rows, in listing order.
    pub rows: Vec<FamilyRow>,
    /// Where the next page starts, when there is one.
    pub next: Option<FamilyCursor>,
}

/// One family row as the listing shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyRow {
    /// Its place in the listing.
    pub cursor: FamilyCursor,
    /// The Hub's title, for a Hub family.
    pub hub_title: Option<String>,
    /// Its Works.
    pub works: Vec<WorkRow>,
}

/// A search found this Instance (it comes first in its Work and is highlighted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// The search found it.
    Found,
    /// Shown because its family was found, or no search was made.
    Family,
}

/// One Work in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkRow {
    /// The Work.
    pub id: WorkId,
    /// Preferred title.
    pub title: String,
    /// The main contributor, with its kind of agent.
    pub main_contributor: Option<(AgentKind, String)>,
    /// The main contributor's agent, which its authority block edits.
    pub main_agent: Option<AgentId>,
    /// Whether the main contributor is the Work's main entry, rather than its first
    /// contributor (authorities.md, item 21): only a main entry is "written by".
    pub main_entry: bool,
    /// The main contributor's roles, as [`ShownAgent::roles`].
    pub main_roles: Vec<String>,
    /// Its other contributors, each agent once, in contribution order.
    pub other_agents: Vec<ShownAgent>,
    /// Classification number.
    pub classification: Option<String>,
    /// Language codes.
    pub languages: Vec<String>,
    /// Its other titles (`bf:title` variant titles), such as the original title.
    pub other_titles: Vec<String>,
    /// Its genres and forms (`bf:genreForm`), as labels.
    pub genres: Vec<String>,
    /// Its intended audience, as written.
    pub audience: Option<String>,
    /// Its summary.
    pub summary: Option<String>,
    /// Its geographic coverage (`bf:geographicCoverage`), as labels.
    pub coverage: Vec<String>,
    /// All its subjects, in order: the canvas gives each its authority block, and the
    /// listing line shows the first [`SUBJECTS_PER_WORK`].
    pub subjects: Vec<ShownSubject>,
    /// How many subjects the listing line does not show.
    pub more_subjects: usize,
    /// Its Instances.
    pub instances: Vec<InstanceRow>,
}

/// One Instance in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRow {
    /// The Instance.
    pub id: InstanceId,
    /// Its record's version.
    pub version: i64,
    /// Whether a search found it.
    pub matched: Match,
    /// Title as on the publication.
    pub title: String,
    /// Who contributed to it alone ([`FamilyInstance::agents`]).
    pub agents: Vec<ShownAgent>,
    /// Its places of publication ([`FamilyInstance::places`]).
    pub places: Vec<ShownSubject>,
    /// Edition statement.
    pub edition: Option<String>,
    /// Place of publication.
    pub place: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Date of publication.
    pub date: Option<String>,
    /// Physical description as ISBD writes it: extent, details, dimensions.
    pub extent: Option<String>,
    /// Responsibility statement (`bf:responsibilityStatement`).
    pub responsibility: Option<String>,
    /// Series statement.
    pub series: Option<String>,
    /// The first ISBN.
    pub isbn: Option<String>,
    /// The content and carrier its description gives.
    pub material: Material,
    /// Items in all.
    pub items: usize,
    /// Items of other branches left out of the count ([`OwnItems`]).
    pub elsewhere: usize,
    /// Items available.
    pub available: usize,
    /// How many Items show each signal, in [`ShelfSignal::ALL`] order, leaving out the
    /// signals no Item shows.
    pub signals: Vec<SignalCount>,
    /// The first [`PILLS_PER_INSTANCE`] Items, available first, then by inventory number.
    pub pills: Vec<ItemPill>,
    /// How many Items are not shown.
    pub more_items: usize,
}

/// How many Items of an Instance show one signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalCount {
    /// The signal.
    pub signal: ShelfSignal,
    /// How many Items show it; never 0.
    pub count: usize,
}

/// The signals of `pills` counted, in [`ShelfSignal::ALL`] order, without the ones no
/// pill shows. Pure.
#[must_use]
pub fn tally(pills: &[ItemPill]) -> Vec<SignalCount> {
    ShelfSignal::ALL
        .iter()
        .map(|signal| SignalCount {
            signal: *signal,
            count: pills.iter().filter(|pill| pill.signal == *signal).count(),
        })
        .filter(|counted| counted.count > 0)
        .collect()
}

/// One Item as a pill: `branch | location | call number | inventory number`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPill {
    /// The Item.
    pub id: ItemId,
    /// Home branch.
    pub home_branch: BranchId,
    /// Shelving place.
    pub location: Option<SublocationId>,
    /// Call number.
    pub call_number: Option<String>,
    /// Inventory number (tombo).
    pub inventory_number: Option<String>,
    /// The counter signal.
    pub signal: ShelfSignal,
    /// Barcode, to lend it from the pill.
    pub barcode: Option<String>,
    /// Until when it is on loan, while it is.
    pub due: Option<LoanedUntil>,
    /// What the courses change about it, each on its days
    /// (docs/specs/circulation/course-reserves.md, item 23).
    pub courses: Vec<CourseRule>,
    /// Where the staff took it, each on its days
    /// (docs/specs/catalog/temporary-places.md, item 12).
    pub taken: Vec<TemporaryPlace>,
}

impl ItemPill {
    /// The location where it stands on `today`: where the staff took it, the one of a course
    /// or its own.
    #[must_use]
    pub fn location_on(&self, today: jiff::civil::Date) -> Option<SublocationId> {
        place_on((self.location, None), &self.courses, &self.taken, today).0
    }
}

/// One page of the listing, after `after` (from the first when `None`).
///
/// # Errors
///
/// When the catalog fails.
pub fn browse<L: CatalogListing + ?Sized>(
    listing: &L,
    after: Option<&FamilyCursor>,
) -> Result<ListingPage, CatalogReadError> {
    // One more than a page tells whether a next page exists without counting.
    let ask = PAGE_SIZE.saturating_add(1);
    let mut families = listing.families_after(after, ask)?;
    let more = families.len() > PAGE_SIZE.get();
    families.truncate(PAGE_SIZE.get());
    let next = if more {
        families.last().map(|family| family.cursor.clone())
    } else {
        None
    };
    Ok(ListingPage {
        rows: families
            .into_iter()
            .map(|family| row(family, &[]))
            .collect(),
        next,
    })
}

/// One page of the listing that starts at the family of `head`, which is where its title
/// puts it; the first page when there is no such family any more.
///
/// # Errors
///
/// When the catalog fails.
pub fn browse_at<L: CatalogListing + ?Sized>(
    listing: &L,
    head: FamilyHead,
) -> Result<ListingPage, CatalogReadError> {
    let family = listing.families(&[head])?.into_iter().next();
    // Families of one key are ordered by head, so the page after the head before this one
    // starts here.
    let before = family.map(|family| FamilyCursor {
        sort_key: family.cursor.sort_key,
        head: match head {
            FamilyHead::Hub(hub) => FamilyHead::Hub(HubId(hub.0 - 1)),
            FamilyHead::Work(work) => FamilyHead::Work(WorkId(work.0 - 1)),
        },
    });
    browse(listing, before.as_ref())
}

/// Search hits read per page; they make at most [`PAGE_SIZE`] families.
pub const HITS_PER_PAGE: usize = 60;

/// Furthest hit a page can start from, so a crafted URL cannot make the index skip
/// millions of documents.
pub const MAX_FROM: usize = 10_000;

/// One page of families found by a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage {
    /// The query as used (trimmed and cut to [`MAX_QUERY_CHARS`]).
    pub query: String,
    /// Matching Instances in all.
    pub total: usize,
    /// The rows, best family first.
    pub rows: Vec<FamilyRow>,
    /// The hit the next page starts from, when there is one.
    pub next: Option<usize>,
}

/// The listing could not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListingError {
    /// The index failed.
    #[error(transparent)]
    Search(#[from] SearchError),
    /// The catalog failed.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
}

/// The families of the Instances matching `asked` (words and rows, passing its filters
/// and range), starting at hit `from`: hits are grouped by family (Hub, else Work), families ordered by their best
/// hit, and the Instances found marked. A page ends before the hit that would start a
/// family past [`PAGE_SIZE`], so no hit is skipped between pages. With filters and no
/// words or rows, every Instance passing them is a hit (docs/specs/catalog/facets.md,
/// item 5); with none of these, the page is empty and the caller browses.
///
/// # Errors
///
/// When the index or the catalog fails.
pub fn search<I, L>(
    index: &I,
    listing: &L,
    asked: &SearchQuery<'_>,
    from: usize,
) -> Result<SearchPage, ListingError>
where
    I: SearchIndex + ?Sized,
    L: CatalogListing + ?Sized,
{
    let query: String = asked.text.trim().chars().take(MAX_QUERY_CHARS).collect();
    let asked = SearchQuery {
        text: &query,
        ..*asked
    };
    if asked.is_plain() {
        return Ok(SearchPage {
            query,
            total: 0,
            rows: Vec::new(),
            next: None,
        });
    }
    let from = from.min(MAX_FROM);
    let results = index.search(&asked, SearchScope::Staff, from, HITS_PER_PAGE)?;
    let mut heads: Vec<FamilyHead> = Vec::new();
    let mut found: Vec<InstanceId> = Vec::new();
    let mut used = 0;
    for hit in &results.hits {
        let head = hit.hub.map_or(FamilyHead::Work(hit.work), FamilyHead::Hub);
        if !heads.contains(&head) {
            if heads.len() == PAGE_SIZE.get() {
                break;
            }
            heads.push(head);
        }
        found.push(hit.instance);
        used += 1;
    }
    let after = from.saturating_add(used);
    let next = (after < results.total && after <= MAX_FROM).then_some(after);
    let rows = listing
        .families(&heads)?
        .into_iter()
        .map(|family| row(family, &found))
        .collect();
    Ok(SearchPage {
        query,
        total: results.total,
        rows,
        next,
    })
}

/// What a row shows of a stored family; the Instances in `found` come first in their
/// Work, marked. Pure.
#[must_use]
pub fn row(family: Family, found: &[InstanceId]) -> FamilyRow {
    FamilyRow {
        cursor: family.cursor,
        hub_title: family.hub_title,
        works: family
            .works
            .into_iter()
            .map(|work| work_row(work, found))
            .collect(),
    }
}

fn work_row(work: FamilyWork, found: &[InstanceId]) -> WorkRow {
    let more_subjects = work.subjects.len().saturating_sub(SUBJECTS_PER_WORK);
    let subjects = work.subjects;
    WorkRow {
        id: work.id,
        title: work.title,
        main_contributor: work.main_contributor,
        main_agent: work.main_agent,
        main_entry: work.main_entry,
        main_roles: work.main_roles,
        other_agents: work.other_agents,
        classification: work.classification,
        languages: work.languages,
        other_titles: work.other_titles,
        genres: work.genres,
        audience: work.audience,
        summary: work.summary,
        coverage: work.coverage,
        subjects,
        more_subjects,
        instances: {
            let mut instances: Vec<InstanceRow> = work
                .instances
                .into_iter()
                .map(|instance| {
                    let matched = if found.contains(&instance.id) {
                        Match::Found
                    } else {
                        Match::Family
                    };
                    instance_row(instance, matched)
                })
                .collect();
            // Stable: found first, each group in id order.
            instances.sort_by_key(|instance| instance.matched != Match::Found);
            instances
        },
    }
}

fn instance_row(instance: FamilyInstance, matched: Match) -> InstanceRow {
    let items = instance.items.len();
    let mut pills: Vec<ItemPill> = instance.items.into_iter().map(ItemPill::from).collect();
    let signals = tally(&pills);
    let available = signals
        .iter()
        .find(|counted| counted.signal == ShelfSignal::Available)
        .map_or(0, |counted| counted.count);
    // Stable: Items with the same signal and inventory number keep creation order.
    pills.sort_by(|a, b| {
        (a.signal != ShelfSignal::Available, &a.inventory_number)
            .cmp(&(b.signal != ShelfSignal::Available, &b.inventory_number))
    });
    pills.truncate(PILLS_PER_INSTANCE);
    InstanceRow {
        id: instance.id,
        version: instance.version,
        matched,
        agents: instance.agents,
        places: instance.places,
        title: instance.title,
        edition: instance.edition,
        place: instance.place,
        publisher: instance.publisher,
        date: instance.date,
        extent: instance.extent,
        responsibility: instance.responsibility,
        series: instance.series,
        isbn: instance.isbn,
        material: instance.material,
        items,
        elsewhere: instance.elsewhere,
        available,
        signals,
        more_items: items.saturating_sub(pills.len()),
        pills,
    }
}

impl From<ItemView> for ItemPill {
    fn from(item: ItemView) -> Self {
        Self {
            id: item.id,
            signal: item.signal(),
            barcode: item.barcode,
            due: item.due,
            home_branch: item.home_branch,
            location: item.location,
            call_number: item.call_number,
            inventory_number: item.inventory_number,
            courses: item.courses,
            taken: item.taken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ItemStatus;
    use crate::search::{Filter, SearchHit};
    use elzevir_domain::catalog::PolicyId;

    #[test]
    fn a_number_of_a_publication_is_told_from_any_other_text() {
        let book = PublicationNumber::Isbn("9780804429573".to_owned());
        for text in ["0-8044-2957-x", " 080442957X ", "978 0 8044 2957 3"] {
            assert_eq!(PublicationNumber::read(text), Some(book.clone()), "{text}");
        }
        let journal = PublicationNumber::read("0378-5955").unwrap();
        assert_eq!(journal, PublicationNumber::Issn("03785955".to_owned()));
        // A wrong digit, years, a call number, words.
        for text in [
            "9780804429574",
            "0378-5956",
            "1999-2003",
            "869.3",
            "",
            "casmurro",
        ] {
            assert_eq!(PublicationNumber::read(text), None, "{text}");
        }
        assert!(book.is(IdentifierKind::Isbn, "0-8044-2957-X"));
        assert!(!book.is(IdentifierKind::Issn, "9780804429573"));
        assert!(journal.is(IdentifierKind::Issn, "0378-5955"));
        assert!(!journal.is(IdentifierKind::Isbn, "0378-5955"));
    }

    #[test]
    fn sort_keys_ignore_case_accents_and_punctuation() {
        assert_eq!(sort_key("Ética"), "etica");
        assert_eq!(sort_key("[Ética] : a  vida"), "etica a vida");
        assert_eq!(sort_key("  Coração... "), "coracao");
        assert_eq!(sort_key("1984"), "1984");
        assert_eq!(sort_key("¿?"), "");
    }

    #[test]
    fn the_signal_follows_the_item_status() {
        let status = |not_for_loan, lost| ItemStatus {
            not_for_loan,
            lost,
            ..ItemStatus::default()
        };
        assert_eq!(status(0, 0).signal(), ShelfSignal::Available);
        assert_eq!(status(1, 0).signal(), ShelfSignal::NotForLoan);
        assert_eq!(status(1, 2).signal(), ShelfSignal::OutOfCirculation);
        let restricted = ItemStatus {
            restricted: 1,
            ..ItemStatus::default()
        };
        assert_eq!(restricted.signal(), ShelfSignal::NotForLoan);
        // Withdrawn has left the collection: it wins over lost and damaged.
        let withdrawn = ItemStatus {
            withdrawn: 1,
            lost: 1,
            damaged: 1,
            ..ItemStatus::default()
        };
        assert_eq!(withdrawn.signal(), ShelfSignal::Withdrawn);
    }

    #[test]
    fn a_loan_then_the_status_then_the_movement_give_the_signal() {
        use crate::catalog::Movement::{InTransit, OnHoldShelf, Shelved};
        let ok = ItemStatus::default();
        let local = ItemStatus {
            not_for_loan: 1,
            ..ItemStatus::default()
        };
        let lost = ItemStatus {
            lost: 1,
            ..ItemStatus::default()
        };
        let withdrawn = ItemStatus {
            withdrawn: 1,
            ..ItemStatus::default()
        };
        let day = LoanedUntil::Day(jiff::civil::date(2026, 12, 10));
        let cases = [
            (ok, None, Shelved, ShelfSignal::Available),
            (ok, None, OnHoldShelf, ShelfSignal::OnHold),
            (ok, None, InTransit, ShelfSignal::InTransit),
            (local, None, Shelved, ShelfSignal::NotForLoan),
            // Off its shelf, a local-use Item says where it is.
            (local, None, OnHoldShelf, ShelfSignal::OnHold),
            (local, None, InTransit, ShelfSignal::InTransit),
            (lost, None, InTransit, ShelfSignal::OutOfCirculation),
            (withdrawn, None, OnHoldShelf, ShelfSignal::Withdrawn),
            // The loan keeps the status it went out with.
            (lost, Some(day), Shelved, ShelfSignal::OnLoan),
            (ok, Some(day), InTransit, ShelfSignal::OnLoan),
            (ok, Some(LoanedUntil::Unread), Shelved, ShelfSignal::OnLoan),
        ];
        for (status, due, movement, expected) in cases {
            let view = ItemView {
                due,
                movement,
                ..item(1, "0001", status)
            };
            assert_eq!(view.signal(), expected, "{status:?} {due:?} {movement:?}");
        }
    }

    #[test]
    fn the_tally_counts_every_item_in_signal_order() {
        use crate::catalog::Movement::{InTransit, OnHoldShelf};
        let withdrawn = ItemStatus {
            withdrawn: 1,
            ..ItemStatus::default()
        };
        let ok = ItemStatus::default();
        let items = vec![
            item(1, "0001", withdrawn),
            ItemView {
                movement: OnHoldShelf,
                ..item(2, "0002", ok)
            },
            item(3, "0003", ok),
            ItemView {
                due: Some(LoanedUntil::Day(jiff::civil::date(2026, 12, 10))),
                ..item(4, "0004", ok)
            },
            item(5, "0005", ok),
            ItemView {
                movement: InTransit,
                ..item(6, "0006", ok)
            },
            item(7, "0007", ok),
        ];
        let instance = FamilyInstance {
            opac_hidden: false,
            agents: Vec::new(),
            places: Vec::new(),
            elsewhere: 0,
            hidden_by_rule: false,
            id: InstanceId(1),
            version: 1,
            title: "T".to_owned(),
            edition: None,
            place: None,
            publisher: None,
            date: None,
            extent: None,
            responsibility: None,
            series: None,
            isbn: None,
            material: Material::default(),
            items,
        };
        let row = instance_row(instance, Match::Family);
        let counted: Vec<(ShelfSignal, usize)> = row
            .signals
            .iter()
            .map(|counted| (counted.signal, counted.count))
            .collect();
        // Every Item counts, also the ones the pills leave out.
        assert_eq!(
            counted,
            [
                (ShelfSignal::Available, 3),
                (ShelfSignal::OnLoan, 1),
                (ShelfSignal::OnHold, 1),
                (ShelfSignal::InTransit, 1),
                (ShelfSignal::Withdrawn, 1),
            ]
        );
        assert_eq!((row.items, row.available, row.more_items), (7, 3, 0));
        assert!(tally(&[]).is_empty());
    }

    fn item(id: i64, inventory: &str, status: ItemStatus) -> ItemView {
        ItemView {
            holding_branch: BranchId(1),
            id: ItemId(id),
            barcode: None,
            inventory_number: Some(inventory.to_owned()),
            home_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            status,
            due: None,
            movement: crate::catalog::Movement::Shelved,
            acquired_on: None,
            source: None,
            opac_hidden: false,
            courses: Vec::new(),
            taken: Vec::new(),
        }
    }

    #[test]
    fn pills_show_available_items_first_then_by_inventory_number() {
        let lost = ItemStatus {
            lost: 1,
            ..ItemStatus::default()
        };
        let ok = ItemStatus::default();
        let instance = FamilyInstance {
            opac_hidden: false,
            agents: Vec::new(),
            places: Vec::new(),
            elsewhere: 0,
            hidden_by_rule: false,
            id: InstanceId(1),
            version: 1,
            title: "T".to_owned(),
            edition: None,
            place: None,
            publisher: None,
            date: None,
            extent: None,
            responsibility: None,
            series: None,
            isbn: None,
            material: Material::default(),
            items: vec![
                item(1, "0005", lost),
                item(2, "0004", ok),
                item(3, "0001", lost),
                item(4, "0003", ok),
                item(5, "0002", ok),
                item(6, "0006", ok),
            ],
        };
        let row = instance_row(instance, Match::Family);
        let ids: Vec<i64> = row.pills.iter().map(|pill| pill.id.0).collect();
        assert_eq!(ids, [5, 4, 2, 6, 3, 1]);
        assert_eq!((row.items, row.available, row.more_items), (6, 4, 0));
    }

    #[test]
    fn pills_stop_at_the_canvas_limit_and_count_the_rest() {
        let instance = FamilyInstance {
            opac_hidden: false,
            agents: Vec::new(),
            places: Vec::new(),
            elsewhere: 0,
            hidden_by_rule: false,
            id: InstanceId(1),
            version: 1,
            title: "T".to_owned(),
            edition: None,
            place: None,
            publisher: None,
            date: None,
            extent: None,
            responsibility: None,
            series: None,
            isbn: None,
            material: Material::default(),
            items: (1..=14)
                .map(|n| item(n, &format!("{n:04}"), ItemStatus::default()))
                .collect(),
        };
        let row = instance_row(instance, Match::Family);
        assert_eq!(row.pills.len(), PILLS_PER_INSTANCE);
        assert_eq!(row.more_items, 14 - PILLS_PER_INSTANCE);
    }

    struct Fake(Vec<Family>);

    impl CatalogListing for Fake {
        fn families_after(
            &self,
            after: Option<&FamilyCursor>,
            limit: NonZeroUsize,
        ) -> Result<Vec<Family>, CatalogReadError> {
            Ok(self
                .0
                .iter()
                .filter(|family| after.is_none_or(|after| &family.cursor > after))
                .take(limit.get())
                .cloned()
                .collect())
        }

        fn families(&self, heads: &[FamilyHead]) -> Result<Vec<Family>, CatalogReadError> {
            Ok(heads
                .iter()
                .filter_map(|head| self.0.iter().find(|family| family.cursor.head == *head))
                .cloned()
                .collect())
        }

        /// Item 7 of Instance 70 (Work 7) has barcode `9788535910667`, which is also a
        /// valid ISBN; Instance 80 (Work 8) has ISBN 9788535902778.
        fn scanned(&self, code: ScanCode<'_>) -> Result<Option<Scanned>, CatalogReadError> {
            let owner = |work, instance, item| Scanned {
                head: FamilyHead::Work(WorkId(work)),
                instance: InstanceId(instance),
                item,
            };
            Ok(match code {
                ScanCode::Barcode("9788535910667") => Some(owner(7, 70, Some(ItemId(7)))),
                ScanCode::Isbn("9788535902778") => Some(owner(8, 80, None)),
                _ => None,
            })
        }
    }

    #[test]
    fn a_scanned_code_is_a_barcode_then_an_isbn_then_text() {
        let fake = Fake((1..=9).map(family).collect());
        let known = |work, instance, item: Option<i64>| {
            Scan::Known(Scanned {
                head: FamilyHead::Work(WorkId(work)),
                instance: InstanceId(instance),
                item: item.map(ItemId),
            })
        };
        // A barcode wins even when it is also a valid ISBN.
        assert_eq!(
            scan(&fake, " 9788535910667 ").unwrap(),
            known(7, 70, Some(7))
        );
        // ISBN-13, hyphenated, and the ISBN-10 of the same book find the Instance.
        for isbn in ["9788535902778", "978-85-359-0277-8", "8535902775"] {
            assert_eq!(scan(&fake, isbn).unwrap(), known(8, 80, None), "{isbn}");
        }
        // A valid ISBN nobody has opens a new family with its 13 digits.
        assert_eq!(
            scan(&fake, "85-359-1067-0").unwrap(),
            Scan::NewIsbn("9788535910674".to_owned())
        );
        // Wrong check digit, words, text around an ISBN, long codes: text.
        for text in [
            "9788535902779",
            "dom casmurro",
            "isbn:9788535902778",
            "9788535902778 x",
            "",
            &"1".repeat(MAX_CODE_CHARS + 1),
        ] {
            assert_eq!(scan(&fake, text).unwrap(), Scan::Text, "{text}");
        }
    }

    #[test]
    fn a_scanned_page_is_the_family_alone() {
        let fake = Fake((1..=9).map(family).collect());
        let owner = Scanned {
            head: FamilyHead::Work(WorkId(8)),
            instance: InstanceId(80),
            item: None,
        };
        let page = scanned_page(&fake, " 8535902775 ", &owner).unwrap();
        assert_eq!(page.query, "8535902775");
        assert_eq!((page.total, page.next), (1, None));
        assert_eq!(page.rows[0].cursor.head, owner.head);
    }

    fn family(n: i64) -> Family {
        Family {
            cursor: FamilyCursor {
                sort_key: format!("{n:03}"),
                head: FamilyHead::Work(WorkId(n)),
            },
            hub_title: None,
            works: Vec::new(),
        }
    }

    #[test]
    fn the_items_of_one_branch_leave_no_family_out_and_count_the_others() {
        let with = |work: i64, branches: &[i64]| {
            let mut family = work_family(work, &[work * 10]);
            family.works[0].instances[0].items = (1..)
                .zip(branches)
                .map(|(id, branch)| ItemView {
                    home_branch: BranchId(*branch),
                    ..item(id, "0001", ItemStatus::default())
                })
                .collect();
            family
        };
        let whole = Fake(vec![with(1, &[1, 2, 2]), with(2, &[2]), with(3, &[])]);
        let own = OwnItems {
            listing: &whole,
            branch: BranchId(1),
        };
        let counted = |rows: Vec<FamilyRow>| -> Vec<(usize, usize)> {
            rows.iter()
                .flat_map(|row| &row.works)
                .flat_map(|work| &work.instances)
                .map(|instance| (instance.items, instance.elsewhere))
                .collect()
        };
        let expected = [(1, 2), (0, 1), (0, 0)];
        assert_eq!(counted(browse(&own, None).unwrap().rows), expected);
        let heads = [1, 2, 3].map(|work| FamilyHead::Work(WorkId(work)));
        let rows = own.families(&heads).unwrap();
        let rows = rows.into_iter().map(|family| row(family, &[])).collect();
        assert_eq!(counted(rows), expected);
        // Without it nothing is said to be elsewhere.
        let every = counted(browse(&whole, None).unwrap().rows);
        assert_eq!(every, [(3, 0), (1, 0), (0, 0)]);
    }

    #[test]
    fn pages_follow_each_other_without_gaps_or_repeats() {
        let fake = Fake((1..=65).map(family).collect());
        let mut seen = Vec::new();
        let mut after = None;
        loop {
            let page = browse(&fake, after.as_ref()).unwrap();
            assert!(page.rows.len() <= PAGE_SIZE.get());
            seen.extend(page.rows.iter().map(|row| row.cursor.head));
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        let expected: Vec<FamilyHead> = (1..=65).map(|n| FamilyHead::Work(WorkId(n))).collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn cursor_tokens_round_trip_and_refuse_garbage() {
        let cursor = FamilyCursor {
            sort_key: "dom casmurro. 2".to_owned(),
            head: FamilyHead::Hub(HubId(7)),
        };
        assert_eq!(cursor.token(), "h7.dom casmurro. 2");
        assert_eq!(FamilyCursor::from_token(&cursor.token()), Some(cursor));
        for garbage in ["", "w", "x7.a", "w.a", "wx.a", "w7"] {
            assert_eq!(FamilyCursor::from_token(garbage), None, "{garbage}");
        }
        let long = format!("w1.{}", "a".repeat(MAX_TOKEN_CHARS));
        assert_eq!(FamilyCursor::from_token(&long), None);
    }

    struct Hits(Vec<SearchHit>);

    impl SearchIndex for Hits {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(0)
        }

        fn apply(&self, _: crate::search::IndexBatch) -> Result<(), SearchError> {
            Ok(())
        }

        fn search(
            &self,
            _: &SearchQuery<'_>,
            _: SearchScope,
            offset: usize,
            limit: usize,
        ) -> Result<crate::search::SearchResults, SearchError> {
            Ok(crate::search::SearchResults {
                total: self.0.len(),
                hits: self.0.iter().skip(offset).take(limit).cloned().collect(),
            })
        }

        fn among(
            &self,
            _: &[InstanceId],
            _: SearchScope,
            _: Option<crate::search::Sort>,
            _: usize,
            _: usize,
        ) -> Result<crate::search::SearchResults, SearchError> {
            Ok(crate::search::SearchResults {
                total: 0,
                hits: Vec::new(),
            })
        }

        fn facets(
            &self,
            _: &SearchQuery<'_>,
            _: SearchScope,
        ) -> Result<crate::search::FacetCounts, SearchError> {
            Ok(crate::search::FacetCounts::default())
        }
    }

    fn hit(instance: i64, work: i64, hub: Option<i64>) -> SearchHit {
        SearchHit {
            instance: InstanceId(instance),
            work: WorkId(work),
            hub: hub.map(HubId),
            score: 1.0,
            title: String::new(),
            main_contributor: None,
            date: None,
            material: Material::default(),
            call_number: None,
        }
    }

    #[test]
    fn a_row_keeps_every_subject_for_the_canvas_and_counts_the_ones_its_line_hides() {
        let mut family = work_family(1, &[10]);
        let headings = ["A", "B", "C", "D", "E"];
        family.works[0].subjects = headings
            .iter()
            .zip(1..)
            .map(|(heading, id)| ShownSubject {
                id: SubjectId(id),
                kind: SubjectKind::Topic,
                heading: (*heading).to_owned(),
            })
            .collect();
        let row = row(family, &[]);
        let shown: Vec<&str> = row.works[0]
            .subjects
            .iter()
            .map(|s| s.heading.as_str())
            .collect();
        assert_eq!(shown, headings);
        assert_eq!(row.works[0].more_subjects, 2);
    }

    fn work_family(work: i64, instances: &[i64]) -> Family {
        Family {
            cursor: FamilyCursor {
                sort_key: String::new(),
                head: FamilyHead::Work(WorkId(work)),
            },
            hub_title: None,
            works: vec![FamilyWork {
                id: WorkId(work),
                title: String::new(),
                main_contributor: None,
                main_agent: None,
                main_entry: false,
                main_roles: Vec::new(),
                other_agents: Vec::new(),
                classification: None,
                languages: Vec::new(),
                other_titles: Vec::new(),
                genres: Vec::new(),
                audience: None,
                summary: None,
                coverage: Vec::new(),
                subjects: Vec::new(),
                instances: instances
                    .iter()
                    .map(|id| FamilyInstance {
                        opac_hidden: false,
                        agents: Vec::new(),
                        places: Vec::new(),
                        elsewhere: 0,
                        hidden_by_rule: false,
                        id: InstanceId(*id),
                        version: 1,
                        title: String::new(),
                        edition: None,
                        place: None,
                        publisher: None,
                        date: None,
                        extent: None,
                        responsibility: None,
                        series: None,
                        isbn: None,
                        material: Material::default(),
                        items: Vec::new(),
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn hits_are_grouped_by_family_with_the_found_instances_first() {
        let index = Hits(vec![hit(12, 2, None), hit(10, 1, None), hit(13, 2, None)]);
        let listing = Fake(vec![work_family(1, &[10]), work_family(2, &[11, 12, 13])]);
        let page = search(
            &index,
            &listing,
            &SearchQuery {
                text: "  x  ",
                rows: None,
                filters: &[],
                years: None,
                sort: None,
                acquired: None,
                within: None,
            },
            0,
        )
        .unwrap();
        assert_eq!(page.query, "x");
        let heads: Vec<FamilyHead> = page.rows.iter().map(|row| row.cursor.head).collect();
        assert_eq!(
            heads,
            [FamilyHead::Work(WorkId(2)), FamilyHead::Work(WorkId(1))]
        );
        let order: Vec<(i64, Match)> = page.rows[0].works[0]
            .instances
            .iter()
            .map(|instance| (instance.id.0, instance.matched))
            .collect();
        assert_eq!(
            order,
            [(12, Match::Found), (13, Match::Found), (11, Match::Family)]
        );
        assert_eq!(page.next, None);
    }

    #[test]
    fn filters_without_words_list_what_passes_them() {
        let index = Hits(vec![hit(10, 1, None)]);
        let listing = Fake(vec![work_family(1, &[10])]);
        assert!(
            search(
                &index,
                &listing,
                &SearchQuery {
                    text: " ",
                    rows: None,
                    filters: &[],
                    years: None,
                    sort: None,
                    acquired: None,
                    within: None,
                },
                0
            )
            .unwrap()
            .rows
            .is_empty()
        );
        let filters = Filter::parse([("language", "por")]);
        let page = search(
            &index,
            &listing,
            &SearchQuery {
                text: " ",
                rows: None,
                filters: &filters,
                years: None,
                sort: None,
                acquired: None,
                within: None,
            },
            0,
        )
        .unwrap();
        assert_eq!((page.query.as_str(), page.rows.len()), ("", 1));
    }

    #[test]
    fn a_search_page_stops_before_the_family_that_does_not_fit() {
        // 31 families: the 31st hit starts the next page.
        let index = Hits((1..=31).map(|n| hit(n, n, None)).collect());
        let listing = Fake((1..=31).map(|n| work_family(n, &[n])).collect());
        let first = search(
            &index,
            &listing,
            &SearchQuery {
                text: "x",
                rows: None,
                filters: &[],
                years: None,
                sort: None,
                acquired: None,
                within: None,
            },
            0,
        )
        .unwrap();
        assert_eq!(first.rows.len(), 30);
        assert_eq!(first.next, Some(30));
        let second = search(
            &index,
            &listing,
            &SearchQuery {
                text: "x",
                rows: None,
                filters: &[],
                years: None,
                sort: None,
                acquired: None,
                within: None,
            },
            30,
        )
        .unwrap();
        assert_eq!(second.rows.len(), 1);
        assert_eq!(second.next, None);
    }

    #[test]
    fn a_full_last_page_has_no_next_page() {
        let fake = Fake((1..=30).map(family).collect());
        let page = browse(&fake, None).unwrap();
        assert_eq!(page.rows.len(), 30);
        assert_eq!(page.next, None);
    }
}
