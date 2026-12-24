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
    Chosen, Decision, ForeignKey, KeyProblem, MAX_FOREIGN_KEYS, PENDING, Recipe, RecipeError,
    convert::{Staged, member, recipe},
};
use crate::import::{
    evidence::keys::{Assessment, Inventory, Pair, pass},
    relations::Cardinality,
};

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

/// One parent that an ambiguous child key may refer to, with the
/// inventory's own evidence (ADR 0036, spec "Choosing among alternatives").
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Alternative {
    /// One-based parent member.
    pub parent: usize,
    /// Parent positions, aligned with the child's columns.
    pub key: Vec<usize>,
    /// Child rows whose value one parent row holds.
    pub matched: u64,
    /// Child rows whose value no parent holds.
    pub orphans: u64,
    /// Distinct child values no parent holds.
    pub orphan_values: u64,
    /// Overlap weight in centibits, when the pair was weighed.
    pub weight: Option<u64>,
    /// Cardinality, when the parent key is unique.
    pub cardinality: Option<Cardinality>,
    /// Whether other parents hold the same values.
    pub competing: bool,
}

/// A child key that key discovery left ambiguous, with every parent it may
/// refer to, heaviest first. Nothing of it is written until chosen. Keys
/// marked `sole` come first (ADR 0037, rule 2).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Alternatives {
    /// One-based child member.
    pub member: usize,
    /// Child positions, in comparison order.
    pub columns: Vec<usize>,
    /// Child rows with a nonblank reference.
    pub nonblank: u64,
    /// Distinct nonblank child values.
    pub distinct: u64,
    /// One option and no competing parent: a single yes or no for the
    /// operator, such as a one-to-one reference. It does not say the
    /// option is right.
    pub sole: bool,
    /// The parents on offer.
    pub options: Vec<Alternative>,
}

/// The operator's choice of one offered parent for one child key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// One-based child member.
    pub member: usize,
    /// Child positions, as offered.
    pub columns: Vec<usize>,
    /// One-based parent member.
    pub parent: usize,
    /// Parent positions, as offered.
    pub key: Vec<usize>,
}

impl std::str::FromStr for Choice {
    type Err = String;

    /// Reads `member:column[+column...]=member:column[+column...]`, the
    /// child key and then the parent key, in proposal numbering.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let side = |side: &str| -> Option<(usize, Vec<usize>)> {
            let (member, columns) = side.split_once(':')?;
            let columns = columns
                .split('+')
                .map(|column| column.parse().ok())
                .collect::<Option<Vec<usize>>>()?;
            Some((member.parse().ok()?, columns))
        };
        let parsed = text
            .split_once('=')
            .and_then(|(child, parent)| Some((side(child)?, side(parent)?)));
        let Some(((member, columns), (parent, key))) = parsed else {
            return Err("a choice is CHILD=PARENT, each member:column[+column]".into());
        };
        Ok(Self {
            member,
            columns,
            parent,
            key,
        })
    }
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
    /// Ambiguous child keys and their parents, for the operator to choose.
    pub alternatives: Vec<Alternatives>,
}

impl Proposal {
    /// Writes one offered primary key into the draft.
    /// # Errors
    /// Refuses a key that was not offered, or one that makes the draft
    /// invalid, and leaves the draft as it was.
    pub fn keep_primary(&mut self, candidate: &PrimaryCandidate) -> Result<(), RecipeError> {
        let refused = RecipeError::Key {
            member: candidate.member,
            problem: KeyProblem::Primary,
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

    /// Writes one offered alternative into the draft as a foreign key
    /// marked as chosen by a person.
    /// # Errors
    /// Refuses a reference that was not offered, a second reference for a
    /// child key already chosen, and one that makes the draft invalid, such
    /// as a member past its limit of foreign keys; the draft stays as it was.
    pub fn choose(&mut self, choice: &Choice) -> Result<(), RecipeError> {
        let refused = |problem| RecipeError::Key {
            member: choice.member,
            problem,
        };
        let offered = self.alternatives.iter().any(|alternatives| {
            alternatives.member == choice.member
                && alternatives.columns == choice.columns
                && alternatives
                    .options
                    .iter()
                    .any(|option| option.parent == choice.parent && option.key == choice.key)
        });
        if !offered {
            return Err(refused(KeyProblem::NotOffered));
        }
        let mut draft = self.recipe.clone();
        let Some(member) = choice
            .member
            .checked_sub(1)
            .and_then(|index| draft.source.members.get_mut(index))
        else {
            return Err(refused(KeyProblem::NotOffered));
        };
        let foreign = member.foreign_keys.get_or_insert_with(Vec::new);
        if foreign
            .iter()
            .any(|reference| reference.columns == choice.columns)
        {
            return Err(refused(KeyProblem::AlreadyChosen));
        }
        foreign.push(ForeignKey {
            columns: choice.columns.clone(),
            member: choice.parent,
            key: choice.key.clone(),
            orphans: None,
            chosen: Some(Chosen::Person),
        });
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
    let alternatives = alternatives(inventories);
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
            chosen: None,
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
        alternatives,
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

/// Child keys whose pairs are all `ambiguous`, each with its parents, the
/// heaviest first (ADR 0036). A key with a `candidate` or a
/// `candidate_with_orphans` pair already has its proposal elsewhere.
fn alternatives(inventories: &[Inventory]) -> Vec<Alternatives> {
    let pairs = || inventories.iter().flat_map(|inventory| &inventory.pairs);
    let child = |pair: &Pair| {
        (
            pair.child.member,
            pair.child.components().collect::<Vec<_>>(),
        )
    };
    let settled: Vec<_> = pairs()
        .filter(|pair| {
            matches!(
                pair.assessment,
                Assessment::Candidate | Assessment::CandidateWithOrphans
            )
        })
        .map(child)
        .collect();
    let mut keys: BTreeMap<(usize, Vec<usize>), Alternatives> = BTreeMap::new();
    for pair in pairs().filter(|pair| matches!(pair.assessment, Assessment::Ambiguous)) {
        let (member, columns) = child(pair);
        if settled.iter().any(|(m, c)| *m == member && *c == columns) {
            continue;
        }
        let option = Alternative {
            parent: pair.parent.member,
            key: pair.parent.components().collect(),
            matched: pair.matched,
            orphans: pair.orphans,
            orphan_values: pair.orphan_values,
            weight: pair.weight,
            cardinality: pair.cardinality,
            competing: pair.competing,
        };
        let entry = keys
            .entry((member, columns.clone()))
            .or_insert_with(|| Alternatives {
                member,
                columns,
                nonblank: pair.child.rows.saturating_sub(pair.child.blank),
                distinct: pair.child.distinct,
                sole: false,
                options: Vec::new(),
            });
        if !entry
            .options
            .iter()
            .any(|known| known.parent == option.parent && known.key == option.key)
        {
            entry.options.push(option);
        }
    }
    let mut keys: Vec<_> = keys
        .into_values()
        .map(|mut alternatives| {
            alternatives.options.sort_by(|a, b| {
                b.weight
                    .cmp(&a.weight)
                    .then_with(|| (a.parent, &a.key).cmp(&(b.parent, &b.key)))
            });
            alternatives.sole =
                matches!(alternatives.options.as_slice(), [only] if !only.competing);
            alternatives
        })
        .collect();
    // Stable: member and column order within each group.
    keys.sort_by_key(|alternatives| !alternatives.sole);
    keys
}
