// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library already has of a record found elsewhere: the Instance itself, or the
//! Works it may belong to, each with why (docs/specs/catalog/copy-cataloging.md, items 26
//! to 28). It suggests; only the cataloger links.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{InstanceId, MatchRule};

use crate::catalog::{CatalogReadError, NewRecord};
use crate::duplicates::{Sources, main_contributor, query_text, same_author, same_title};
use crate::instance_move::MoveWork;
use crate::listing::ScanCode;
use crate::matching::{identifier_key, source_control_number};
use crate::search::{SearchHit, SearchQuery, SearchScope};

/// Most Works suggested for one record.
pub const MOST_SUGGESTED: usize = 5;
/// Hits read from the search before the title and author test.
const HITS: usize = 30;
/// Codes of a language that say none: undetermined, several, no linguistic content.
const NO_LANGUAGE: [&str; 3] = ["und", "mul", "zxx"];

/// How a record found elsewhere and a stored one are tied, the strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tie {
    /// The same ISBN, ISSN, or control number from the same source: the Instance itself.
    SameInstance,
    /// The same title, main contributor and language: likely the same Work.
    SameWork,
    /// The same title and main contributor, and one of them does not say its language.
    LanguageUnsaid,
    /// The same title and main contributor in another language: another expression.
    OtherLanguage,
    /// The title alone, since one of them names no contributor.
    TitleOnly,
}

/// What the library has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InLibrary {
    /// Why it is here.
    pub tie: Tie,
    /// The Instance found, or the best one of the Work; `None` when the Work has none yet
    /// (docs/specs/catalog/moving.md, item 31).
    pub instance: Option<InstanceId>,
    /// Its title, or the Work's.
    pub title: String,
    /// Its date of publication.
    pub date: Option<String>,
    /// Its Work.
    pub work: MoveWork,
}

/// The stored Instances that `record` is, or else the Works it may belong to, the
/// strongest tie first and at most [`MOST_SUGGESTED`]. `record` comes with its source
/// record and origin, as [`crate::drafts::approved`] leaves it.
///
/// # Errors
///
/// When storage or the index fails.
pub fn in_library(
    sources: Sources<'_>,
    record: &NewRecord,
) -> Result<Vec<InLibrary>, CatalogReadError> {
    let mut found = Vec::new();
    for instance in same_instances(sources, record)? {
        found.extend(named(sources, instance, Tie::SameInstance)?);
    }
    if found.is_empty() {
        found = works(sources, record)?;
    }
    found.truncate(MOST_SUGGESTED);
    Ok(found)
}

/// The Instances with a number of `record`.
fn same_instances(
    sources: Sources<'_>,
    record: &NewRecord,
) -> Result<BTreeSet<InstanceId>, CatalogReadError> {
    let mut found = BTreeSet::new();
    let mut take = |code: ScanCode<'_>| -> Result<(), CatalogReadError> {
        found.extend(sources.listing.scanned(code)?.map(|owner| owner.instance));
        Ok(())
    };
    for identifier in &record.instance.identifiers {
        // A cancelled or wrong number is written with its kind, and has no key.
        match identifier_key(identifier.kind, &identifier.value) {
            Some(key) if key.rule == MatchRule::Isbn => take(ScanCode::Isbn(&key.key))?,
            Some(key) if key.rule == MatchRule::Issn => take(ScanCode::Issn(&key.key))?,
            _ => {}
        }
    }
    if let (Some(origin), Some((system, number))) =
        (&record.instance.origin, source_control_number(record))
    {
        take(ScanCode::Source {
            origin,
            system: &system,
            number: &number,
        })?;
    }
    Ok(found)
}

/// The Works with the title of `record`, unless another main contributor tells them apart.
fn works(sources: Sources<'_>, record: &NewRecord) -> Result<Vec<InLibrary>, CatalogReadError> {
    let contributor = main_contributor(record);
    let mut found: Vec<InLibrary> = Vec::new();
    // With the author first: a common title alone fills the hits with other books.
    let texts = [
        contributor.and(query_text(&record.work_title, contributor)),
        query_text(&record.work_title, None),
    ];
    for text in texts.into_iter().flatten() {
        let hits = sources
            .index
            .search(&SearchQuery::words(&text), SearchScope::Staff, 0, HITS)
            .map_err(|error| CatalogReadError(error.0))?
            .hits;
        for hit in hits {
            let new = !found.iter().any(|known| known.work.id == hit.work);
            if new && let Some(tie) = tie(sources, record, contributor, &hit)? {
                found.extend(named(sources, hit.instance, tie)?);
            }
        }
        for work in sources.lone_works(&text)? {
            let new = !found.iter().any(|known| known.work.id == work.id);
            if new && let Some(tie) = lone_tie(sources, record, contributor, &work)? {
                found.push(InLibrary {
                    tie,
                    instance: None,
                    title: work.title.clone(),
                    date: None,
                    work,
                });
            }
        }
    }
    found.sort_by_key(|known| known.tie);
    Ok(found)
}

/// How the Work of `hit` is tied to `record`, if it is.
fn tie(
    sources: Sources<'_>,
    record: &NewRecord,
    contributor: Option<&str>,
    hit: &SearchHit,
) -> Result<Option<Tie>, CatalogReadError> {
    let stored = hit.main_contributor.as_deref();
    if !same_title(&record.work_title, &hit.title) || !same_author(contributor, stored) {
        return Ok(None);
    }
    if contributor.is_none() || stored.is_none() {
        return Ok(Some(Tie::TitleOnly));
    }
    let Some(view) = sources.catalog.instance(hit.instance)? else {
        return Ok(None);
    };
    Ok(Some(by_language(&record.languages, &view.languages)))
}

/// How a Work with no Instance is tied to `record`, if it is.
fn lone_tie(
    sources: Sources<'_>,
    record: &NewRecord,
    contributor: Option<&str>,
    work: &MoveWork,
) -> Result<Option<Tie>, CatalogReadError> {
    let stored = work.agent.as_deref();
    if !same_title(&record.work_title, &work.title) || !same_author(contributor, stored) {
        return Ok(None);
    }
    if contributor.is_none() || stored.is_none() {
        return Ok(Some(Tie::TitleOnly));
    }
    let family = sources.listing.family_with(work.family, &[work.id])?;
    let shown = family.and_then(|family| family.works.into_iter().next());
    Ok(shown.map(|shown| by_language(&record.languages, &shown.languages)))
}

/// The tie of two Works of one title and main contributor, by the languages they state.
fn by_language(own: &[String], stored: &[String]) -> Tie {
    let (own, stored) = (said(own), said(stored));
    if own.is_empty() || stored.is_empty() {
        Tie::LanguageUnsaid
    } else if own.is_disjoint(&stored) {
        Tie::OtherLanguage
    } else {
        Tie::SameWork
    }
}

/// The languages that `codes` say.
fn said(codes: &[String]) -> BTreeSet<&str> {
    codes
        .iter()
        .map(String::as_str)
        .filter(|code| !code.is_empty() && !NO_LANGUAGE.contains(code))
        .collect()
}

fn named(
    sources: Sources<'_>,
    instance: InstanceId,
    tie: Tie,
) -> Result<Option<InLibrary>, CatalogReadError> {
    let stored = sources.catalog.moving_instance(instance)?;
    Ok(stored.map(|stored| InLibrary {
        tie,
        instance: Some(instance),
        title: stored.title,
        date: stored.date,
        work: stored.from,
    }))
}
