// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers found by ISBN in outside sources (docs/specs/catalog/covers.md, items 18 to 28).
//!
//! The run is written against [`Fetch`], so the rules here never touch the network: the
//! binary gives a fetcher that paces and limits the requests, and tests give a fake.

use std::collections::BTreeMap;

use elzevir_domain::catalog::{InstanceId, isbn10, isbn13};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::covers::{CoverError, CoverSource, PreparedCover, prepare};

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
}

impl OutsideSource {
    /// Every source, in the default order.
    pub const ALL: [Self; 3] = [Self::OpenLibrary, Self::Google, Self::Amazon];

    /// The name `elzevir.toml` uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenLibrary => "open_library",
            Self::Google => "google",
            Self::Amazon => "amazon",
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
pub struct FoundCover {
    /// Its two sizes.
    pub cover: Box<PreparedCover>,
    /// Its source.
    pub source: CoverSource,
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
            Some(&number) => {
                let image = fetch.get(
                    &open_library_cover_url(number),
                    crate::content_images::MAX_IMAGE_BYTES,
                )?;
                if refused(image.status) {
                    return Err(RunStop::Refused);
                }
                (image.status == 200)
                    .then(|| prepare(&image.body).ok())
                    .flatten()
                    .map(|cover| FoundCover {
                        cover: Box::new(cover),
                        source: CoverSource::OpenLibrary {
                            cover_number: number,
                        },
                    })
            }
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

#[cfg(test)]
mod tests;
