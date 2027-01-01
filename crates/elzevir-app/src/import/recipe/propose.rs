// SPDX-License-Identifier: GPL-3.0-or-later
//! A first recipe for a verified batch, built from its headers and the key
//! candidates of key discovery version 3 and the keys its source declares.
//!
//! The proposal writes structure only. Every mapping decision starts
//! `pending`, and suggestions from evidence and the thesaurus stay beside
//! the recipe, never inside it, so nothing reaches the catalog until a
//! person decides each column.
use std::collections::BTreeMap;

use serde::Serialize;

use super::{
    Chosen, Decision, ForeignKey, KeyProblem, MAX_FOREIGN_KEYS, Member, PENDING, Recipe,
    RecipeError,
    convert::{Staged, member, recipe},
};
use crate::import::{
    declared_keys::MemberReference,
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

/// The keys that the source declares for one proposal member (ADR 0047).
#[derive(Debug, Clone, Default)]
pub struct Declared {
    /// Its primary key.
    pub primary: Option<Vec<usize>>,
    /// Its foreign keys, in proposal numbering.
    pub foreign: Vec<MemberReference>,
    /// Its columns with lists, by position.
    pub lists: Vec<usize>,
    /// What stands between the values of a list.
    pub separator: Option<char>,
}

/// A foreign key of the draft that the source declares.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct DeclaredReference {
    /// One-based child member.
    pub member: usize,
    /// Child positions, in comparison order.
    pub columns: Vec<usize>,
    /// What it refers to.
    #[serde(flatten)]
    pub reference: ParentKey,
}

/// A key of a parent member.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ParentKey {
    /// One-based parent member.
    pub parent: usize,
    /// Parent positions, aligned with the child's columns.
    pub key: Vec<usize>,
}

/// A child key whose declared parent is not the one its values point to, or
/// that is declared for several parents. None is written until chosen.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    /// One-based child member.
    pub member: usize,
    /// Child positions, in comparison order.
    pub columns: Vec<usize>,
    /// The parents that the source declares.
    pub declared: Vec<ParentKey>,
    /// The `candidate` parents of key discovery, with their evidence.
    pub inferred: Vec<Alternative>,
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
    /// Primary keys of the draft that the source declares.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declared_primary: Vec<PrimaryCandidate>,
    /// Foreign keys of the draft that the source declares.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declared: Vec<DeclaredReference>,
    /// Child keys on which the source and its values differ.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub disagreements: Vec<Disagreement>,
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
        }) || self.disagreements.iter().any(|differing| {
            differing.member == choice.member
                && differing.columns == choice.columns
                && (differing
                    .declared
                    .iter()
                    .any(|parent| parent.parent == choice.parent && parent.key == choice.key)
                    || differing
                        .inferred
                        .iter()
                        .any(|option| option.parent == choice.parent && option.key == choice.key))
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

/// What says that one child key refers to a parent.
#[derive(Default)]
struct Found {
    declared: Vec<ForeignKey>,
    inferred: Vec<ForeignKey>,
}

/// The references of the proposal, by child member and columns.
type References = BTreeMap<(usize, Vec<usize>), Found>;

fn references(declared: &[Declared], candidates: &[&Pair]) -> References {
    let mut references = References::new();
    let mut add = |member: usize, reference: ForeignKey, stated: bool| {
        let found = references
            .entry((member, reference.columns.clone()))
            .or_default();
        let list = if stated {
            &mut found.declared
        } else {
            &mut found.inferred
        };
        if !list.contains(&reference) {
            list.push(reference);
        }
    };
    let reference = |columns, member, key| ForeignKey {
        columns,
        member,
        key,
        orphans: None,
        chosen: None,
    };
    for (index, member) in declared.iter().enumerate() {
        for MemberReference {
            columns,
            member,
            key,
        } in member.foreign.clone()
        {
            add(index + 1, reference(columns, member, key), true);
        }
    }
    for pair in candidates {
        let columns = pair.child.components().collect();
        let key = pair.parent.components().collect();
        add(
            pair.child.member,
            reference(columns, pair.parent.member, key),
            false,
        );
    }
    references
}

/// What a proposal writes and what it leaves to the operator.
#[derive(Default)]
struct Settled {
    unwritten: Vec<Unwritten>,
    declared: Vec<DeclaredReference>,
    disagreements: Vec<Disagreement>,
}

/// Writes the references that nothing contradicts into `members`.
fn settle(
    members: &mut [Member],
    references: References,
    inventories: &[Inventory],
) -> Result<Settled, RecipeError> {
    let mut settled = Settled::default();
    for ((child, columns), found) in references {
        let (reference, stated) = match (found.declared.as_slice(), found.inferred.as_slice()) {
            ([only], inferred) if inferred.is_empty() || inferred.contains(only) => (only, true),
            ([], [only]) => (only, false),
            ([], _) => {
                settled.unwritten.push(Unwritten {
                    member: child,
                    columns,
                    reason: Left::SeveralParents,
                });
                continue;
            }
            _ => {
                settled
                    .disagreements
                    .push(disagreement(child, columns, &found, inventories));
                continue;
            }
        };
        let member = child
            .checked_sub(1)
            .and_then(|index| members.get_mut(index))
            .ok_or(RecipeError::MissingMember { member: child })?;
        if member.foreign_keys.as_ref().map_or(0, Vec::len) >= MAX_FOREIGN_KEYS {
            settled.unwritten.push(Unwritten {
                member: child,
                columns,
                reason: Left::Limit,
            });
            continue;
        }
        if stated {
            settled.declared.push(DeclaredReference {
                member: child,
                columns,
                reference: parent_key(reference),
            });
        }
        member
            .foreign_keys
            .get_or_insert_with(Vec::new)
            .push(reference.clone());
    }
    Ok(settled)
}

fn parent_key(reference: &ForeignKey) -> ParentKey {
    ParentKey {
        parent: reference.member,
        key: reference.key.clone(),
    }
}

fn disagreement(
    member: usize,
    columns: Vec<usize>,
    found: &Found,
    inventories: &[Inventory],
) -> Disagreement {
    let inferred = inventories
        .iter()
        .flat_map(|inventory| &inventory.pairs)
        .filter(|pair| pair.child.member == member && pair.child.components().eq(columns.clone()))
        .map(alternative)
        .filter(|option| {
            found
                .inferred
                .iter()
                .any(|reference| reference.member == option.parent && reference.key == option.key)
        })
        .collect();
    Disagreement {
        member,
        columns,
        declared: found.declared.iter().map(parent_key).collect(),
        inferred,
    }
}

/// [`propose_declared`] for a source that declares no key.
/// # Errors
/// As [`propose_declared`].
pub fn propose(
    staged: &[Staged<'_>],
    inventories: &[Inventory],
    subject: usize,
) -> Result<Proposal, RecipeError> {
    propose_declared(staged, inventories, &[], subject)
}

/// Proposes a draft for the members of one verified batch, in manifest
/// order, from the inventories that key discovery wrote for them and the
/// keys that their source declares, one [`Declared`] per member.
///
/// Only declared keys and `candidate` pairs become structure: a pair that is
/// ambiguous, incompatible or unmapped is evidence for the operator. A
/// `candidate_with_orphans` pair is listed in `with_orphans` and never
/// preselected (ADR 0022). A child key whose declared parent is not among
/// its `candidate` ones is listed in `disagreements` and not written (ADR
/// 0047). `subject` is the one-based member whose rows describe the catalog.
/// # Errors
/// Refuses an inventory from another key discovery version, and any draft
/// that fails the recipe's own validation, such as a pair naming a member
/// outside the batch or a subject out of range.
pub fn propose_declared(
    staged: &[Staged<'_>],
    inventories: &[Inventory],
    declared: &[Declared],
    subject: usize,
) -> Result<Proposal, RecipeError> {
    if inventories
        .iter()
        .any(|inventory| inventory.version != pass::VERSION)
    {
        return Err(RecipeError::Engine);
    }
    let candidates: Vec<&Pair> = inventories
        .iter()
        .flat_map(|inventory| &inventory.pairs)
        .filter(|pair| matches!(pair.assessment, Assessment::Candidate))
        .collect();
    let references = references(declared, &candidates);
    let mut alternatives = alternatives(inventories);
    // The source already says what these refer to.
    alternatives.retain(|key| {
        references
            .get(&(key.member, key.columns.clone()))
            .is_none_or(|found| found.declared.is_empty())
    });
    let mut members: Vec<_> = staged.iter().map(member).collect();
    let mut declared_primary = Vec::new();
    for (index, (member, keys)) in members.iter_mut().zip(declared).enumerate() {
        for column in &mut member.columns {
            if keys.lists.contains(&column.position) {
                column.separator = keys.separator;
            }
        }
        member.primary_key.clone_from(&keys.primary);
        declared_primary.extend(keys.primary.clone().map(|columns| PrimaryCandidate {
            member: index + 1,
            columns,
        }));
    }
    let settled = settle(&mut members, references, inventories)?;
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
        .filter(|candidate| !declared_primary.contains(candidate))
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
        unwritten: settled.unwritten,
        with_orphans: with_orphans(inventories),
        alternatives,
        declared_primary,
        declared: settled.declared,
        disagreements: settled.disagreements,
    })
}

fn alternative(pair: &Pair) -> Alternative {
    Alternative {
        parent: pair.parent.member,
        key: pair.parent.components().collect(),
        matched: pair.matched,
        orphans: pair.orphans,
        orphan_values: pair.orphan_values,
        weight: pair.weight,
        cardinality: pair.cardinality,
        competing: pair.competing,
    }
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
        let option = alternative(pair);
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
