// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers of Instances without an ISBN, searched by title, main contributor, publisher and
//! year (docs/specs/catalog/covers.md, items 30 and 31). A cover is kept only when the
//! search finds exactly one edition that matches all four.

use std::fmt::Write as _;

use elzevir_domain::catalog::InstanceId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{FoundCover, MAX_ANSWER_BYTES, REMEMBER, RunStop, first_isbn, open_library_cover};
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
fn person_name(heading: &str) -> String {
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
fn year(date: &str) -> Option<String> {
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
}

/// `text` with every byte but ASCII letters, digits and spaces written as `%XX`, and spaces
/// as `+`, for a query string.
fn query_value(text: &str) -> String {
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

#[cfg(test)]
mod tests;
