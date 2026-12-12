// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers found by ISBN in outside sources (docs/specs/catalog/covers.md, items 18 to 28).
//!
//! The run is written against [`Fetch`], so the rules here never touch the network: the
//! binary gives a fetcher that paces and limits the requests, and tests give a fake.

use std::collections::BTreeMap;

use elzevir_domain::catalog::{InstanceId, isbn10, isbn13};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::cover_sketch::CoverSketch;
use crate::covers::{CoverError, CoverSource, PreparedCover, prepare, sketch};

/// Instances looked up together (spec, item 21).
pub const LOOKUP_BATCH: usize = 50;

/// Most requests of one run (spec, item 23).
pub const REQUESTS_PER_RUN: usize = 600;

/// How long a lookup is remembered (spec, item 20).
pub const REMEMBER: SignedDuration = SignedDuration::from_hours(30 * 24);

/// Most bytes of an API answer (spec, item 23).
pub const MAX_ANSWER_BYTES: usize = 1024 * 1024;

/// An outside source of covers (spec, item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutsideSource {
    /// Open Library: the server keeps the image.
    OpenLibrary,
    /// Google Books: the server keeps the address.
    Google,
    /// Amazon: the server keeps the address.
    Amazon,
    /// The Internet Archive, searched only for Instances without an ISBN: the server
    /// keeps the image (spec, item 32).
    InternetArchive,
}

impl OutsideSource {
    /// Every source, in the default order.
    pub const ALL: [Self; 4] = [
        Self::OpenLibrary,
        Self::Google,
        Self::Amazon,
        Self::InternetArchive,
    ];

    /// The name `elzevir.toml` uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenLibrary => "open_library",
            Self::Google => "google",
            Self::Amazon => "amazon",
            Self::InternetArchive => "internet_archive",
        }
    }

    /// The host the reader's browser loads this source's covers from, which the page
    /// security policy allows; `None` for Open Library and the Internet Archive, whose
    /// covers the server keeps (spec, item 12).
    #[must_use]
    pub const fn image_host(self) -> Option<&'static str> {
        match self {
            Self::OpenLibrary | Self::InternetArchive => None,
            Self::Google => Some("https://books.google.com"),
            Self::Amazon => Some("https://images-na.ssl-images-amazon.com"),
        }
    }

    /// The source of the addresses it gives, for the two the reader's browser loads.
    #[must_use]
    pub const fn link_source(self) -> Option<LinkSource> {
        match self {
            Self::OpenLibrary | Self::InternetArchive => None,
            Self::Google => Some(LinkSource::Google),
            Self::Amazon => Some(LinkSource::Amazon),
        }
    }

    /// The source `name` names, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == name)
    }
}

/// The ISBN Koha sends to the cover sources for one ISBN text: the text before the first
/// `|`, read as an ISBN-10 or ISBN-13, written as an ISBN-10 without hyphens, or as an
/// ISBN-13 when it starts with 979; `None` when the text is no valid ISBN (spec, item 19).
///
/// Koha: `C4::Koha::GetNormalizedISBN` and `_isbn_cleanup`.
#[must_use]
pub fn normalized_isbn(text: &str) -> Option<String> {
    let first = text.split('|').next()?;
    let isbn = isbn13(first)?;
    // 979-0 is an ISMN, a music number, which Koha does not take as an ISBN.
    if isbn.starts_with("9790") {
        return None;
    }
    if isbn.starts_with("979") {
        Some(isbn)
    } else {
        isbn10(&isbn)
    }
}

/// The first of `isbns` that is a valid ISBN, normalized (spec, item 19).
pub fn first_isbn<'a>(isbns: impl IntoIterator<Item = &'a str>) -> Option<String> {
    isbns.into_iter().find_map(normalized_isbn)
}

/// The last lookup of an Instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastLookup {
    /// The ISBN it was looked up by.
    pub isbn: String,
    /// When.
    pub at: Timestamp,
    /// Whether the library removed the cover it found (spec, item 20).
    pub blocked: bool,
}

/// An Instance without a cover that has ISBNs, as the store lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverCandidate {
    /// The Instance.
    pub instance: InstanceId,
    /// Its ISBN texts, in the order of its identifiers.
    pub isbns: Vec<String>,
    /// Its last lookup.
    pub last: Option<LastLookup>,
}

impl CoverCandidate {
    /// The ISBN to look the Instance up by now, when it is due (spec, item 20).
    #[must_use]
    pub fn due(&self, now: Timestamp) -> Option<String> {
        let isbn = first_isbn(self.isbns.iter().map(String::as_str))?;
        match &self.last {
            Some(last) if last.isbn == isbn && (last.blocked || now < last.at + REMEMBER) => None,
            _ => Some(isbn),
        }
    }
}

/// A cover a source had for an Instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FoundCover {
    /// An image the server keeps (Open Library).
    Kept {
        /// Its two sizes.
        cover: Box<PreparedCover>,
        /// Its source.
        source: CoverSource,
    },
    /// An address the reader's browser loads (Google Books or Amazon).
    Link(CoverLink),
}

/// The source of an outside address (spec, items 25 and 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LinkSource {
    /// Google Books.
    Google,
    /// Amazon.
    Amazon,
}

impl LinkSource {
    /// The name the database keeps.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Amazon => "amazon",
        }
    }
}

/// Where Google Books' cover addresses start (spec, item 25).
pub const GOOGLE_COVERS: &str = "https://books.google.com/books/content?";

/// Where Amazon's cover addresses start (spec, item 26).
pub const AMAZON_COVERS: &str = "https://images-na.ssl-images-amazon.com/images/P/";

/// Amazon's size for the record page and for lists (spec, item 27).
const AMAZON_MEDIUM: &str = ".01.MZZZZZZZ.jpg";
const AMAZON_SMALL: &str = ".01.TZZZZZZZ.jpg";

/// The address of an Instance's cover at Google Books or Amazon, which the reader's
/// browser loads; built only from an address of the source's own host, made only of the
/// characters an address of that kind has. It may carry the sketch of the picture the
/// run saw there (spec, item 29).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CoverLink {
    source: LinkSource,
    address: String,
    sketch: Option<CoverSketch>,
}

impl CoverLink {
    /// Google's `thumbnail_url`, when it is a `books.google.com/books/content` address
    /// (spec, item 25 and edge case 19).
    #[must_use]
    pub fn google(address: &str) -> Option<Self> {
        let query = address.strip_prefix(GOOGLE_COVERS)?;
        let plain = query
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.=&%".contains(&byte));
        (plain && !query.is_empty() && address.len() <= 512).then(|| Self {
            source: LinkSource::Google,
            address: address.to_owned(),
            sketch: None,
        })
    }

    /// Amazon's address of the cover of `isbn10` at the record's size (spec, item 26).
    #[must_use]
    pub fn amazon(isbn10: &str) -> Option<Self> {
        let valid = isbn10.len() == 10
            && isbn10
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'X');
        valid.then(|| Self {
            source: LinkSource::Amazon,
            address: format!("{AMAZON_COVERS}{isbn10}{AMAZON_MEDIUM}"),
            sketch: None,
        })
    }

    /// The link the database kept, checked again.
    #[must_use]
    pub fn stored(source: &str, address: &str) -> Option<Self> {
        match source {
            "google" => Self::google(address),
            "amazon" => Self::amazon(
                address
                    .strip_prefix(AMAZON_COVERS)?
                    .strip_suffix(AMAZON_MEDIUM)?,
            ),
            _ => None,
        }
    }

    /// The link with `sketch`.
    #[must_use]
    pub fn with_sketch(self, sketch: Option<CoverSketch>) -> Self {
        Self { sketch, ..self }
    }

    /// The sketch of its picture, when the run saw it (spec, item 29).
    #[must_use]
    pub const fn sketch(&self) -> Option<&CoverSketch> {
        self.sketch.as_ref()
    }

    /// Its source.
    #[must_use]
    pub const fn source(&self) -> LinkSource {
        self.source
    }

    /// The address as kept.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The address lists show: Google's `zoom=5`, Amazon's `TZZZZZZZ` (spec, item 27).
    #[must_use]
    pub fn thumbnail_url(&self) -> String {
        match self.source {
            LinkSource::Google => self.address.clone(),
            LinkSource::Amazon => self.address.replace(AMAZON_MEDIUM, AMAZON_SMALL),
        }
    }

    /// The address the record page shows: Google's `zoom=1`, Amazon's `MZZZZZZZ`
    /// (spec, item 27).
    #[must_use]
    pub fn url(&self) -> String {
        match self.source {
            LinkSource::Google => self.address.replace("zoom=5", "zoom=1"),
            LinkSource::Amazon => self.address.clone(),
        }
    }
}

/// What one lookup found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looked {
    /// The Instance.
    pub instance: InstanceId,
    /// The ISBN it was looked up by.
    pub isbn: String,
    /// The cover, or `None` when no source had one.
    pub found: Option<FoundCover>,
}

/// One answer of an outside source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The body, cut at the limit the request named.
    pub body: Vec<u8>,
}

/// Why a run stops (spec, item 23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RunStop {
    /// The source refused: 403 or 429.
    #[error("the source refused the requests")]
    Refused,
    /// The network failed, timed out, or the body passed its limit.
    #[error("the source could not be reached")]
    Unreachable,
    /// The answer could not be read.
    #[error("the source's answer could not be read")]
    Unreadable,
    /// The run used its requests.
    #[error("the run used its {REQUESTS_PER_RUN} requests")]
    Spent,
}

/// The network, paced and counted by whoever gives it.
pub trait Fetch {
    /// Gets `url`, reading at most `limit` bytes of its body.
    ///
    /// # Errors
    /// [`RunStop::Unreachable`] when the network fails, and [`RunStop::Spent`] when the
    /// run used its requests.
    fn get(&mut self, url: &str, limit: usize) -> Result<Answer, RunStop>;
}

/// The Books API address for `isbns` (spec, item 22).
#[must_use]
pub fn open_library_books_url(isbns: &[&str]) -> String {
    let keys: Vec<String> = isbns.iter().map(|isbn| format!("ISBN:{isbn}")).collect();
    format!(
        "https://openlibrary.org/api/books?bibkeys={}&jscmd=data&format=json",
        keys.join(",")
    )
}

/// The address of an Open Library cover at the medium size (spec, item 22).
#[must_use]
pub fn open_library_cover_url(number: i64) -> String {
    format!("https://covers.openlibrary.org/b/id/{number}-M.jpg")
}

/// The cover numbers a Books API answer names, by ISBN.
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer is not the API's JSON.
pub fn open_library_numbers(body: &[u8]) -> Result<BTreeMap<String, i64>, RunStop> {
    #[derive(Deserialize)]
    struct Book {
        cover: Option<Sizes>,
    }
    #[derive(Deserialize)]
    struct Sizes {
        medium: Option<String>,
    }
    let books: BTreeMap<String, Book> =
        serde_json::from_slice(body).map_err(|_| RunStop::Unreadable)?;
    Ok(books
        .into_iter()
        .filter_map(|(key, book)| {
            let isbn = key.strip_prefix("ISBN:")?.to_owned();
            let medium = book.cover?.medium?;
            let number = medium
                .strip_prefix("https://covers.openlibrary.org/b/id/")?
                .strip_suffix("-M.jpg")?
                .parse()
                .ok()?;
            Some((isbn, number))
        })
        .collect())
}

/// Status codes that stop the run (spec, item 23).
const fn refused(status: u16) -> bool {
    matches!(status, 403 | 429)
}

/// Fetches Open Library's cover `number` at the medium size and prepares it as an upload;
/// a picture the upload rules refuse, or one that does not come, is a miss (spec, item 22).
///
/// # Errors
/// The [`RunStop`] that ends the run.
fn open_library_cover(fetch: &mut dyn Fetch, number: i64) -> Result<Option<FoundCover>, RunStop> {
    let image = fetch.get(
        &open_library_cover_url(number),
        crate::content_images::MAX_IMAGE_BYTES,
    )?;
    if refused(image.status) {
        return Err(RunStop::Refused);
    }
    Ok((image.status == 200)
        .then(|| prepare(&image.body).ok())
        .flatten()
        .map(|cover| FoundCover::Kept {
            cover: Box::new(cover),
            source: CoverSource::OpenLibrary {
                cover_number: number,
            },
        }))
}

/// Looks up one batch at Open Library: one Books API request, then one request per cover
/// it names. A cover whose image is refused by the upload rules is a miss.
///
/// # Errors
/// The [`RunStop`] that ends the run; nothing of the batch is kept then.
pub fn open_library(
    fetch: &mut dyn Fetch,
    batch: &[(InstanceId, String)],
) -> Result<Vec<Looked>, RunStop> {
    let isbns: Vec<&str> = batch.iter().map(|(_, isbn)| isbn.as_str()).collect();
    let answer = fetch.get(&open_library_books_url(&isbns), MAX_ANSWER_BYTES)?;
    if refused(answer.status) {
        return Err(RunStop::Refused);
    }
    if answer.status != 200 {
        return Err(RunStop::Unreadable);
    }
    let numbers = open_library_numbers(&answer.body)?;
    let mut looked = Vec::with_capacity(batch.len());
    for (instance, isbn) in batch {
        let found = match numbers.get(isbn) {
            Some(&number) => open_library_cover(fetch, number)?,
            None => None,
        };
        looked.push(Looked {
            instance: *instance,
            isbn: isbn.clone(),
            found,
        });
    }
    Ok(looked)
}

/// The Books API address of Google for `isbns`, as Koha's script asks it (spec, item 25).
#[must_use]
pub fn google_books_url(isbns: &[&str]) -> String {
    let keys: Vec<String> = isbns.iter().map(|isbn| format!("ISBN:{isbn}")).collect();
    format!(
        "https://books.google.com/books?bibkeys={}&jscmd=viewapi",
        keys.join(",")
    )
}

/// The cover addresses a Google answer gives, by ISBN. The answer is JavaScript that
/// assigns one JSON object; an address on another host is left out (edge case 19).
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer holds no such object.
pub fn google_links(body: &[u8]) -> Result<BTreeMap<String, CoverLink>, RunStop> {
    #[derive(Deserialize)]
    struct Book {
        thumbnail_url: Option<String>,
    }
    let start = body.iter().position(|&byte| byte == b'{');
    let end = body.iter().rposition(|&byte| byte == b'}');
    let object = match (start, end) {
        (Some(start), Some(end)) if start < end => body.get(start..=end),
        _ => None,
    }
    .ok_or(RunStop::Unreadable)?;
    let books: BTreeMap<String, Book> =
        serde_json::from_slice(object).map_err(|_| RunStop::Unreadable)?;
    Ok(books
        .into_iter()
        .filter_map(|(key, book)| {
            let isbn = key.strip_prefix("ISBN:")?.to_owned();
            Some((isbn, CoverLink::google(&book.thumbnail_url?)?))
        })
        .collect())
}

/// Asks Google Books once for `batch` (spec, item 25).
///
/// # Errors
/// The [`RunStop`] that ends the run.
pub fn google(
    fetch: &mut dyn Fetch,
    batch: &[(InstanceId, String)],
) -> Result<BTreeMap<String, CoverLink>, RunStop> {
    let isbns: Vec<&str> = batch.iter().map(|(_, isbn)| isbn.as_str()).collect();
    let answer = fetch.get(&google_books_url(&isbns), MAX_ANSWER_BYTES)?;
    if refused(answer.status) {
        return Err(RunStop::Refused);
    }
    if answer.status != 200 {
        return Err(RunStop::Unreadable);
    }
    google_links(&answer.body)
}

/// Asks Amazon for the cover of `isbn`, an ISBN-10: its address when the answer is a
/// JPEG, and `None` for its blank GIF or any other answer (spec, item 26, edge case 18).
/// An ISBN-13, which has no Amazon address, asks nothing.
///
/// # Errors
/// The [`RunStop`] that ends the run.
pub fn amazon(fetch: &mut dyn Fetch, isbn: &str) -> Result<Option<CoverLink>, RunStop> {
    let Some(link) = CoverLink::amazon(isbn) else {
        return Ok(None);
    };
    let answer = fetch.get(link.address(), crate::content_images::MAX_IMAGE_BYTES)?;
    if refused(answer.status) {
        return Err(RunStop::Refused);
    }
    let jpeg = crate::content_images::ImageType::sniff(&answer.body)
        == Some(crate::content_images::ImageType::Jpeg);
    Ok((answer.status == 200 && jpeg).then(|| link.with_sketch(sketch(&answer.body))))
}

/// `link` with the sketch of its list picture, which costs one more request; a link whose
/// picture does not come is kept without one (spec, item 29).
///
/// # Errors
/// The [`RunStop`] that ends the run.
pub fn sketched(fetch: &mut dyn Fetch, link: CoverLink) -> Result<CoverLink, RunStop> {
    let answer = fetch.get(
        &link.thumbnail_url(),
        crate::content_images::MAX_IMAGE_BYTES,
    )?;
    if refused(answer.status) {
        return Err(RunStop::Refused);
    }
    let drawn = if answer.status == 200 {
        sketch(&answer.body)
    } else {
        None
    };
    Ok(link.with_sketch(drawn))
}

/// Looks one batch up in `sources`, in their order, each asked only for the Instances
/// still without a cover (spec, item 21).
///
/// # Errors
/// The [`RunStop`] that ends the run; nothing of the batch is kept then.
pub fn look_up(
    fetch: &mut dyn Fetch,
    sources: &[OutsideSource],
    batch: &[(InstanceId, String)],
) -> Result<Vec<Looked>, RunStop> {
    let mut looked: Vec<Looked> = batch
        .iter()
        .map(|(instance, isbn)| Looked {
            instance: *instance,
            isbn: isbn.clone(),
            found: None,
        })
        .collect();
    for source in sources {
        let missing: Vec<(InstanceId, String)> = looked
            .iter()
            .filter(|entry| entry.found.is_none())
            .map(|entry| (entry.instance, entry.isbn.clone()))
            .collect();
        if missing.is_empty() {
            break;
        }
        match source {
            OutsideSource::OpenLibrary => {
                let found: BTreeMap<InstanceId, FoundCover> = open_library(fetch, &missing)?
                    .into_iter()
                    .filter_map(|entry| Some((entry.instance, entry.found?)))
                    .collect();
                fill(&mut looked, |entry| found.get(&entry.instance).cloned());
            }
            OutsideSource::Google => {
                let mut links = BTreeMap::new();
                for (isbn, link) in google(fetch, &missing)? {
                    links.insert(isbn, sketched(fetch, link)?);
                }
                fill(&mut looked, |entry| {
                    links.get(&entry.isbn).cloned().map(FoundCover::Link)
                });
            }
            OutsideSource::Amazon => {
                for entry in looked.iter_mut().filter(|entry| entry.found.is_none()) {
                    entry.found = amazon(fetch, &entry.isbn)?.map(FoundCover::Link);
                }
            }
            // The Archive is searched without an ISBN only (spec, item 32).
            OutsideSource::InternetArchive => {}
        }
    }
    Ok(looked)
}

/// Gives each lookup still without a cover what `found` has for it.
fn fill(looked: &mut [Looked], found: impl Fn(&Looked) -> Option<FoundCover>) {
    for entry in looked.iter_mut().filter(|entry| entry.found.is_none()) {
        entry.found = found(entry);
    }
}

/// The Instances without a cover that have ISBNs, for the run.
pub trait CoverCandidates: Send + Sync {
    /// Up to `limit` Instances after `after`, in Instance order, that have no cover and
    /// at least one ISBN.
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn candidates(
        &self,
        after: Option<InstanceId>,
        limit: usize,
    ) -> Result<Vec<CoverCandidate>, CoverError>;
}

pub mod search;

#[cfg(test)]
mod tests;
