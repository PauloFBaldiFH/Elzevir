// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging two Works, or two Hubs (docs/specs/catalog/record-merge.md, section 7): the
//! union of what they say, what the person decides, and what is kept to undo it.

use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, check_description};
use serde::{Deserialize, Serialize};

use super::{Decision, MergeRefusal, NamedBy, Read, Side, add, described, entity, renamed};
use crate::block_deletion::EmptiedAbove;
use crate::catalog::NewWorkRelation;
use crate::entity_image::{ContributionImage, HubImage, WorkImage};

/// `catalog.merge_works`: the absorbed Work goes into the kept one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkMerge {
    /// The Work that stays.
    pub kept: Read<WorkId>,
    /// The one that goes.
    pub absorbed: Read<WorkId>,
    /// The answer for each part in conflict.
    #[serde(default)]
    pub decisions: Vec<Decision<WorkConflict>>,
    /// What becomes of a Hub left empty; `None` when nobody was asked.
    #[serde(default)]
    pub emptied: Option<EmptiedAbove>,
}

/// `catalog.merge_hubs`: the absorbed Hub goes into the kept one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubMerge {
    /// The Hub that stays.
    pub kept: Read<HubId>,
    /// The one that goes.
    pub absorbed: Read<HubId>,
    /// Whose title stays, when they differ.
    #[serde(default)]
    pub title: Option<Side>,
}

/// A part of a Work that holds one value, and in which two Works may differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkConflict {
    /// The title.
    Title,
    /// The Hub it is in.
    Hub,
    /// The classification number and its scheme.
    Classification,
    /// The summary.
    Summary,
    /// The intended audience.
    Audience,
    /// Who the main entry is. The other one stays as an added entry.
    MainContribution,
}

fn main_of(work: &WorkImage) -> Option<&ContributionImage> {
    work.contributions
        .iter()
        .find(|contribution| contribution.primary)
}

/// The parts that hold one value and in which the two say different things.
#[must_use]
pub fn work_conflicts(kept: &WorkImage, absorbed: &WorkImage) -> Vec<WorkConflict> {
    fn differ<T: PartialEq>(one: Option<&T>, other: Option<&T>) -> bool {
        one.is_some() && other.is_some() && one != other
    }
    let main = |work| main_of(work).map(|contribution| &contribution.agent.id);
    let class = |work: &WorkImage| {
        let number = work.classification.clone()?;
        Some((number, work.classification_scheme.clone()))
    };
    [
        (WorkConflict::Title, kept.title != absorbed.title),
        (
            WorkConflict::Hub,
            differ(kept.hub.as_ref(), absorbed.hub.as_ref()),
        ),
        (
            WorkConflict::Classification,
            differ(class(kept).as_ref(), class(absorbed).as_ref()),
        ),
        (
            WorkConflict::Summary,
            differ(kept.summary.as_ref(), absorbed.summary.as_ref()),
        ),
        (
            WorkConflict::Audience,
            differ(kept.audience.as_ref(), absorbed.audience.as_ref()),
        ),
        (
            WorkConflict::MainContribution,
            differ(main(kept), main(absorbed)),
        ),
    ]
    .into_iter()
    .filter_map(|(part, differs)| differs.then_some(part))
    .collect()
}

/// The kept Work with what the absorbed one adds to it.
///
/// # Errors
/// [`MergeRefusal::UndecidedWork`] with every conflict without an answer, and
/// [`MergeRefusal::TooMuch`] when the union is more than one Work holds.
pub fn work_union(
    kept: &WorkImage,
    absorbed: &WorkImage,
    decisions: &[Decision<WorkConflict>],
) -> Result<WorkImage, MergeRefusal> {
    let answer = |part| {
        decisions
            .iter()
            .find(|decision| decision.part == part)
            .map(|decision| decision.side)
    };
    let conflicts = work_conflicts(kept, absorbed);
    let undecided: Vec<WorkConflict> = conflicts
        .iter()
        .copied()
        .filter(|part| answer(*part).is_none())
        .collect();
    if !undecided.is_empty() {
        return Err(MergeRefusal::UndecidedWork(undecided));
    }
    let takes = |part| conflicts.contains(&part) && answer(part) == Some(Side::Absorbed);
    let mut merged = kept.clone();
    if takes(WorkConflict::Title) {
        merged.title.clone_from(&absorbed.title);
        merged.nonsort = absorbed.nonsort;
    } else if kept.title == absorbed.title {
        merged.nonsort = kept.nonsort.or(absorbed.nonsort);
    }
    if takes(WorkConflict::Hub) || kept.hub.is_none() {
        merged.hub = absorbed.hub;
    }
    if takes(WorkConflict::Classification) || kept.classification.is_none() {
        merged.classification.clone_from(&absorbed.classification);
        merged
            .classification_scheme
            .clone_from(&absorbed.classification_scheme);
    }
    if takes(WorkConflict::Summary) || kept.summary.is_none() {
        merged.summary.clone_from(&absorbed.summary);
    }
    if takes(WorkConflict::Audience) || kept.audience.is_none() {
        merged.audience.clone_from(&absorbed.audience);
    }
    add(&mut merged.languages, &absorbed.languages, PartialEq::eq);
    merged.contributions = contributions(kept, absorbed, takes(WorkConflict::MainContribution));
    for subject in &absorbed.subjects {
        match merged.subjects.iter_mut().find(|has| has.id == subject.id) {
            Some(has) => add(&mut has.identifiers, &subject.identifiers, PartialEq::eq),
            None => merged.subjects.push(subject.clone()),
        }
    }
    add(&mut merged.relations, &absorbed.relations, PartialEq::eq);
    let of_itself = renamed(
        &absorbed.description,
        entity(EntityKind::Work, absorbed.id.0),
        entity(EntityKind::Work, kept.id.0),
    );
    merged.description = described(
        &kept.description,
        of_itself.as_ref().unwrap_or(&absorbed.description),
    );
    if check_description(EntityKind::Work, &merged.description).is_ok() {
        Ok(merged)
    } else {
        Err(MergeRefusal::TooMuch)
    }
}

/// Whether two contributions of one agent say the same: one without a role adds nothing.
fn same_contribution(one: &ContributionImage, other: &ContributionImage) -> bool {
    let role = |of: &ContributionImage| {
        (of.role.is_some() || of.role_term.is_some())
            .then(|| (of.role.clone(), of.role_term.clone()))
    };
    one.agent.id == other.agent.id
        && match (role(one), role(other)) {
            (Some(one), Some(other)) => one == other,
            _ => true,
        }
}

/// The contributions of the two, with one main entry: that of the kept Work, unless it has
/// none or the person chose the other's.
fn contributions(kept: &WorkImage, absorbed: &WorkImage, theirs: bool) -> Vec<ContributionImage> {
    let mut merged = kept.contributions.clone();
    for contribution in &absorbed.contributions {
        match merged
            .iter_mut()
            .find(|has| same_contribution(has, contribution))
        {
            Some(has) => {
                if has.role.is_none() && has.role_term.is_none() {
                    has.role.clone_from(&contribution.role);
                    has.role_term.clone_from(&contribution.role_term);
                }
                add(
                    &mut has.identifiers,
                    &contribution.identifiers,
                    PartialEq::eq,
                );
            }
            None => merged.push(ContributionImage {
                primary: false,
                ..contribution.clone()
            }),
        }
    }
    let main = main_of(kept)
        .filter(|_| !theirs)
        .or_else(|| main_of(absorbed))
        .cloned();
    if let Some(main) = main {
        let at = merged.iter().position(|has| same_contribution(has, &main));
        for (position, contribution) in merged.iter_mut().enumerate() {
            contribution.primary = Some(position) == at;
        }
    }
    merged
}

/// The kept Hub with what the absorbed one adds to it.
///
/// # Errors
/// [`MergeRefusal::UndecidedHub`] when the titles differ and nobody said which stays, and
/// [`MergeRefusal::TooMuch`] when the union is more than one Hub holds.
pub fn hub_union(
    kept: &HubImage,
    absorbed: &HubImage,
    title: Option<Side>,
) -> Result<HubImage, MergeRefusal> {
    let mut merged = kept.clone();
    if kept.title == absorbed.title {
        merged.nonsort = kept.nonsort.or(absorbed.nonsort);
    } else {
        match title {
            None => return Err(MergeRefusal::UndecidedHub),
            Some(Side::Kept) => {}
            Some(Side::Absorbed) => {
                merged.title.clone_from(&absorbed.title);
                merged.nonsort = absorbed.nonsort;
            }
        }
    }
    let of_itself = renamed(
        &absorbed.description,
        entity(EntityKind::Hub, absorbed.id.0),
        entity(EntityKind::Hub, kept.id.0),
    );
    merged.description = described(
        &kept.description,
        of_itself.as_ref().unwrap_or(&absorbed.description),
    );
    if check_description(EntityKind::Hub, &merged.description).is_ok() {
        Ok(merged)
    } else {
        Err(MergeRefusal::TooMuch)
    }
}

/// What the merge of two Works changed, kept to undo it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkManifest {
    /// The format.
    pub format: u32,
    /// The kept Work before the merge.
    pub before: WorkImage,
    /// The kept Work after it.
    pub after: WorkImage,
    /// The Instances that moved.
    pub instances: Vec<InstanceId>,
    /// The Works whose relations named the absorbed one.
    pub related: Vec<RelatedBy>,
    /// The other entities whose statements named it.
    pub named: Vec<NamedBy>,
    /// The places in saved lists.
    pub lists: ListPlaces,
    /// The entries of reading lists. A merge made before they existed moved none.
    #[serde(default)]
    pub reading_entries: Vec<i64>,
}

/// What the merge of two Hubs changed, kept to undo it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubManifest {
    /// The format.
    pub format: u32,
    /// The kept Hub before the merge.
    pub before: HubImage,
    /// The kept Hub after it.
    pub after: HubImage,
    /// The Works that moved.
    pub works: Vec<WorkId>,
    /// The other entities whose statements named the absorbed Hub.
    pub named: Vec<NamedBy>,
    /// The places in saved lists.
    pub lists: ListPlaces,
}

/// A Work whose relations named the absorbed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedBy {
    /// The Work.
    pub work: WorkId,
    /// Its relations before the merge.
    pub before: Vec<NewWorkRelation>,
    /// Its relations after it.
    pub after: Vec<NewWorkRelation>,
}

/// `relations` with `to` where they had `from`, each once.
#[must_use]
pub fn relations_renamed(
    relations: &[NewWorkRelation],
    from: WorkId,
    to: WorkId,
) -> Vec<NewWorkRelation> {
    let mut renamed: Vec<NewWorkRelation> = Vec::with_capacity(relations.len());
    for relation in relations {
        let work = if relation.work == from {
            to
        } else {
            relation.work
        };
        let relation = NewWorkRelation { work, ..*relation };
        if !renamed.contains(&relation) {
            renamed.push(relation);
        }
    }
    renamed
}

/// The places in saved lists that a merge gave to the family that stayed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPlaces {
    /// The family that stayed.
    pub family: String,
    /// The lists it entered.
    pub entered: Vec<i64>,
    /// The places the kept Work left when it entered the family of the other: a Work in a
    /// Hub has the places of the Hub.
    pub left: Vec<LeftPlace>,
}

/// A place in a saved list that a family left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftPlace {
    /// The list.
    pub list: i64,
    /// The family.
    pub family: String,
    /// The order in which it had joined.
    pub added: i64,
}
