// SPDX-License-Identifier: GPL-3.0-or-later
//! What becomes of the authorities of a harvest (docs/specs/catalog/oai-harvesting.md,
//! items 18b to 18g).
//!
//! The import of authorities takes a file whole or not at all, and never changes one that is
//! here. So each record is told apart before: new, the same, changed there, or one that
//! cannot enter, with its reason.
//!
//! Koha: `Koha::OAI::Client::Harvester::processRecord`, with `ModAuthority`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use elzevir_domain::catalog::SubjectKind;
use elzevir_marc::{MARCXML_COLLECTION_FOOTER, MARCXML_COLLECTION_HEADER};

use super::{ChangedThere, Harvested, LeftOut, Numbered};
use crate::import::authority::{self, ControlKey, Unit};
use crate::import::batches::MAX_SOURCE_MEMBERS;

/// How the authority of a number stands here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It never came.
    New,
    /// It came saying the same.
    Same,
    /// It came saying another thing.
    Changed,
}

/// Port: the authorities that came before from an origin. The store implements it.
pub trait KnownAuthorities {
    /// How the authority `unit` says stands here, and the fingerprint of what it says.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn standing(&self, origin: &str, unit: &Unit) -> Result<(Standing, String), String>;

    /// The kind of the authority of that number; none when it is not here.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn kind(&self, origin: &str, key: &ControlKey) -> Result<Option<SubjectKind>, String>;
}

/// Why the authorities of a harvest could not be told apart.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthoritiesError {
    /// Storage failed.
    #[error("storage failed: {0}")]
    Unavailable(String),
    /// More authorities that lead to each other than one file takes, or more files than one
    /// set does.
    #[error("the harvest has more authorities than one import takes; ask for one set")]
    TooLarge,
}

/// One that may enter.
struct Candidate {
    identifier: String,
    unit: Unit,
    xml: String,
}

/// Leaves in `harvested` only the authorities that can enter, tells where the others went,
/// and gives the files of MARCXML for the import. Authorities that lead to each other are in
/// the same file, because each file enters by itself.
///
/// # Errors
///
/// [`AuthoritiesError`].
pub fn sort(
    origin: &str,
    harvested: &mut Harvested,
    known: &impl KnownAuthorities,
) -> Result<Vec<String>, AuthoritiesError> {
    let mut candidates = read(origin, harvested, known)?;
    leave_unresolved(origin, &mut candidates, harvested, known)?;
    harvested.brought = candidates.len();
    harvested
        .left_out
        .sort_by_key(|(_, reason)| *reason == LeftOut::Deleted);
    files(&candidates)
}

/// The new authorities, with the others already told in `harvested`.
fn read(
    origin: &str,
    harvested: &mut Harvested,
    known: &impl KnownAuthorities,
) -> Result<Vec<Candidate>, AuthoritiesError> {
    let marcxml = std::mem::take(&mut harvested.marcxml);
    let mut numbers: BTreeSet<ControlKey> = BTreeSet::new();
    let mut candidates = Vec::new();
    for (identifier, place) in std::mem::take(&mut harvested.places) {
        let xml = marcxml.get(place).unwrap_or_default();
        let one = [MARCXML_COLLECTION_HEADER, xml, MARCXML_COLLECTION_FOOTER].concat();
        let read = authority::single(one.as_bytes()).ok();
        let Some((unit, key)) = read.and_then(|unit| unit.key.clone().map(|key| (unit, key)))
        else {
            harvested.left_out.push((identifier, LeftOut::NotAuthority));
            continue;
        };
        if !numbers.insert(key.clone()) {
            harvested.left_out.push((identifier, LeftOut::SameNumber));
            continue;
        }
        let (standing, said) = known
            .standing(origin, &unit)
            .map_err(AuthoritiesError::Unavailable)?;
        match standing {
            Standing::New => candidates.push(Candidate {
                identifier,
                unit,
                xml: xml.to_owned(),
            }),
            Standing::Same => harvested.unchanged += 1,
            Standing::Changed => {
                harvested.numbers.retain(|one| one.identifier != identifier);
                harvested.changed.push(ChangedThere {
                    numbered: Numbered {
                        identifier,
                        number: key.number,
                        agency: key.agency,
                    },
                    heading: unit.authorized.heading.clone(),
                    said,
                });
            }
        }
    }
    Ok(candidates)
}

/// The numbers `unit` leads to that the import follows, each with the kind it says of it.
fn followed(unit: &Unit) -> impl Iterator<Item = (&ControlKey, Option<SubjectKind>)> {
    unit.relations.iter().filter_map(|link| {
        let kind = link.form.as_ref().map(|form| form.kind);
        link.followed().map(|target| (target, kind))
    })
}

/// Takes out the authorities that lead to one that neither came nor is here, and then the
/// ones that lead to these.
fn leave_unresolved(
    origin: &str,
    candidates: &mut Vec<Candidate>,
    harvested: &mut Harvested,
    known: &impl KnownAuthorities,
) -> Result<(), AuthoritiesError> {
    let places = places(candidates);
    let mut leaves = vec![false; candidates.len()];
    // Who leads to each one that came.
    let mut led_by: Vec<Vec<usize>> = vec![Vec::new(); candidates.len()];
    let mut leaving = Vec::new();
    for (place, candidate) in candidates.iter().enumerate() {
        let mut resolved = true;
        for (target, said) in followed(&candidate.unit) {
            let came = places.get(target).copied();
            let kind = match came.and_then(|came| candidates.get(came)) {
                Some(target) => Some(target.unit.authorized.kind),
                None => known
                    .kind(origin, target)
                    .map_err(AuthoritiesError::Unavailable)?,
            };
            resolved &= kind.is_some_and(|kind| said.is_none_or(|said| said == kind));
            if let Some(led) = came.and_then(|came| led_by.get_mut(came)) {
                led.push(place);
            }
        }
        if !resolved {
            leaving.push(place);
        }
    }
    while let Some(place) = leaving.pop() {
        let Some(gone) = leaves.get_mut(place).filter(|gone| !**gone) else {
            continue;
        };
        *gone = true;
        leaving.extend(led_by.get(place).into_iter().flatten());
    }
    let mut leaves = leaves.into_iter();
    candidates.retain(|candidate| {
        let stays = !leaves.next().unwrap_or_default();
        if !stays {
            let identifier = candidate.identifier.clone();
            harvested.left_out.push((identifier, LeftOut::Unresolved));
        }
        stays
    });
    Ok(())
}

fn places(candidates: &[Candidate]) -> HashMap<ControlKey, usize> {
    candidates
        .iter()
        .enumerate()
        .filter_map(|(place, candidate)| Some((candidate.unit.key.clone()?, place)))
        .collect()
}

/// The files, each within what one review of authorities takes.
fn files(candidates: &[Candidate]) -> Result<Vec<String>, AuthoritiesError> {
    let frame = MARCXML_COLLECTION_HEADER.len() + MARCXML_COLLECTION_FOOTER.len();
    let mut files: Vec<(String, usize)> = Vec::new();
    for group in groups(candidates) {
        let bytes: usize = group.iter().map(|one| one.xml.len()).sum();
        if group.len() > authority::MAX_RECORDS || frame + bytes > authority::MAX_BYTES {
            return Err(AuthoritiesError::TooLarge);
        }
        let fits = files.last().is_some_and(|(file, records)| {
            records + group.len() <= authority::MAX_RECORDS
                && file.len() + bytes + MARCXML_COLLECTION_FOOTER.len() <= authority::MAX_BYTES
        });
        if !fits {
            files.push((MARCXML_COLLECTION_HEADER.to_owned(), 0));
        }
        if let Some((file, records)) = files.last_mut() {
            *records += group.len();
            file.extend(group.iter().map(|one| one.xml.as_str()));
        }
    }
    if files.len() > MAX_SOURCE_MEMBERS {
        return Err(AuthoritiesError::TooLarge);
    }
    Ok(files
        .into_iter()
        .map(|(file, _)| file + MARCXML_COLLECTION_FOOTER)
        .collect())
}

/// The authorities in groups that lead to nothing outside of them, in the order they came.
fn groups(candidates: &[Candidate]) -> Vec<Vec<&Candidate>> {
    let places = places(candidates);
    let mut heads: Vec<usize> = (0..candidates.len()).collect();
    for (place, candidate) in candidates.iter().enumerate() {
        for (target, _) in followed(&candidate.unit) {
            let Some(target) = places.get(target) else {
                continue;
            };
            let (one, other) = (head(&mut heads, place), head(&mut heads, *target));
            if let Some(late) = heads.get_mut(one.max(other)) {
                *late = one.min(other);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<&Candidate>> = BTreeMap::new();
    for (place, candidate) in candidates.iter().enumerate() {
        groups
            .entry(head(&mut heads, place))
            .or_default()
            .push(candidate);
    }
    groups.into_values().collect()
}

/// The first of the group of `place`, shortening the way there for the next who asks.
fn head(heads: &mut [usize], mut place: usize) -> usize {
    loop {
        let Some(above) = heads.get(place).copied().filter(|above| *above != place) else {
            return place;
        };
        let further = heads.get(above).copied().unwrap_or(above);
        if let Some(here) = heads.get_mut(place) {
            *here = further;
        }
        place = above;
    }
}

#[cfg(test)]
#[path = "authorities_tests.rs"]
mod tests;
