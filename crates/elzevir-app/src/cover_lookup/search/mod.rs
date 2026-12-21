// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers of Instances without an ISBN, searched by title, main contributor, publisher and
//! year (docs/specs/catalog/covers.md, items 30 and 31). A cover is kept only when the
//! search finds exactly one edition that matches all four.

use std::fmt::Write as _;

use elzevir_domain::catalog::InstanceId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    FoundCover, MAX_ANSWER_BYTES, OutsideSource, REMEMBER, RunStop, StoppedSources, first_isbn,
    open_library_cover,
};
use crate::covers::{ArchiveIdentifier, CoverSource, prepare};
use crate::listing::sort_key;

/// The four values an Instance is searched by, each folded to lowercase without accents
/// or punctuation (spec, item 30).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchKey {
    title: String,
    author: String,
    publisher: String,
    year: String,
}

impl SearchKey {
    /// The key of an Instance's values, or `None` when one of them is missing.
    #[must_use]
    pub fn new(title: &str, author: &str, publisher: &str, date: &str) -> Option<Self> {
        let key = Self {
            title: sort_key(title),
            author: sort_key(&person_name(author)),
            publisher: sort_key(publisher),
            year: year(date)?,
        };
        let complete = !key.title.is_empty() && !key.author.is_empty() && !key.publisher.is_empty();
        complete.then_some(key)
    }

    /// The fingerprint remembered for the search: the SHA-256 of the four folded values,
    /// so a change to any of them searches again (spec, item 30).
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let text = [&self.title, &self.author, &self.publisher, &self.year];
        let mut digest = Sha256::new();
        for value in text {
            digest.update(value.as_bytes());
            digest.update([0x1f]);
        }
        crate::content_images::hex(&digest.finalize())
    }
}

/// A heading's name as a person writes it: "Assis, Machado de, 1839-1908" becomes
/// "Machado de Assis". The parts after the second comma (dates, numbers) are dropped; a
/// heading without a comma, such as a body's name, stays as it is.
pub(crate) fn person_name(heading: &str) -> String {
    let mut parts = heading.split(',').map(str::trim);
    let surname = parts.next().unwrap_or_default();
    match parts.next() {
        Some(forenames)
            if !forenames.is_empty() && !forenames.chars().any(|c| c.is_ascii_digit()) =>
        {
            format!("{forenames} {surname}")
        }
        _ => surname.to_owned(),
    }
}

/// The first year of a publication date, such as `[1998?]` or `c2019`: four digits from
/// 1000 to 2999.
pub(crate) fn year(date: &str) -> Option<String> {
    let bytes = date.as_bytes();
    (0..bytes.len().saturating_sub(3)).find_map(|start| {
        let digits = bytes.get(start..start + 4)?;
        let before = start.checked_sub(1).and_then(|at| bytes.get(at));
        let after = bytes.get(start + 4);
        let alone =
            !before.is_some_and(u8::is_ascii_digit) && !after.is_some_and(u8::is_ascii_digit);
        let plausible = matches!(digits.first(), Some(b'1' | b'2'));
        (alone && plausible && digits.iter().all(u8::is_ascii_digit))
            .then(|| String::from_utf8_lossy(digits).into_owned())
    })
}

/// When an Instance was last searched, as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSearch {
    /// The fingerprint of the key it was searched by.
    pub fingerprint: String,
    /// When.
    pub at: Timestamp,
    /// Whether the library removed the cover the search found (spec, item 20).
    pub blocked: bool,
}

/// An Instance without a cover or an outside address, with what it is searched by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchCandidate {
    /// The Instance.
    pub instance: InstanceId,
    /// Its ISBN texts; an Instance with a valid one is looked up by it instead.
    pub isbns: Vec<String>,
    /// Its title.
    pub title: String,
    /// The heading of its Work's first primary Agent.
    pub author: Option<String>,
    /// Its publisher.
    pub publisher: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// Its last search.
    pub last: Option<LastSearch>,
}

impl SearchCandidate {
    /// The key to search the Instance by now, when it is due (spec, item 30).
    #[must_use]
    pub fn due(&self, now: Timestamp) -> Option<SearchKey> {
        if first_isbn(self.isbns.iter().map(String::as_str)).is_some() {
            return None;
        }
        let key = SearchKey::new(
            &self.title,
            self.author.as_deref()?,
            self.publisher.as_deref()?,
            self.date.as_deref()?,
        )?;
        match &self.last {
            Some(last)
                if last.fingerprint == key.fingerprint()
                    && (last.blocked || now < last.at + REMEMBER) =>
            {
                None
            }
            _ => Some(key),
        }
    }
}

/// What one search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Searched {
    /// The Instance.
    pub instance: InstanceId,
    /// The fingerprint of its key.
    pub fingerprint: String,
    /// The cover, or `None` when the search found no single edition with one.
    pub found: Option<FoundCover>,
    /// Whether a source that is on could not be asked (spec, item 20).
    #[serde(default)]
    pub partial: bool,
}

/// `text` with every byte but ASCII letters, digits and spaces written as `%XX`, and spaces
/// as `+`, for a query string.
pub(crate) fn query_value(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b' ' => encoded.push('+'),
            byte if byte.is_ascii_alphanumeric() => encoded.push(char::from(byte)),
            // Writing to a `String` cannot fail.
            byte => {
                let _written = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

/// The Open Library search for the editions that match `key` (spec, item 31). The folded
/// values hold only letters, digits and spaces, so the quotes around them stay whole.
#[must_use]
pub fn open_library_search_url(key: &SearchKey) -> String {
    let query = format!(
        "title:\"{}\" author:\"{}\" publisher:\"{}\" publish_year:{}",
        key.title, key.author, key.publisher, key.year
    );
    format!(
        "https://openlibrary.org/search.json?q={}&fields=key,editions,editions.key,\
         editions.title,editions.cover_i,editions.publisher,editions.publish_date&limit=2",
        query_value(&query)
    )
}

/// The cover number of the one edition an Open Library answer gives for `key`, when there
/// is exactly one, it has a cover, and its title, a publisher and the year of its date
/// match `key` after folding (spec, item 31 and edge case 24).
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer is not a search answer.
pub fn open_library_edition(body: &[u8], key: &SearchKey) -> Result<Option<i64>, RunStop> {
    #[derive(Deserialize)]
    struct Answer {
        docs: Vec<Work>,
    }
    #[derive(Deserialize)]
    struct Work {
        editions: Option<Editions>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Editions {
        num_found: u64,
        docs: Vec<Edition>,
    }
    #[derive(Deserialize)]
    struct Edition {
        title: Option<String>,
        cover_i: Option<i64>,
        #[serde(default)]
        publisher: Vec<String>,
        #[serde(default)]
        publish_date: Vec<String>,
    }
    let answer: Answer = serde_json::from_slice(body).map_err(|_| RunStop::Unreadable)?;
    let [work] = answer.docs.as_slice() else {
        return Ok(None);
    };
    let Some(Editions { num_found: 1, docs }) = &work.editions else {
        return Ok(None);
    };
    let [edition] = docs.as_slice() else {
        return Ok(None);
    };
    let same_title = edition
        .title
        .as_deref()
        .is_some_and(|title| sort_key(title) == key.title);
    let same_publisher = edition
        .publisher
        .iter()
        .any(|publisher| sort_key(publisher) == key.publisher);
    let same_year = edition
        .publish_date
        .iter()
        .any(|date| year(date).as_deref() == Some(key.year.as_str()));
    Ok(edition
        .cover_i
        .filter(|number| *number > 0 && same_title && same_publisher && same_year))
}

/// Searches Open Library for `key`: one search, then the cover of the edition it finds
/// (spec, item 31).
///
/// # Errors
/// The [`RunStop`] that ends the run; nothing of the batch is kept then.
pub fn open_library_search(
    fetch: &mut dyn super::Fetch,
    key: &SearchKey,
) -> Result<Option<FoundCover>, RunStop> {
    let answer = fetch.get(&open_library_search_url(key), MAX_ANSWER_BYTES)?;
    if super::refused(answer.status) {
        return Err(RunStop::Refused);
    }
    if answer.status != 200 {
        return Err(RunStop::Unreadable);
    }
    match open_library_edition(&answer.body, key)? {
        Some(number) => open_library_cover(fetch, number),
        None => Ok(None),
    }
}

/// The Internet Archive search for the books (`mediatype:texts`) that match `key`
/// (spec, item 32): the title as a phrase, every word of three letters or more of the
/// contributor and of the publisher, and the year.
#[must_use]
pub fn internet_archive_search_url(key: &SearchKey) -> String {
    let words = |text: &str| {
        text.split(' ')
            .filter(|word| word.chars().count() >= 3)
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    let mut query = format!("title:(\"{}\")", key.title);
    for (field, value) in [("creator", &key.author), ("publisher", &key.publisher)] {
        let words = words(value);
        if !words.is_empty() {
            // Writing to a `String` cannot fail.
            let _written = write!(query, " AND {field}:({words})");
        }
    }
    let _written = write!(query, " AND year:{} AND mediatype:texts", key.year);
    format!(
        "https://archive.org/advancedsearch.php?q={}&fl%5B%5D=identifier&fl%5B%5D=title\
         &fl%5B%5D=publisher&fl%5B%5D=year&rows=2&output=json",
        query_value(&query)
    )
}

/// The texts of a field the Archive gives as one string, a list of strings or a number.
pub(crate) fn texts(value: Option<&serde_json::Value>) -> Vec<String> {
    match value {
        Some(serde_json::Value::String(text)) => vec![text.clone()],
        Some(serde_json::Value::Number(number)) => vec![number.to_string()],
        Some(serde_json::Value::Array(values)) => {
            values.iter().flat_map(|value| texts(Some(value))).collect()
        }
        _ => Vec::new(),
    }
}

/// The identifier of the one item an Internet Archive answer gives for `key`, when there
/// is exactly one and its title and year equal `key`'s and one of its publishers holds
/// `key`'s publisher as whole words, since the Archive writes the place before it
/// ("São Paulo : Editora Exemplo") (spec, item 32 and edge case 25).
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer is not a search answer.
pub fn internet_archive_item(
    body: &[u8],
    key: &SearchKey,
) -> Result<Option<ArchiveIdentifier>, RunStop> {
    #[derive(Deserialize)]
    struct Answer {
        response: Response,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Response {
        num_found: u64,
        docs: Vec<serde_json::Map<String, serde_json::Value>>,
    }
    let answer: Answer = serde_json::from_slice(body).map_err(|_| RunStop::Unreadable)?;
    let (1, [item]) = (answer.response.num_found, answer.response.docs.as_slice()) else {
        return Ok(None);
    };
    let same_title = texts(item.get("title"))
        .iter()
        .any(|title| sort_key(title) == key.title);
    let same_year = texts(item.get("year"))
        .iter()
        .any(|text| year(text).as_deref() == Some(key.year.as_str()));
    let publisher = format!(" {} ", key.publisher);
    let same_publisher = texts(item.get("publisher"))
        .iter()
        .any(|text| format!(" {} ", sort_key(text)).contains(&publisher));
    Ok(texts(item.get("identifier"))
        .first()
        .and_then(|identifier| ArchiveIdentifier::parse(identifier))
        .filter(|_| same_title && same_year && same_publisher))
}

/// The address of an Internet Archive item's picture.
#[must_use]
pub fn internet_archive_picture_url(identifier: &ArchiveIdentifier) -> String {
    format!("https://archive.org/services/img/{}", identifier.as_str())
}

/// Searches the Internet Archive for `key`: one search, then the picture of the item it
/// finds, prepared as an upload; a picture refused by the upload rules is a miss
/// (spec, item 32).
///
/// # Errors
/// The [`RunStop`] that ends the run.
pub fn internet_archive_search(
    fetch: &mut dyn super::Fetch,
    key: &SearchKey,
) -> Result<Option<FoundCover>, RunStop> {
    let answer = fetch.get(&internet_archive_search_url(key), MAX_ANSWER_BYTES)?;
    if super::refused(answer.status) {
        return Err(RunStop::Refused);
    }
    if answer.status != 200 {
        return Err(RunStop::Unreadable);
    }
    let Some(identifier) = internet_archive_item(&answer.body, key)? else {
        return Ok(None);
    };
    let image = fetch.get(
        &internet_archive_picture_url(&identifier),
        crate::content_images::MAX_IMAGE_BYTES,
    )?;
    if super::refused(image.status) {
        return Err(RunStop::Refused);
    }
    Ok((image.status == 200)
        .then(|| prepare(&image.body).ok())
        .flatten()
        .map(|cover| FoundCover::Kept {
            cover: Box::new(cover),
            source: CoverSource::InternetArchive { identifier },
        }))
}

/// What a search of the sources came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOutcome {
    /// The cover, or `None` when no source that answered had one.
    pub found: Option<FoundCover>,
    /// Whether a source that is on could not be asked (spec, item 20).
    pub partial: bool,
}

/// Searches `sources` in their order for `key`, each only while no cover was found; the
/// sources that only take ISBNs are passed over (spec, item 34). A source that fails is
/// noted in `stopped` and the others go on (spec, item 23). `None` when no source answered
/// or the run's requests ended before all were asked, so the next run searches again.
pub fn search(
    fetch: &mut dyn super::Fetch,
    sources: &[OutsideSource],
    stopped: &mut StoppedSources,
    key: &SearchKey,
) -> Option<SearchOutcome> {
    let mut answered = false;
    let mut partial = false;
    for source in sources {
        let ask = match source {
            OutsideSource::OpenLibrary => open_library_search,
            OutsideSource::InternetArchive => internet_archive_search,
            OutsideSource::Google | OutsideSource::Amazon => continue,
        };
        if !stopped.asks(*source) {
            partial = true;
            continue;
        }
        match ask(fetch, key) {
            Ok(None) => answered = true,
            Ok(found) => {
                return Some(SearchOutcome {
                    found,
                    partial: false,
                });
            }
            Err(stop) => {
                stopped.note(*source, stop);
                partial = true;
            }
        }
    }
    let settled = !partial || (answered && !stopped.spent());
    settled.then_some(SearchOutcome {
        found: None,
        partial,
    })
}

/// The Instances a run may search without an ISBN.
pub trait SearchCandidates: Send + Sync {
    /// Up to `limit` Instances after `after`, in Instance order, that have no cover, no
    /// outside address, a publisher and a date.
    ///
    /// # Errors
    /// [`crate::covers::CoverError::Unavailable`] when storage fails.
    fn search_candidates(
        &self,
        after: Option<InstanceId>,
        limit: usize,
    ) -> Result<Vec<SearchCandidate>, crate::covers::CoverError>;
}

pub mod choices;

#[cfg(test)]
mod tests;
