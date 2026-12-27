// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's groups of branches (`library_groups`) for the switch
//! (docs/specs/operations/branch-groups.md, item 19).
//!
//! Koha keeps a tree whose root says what is shared. Holds and floating go by the whole
//! tree of the root; the patrons seen and the Items changed go by the part of the tree a
//! branch is in; the searches go by the group that is marked. Elzevir has no levels, so one
//! tree gives one group for each of these sets.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

/// The groups deeper than this are not read: a tree of Koha's page has two or three levels.
const MAX_DEPTH: usize = 20;

/// A group of branches, by Koha's codes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate mark of a group, as Koha keeps them"
)]
pub struct KohaBranchGroup {
    /// `title`.
    pub name: String,
    /// Its branches.
    pub branches: Vec<String>,
    /// `ft_local_hold_group`.
    pub holds: bool,
    /// `ft_local_float_group`.
    pub returns: bool,
    /// `ft_search_groups_opac`.
    pub public_search: bool,
    /// `ft_search_groups_staff`.
    pub staff_search: bool,
    /// `ft_hide_patron_info`: the patrons of the others are hidden, those of the group seen.
    pub patrons_seen: bool,
    /// `ft_limit_item_editing`.
    pub items_changed: bool,
}

impl KohaBranchGroup {
    /// Whether it says anything.
    const fn marks(&self) -> bool {
        self.holds
            || self.returns
            || self.public_search
            || self.staff_search
            || self.patrons_seen
            || self.items_changed
    }
}

/// A row that is a group: the others are the branches in one.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one purpose of the group, chosen apart from the others"
)]
struct Node {
    parent: Option<u64>,
    title: String,
    holds: bool,
    returns: bool,
    public_search: bool,
    staff_search: bool,
    patrons_seen: bool,
    items_changed: bool,
}

/// The tree: its groups, and the branches directly in each.
#[derive(Default)]
struct Tree {
    nodes: BTreeMap<u64, Node>,
    direct: BTreeMap<u64, BTreeSet<String>>,
}

impl Tree {
    fn of(rows: &[Row]) -> Self {
        let mut tree = Self::default();
        for row in rows {
            let id = |column: &str| number(text(row, column).as_deref());
            let mark = |column: &str| text(row, column).is_some_and(|value| value != "0");
            let parent = id("parent_id");
            if let Some(branch) = text(row, "branchcode") {
                // A branch out of any group says nothing.
                if let Some(parent) = parent {
                    tree.direct.entry(parent).or_default().insert(branch);
                }
            } else if let Some(own) = id("id") {
                let node = Node {
                    parent,
                    title: text(row, "title").unwrap_or_else(|| own.to_string()),
                    holds: mark("ft_local_hold_group"),
                    returns: mark("ft_local_float_group"),
                    public_search: mark("ft_search_groups_opac"),
                    staff_search: mark("ft_search_groups_staff"),
                    patrons_seen: mark("ft_hide_patron_info"),
                    items_changed: mark("ft_limit_item_editing"),
                };
                tree.nodes.insert(own, node);
            }
        }
        tree
    }

    /// The root over `node`, whose marks are the ones that count; none in a broken tree.
    fn root(&self, node: u64) -> Option<&Node> {
        let mut at = self.nodes.get(&node)?;
        for _ in 0..MAX_DEPTH {
            match at.parent {
                Some(parent) => at = self.nodes.get(&parent)?,
                None => return Some(at),
            }
        }
        None
    }

    /// The branches of `node` and of the groups under it.
    ///
    /// Koha: `Koha::Library::Group::all_libraries`.
    fn all(&self, node: u64, depth: usize) -> BTreeSet<String> {
        let mut all = self.direct.get(&node).cloned().unwrap_or_default();
        if depth < MAX_DEPTH {
            for (id, _) in self.nodes.iter().filter(|(_, at)| at.parent == Some(node)) {
                all.extend(self.all(*id, depth + 1));
            }
        }
        all
    }
}

/// Reads the groups into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::BranchGroups)
        .map_or(&[][..], Vec::as_slice);
    let tree = Tree::of(rows);
    for (id, node) in &tree.nodes {
        let all = tree.all(*id, 0);
        if all.is_empty() {
            plan.branch_groups_empty += 1;
            continue;
        }
        let Some(root) = tree.root(*id) else {
            plan.branch_groups_empty += 1;
            continue;
        };
        let is_root = node.parent.is_none();
        let direct = tree.direct.get(id).cloned().unwrap_or_default();
        let whole = KohaBranchGroup {
            name: node.title.clone(),
            holds: is_root && node.holds,
            returns: is_root && node.returns,
            public_search: node.public_search,
            staff_search: node.staff_search,
            branches: all.iter().cloned().collect(),
            ..KohaBranchGroup::default()
        };
        // In Koha a branch sees its own part of the tree and the parts under it, and those
        // under it do not see it. Without levels only what goes both ways comes, so nobody
        // sees more than before.
        let near = KohaBranchGroup {
            patrons_seen: root.patrons_seen,
            items_changed: root.items_changed,
            branches: direct.iter().cloned().collect(),
            ..KohaBranchGroup::default()
        };
        if direct == all {
            plan.branch_groups.push(KohaBranchGroup {
                patrons_seen: near.patrons_seen,
                items_changed: near.items_changed,
                ..whole
            });
            // A group under another that says nothing of its own is only a level.
            if !is_root
                && plan
                    .branch_groups
                    .last()
                    .is_some_and(|group| !group.marks())
            {
                plan.branch_groups.pop();
                plan.branch_groups_levels += 1;
            }
            continue;
        }
        if is_root || whole.marks() {
            plan.branch_groups.push(whole);
        } else {
            plan.branch_groups_levels += 1;
        }
        if near.marks() && !near.branches.is_empty() {
            plan.branch_groups.push(KohaBranchGroup {
                name: format!("{} (2)", node.title),
                ..near
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of the table: id, parent, branch and the marks that are on.
    fn row(id: u64, parent: Option<u64>, branch: Option<&str>, marks: &[&'static str]) -> Row {
        let cell = |value: String| Some(value.into_bytes());
        let mut row: Row = vec![
            ("id", cell(id.to_string())),
            (
                "parent_id",
                parent.and_then(|parent| cell(parent.to_string())),
            ),
            (
                "branchcode",
                branch.and_then(|branch| cell(branch.to_owned())),
            ),
            (
                "title",
                branch.is_none().then(|| format!("Grupo {id}").into_bytes()),
            ),
        ];
        row.extend(marks.iter().map(|mark| (*mark, cell("1".to_owned()))));
        row
    }

    fn plan(rows: Vec<Row>) -> KohaPlan {
        let mut plan = KohaPlan::default();
        read(&BTreeMap::from([(Table::BranchGroups, rows)]), &mut plan);
        plan
    }

    /// Name, branches, and the marks as letters.
    fn seen(plan: &KohaPlan) -> Vec<(String, String, String)> {
        plan.branch_groups
            .iter()
            .map(|group| {
                let marks = [
                    (group.holds, 'h'),
                    (group.returns, 'r'),
                    (group.public_search, 'o'),
                    (group.staff_search, 's'),
                    (group.patrons_seen, 'p'),
                    (group.items_changed, 'i'),
                ];
                (
                    group.name.clone(),
                    group.branches.join(","),
                    marks
                        .iter()
                        .filter(|(on, _)| *on)
                        .map(|(_, c)| *c)
                        .collect(),
                )
            })
            .collect()
    }

    fn group(name: &str, branches: &str, marks: &str) -> (String, String, String) {
        (name.to_owned(), branches.to_owned(), marks.to_owned())
    }

    #[test]
    fn a_group_without_levels_comes_as_it_is() {
        let read = plan(vec![
            row(
                1,
                None,
                None,
                &["ft_local_hold_group", "ft_hide_patron_info"],
            ),
            row(2, Some(1), Some("ANX"), &[]),
            row(3, Some(1), Some("CTR"), &[]),
            row(4, None, None, &[]),
        ]);
        assert_eq!(seen(&read), [group("Grupo 1", "ANX,CTR", "hp")]);
        assert_eq!(read.branch_groups_empty, 1);
    }

    #[test]
    fn a_tree_gives_the_whole_for_holds_and_each_part_for_the_patrons() {
        let read = plan(vec![
            row(
                1,
                None,
                None,
                &["ft_local_hold_group", "ft_hide_patron_info"],
            ),
            row(2, Some(1), Some("CTR"), &[]),
            row(3, Some(1), Some("ANX"), &[]),
            row(4, Some(1), None, &[]),
            row(5, Some(4), Some("SUL"), &[]),
            row(6, Some(4), Some("LES"), &[]),
        ]);
        assert_eq!(
            seen(&read),
            [
                group("Grupo 1", "ANX,CTR,LES,SUL", "h"),
                group("Grupo 1 (2)", "ANX,CTR", "p"),
                group("Grupo 4", "LES,SUL", "p"),
            ]
        );
    }

    #[test]
    fn a_level_that_says_nothing_does_not_come_and_one_marked_for_searches_does() {
        let read = plan(vec![
            row(1, None, None, &["ft_local_float_group"]),
            row(2, Some(1), None, &[]),
            row(3, Some(2), Some("CTR"), &[]),
            row(4, Some(1), None, &["ft_search_groups_opac"]),
            row(5, Some(4), Some("ANX"), &[]),
        ]);
        assert_eq!(
            seen(&read),
            [
                group("Grupo 1", "ANX,CTR", "r"),
                group("Grupo 4", "ANX", "o"),
            ]
        );
        assert_eq!(read.branch_groups_levels, 1);
    }
}
