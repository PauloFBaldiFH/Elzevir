// SPDX-License-Identifier: GPL-3.0-or-later
//! Instances that are possibly one (docs/specs/catalog/record-merge.md, section 11): they
//! share a match key of the import, and nobody told them apart.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::catalog::{InstanceId, MatchRule};
use serde::{Deserialize, Serialize};

use crate::catalog::CatalogReadError;
use crate::listing::FamilyHead;
use crate::matching::MatchKey;

/// Groups, or pairs told apart, on one page (item 49).
pub const PER_PAGE: usize = 50;

/// Instances of a group a page shows; it counts the rest (item 50).
pub const SHOWN: usize = 20;

/// Most Instances "Not the same" names (item 46).
pub const MAX_APART: usize = 64;

/// The rules whose keys say that two records are possibly one (item 44).
pub const RULES: [MatchRule; 2] = [MatchRule::Isbn, MatchRule::Issn];

/// An Instance as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRow {
    /// The Instance.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The family it is listed in.
    pub family: FamilyHead,
    /// The main name of its Work.
    pub agent: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// Its publisher.
    pub publisher: Option<String>,
    /// How many Items it has.
    pub items: u64,
}

/// What the list is computed from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DuplicateRecords {
    /// The Instances that share a key with another.
    pub rows: Vec<RecordRow>,
    /// The keys, each with the Instances that carry it (item 45).
    pub keys: Vec<(MatchKey, Vec<InstanceId>)>,
    /// The pairs told apart, as they stand now (item 48).
    pub apart: Vec<Apart>,
}

/// Two Instances, the lower number first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Apart(InstanceId, InstanceId);

impl Apart {
    /// The pair; `None` when the two are the same Instance.
    #[must_use]
    pub fn new(one: InstanceId, other: InstanceId) -> Option<Self> {
        (one != other).then(|| Self(one.min(other), one.max(other)))
    }

    /// The two Instances.
    #[must_use]
    pub const fn both(self) -> [InstanceId; 2] {
        [self.0, self.1]
    }
}

/// `catalog.tell_records_apart` (items 46 and 47).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TellApart {
    /// `one` is none of the `others`.
    From {
        /// The Instance taken out of the group.
        one: InstanceId,
        /// The rest of the group.
        others: Vec<InstanceId>,
    },
    /// The two of the pair may be one again.
    Join(Apart),
}

impl TellApart {
    /// The Instances named, each once.
    #[must_use]
    pub fn named(&self) -> BTreeSet<InstanceId> {
        match self {
            Self::From { one, others } => others.iter().copied().chain([*one]).collect(),
            Self::Join(pair) => pair.both().into(),
        }
    }
}

/// Instances that are possibly one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordGroup {
    /// The members, the one of most Items first, then by number.
    pub members: Vec<RecordRow>,
    /// The keys they share.
    pub keys: Vec<MatchKey>,
}

impl RecordGroup {
    /// How many Items its members have.
    #[must_use]
    pub fn items(&self) -> u64 {
        self.members.iter().map(|member| member.items).sum()
    }
}

/// Two that were told apart, with their titles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApartRow {
    /// The pair, by the numbers it was told with.
    pub pair: Apart,
    /// What stands for each now, with its title.
    pub titles: [(InstanceId, String); 2],
}

/// The sets of linked Instances, each named by its lowest member.
#[derive(Default)]
struct Sets(BTreeMap<InstanceId, InstanceId>);

impl Sets {
    fn root(&self, mut at: InstanceId) -> InstanceId {
        // Each step goes to a lower number, so this ends.
        while let Some(above) = self.0.get(&at).filter(|above| **above != at) {
            at = *above;
        }
        at
    }

    fn join(&mut self, one: InstanceId, other: InstanceId) {
        let (one, other) = (self.root(one), self.root(other));
        self.0.insert(one.max(other), one.min(other));
    }
}

/// The groups, those of most Items first (items 44 to 46, 49).
#[must_use]
pub fn groups(input: &DuplicateRecords) -> Vec<RecordGroup> {
    let apart: BTreeSet<Apart> = input.apart.iter().copied().collect();
    let told: BTreeSet<InstanceId> = apart.iter().flat_map(|pair| pair.both()).collect();
    let mut sets = Sets::default();
    let mut keys: Vec<(&MatchKey, InstanceId)> = Vec::new();
    for (key, carriers) in &input.keys {
        for (one, other) in links(carriers, &told, &apart) {
            sets.join(one, other);
            keys.push((key, one));
        }
    }
    let mut found: BTreeMap<InstanceId, RecordGroup> = BTreeMap::new();
    for row in &input.rows {
        found
            .entry(sets.root(row.instance))
            .or_insert_with(|| RecordGroup {
                members: Vec::new(),
                keys: Vec::new(),
            })
            .members
            .push(row.clone());
    }
    for (key, carrier) in keys {
        if let Some(group) = found.get_mut(&sets.root(carrier))
            && !group.keys.contains(key)
        {
            group.keys.push(key.clone());
        }
    }
    let mut groups: Vec<RecordGroup> = found
        .into_values()
        .filter(|group| group.members.len() > 1)
        .collect();
    for group in &mut groups {
        group
            .members
            .sort_by_key(|row| (std::cmp::Reverse(row.items), row.instance));
    }
    groups.sort_by_key(|group| {
        let first = group.members.first().map(|row| row.instance);
        (std::cmp::Reverse(group.items()), first)
    });
    groups
}

/// The pairs that one key links. One that was never told apart from anything links with all
/// the others, so a number on thousands of records costs one pass.
fn links(
    carriers: &[InstanceId],
    told: &BTreeSet<InstanceId>,
    apart: &BTreeSet<Apart>,
) -> Vec<(InstanceId, InstanceId)> {
    if let Some(free) = carriers.iter().find(|carrier| !told.contains(carrier)) {
        let others = carriers.iter().filter(|other| *other != free);
        return others.map(|other| (*free, *other)).collect();
    }
    let mut found = Vec::new();
    for (at, one) in carriers.iter().enumerate() {
        for other in carriers.iter().skip(at.saturating_add(1)) {
            if Apart::new(*one, *other).is_some_and(|pair| !apart.contains(&pair)) {
                found.push((*one, *other));
            }
        }
    }
    found
}

/// Reads what is possibly duplicated.
pub trait DuplicateRecordReader: Send + Sync {
    /// The groups, as [`groups`] gives them.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn duplicate_records(&self) -> Result<Vec<RecordGroup>, CatalogReadError>;

    /// A page, from 1, of the pairs told apart whose two are in the catalog, the last told
    /// first, and how many there are.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn told_apart(&self, page: usize) -> Result<(Vec<ApartRow>, usize), CatalogReadError>;
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::WorkId;

    use super::*;

    fn row(id: i64, items: u64) -> RecordRow {
        RecordRow {
            instance: InstanceId(id),
            title: format!("Título {id}"),
            family: FamilyHead::Work(WorkId(id)),
            agent: None,
            date: None,
            publisher: None,
            items,
        }
    }

    fn key(key: &str, carriers: &[i64]) -> (MatchKey, Vec<InstanceId>) {
        let key = MatchKey {
            rule: MatchRule::Isbn,
            key: key.to_owned(),
        };
        (key, carriers.iter().copied().map(InstanceId).collect())
    }

    fn apart(pairs: &[(i64, i64)]) -> Vec<Apart> {
        pairs
            .iter()
            .filter_map(|(one, other)| Apart::new(InstanceId(*one), InstanceId(*other)))
            .collect()
    }

    fn numbers(input: &DuplicateRecords) -> Vec<Vec<i64>> {
        groups(input)
            .iter()
            .map(|group| group.members.iter().map(|row| row.instance.0).collect())
            .collect()
    }

    #[test]
    fn a_key_links_and_the_one_of_most_items_comes_first() {
        let input = DuplicateRecords {
            rows: vec![row(1, 1), row(2, 4), row(3, 0), row(4, 9), row(5, 9)],
            keys: vec![key("a", &[1, 2]), key("b", &[2, 3]), key("c", &[4, 5])],
            apart: Vec::new(),
        };
        assert_eq!(numbers(&input), vec![vec![4, 5], vec![2, 1, 3]]);
        let keys: Vec<Vec<String>> = groups(&input)
            .into_iter()
            .map(|group| group.keys.into_iter().map(|key| key.key).collect())
            .collect();
        assert_eq!(keys, vec![vec!["c"], vec!["a", "b"]]);
    }

    #[test]
    fn two_told_apart_do_not_link_but_a_third_may_link_both() {
        let mut input = DuplicateRecords {
            rows: vec![row(1, 1), row(2, 1)],
            keys: vec![key("a", &[1, 2])],
            apart: apart(&[(2, 1)]),
        };
        assert!(numbers(&input).is_empty());
        input.rows.push(row(3, 0));
        input.keys = vec![key("a", &[1, 2, 3])];
        assert_eq!(numbers(&input), vec![vec![1, 2, 3]]);
        // The third told apart from the two: nothing is left.
        input.apart = apart(&[(1, 2), (1, 3), (2, 3)]);
        assert!(numbers(&input).is_empty());
        input.apart = apart(&[(1, 2), (1, 3)]);
        assert_eq!(numbers(&input), vec![vec![2, 3]]);
    }

    #[test]
    fn a_number_on_many_records_is_one_group() {
        let ids: Vec<i64> = (1..=5_000).collect();
        let input = DuplicateRecords {
            rows: ids.iter().map(|id| row(*id, 1)).collect(),
            keys: vec![key("0", &ids)],
            apart: apart(&[(1, 2)]),
        };
        let found = groups(&input);
        assert_eq!(found.len(), 1);
        assert_eq!(found.first().map(|group| group.members.len()), Some(5_000));
    }

    #[test]
    fn a_pair_has_one_order_and_two_instances() {
        let (one, other) = (InstanceId(7), InstanceId(3));
        assert_eq!(Apart::new(one, other), Apart::new(other, one));
        assert_eq!(Apart::new(one, one), None);
    }
}
