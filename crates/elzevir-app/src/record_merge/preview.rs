// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screen shows before two records are merged: the two side by side, what the one
//! that stays gains, what moves, and what the person has to say
//! (docs/specs/catalog/record-merge.md, section 8).

use elzevir_domain::statement::{EntityKind, EntityRef, Resource, Statement, Value};

use super::titles::{WorkConflict, hub_union, work_conflicts, work_union};
use super::{Decision, MergeRefusal, Side, conflicts, entity, union};
use crate::block_deletion::Emptied;
use crate::entity_image::{HubImage, InstanceImage, WorkImage};

/// Two blocks of the same level as they are now, and the kept one as the merge leaves it
/// when every answer is for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared<Image> {
    /// The one that stays.
    pub kept: Image,
    /// The one that goes.
    pub absorbed: Image,
    /// The one that stays, with what the other adds; `None` when the two say more than one
    /// record holds.
    pub merged: Option<Image>,
}

/// The two blocks, by level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pair {
    /// Two Instances.
    Instances(Box<Compared<InstanceImage>>),
    /// Two Works.
    Works(Box<Compared<WorkImage>>),
    /// Two Hubs.
    Hubs(Box<Compared<HubImage>>),
}

/// The result of a union in which every answer is for the kept one: the parts in conflict
/// are answered, so it only fails when the sum does not fit.
fn fitting<Image>(merged: Result<Image, MergeRefusal>) -> Option<Image> {
    merged.ok()
}

fn for_kept<Part>(parts: Vec<Part>) -> Vec<Decision<Part>> {
    parts
        .into_iter()
        .map(|part| Decision {
            part,
            side: Side::Kept,
        })
        .collect()
}

impl Pair {
    /// Two Instances, compared.
    #[must_use]
    pub fn instances(kept: InstanceImage, absorbed: InstanceImage) -> Self {
        let answers = for_kept(conflicts(&kept, &absorbed));
        let merged = fitting(union(&kept, &absorbed, &answers));
        Self::Instances(Box::new(Compared {
            kept,
            absorbed,
            merged,
        }))
    }

    /// Two Works, compared.
    #[must_use]
    pub fn works(kept: WorkImage, absorbed: WorkImage) -> Self {
        let answers = for_kept(work_conflicts(&kept, &absorbed));
        let merged = fitting(work_union(&kept, &absorbed, &answers));
        Self::Works(Box::new(Compared {
            kept,
            absorbed,
            merged,
        }))
    }

    /// Two Hubs, compared.
    #[must_use]
    pub fn hubs(kept: HubImage, absorbed: HubImage) -> Self {
        let merged = fitting(hub_union(&kept, &absorbed, Some(Side::Kept)));
        Self::Hubs(Box::new(Compared {
            kept,
            absorbed,
            merged,
        }))
    }

    /// Whether the two together say more than one record holds.
    #[must_use]
    pub fn is_too_much(&self) -> bool {
        match self {
            Self::Instances(pair) => pair.merged.is_none(),
            Self::Works(pair) => pair.merged.is_none(),
            Self::Hubs(pair) => pair.merged.is_none(),
        }
    }

    /// The versions read, of the kept one and of the absorbed one.
    #[must_use]
    pub fn versions(&self) -> (i64, i64) {
        match self {
            Self::Instances(pair) => (pair.kept.row_version, pair.absorbed.row_version),
            Self::Works(pair) => (pair.kept.row_version, pair.absorbed.row_version),
            Self::Hubs(pair) => (pair.kept.row_version, pair.absorbed.row_version),
        }
    }

    /// The titles, of the kept one and of the absorbed one.
    #[must_use]
    pub fn titles(&self) -> (&str, &str) {
        match self {
            Self::Instances(pair) => (&pair.kept.title, &pair.absorbed.title),
            Self::Works(pair) => (&pair.kept.title, &pair.absorbed.title),
            Self::Hubs(pair) => (&pair.kept.title, &pair.absorbed.title),
        }
    }

    /// The other blocks the two name, each once, for the screen to say their titles.
    #[must_use]
    pub fn names(&self) -> Vec<EntityRef> {
        let mut found = Vec::new();
        match self {
            Self::Instances(pair) => {
                for image in [&pair.kept, &pair.absorbed] {
                    named_in(&image.description.statements, &mut found);
                }
            }
            Self::Works(pair) => {
                for image in [&pair.kept, &pair.absorbed] {
                    found.extend(image.hub.map(|hub| entity(EntityKind::Hub, hub.0)));
                    found.extend(
                        image
                            .relations
                            .iter()
                            .map(|relation| entity(EntityKind::Work, relation.work.0)),
                    );
                    named_in(&image.description.statements, &mut found);
                }
            }
            Self::Hubs(pair) => {
                for image in [&pair.kept, &pair.absorbed] {
                    named_in(&image.description.statements, &mut found);
                }
            }
        }
        let mut each: Vec<EntityRef> = Vec::with_capacity(found.len());
        for named in found {
            if !each.contains(&named) {
                each.push(named);
            }
        }
        each
    }
}

/// The entities `statements` name, nested or not. The depth is bounded by what a record
/// may hold.
fn named_in(statements: &[Statement], found: &mut Vec<EntityRef>) {
    for statement in statements {
        match &statement.value {
            Value::Entity(named) => found.push(*named),
            Value::Resource(Resource { statements, .. }) => named_in(statements, found),
            _ => {}
        }
    }
}

/// How much goes from the absorbed record to the kept one. Holds are a number: nothing here
/// says whose they are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Moves {
    /// Works, of a Hub.
    pub works: usize,
    /// Instances, of a Work.
    pub instances: usize,
    /// Items, of an Instance.
    pub items: usize,
    /// Holds.
    pub holds: usize,
    /// Subscriptions.
    pub subscriptions: usize,
    /// Order lines, cancelled ones too.
    pub order_lines: usize,
    /// Purchase suggestions.
    pub suggestions: usize,
    /// Places in lists.
    pub lists: usize,
    /// Covers, with the address of one kept outside.
    pub covers: usize,
    /// Deposits in the repository: one at most.
    pub deposits: usize,
    /// Other blocks and Items that name the absorbed one, and will name the kept one.
    pub named: usize,
}

/// Why the two cannot be merged as they are, known before the person decides anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hindrance {
    /// One is the host or a part of the other, relates to it, or names it (item 9).
    Related,
    /// Both have a deposit in the repository (item 10).
    BothDeposited,
    /// One has a book of a partner library, which is not ours (docs/specs/circulation/
    /// interlibrary-loan.md, item 33).
    OfPartner,
    /// The two say more than one record holds.
    TooMuch,
}

/// What the screen shows before a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePreview {
    /// The two, side by side.
    pub pair: Pair,
    /// The blocks they name, with their titles; an Item has the title of its record.
    pub names: Vec<(EntityRef, String)>,
    /// What moves.
    pub moves: Moves,
    /// Whose each hold in the queue is, in the order the merge leaves them; empty when no
    /// hold moves, because then the queue stays as it is (item 6).
    pub queue: Vec<Side>,
    /// The blocks above that would be left empty: the Work of the absorbed Instance and its
    /// Hub, or, of two Works, each Hub that would have none if the other is chosen.
    pub emptied: Vec<Emptied>,
    /// What stands in the way.
    pub hindrances: Vec<Hindrance>,
}

impl MergePreview {
    /// How many answers the person owes about the description.
    #[must_use]
    pub fn conflicts(&self) -> usize {
        match &self.pair {
            Pair::Instances(pair) => conflicts(&pair.kept, &pair.absorbed).len(),
            Pair::Works(pair) => work_conflicts(&pair.kept, &pair.absorbed).len(),
            Pair::Hubs(pair) => usize::from(pair.kept.title != pair.absorbed.title),
        }
    }

    /// Whether the two Works are in two Hubs, so that one of the Hubs may be left empty.
    #[must_use]
    pub fn chooses_hub(&self) -> bool {
        matches!(&self.pair, Pair::Works(pair)
            if work_conflicts(&pair.kept, &pair.absorbed).contains(&WorkConflict::Hub))
    }
}
