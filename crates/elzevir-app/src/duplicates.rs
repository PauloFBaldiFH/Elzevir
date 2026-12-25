// SPDX-License-Identifier: GPL-3.0-or-later
//! Records a new one may repeat (docs/specs/catalog/record-creation.md, items 29 to 36).
//!
//! The one place the rule lives: the creation routes ask it before the command, and the
//! ISBN field asks it while the cataloguer types.

use elzevir_domain::catalog::{IdentifierKind, InstanceId, isbn13};

use crate::catalog::{CatalogReadError, CatalogReader, NewInstance, NewRecord};
use crate::instance_move::MoveWork;
use crate::listing::{CatalogListing, ScanCode, sort_key};
use crate::lone_works::{self, LoneWorkIndex};
use crate::search::{SearchIndex, SearchQuery, SearchScope};

/// Most candidates listed (item 32).
pub const MAX_CANDIDATES: usize = 5;

/// Hits read from the search before the title and author test.
const HITS: usize = 30;

/// Why a stored record is a candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Likeness {
    /// It has this ISBN, as 13 digits (item 30).
    SameIsbn(String),
    /// Its title and main contributor read as the typed ones (item 31).
    SameTitleAndAuthor,
}

/// A stored Instance the new record may repeat, or a Work that has none yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The Instance; `None` for a Work with no Instance (moving.md, item 31).
    pub instance: Option<InstanceId>,
    /// Its title, or the Work's.
    pub title: String,
    /// Its date of publication.
    pub date: Option<String>,
    /// Its Work, with the family it is listed in.
    pub work: MoveWork,
    /// Why it was found.
    pub likeness: Likeness,
}

/// What is being created: the checks differ (item 31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Creating<'a> {
    /// A new family: ISBN, then title and author.
    Family(&'a NewRecord),
    /// An Instance of a known Work, or a Work beside a stored one: ISBN only.
    Instance(&'a NewInstance),
}

/// The ports the look-up reads.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    /// ISBN match keys.
    pub listing: &'a dyn CatalogListing,
    /// The catalog's own search.
    pub index: &'a dyn SearchIndex,
    /// The Instances and Works found, as the panel names them.
    pub catalog: &'a dyn CatalogReader,
    /// The Works with no Instance (docs/specs/catalog/moving.md, item 28).
    pub lone: Option<&'a dyn LoneWorkIndex>,
}

impl Sources<'_> {
    /// The Works with no Instance that have every word of `text`.
    pub(crate) fn lone_works(self, text: &str) -> Result<Vec<MoveWork>, CatalogReadError> {
        self.lone.map_or(Ok(Vec::new()), |lone| {
            lone_works::find(lone, self.catalog, text, HITS)
        })
    }
}

/// The stored records the new one may repeat, at most [`MAX_CANDIDATES`], ISBN ones first
/// (items 30 to 32).
///
/// # Errors
///
/// When storage or the index fails.
pub fn candidates(
    sources: Sources<'_>,
    creating: Creating<'_>,
) -> Result<Vec<Candidate>, CatalogReadError> {
    let instance = match creating {
        Creating::Family(record) => &record.instance,
        Creating::Instance(instance) => instance,
    };
    let mut found = Vec::new();
    for key in isbn_keys(instance) {
        if found.len() == MAX_CANDIDATES {
            return Ok(found);
        }
        let Some(owner) = sources.listing.scanned(ScanCode::Isbn(&key))? else {
            continue;
        };
        if found
            .iter()
            .any(|c: &Candidate| c.instance == Some(owner.instance))
        {
            continue;
        }
        found.extend(named(
            sources.catalog,
            owner.instance,
            Likeness::SameIsbn(key),
        )?);
    }
    if let Creating::Family(record) = creating {
        same_work(sources, record, &mut found)?;
    }
    Ok(found)
}

/// The ISBNs of the new Instance as 13-digit keys, each once.
fn isbn_keys(instance: &NewInstance) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for identifier in &instance.identifiers {
        if identifier.kind != IdentifierKind::Isbn {
            continue;
        }
        if let Some(key) = isbn13(&identifier.value)
            && !keys.contains(&key)
        {
            keys.push(key);
        }
    }
    keys
}

/// Adds the Works the search finds with the same title and author (item 31).
fn same_work(
    sources: Sources<'_>,
    record: &NewRecord,
    found: &mut Vec<Candidate>,
) -> Result<(), CatalogReadError> {
    let contributor = main_contributor(record);
    let Some(text) = query_text(&record.work_title, contributor) else {
        return Ok(());
    };
    let hits = sources
        .index
        .search(&SearchQuery::words(&text), SearchScope::Staff, 0, HITS)
        .map_err(|error| CatalogReadError(error.0))?
        .hits;
    for hit in hits {
        if found.len() == MAX_CANDIDATES {
            break;
        }
        let known = found
            .iter()
            .any(|c| c.instance == Some(hit.instance) || c.work.id == hit.work);
        if known
            || !same_title(&record.work_title, &hit.title)
            || !same_author(contributor, hit.main_contributor.as_deref())
        {
            continue;
        }
        found.extend(named(
            sources.catalog,
            hit.instance,
            Likeness::SameTitleAndAuthor,
        )?);
    }
    for work in sources.lone_works(&text)? {
        if found.len() == MAX_CANDIDATES {
            break;
        }
        if same_title(&record.work_title, &work.title)
            && same_author(contributor, work.agent.as_deref())
        {
            found.push(Candidate {
                instance: None,
                title: work.title.clone(),
                date: None,
                work,
                likeness: Likeness::SameTitleAndAuthor,
            });
        }
    }
    Ok(())
}

/// The main entry of the new record, else its first contributor.
pub(crate) fn main_contributor(record: &NewRecord) -> Option<&str> {
    record
        .contributions
        .iter()
        .find(|contribution| contribution.primary)
        .or_else(|| record.contributions.first())
        .map(|contribution| contribution.heading.as_str())
}

fn named(
    catalog: &dyn CatalogReader,
    instance: InstanceId,
    likeness: Likeness,
) -> Result<Option<Candidate>, CatalogReadError> {
    Ok(catalog.moving_instance(instance)?.map(|stored| Candidate {
        instance: Some(instance),
        title: stored.title,
        date: stored.date,
        work: stored.from,
        likeness,
    }))
}

/// The words searched: the title proper and the heading's first name part (item 31).
/// `None` without a title.
#[must_use]
pub fn query_text(title: &str, contributor: Option<&str>) -> Option<String> {
    let proper = title_proper(title).trim();
    if sort_key(proper).is_empty() {
        return None;
    }
    let mut text = proper.to_owned();
    if let Some(surname) = contributor.map(surname).filter(|name| !name.is_empty()) {
        text.push(' ');
        text.push_str(surname);
    }
    // The search reads quotes and operators; a title is words only.
    let words: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    Some(words.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Whether two titles read the same, whole or, when one has no subtitle, up to ` : `
/// (item 31).
#[must_use]
pub fn same_title(typed: &str, found: &str) -> bool {
    let whole = sort_key(typed);
    if whole.is_empty() {
        return false;
    }
    if whole == sort_key(found) {
        return true;
    }
    let (typed_proper, typed_rest) = split_subtitle(typed);
    let (found_proper, found_rest) = split_subtitle(found);
    (typed_rest.is_none() || found_rest.is_none())
        && sort_key(typed_proper) == sort_key(found_proper)
}

/// Whether two main contributors read the same by their first name part; a side without
/// one does not tell them apart (item 31).
#[must_use]
pub fn same_author(typed: Option<&str>, found: Option<&str>) -> bool {
    match (typed, found) {
        (Some(typed), Some(found)) => sort_key(surname(typed)) == sort_key(surname(found)),
        _ => true,
    }
}

fn split_subtitle(title: &str) -> (&str, Option<&str>) {
    match title.split_once(" : ") {
        Some((proper, rest)) => (proper, Some(rest)),
        None => (title, None),
    }
}

fn title_proper(title: &str) -> &str {
    split_subtitle(title).0
}

/// The heading up to its first comma: the surname of "Assis, Machado de".
fn surname(heading: &str) -> &str {
    heading.split(',').next().unwrap_or(heading).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_takes_the_title_proper_and_the_surname_as_words() {
        assert_eq!(
            query_text(
                "Dom Casmurro : romance",
                Some("Assis, Machado de, 1839-1908")
            ),
            Some("Dom Casmurro Assis".to_owned())
        );
        assert_eq!(
            query_text("\"O\" (alienista)", None),
            Some("O alienista".to_owned())
        );
        assert_eq!(query_text(" : ", None), None);
    }

    #[test]
    fn titles_match_whole_or_up_to_the_subtitle_when_one_has_none() {
        assert!(same_title("Dom Casmurro.", "dom casmurro"));
        assert!(same_title("Dom Casmurro", "Dom Casmurro : romance"));
        assert!(same_title("Dom Casmurro : romance", "Dom Casmurro"));
        // Two volumes of one series differ after ` : `.
        assert!(!same_title(
            "Diário de um banana : dias de cão",
            "Diário de um banana : Rodrick é o cara"
        ));
        assert!(!same_title("Memórias póstumas", "Dom Casmurro"));
        assert!(!same_title("", ""));
    }

    #[test]
    fn authors_match_by_surname_and_an_absent_one_does_not_tell() {
        assert!(same_author(
            Some("Assis, Machado de"),
            Some("ASSIS, Machado de, 1839-1908")
        ));
        assert!(!same_author(
            Some("Alencar, José de"),
            Some("Assis, Machado de")
        ));
        assert!(same_author(None, Some("Assis, Machado de")));
        assert!(same_author(Some("Assis, Machado de"), None));
    }
}
