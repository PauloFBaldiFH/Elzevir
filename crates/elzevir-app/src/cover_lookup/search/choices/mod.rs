// SPDX-License-Identifier: GPL-3.0-or-later
//! "Look for covers": the covers a staff member chooses among, for an Instance the
//! automatic search left without one (docs/specs/catalog/covers.md, item 33). The
//! searches drop the publisher and the year, so the editions a strict search refuses come
//! back, those that share the publisher and year first.

use elzevir_domain::catalog::InstanceId;
use serde::Deserialize;

use super::{person_name, query_value, texts, year};
use crate::content_images::MAX_IMAGE_BYTES;
use crate::cover_lookup::{
    Fetch, FoundCover, MAX_ANSWER_BYTES, OutsideSource, RunStop, open_library_cover,
    open_library_cover_url, refused,
};
use crate::covers::{ArchiveIdentifier, CoverSource, prepare};
use crate::listing::sort_key;

/// Most covers shown to choose from (spec, item 33).
pub const MAX_CHOICES: usize = 12;

/// Most Open Library Works whose editions are read.
const WORKS: usize = 2;

/// Most editions read for one Work.
const EDITIONS: usize = 100;

/// What an Instance is looked for by: its title and contributor, with its publisher and
/// year only to put the closest editions first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceKey {
    title: String,
    author: Option<String>,
    publisher: Option<String>,
    year: Option<String>,
}

impl ChoiceKey {
    /// The key of an Instance's values; `None` without a title.
    #[must_use]
    pub fn new(
        title: &str,
        author: Option<&str>,
        publisher: Option<&str>,
        date: Option<&str>,
    ) -> Option<Self> {
        let folded = |text: Option<&str>| text.map(sort_key).filter(|text| !text.is_empty());
        let key = Self {
            title: sort_key(title),
            author: folded(author.map(person_name).as_deref()),
            publisher: folded(publisher),
            year: date.and_then(year),
        };
        (!key.title.is_empty()).then_some(key)
    }
}

/// Where a cover to choose comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceSource {
    /// An Open Library cover, by its number.
    OpenLibrary {
        /// The cover's number.
        cover_number: i64,
    },
    /// The picture of an Internet Archive item.
    InternetArchive {
        /// The item.
        identifier: ArchiveIdentifier,
    },
}

impl ChoiceSource {
    /// The value a form sends back: `ol:{number}` or `ia:{identifier}`.
    #[must_use]
    pub fn form_value(&self) -> String {
        match self {
            Self::OpenLibrary { cover_number } => format!("ol:{cover_number}"),
            Self::InternetArchive { identifier } => format!("ia:{}", identifier.as_str()),
        }
    }

    /// The source a form sent, checked again: a positive number, or an identifier the
    /// Archive allows.
    #[must_use]
    pub fn from_form(value: &str) -> Option<Self> {
        match value.split_once(':')? {
            ("ol", number) => {
                let cover_number = number.parse::<i64>().ok().filter(|number| *number > 0)?;
                Some(Self::OpenLibrary { cover_number })
            }
            ("ia", identifier) => Some(Self::InternetArchive {
                identifier: ArchiveIdentifier::parse(identifier)?,
            }),
            _ => None,
        }
    }

    /// The address of its picture, which the staff member's browser loads.
    #[must_use]
    pub fn picture_url(&self) -> String {
        match self {
            Self::OpenLibrary { cover_number } => open_library_cover_url(*cover_number),
            Self::InternetArchive { identifier } => super::internet_archive_picture_url(identifier),
        }
    }
}

/// A cover to choose, with what tells the editions apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverChoice {
    /// Where it comes from.
    pub source: ChoiceSource,
    /// The edition's title.
    pub title: String,
    /// Its publisher, when the source names one.
    pub publisher: Option<String>,
    /// Its year, when the source gives one.
    pub year: Option<String>,
}

impl CoverChoice {
    /// How close it is to `key`: 2 for the same publisher and year, 1 for one of them.
    fn closeness(&self, key: &ChoiceKey) -> u8 {
        let publisher = match (&self.publisher, &key.publisher) {
            (Some(theirs), Some(ours)) => {
                format!(" {} ", sort_key(theirs)).contains(&format!(" {ours} "))
            }
            _ => false,
        };
        let year = self.year.is_some() && self.year == key.year;
        u8::from(publisher) + u8::from(year)
    }
}

/// The Open Library search for the Works with `key`'s title and contributor.
#[must_use]
pub fn open_library_works_url(key: &ChoiceKey) -> String {
    let query = match &key.author {
        Some(author) => format!("title:\"{}\" author:\"{author}\"", key.title),
        None => format!("title:\"{}\"", key.title),
    };
    format!(
        "https://openlibrary.org/search.json?q={}&fields=key&limit={WORKS}",
        query_value(&query)
    )
}

/// The keys of the Works an Open Library search gives, each `/works/OL…W`.
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer is not a search answer.
pub fn open_library_works(body: &[u8]) -> Result<Vec<String>, RunStop> {
    #[derive(Deserialize)]
    struct Answer {
        docs: Vec<Work>,
    }
    #[derive(Deserialize)]
    struct Work {
        key: String,
    }
    let answer: Answer = serde_json::from_slice(body).map_err(|_| RunStop::Unreadable)?;
    Ok(answer
        .docs
        .into_iter()
        .map(|work| work.key)
        .filter(|key| {
            key.strip_prefix("/works/OL")
                .and_then(|rest| rest.strip_suffix('W'))
                .is_some_and(|digits| {
                    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
        .take(WORKS)
        .collect())
}

/// The address of a Work's editions.
#[must_use]
pub fn open_library_editions_url(work: &str) -> String {
    format!("https://openlibrary.org{work}/editions.json?limit={EDITIONS}")
}

/// The editions with a cover an Open Library editions answer gives.
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer is not an editions answer.
pub fn open_library_choices(body: &[u8]) -> Result<Vec<CoverChoice>, RunStop> {
    #[derive(Deserialize)]
    struct Answer {
        entries: Vec<Edition>,
    }
    #[derive(Deserialize)]
    struct Edition {
        title: Option<String>,
        #[serde(default)]
        publishers: Vec<String>,
        publish_date: Option<String>,
        covers: Option<Vec<i64>>,
    }
    let answer: Answer = serde_json::from_slice(body).map_err(|_| RunStop::Unreadable)?;
    Ok(answer
        .entries
        .into_iter()
        .filter_map(|edition| {
            // Open Library writes -1 for a cover it took down.
            let cover_number = edition.covers?.into_iter().find(|number| *number > 0)?;
            Some(CoverChoice {
                source: ChoiceSource::OpenLibrary { cover_number },
                title: edition.title.unwrap_or_default(),
                publisher: edition.publishers.into_iter().next(),
                year: edition.publish_date.as_deref().and_then(year),
            })
        })
        .collect())
}

/// The Internet Archive search for books with `key`'s title and contributor.
#[must_use]
pub fn internet_archive_choices_url(key: &ChoiceKey) -> String {
    let words: Vec<&str> = key
        .author
        .iter()
        .flat_map(|author| author.split(' '))
        .filter(|word| word.chars().count() >= 3)
        .collect();
    let creator = if words.is_empty() {
        String::new()
    } else {
        format!(" AND creator:({})", words.join(" AND "))
    };
    let query = format!("title:(\"{}\"){creator} AND mediatype:texts", key.title);
    format!(
        "https://archive.org/advancedsearch.php?q={}&fl%5B%5D=identifier&fl%5B%5D=title\
         &fl%5B%5D=publisher&fl%5B%5D=year&rows={MAX_CHOICES}&output=json",
        query_value(&query)
    )
}

/// The items an Internet Archive answer gives.
///
/// # Errors
/// [`RunStop::Unreadable`] when the answer is not a search answer.
pub fn internet_archive_choices(body: &[u8]) -> Result<Vec<CoverChoice>, RunStop> {
    #[derive(Deserialize)]
    struct Answer {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        docs: Vec<serde_json::Map<String, serde_json::Value>>,
    }
    let answer: Answer = serde_json::from_slice(body).map_err(|_| RunStop::Unreadable)?;
    Ok(answer
        .response
        .docs
        .iter()
        .filter_map(|item| {
            let identifier = texts(item.get("identifier"))
                .first()
                .and_then(|identifier| ArchiveIdentifier::parse(identifier))?;
            Some(CoverChoice {
                source: ChoiceSource::InternetArchive { identifier },
                title: texts(item.get("title"))
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
                publisher: texts(item.get("publisher")).into_iter().next(),
                year: texts(item.get("year")).first().and_then(|text| year(text)),
            })
        })
        .collect())
}

/// Asks `fetch` for `url` and gives its body, stopping on a refusal or an answer that is
/// not 200.
fn body(fetch: &mut dyn Fetch, url: &str) -> Result<Vec<u8>, RunStop> {
    let answer = fetch.get(url, MAX_ANSWER_BYTES)?;
    if refused(answer.status) {
        return Err(RunStop::Refused);
    }
    if answer.status != 200 {
        return Err(RunStop::Unreadable);
    }
    Ok(answer.body)
}

/// The covers to choose for `key` from the searching sources among `sources`, in their
/// order: those that share the publisher and the year first, then one of them, at most
/// [`MAX_CHOICES`] (spec, item 33).
///
/// # Errors
/// The [`RunStop`] of the first source that failed.
pub fn find_choices(
    fetch: &mut dyn Fetch,
    sources: &[OutsideSource],
    key: &ChoiceKey,
) -> Result<Vec<CoverChoice>, RunStop> {
    let mut choices = Vec::new();
    for source in sources {
        match source {
            OutsideSource::OpenLibrary => {
                let works = open_library_works(&body(fetch, &open_library_works_url(key))?)?;
                for work in works {
                    choices.extend(open_library_choices(&body(
                        fetch,
                        &open_library_editions_url(&work),
                    )?)?);
                }
            }
            OutsideSource::InternetArchive => {
                let url = internet_archive_choices_url(key);
                choices.extend(internet_archive_choices(&body(fetch, &url)?)?);
            }
            OutsideSource::Google | OutsideSource::Amazon => {}
        }
    }
    // A stable sort keeps the sources' order among equals.
    choices.sort_by_key(|choice| std::cmp::Reverse(choice.closeness(key)));
    choices.truncate(MAX_CHOICES);
    Ok(choices)
}

/// Fetches the chosen cover and prepares it as an upload; `None` when its picture does not
/// come or the upload rules refuse it.
///
/// # Errors
/// The [`RunStop`] when the source refused or could not be reached.
pub fn fetch_choice(
    fetch: &mut dyn Fetch,
    source: &ChoiceSource,
) -> Result<Option<FoundCover>, RunStop> {
    match source {
        ChoiceSource::OpenLibrary { cover_number } => open_library_cover(fetch, *cover_number),
        ChoiceSource::InternetArchive { identifier } => {
            let image = fetch.get(&source.picture_url(), MAX_IMAGE_BYTES)?;
            if refused(image.status) {
                return Err(RunStop::Refused);
            }
            Ok((image.status == 200)
                .then(|| prepare(&image.body).ok())
                .flatten()
                .map(|cover| FoundCover::Kept {
                    cover: Box::new(cover),
                    source: CoverSource::InternetArchive {
                        identifier: identifier.clone(),
                    },
                }))
        }
    }
}

/// The network for "Look for covers", which the binary gives the web layer.
pub trait CoverFinder: Send + Sync {
    /// The covers to choose for `key`.
    ///
    /// # Errors
    /// The [`RunStop`] of the source that failed.
    fn find(&self, key: &ChoiceKey) -> Result<Vec<CoverChoice>, RunStop>;

    /// The chosen cover, prepared.
    ///
    /// # Errors
    /// The [`RunStop`] when the source refused or could not be reached.
    fn fetch(&self, source: &ChoiceSource) -> Result<Option<FoundCover>, RunStop>;
}

/// What the staff page needs to look an Instance's covers up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceRecord {
    /// The Instance.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The heading of its Work's first primary Agent.
    pub author: Option<String>,
    /// Its publisher.
    pub publisher: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
}

impl ChoiceRecord {
    /// Its key.
    #[must_use]
    pub fn key(&self) -> Option<ChoiceKey> {
        ChoiceKey::new(
            &self.title,
            self.author.as_deref(),
            self.publisher.as_deref(),
            self.date.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests;
