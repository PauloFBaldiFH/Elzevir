// SPDX-License-Identifier: GPL-3.0-or-later
//! Link rehearsal of a version 3 recipe ("Writing links", point 8).
//!
//! Each link mapping is counted while its members are read: the subject
//! shape row by row, the N:1 and N:N shapes by holding the authority rows'
//! checks and the references to them until every member is read. No heading
//! goes near the catalog; the write preview reads catalog evidence.
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use super::{Budget, Key, RehearsalError, Target, Tuple, values};
use crate::import::recipe::links::{LinkKind, LinkMapping, LinkRelator, LinkShape};
use crate::import::recipe::{Column, Recipe};

/// Longest control number an identifier cell may hold, in characters.
pub const MAX_CONTROL_NUMBER_CHARS: usize = 64;

/// Why a link row is refused before the catalog is read.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkRefusal {
    /// A `kind` value the recipe's map lacks, or no value at all.
    UnknownKind,
    /// A reference that points to no row.
    DanglingReference,
    /// An identifier that is neither an `http(s)` IRI nor a control number.
    BadIdentifier,
    /// A `kind`, `relator` or `identifier` cell whose values cannot be
    /// paired with the headings, or more than one heading in a row that
    /// gives one link.
    Unpaired,
}

/// The first refused link row of a mapping.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedLink {
    /// 1-based member the row belongs to.
    pub member: usize,
    /// Logical row of that member, counting the header as 1.
    pub row: u64,
    /// Why it is refused.
    pub reason: LinkRefusal,
}

/// Counts for one link mapping.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkCount {
    /// 1-based place in `mapping.links`.
    pub index: usize,
    /// Links the mapping gives, refused ones left out.
    pub links: u64,
    /// Blank headings, which give no link.
    pub blank: u64,
    /// Refused link rows.
    pub refused: u64,
    /// The first refused link row, in the order the titles' links are read.
    pub first_refused: Option<RefusedLink>,
}

impl LinkCount {
    fn refuse(&mut self, member: usize, row: u64, reason: LinkRefusal) {
        self.refused += 1;
        self.first_refused.get_or_insert(RefusedLink {
            member,
            row,
            reason,
        });
    }

    fn add(&mut self, check: Check, member: usize, row: u64) {
        match check {
            Check::Blank => self.blank += 1,
            Check::Links(count) => self.links += count,
            Check::Refused(reason) => self.refuse(member, row, reason),
        }
    }
}

/// What one row gives a mapping, judged from its own cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    /// The heading is blank.
    Blank,
    /// The row gives this many links.
    Links(u64),
    /// The row is refused.
    Refused(LinkRefusal),
}

/// A reference to an authority row, waiting until every member is read.
struct Pending {
    /// Row of the referring member.
    row: u64,
    /// N:N: the junction row's reference to the subject.
    subject: Option<Tuple>,
    /// The reference to the authority row.
    authority: Tuple,
    /// The check of the junction row's own cells.
    local: Check,
}

/// One link mapping while the members are read.
pub(super) struct Plan<'r> {
    link: &'r LinkMapping,
    shape: LinkShape,
    subject: usize,
    subject_key: &'r [usize],
    /// The member that refers to the authority member: the subject (N:1) or
    /// the junction (N:N).
    from: usize,
    /// Columns of `from` that refer to the authority member.
    to_authority: &'r [usize],
    /// N:N: columns of the junction that refer to the subject.
    to_subject: &'r [usize],
    authority_key: &'r [usize],
    count: LinkCount,
    authorities: HashMap<Tuple, (u64, Check)>,
    pending: Vec<Pending>,
}

/// One plan per link mapping, in mapping order.
pub(super) fn plans(recipe: &Recipe) -> Vec<Plan<'_>> {
    let subject = recipe.mapping.subject;
    recipe
        .links()
        .iter()
        .enumerate()
        .map(|(offset, link)| {
            let shape = recipe.link_shape(link);
            let from = match shape {
                LinkShape::Junction { via } => via,
                LinkShape::Subject | LinkShape::ToOne => subject,
            };
            Plan {
                link,
                shape,
                subject,
                subject_key: primary_key(recipe, subject),
                from,
                to_authority: reference(recipe, from, link.member),
                to_subject: reference(recipe, from, subject),
                authority_key: primary_key(recipe, link.member),
                count: LinkCount {
                    index: offset + 1,
                    links: 0,
                    blank: 0,
                    refused: 0,
                    first_refused: None,
                },
                authorities: HashMap::new(),
                pending: Vec::new(),
            }
        })
        .collect()
}

fn primary_key(recipe: &Recipe, number: usize) -> &[usize] {
    number
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .and_then(|member| member.primary_key.as_deref())
        .unwrap_or_default()
}

/// Columns of `from`'s single foreign key to `to`'s primary key; none when
/// the shape does not use one.
fn reference(recipe: &Recipe, from: usize, to: usize) -> &[usize] {
    let primary = primary_key(recipe, to);
    if from == to || primary.is_empty() {
        return &[];
    }
    from.checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .and_then(|member| {
            member
                .foreign_keys
                .iter()
                .flatten()
                .find(|reference| reference.member == to && reference.key == primary)
        })
        .map_or(&[], |reference| reference.columns.as_slice())
}

/// A key tuple of these positions, or `None` when it is blank or there are
/// no positions.
fn tuple(positions: &[usize], columns: &[Column], cells: &[String]) -> Option<Tuple> {
    if positions.is_empty() {
        return None;
    }
    Key { positions }.tuple(columns, cells)
}

/// Counts one row of member `number` for every mapping that reads it.
pub(super) fn observe(
    plans: &mut [Plan<'_>],
    number: usize,
    row: u64,
    columns: &[Column],
    cells: &[String],
    budget: &mut Budget,
) -> Result<(), RehearsalError> {
    for plan in plans {
        plan.observe(number, row, columns, cells, budget)?;
    }
    Ok(())
}

impl Plan<'_> {
    fn observe(
        &mut self,
        number: usize,
        row: u64,
        columns: &[Column],
        cells: &[String],
        budget: &mut Budget,
    ) -> Result<(), RehearsalError> {
        if self.shape == LinkShape::Subject {
            if number == self.subject {
                let check = check(self.link, number, true, columns, cells);
                self.count.add(check, number, row);
            }
            return Ok(());
        }
        if number == self.from
            && let Some(authority) = tuple(self.to_authority, columns, cells)
        {
            let (subject, local) = match self.shape {
                LinkShape::Junction { .. } => match tuple(self.to_subject, columns, cells) {
                    Some(subject) => (
                        Some(subject),
                        check(self.link, number, false, columns, cells),
                    ),
                    // A junction row with a blank reference links no title.
                    None => return Ok(()),
                },
                LinkShape::Subject | LinkShape::ToOne => (None, Check::Links(1)),
            };
            budget.take()?;
            self.pending.push(Pending {
                row,
                subject,
                authority,
                local,
            });
        }
        if number == self.link.member
            && let Some(key) = tuple(self.authority_key, columns, cells)
        {
            budget.take()?;
            // A duplicate key is reported by the key counts; the first row
            // stands for it here.
            self.authorities
                .entry(key)
                .or_insert_with(|| (row, check(self.link, number, false, columns, cells)));
        }
        Ok(())
    }

    fn resolve(mut self, seen: &BTreeMap<Target<'_>, HashSet<Tuple>>) -> LinkCount {
        let subjects = seen.get(&(self.subject, self.subject_key));
        for pending in std::mem::take(&mut self.pending) {
            let missing_subject = pending
                .subject
                .is_some_and(|subject| !subjects.is_some_and(|seen| seen.contains(&subject)));
            let Some(&(authority_row, authority)) = self
                .authorities
                .get(&pending.authority)
                .filter(|_| !missing_subject)
            else {
                self.count
                    .refuse(self.from, pending.row, LinkRefusal::DanglingReference);
                continue;
            };
            if let Check::Refused(reason) = pending.local {
                self.count.refuse(self.from, pending.row, reason);
                continue;
            }
            self.count.add(authority, self.link.member, authority_row);
        }
        self.count
    }
}

/// Counts for every mapping, once every member is read.
pub(super) fn resolve(
    plans: Vec<Plan<'_>>,
    seen: &BTreeMap<Target<'_>, HashSet<Tuple>>,
) -> Vec<LinkCount> {
    plans.into_iter().map(|plan| plan.resolve(seen)).collect()
}

/// Judges the cells of member `number` that `link` names. `split` is true on
/// the subject member, where each heading part is one link.
fn check(
    link: &LinkMapping,
    number: usize,
    split: bool,
    columns: &[Column],
    cells: &[String],
) -> Check {
    let read = |column: usize| -> Vec<String> {
        column
            .checked_sub(1)
            .and_then(|index| Some(values(columns.get(index)?, cells.get(index)?)))
            .unwrap_or_default()
    };
    let parts = if link.member == number {
        let headings = read(link.heading);
        if headings.is_empty() {
            return Check::Blank;
        }
        if !split && headings.len() > 1 {
            return Check::Refused(LinkRefusal::Unpaired);
        }
        headings.len()
    } else {
        1
    };
    let kind = match &link.kind {
        Some(LinkKind::Column(kind)) if kind.member == number => {
            Some((read(kind.column), &kind.values))
        }
        _ => None,
    };
    let relator = match &link.relator {
        Some(LinkRelator::Column(relator)) if relator.member == number => read(relator.column),
        _ => Vec::new(),
    };
    let identifier = link
        .identifier
        .filter(|identifier| identifier.member == number)
        .map(|identifier| read(identifier.column))
        .unwrap_or_default();
    let paired = |list: &[String]| list.len() <= 1 || list.len() == parts;
    if !paired(&relator)
        || !paired(&identifier)
        || kind.as_ref().is_some_and(|(list, _)| !paired(list))
    {
        return Check::Refused(LinkRefusal::Unpaired);
    }
    if kind.is_some_and(|(list, map)| list.is_empty() || list.iter().any(|v| !map.contains_key(v)))
    {
        return Check::Refused(LinkRefusal::UnknownKind);
    }
    if identifier.iter().any(|value| !valid_identifier(value)) {
        return Check::Refused(LinkRefusal::BadIdentifier);
    }
    Check::Links(parts as u64)
}

/// Whether `value` is an `http` or `https` IRI, or a control number of at
/// most [`MAX_CONTROL_NUMBER_CHARS`] printable characters.
#[must_use]
pub fn valid_identifier(value: &str) -> bool {
    match value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    {
        Some(rest) => {
            !rest.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        }
        None => {
            (1..=MAX_CONTROL_NUMBER_CHARS).contains(&value.chars().count())
                && !value.chars().any(char::is_control)
        }
    }
}
