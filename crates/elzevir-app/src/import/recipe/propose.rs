// SPDX-License-Identifier: GPL-3.0-or-later
//! A first recipe for a verified batch, built from its headers and the key
//! candidates of key discovery version 3.
//!
//! The proposal writes structure only. Every mapping decision starts
//! `pending`, and suggestions from evidence and the thesaurus stay beside
//! the recipe, never inside it, so nothing reaches the catalog until a
//! person decides each column.
use std::collections::BTreeMap;

use serde::Serialize;

use super::{
    Decision, ForeignKey, MAX_FOREIGN_KEYS, PENDING, Recipe, RecipeError,
    convert::{Staged, member, recipe},
};
use crate::import::evidence::keys::{Assessment, Inventory, Pair, pass};

/// Why a candidate pair did not become a foreign key.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Left {
    /// The same child columns are a candidate for more than one parent.
    SeveralParents,
    /// The child member already has the most foreign keys a recipe allows.
    Limit,
}

/// A candidate pair the proposal did not write, by position only.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Unwritten {
    /// One-based child member.
    pub member: usize,
    /// Child positions, in comparison order.
    pub columns: Vec<usize>,
    /// Why it was left out.
    pub reason: Left,
}

/// A unique, nonblank parent key that the operator may keep as a primary key.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PrimaryCandidate {
    /// One-based member.
    pub member: usize,
    /// Key positions, in comparison order.
    pub columns: Vec<usize>,
}

/// A reference with orphans in the review band (ADR 0022), listed for the
/// operator and never written into the draft.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct WithOrphans {
    /// The reference as it would be declared.
    pub member: usize,
    /// Child positions, in comparison order.
    pub columns: Vec<usize>,
    /// One-based parent member.
    pub parent: usize,
    /// Parent positions, aligned with `columns`.
    pub key: Vec<usize>,
    /// Child rows whose value no parent holds.
    pub orphans: u64,
    /// Distinct child values no parent holds.
    pub orphan_values: u64,
    /// Child rows with a nonblank reference.
    pub nonblank: u64,
    /// Distinct nonblank child values.
    pub distinct: u64,
    /// First orphan row, counting the header as one.
    pub first_orphan: Option<u64>,
}

/// A proposed draft and what the operator still chooses.
#[derive(Serialize, Debug)]
pub struct Proposal {
    /// The draft, with every decision `pending`.
    pub recipe: Recipe,
    /// Keys offered as primary keys; none is written until kept.
    pub primary_candidates: Vec<PrimaryCandidate>,
    /// Candidate pairs that did not become foreign keys.
    pub unwritten: Vec<Unwritten>,
    /// References with orphans for the operator to confirm or leave out.
    pub with_orphans: Vec<WithOrphans>,
}

impl Proposal {
    /// Writes one offered primary key into the draft.
    /// # Errors
    /// Refuses a key that was not offered, or one that makes the draft
    /// invalid, and leaves the draft as it was.
    pub fn keep_primary(&mut self, candidate: &PrimaryCandidate) -> Result<(), RecipeError> {
        let refused = RecipeError::Key {
            member: candidate.member,
            problem: super::KeyProblem::Primary,
        };
        if !self.primary_candidates.contains(candidate) {
            return Err(refused);
        }
        let mut draft = self.recipe.clone();
        let Some(member) = candidate
            .member
            .checked_sub(1)
            .and_then(|index| draft.source.members.get_mut(index))
        else {
            return Err(refused);
        };
        member.primary_key = Some(candidate.columns.clone());
        draft.validate()?;
        self.recipe = draft;
        Ok(())
    }
}

/// Proposes a draft for the members of one verified batch, in manifest
/// order, from the inventories that key discovery wrote for them.
///
/// Only `candidate` pairs become structure: a pair that is ambiguous,
/// incompatible or unmapped is evidence for the operator. A
/// `candidate_with_orphans` pair is listed in `with_orphans` and never
/// preselected (ADR 0022). `subject` is
/// the one-based member whose rows describe the catalog.
/// # Errors
/// Refuses an inventory from another key discovery version, and any draft
/// that fails the recipe's own validation, such as a pair naming a member
/// outside the batch or a subject out of range.
pub fn propose(
    staged: &[Staged<'_>],
    inventories: &[Inventory],
    subject: usize,
) -> Result<Proposal, RecipeError> {
    if inventories
        .iter()
        .any(|inventory| inventory.version != pass::VERSION)
    {
        return Err(RecipeError::Engine);
    }
    let with_orphans = with_orphans(inventories);
    let candidates: Vec<&Pair> = inventories
        .iter()
        .flat_map(|inventory| &inventory.pairs)
        .filter(|pair| matches!(pair.assessment, Assessment::Candidate))
        .collect();
    let mut parents: BTreeMap<(usize, Vec<usize>), Vec<ForeignKey>> = BTreeMap::new();
    for pair in &candidates {
        let reference = ForeignKey {
            columns: pair.child.components().collect(),
            member: pair.parent.member,
            key: pair.parent.components().collect(),
            orphans: None,
        };
        let found = parents
            .entry((pair.child.member, reference.columns.clone()))
            .or_default();
        if !found.contains(&reference) {
            found.push(reference);
        }
    }
    let mut members: Vec<_> = staged.iter().map(member).collect();
    let mut unwritten = Vec::new();
    for ((child, columns), mut references) in parents {
        let reason = if references.len() > 1 {
            Some(Left::SeveralParents)
        } else {
            let foreign = child
                .checked_sub(1)
                .and_then(|index| members.get(index))
                .and_then(|member| member.foreign_keys.as_ref())
                .map_or(0, Vec::len);
            (foreign >= MAX_FOREIGN_KEYS).then_some(Left::Limit)
        };
        match (reason, references.pop()) {
            (None, Some(reference)) => {
                let Some(member) = child
                    .checked_sub(1)
                    .and_then(|index| members.get_mut(index))
                else {
                    return Err(RecipeError::MissingMember { member: child });
                };
                member
                    .foreign_keys
                    .get_or_insert_with(Vec::new)
                    .push(reference);
            }
            (reason, _) => unwritten.push(Unwritten {
                member: child,
                columns,
                reason: reason.unwrap_or(Left::SeveralParents),
            }),
        }
    }
    let mut primary_candidates: Vec<PrimaryCandidate> = candidates
        .iter()
        .filter(|pair| {
            let parent = &pair.parent;
            parent.blank == 0 && parent.partial.unwrap_or(0) == 0 && parent.distinct == parent.rows
        })
        .map(|pair| PrimaryCandidate {
            member: pair.parent.member,
            columns: pair.parent.components().collect(),
        })
        .collect();
    primary_candidates.sort_by(|a, b| (a.member, &a.columns).cmp(&(b.member, &b.columns)));
    primary_candidates.dedup();
    let width = subject
        .checked_sub(1)
        .and_then(|index| staged.get(index))
        .map_or(0, |member| member.header.len());
    let decisions = (1..=width)
        .map(|position| Decision {
            position,
            target: PENDING.to_owned(),
        })
        .collect();
    let recipe = recipe(members, subject, decisions);
    recipe.validate()?;
    Ok(Proposal {
        recipe,
        primary_candidates,
        unwritten,
        with_orphans,
    })
}

/// The `candidate_with_orphans` pairs of every inventory, for the operator.
fn with_orphans(inventories: &[Inventory]) -> Vec<WithOrphans> {
    inventories
        .iter()
        .flat_map(|inventory| &inventory.pairs)
        .filter(|pair| matches!(pair.assessment, Assessment::CandidateWithOrphans))
        .map(|pair| WithOrphans {
            member: pair.child.member,
            columns: pair.child.components().collect(),
            parent: pair.parent.member,
            key: pair.parent.components().collect(),
            orphans: pair.orphans,
            orphan_values: pair.orphan_values,
            nonblank: pair.child.rows.saturating_sub(pair.child.blank),
            distinct: pair.child.distinct,
            first_orphan: pair.first_orphan,
        })
        .collect()
}
