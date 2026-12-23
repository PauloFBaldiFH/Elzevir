// SPDX-License-Identifier: GPL-3.0-or-later
//! A merge that stands, as the page that undoes it says it (docs/specs/catalog/record-merge.md,
//! section 9).

use std::collections::BTreeSet;

use elzevir_domain::catalog::BatchId;
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::{HubManifest, Manifest, Moves, NamedBy, Side, WorkManifest};

/// A merge that was not undone and that has what it takes to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptMerge {
    /// The batch, by which it is undone.
    pub batch: BatchId,
    /// The record that stayed, with its title now.
    pub kept: (EntityRef, String),
    /// The record that went, with the title it had.
    pub absorbed: (EntityRef, String),
    /// What moved from one to the other, by number.
    pub moves: Moves,
    /// The Items, Instances or Works that moved, each with its name: an Item's barcode or
    /// accession number, a title.
    pub moved: Vec<(EntityRef, String)>,
}

impl Manifest {
    /// How much the merge moved.
    #[must_use]
    pub fn moves(&self) -> Moves {
        let moved = &self.moved;
        Moves {
            items: moved.items.len(),
            holds: self
                .queue
                .iter()
                .filter(|hold| hold.of == Side::Absorbed)
                .count(),
            subscriptions: moved.subscriptions.len(),
            order_lines: moved.order_lines.len(),
            suggestions: moved.suggestions.len(),
            lists: moved.list_entries.len(),
            covers: moved
                .covers
                .len()
                .saturating_add(usize::from(moved.cover_link)),
            deposits: usize::from(moved.deposit.is_some()),
            named: self.named.len(),
            ..Moves::default()
        }
    }
}

impl WorkManifest {
    /// How much the merge moved.
    #[must_use]
    pub fn moves(&self) -> Moves {
        // One that both relates to it and names it in a statement is one.
        let naming: BTreeSet<(EntityKind, i64)> = self
            .related
            .iter()
            .map(|related| (EntityKind::Work, related.work.0))
            .chain(self.named.iter().map(subject))
            .collect();
        Moves {
            instances: self.instances.len(),
            lists: self.lists.entered.len(),
            named: naming.len(),
            ..Moves::default()
        }
    }
}

impl HubManifest {
    /// How much the merge moved.
    #[must_use]
    pub fn moves(&self) -> Moves {
        Moves {
            works: self.works.len(),
            lists: self.lists.entered.len(),
            named: self.named.len(),
            ..Moves::default()
        }
    }
}

const fn subject(named: &NamedBy) -> (EntityKind, i64) {
    (named.subject.entity, named.subject.id)
}
