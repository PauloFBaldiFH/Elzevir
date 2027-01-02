// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the merge of two agents or two subjects (docs/specs/catalog/authority-merge.md,
//! items 55 to 64; ADR 0026, level 3): the command, what a merge keeps to be undone, and
//! which links of a Work go back to the authority that comes back.

use elzevir_domain::catalog::WorkId;
use serde::{Deserialize, Serialize};

use crate::authority_own_relations::OwnRelation;
use crate::authority_page::AuthorityNote;
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::AuthorityLink;

/// `catalog.undo_authority_merge`: the authority a merge removed comes back (item 57).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoAuthorityMerge {
    /// The audit entry of the merge, or of the linking it was part of.
    pub merge: i64,
    /// The authority that merge removed.
    pub removed: LinkedAuthority,
}

/// A merge of two authorities that stands and can be undone (item 61).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptAuthorityMerge {
    /// Its audit entry.
    pub merge: i64,
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC; `None` before the log kept times.
    pub at: Option<String>,
    /// The login of the staff account; `None` without one.
    pub by: Option<String>,
    /// The authority removed, and its heading.
    pub removed: (LinkedAuthority, String),
    /// The authority kept, and its heading now; that of the merge when it is gone.
    pub kept: (LinkedAuthority, String),
    /// How many Works named the one removed.
    pub works: usize,
}

/// What undoing a merge of authorities did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoritiesApart {
    /// The authority that came back, by the number it has now.
    pub back: LinkedAuthority,
    /// The one it had gone into.
    pub kept: LinkedAuthority,
    /// The Works that name it again.
    pub works: Vec<WorkId>,
    /// How many Works stay as they are: they no longer name the one kept in its place, or
    /// are not in the catalog.
    pub left: usize,
}

/// Why a merge of authorities stays (item 60).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthorityUnmergeRefusal {
    /// The entry merged no such authority, it was undone already, or the authority kept was
    /// deleted.
    #[error("nothing is kept of that merge")]
    Unknown,
    /// The authority kept went into the one with this heading.
    #[error("the authority kept was merged into {0}")]
    KeptMerged(String),
    /// A later merge into the authority kept, which removed this heading, joined two links
    /// of one Work.
    #[error("the later merge of {0} joined links of the same Work")]
    Later(String),
    /// Another authority of its kind has its heading now.
    #[error("{other:?} has the heading {heading}")]
    HeadingTaken {
        /// The heading.
        heading: String,
        /// The authority that has it.
        other: LinkedAuthority,
    },
}

/// Whom a link of a Work names, as the merge sees it: the numbers of the two may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Names {
    /// The authority the merge removed.
    Removed,
    /// The one it kept.
    Kept,
    /// Another, by number.
    Other(i64),
}

/// A contribution or a subject entry of a Work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkLink {
    /// Its place among the links of the Work.
    pub position: i64,
    /// The authority.
    pub names: Names,
    /// The relator, by its number; a subject entry has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<i64>,
    /// The relator term as the record wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_term: Option<String>,
    /// Whether it is the main entry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub primary: bool,
    /// The identifiers it carries: kind and value, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifiers: Vec<(i64, String)>,
}

impl WorkLink {
    fn same_role(&self, other: &Self) -> bool {
        self.role == other.role && self.role_term == other.role_term
    }
}

/// The links a Work has once the merge is undone, from those it had `before` the merge, the
/// ones the merge left (`after`) and those it has `now`; `None` when nothing of it names the
/// authority kept in the place of the one that comes back (item 58).
#[must_use]
pub fn links_apart(
    before: &[WorkLink],
    after: &[WorkLink],
    now: &[WorkLink],
) -> Option<Vec<WorkLink>> {
    if now == after {
        return Some(before.to_vec());
    }
    let mut links = now.to_vec();
    let mut any = false;
    for back in before.iter().filter(|link| link.names == Names::Removed) {
        let twin = before
            .iter()
            .find(|link| link.names == Names::Kept && link.same_role(back));
        let Some(at) = links
            .iter()
            .position(|link| link.names == Names::Kept && link.same_role(back))
        else {
            continue;
        };
        any = true;
        match twin {
            None => {
                if let Some(link) = links.get_mut(at) {
                    link.names = Names::Removed;
                }
            }
            // The merge had joined the two: the one kept gives back what came with the other.
            Some(twin) => {
                let mut again = back.clone();
                if let Some(link) = links.get_mut(at) {
                    again.primary = link.primary && back.primary && !twin.primary;
                    link.primary = link.primary && !again.primary;
                    link.identifiers.retain(|identifier| {
                        twin.identifiers.contains(identifier)
                            || !back.identifiers.contains(identifier)
                    });
                }
                links.insert(at + 1, again);
            }
        }
    }
    for (link, position) in links.iter_mut().zip(0_i64..) {
        link.position = position;
    }
    any.then_some(links)
}

/// A list of the authority kept that a merge adds to: the variant forms, the search-only
/// terms or the identifiers of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joined<T> {
    /// As it was before the merge.
    pub before: Vec<T>,
    /// As the merge left it.
    pub after: Vec<T>,
}

// Written by hand, so that a list of anything has one.
impl<T> Default for Joined<T> {
    fn default() -> Self {
        Self {
            before: Vec::new(),
            after: Vec::new(),
        }
    }
}

impl<T> Joined<T> {
    /// Whether the merge found nothing and left nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }
}

impl<T: Clone + PartialEq> Joined<T> {
    /// What the merge added.
    #[must_use]
    pub fn added(&self) -> Vec<T> {
        let new = |item: &&T| !self.before.contains(item);
        self.after.iter().filter(new).cloned().collect()
    }

    /// The list once the merge is undone, from the one it is `now`: with what the merge took
    /// out of it, without what it added, unless it is among `others`, which other merges
    /// brought too, and with what was changed since.
    #[must_use]
    pub fn apart(&self, now: &[T], others: &[T]) -> Vec<T> {
        let added = self.added();
        let had = self
            .before
            .iter()
            .filter(|item| now.contains(item) || !self.after.contains(item));
        let since = now.iter().filter(|item| {
            !self.before.contains(item) && (!added.contains(item) || others.contains(item))
        });
        had.chain(since).cloned().collect()
    }

    /// Says that `gone`, which an earlier merge had added, was not of the authority itself.
    pub fn forget(&mut self, gone: &[T]) {
        self.before.retain(|item| !gone.contains(item));
    }
}

/// The format of the manifest this build writes.
pub const FORMAT: u32 = 2;

/// What a merge of two authorities keeps, but for the links of the Works (item 56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityManifest {
    /// The format of this text.
    pub format: u32,
    /// The authority removed.
    pub removed: RemovedAuthority,
    /// The heading the one kept had.
    pub kept_heading: String,
    /// The variant forms of the one kept.
    pub variants: Joined<String>,
    /// The search-only terms of the one kept.
    pub search_terms: Joined<String>,
    /// The identifiers of the one kept that are its own.
    pub identifiers: Joined<AuthorityLink>,
    /// The notes and facts the library wrote of the one kept.
    #[serde(default, skip_serializing_if = "Joined::is_empty")]
    pub notes: Joined<AuthorityNote>,
    /// The relations the library wrote of the one kept.
    #[serde(default, skip_serializing_if = "Joined::is_empty")]
    pub relations: Joined<OwnRelation>,
    /// The identifiers taken from the authority record of either, which its original says.
    pub withdrawn: Vec<AuthorityLink>,
    /// The authority record that moved, by its number.
    pub record: Option<i64>,
    /// The authority record that was set aside, when both had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside: Option<RecordAside>,
    /// The authorities whose addresses led to the one removed.
    pub led_here: Vec<i64>,
    /// The authorities marked as not the same as the one removed.
    pub distinct: Vec<i64>,
}

/// The record of the authority removed, when the one kept had another (item 70).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordAside {
    /// The row that keeps it.
    pub row: i64,
    /// The other authority of the same record, which the same entry merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<LinkedAuthority>,
}

/// An authority as its row had it, which goes back to the same database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedAuthority {
    /// The code of its kind.
    pub kind: u8,
    /// Its heading.
    pub heading: String,
    /// What tells it apart from another of the same heading.
    pub identity: String,
    /// Where the parts of the name start, as the row writes them.
    pub name_parts: String,
    /// Its version.
    pub row_version: i64,
    /// Its variant forms, in order.
    pub variants: Vec<String>,
    /// Its search-only terms, in order.
    pub search_terms: Vec<String>,
    /// The identifiers of its own, in order.
    pub identifiers: Vec<AuthorityLink>,
    /// The notes and facts the library wrote of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<AuthorityNote>,
    /// The relations the library wrote of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<OwnRelation>,
    /// What only a subject has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<RemovedSubject>,
}

/// What only a subject has, as its row had it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedSubject {
    /// The thesaurus, by its number.
    pub thesaurus: Option<i64>,
    /// What each subdivision names.
    pub subdivisions: String,
    /// Whether it is an uncontrolled index term.
    pub uncontrolled: bool,
}

#[cfg(test)]
mod tests {
    use super::{Joined, Names, WorkLink, links_apart};

    const AUTHOR: i64 = 1;
    const ILLUSTRATOR: i64 = 2;

    fn link(position: i64, names: Names, role: i64) -> WorkLink {
        WorkLink {
            position,
            names,
            role: Some(role),
            role_term: None,
            primary: position == 0,
            identifiers: Vec::new(),
        }
    }

    fn who(links: &[WorkLink]) -> Vec<(Names, i64)> {
        links
            .iter()
            .map(|link| (link.names, link.role.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn a_work_as_the_merge_left_it_has_what_it_had() {
        let before = [
            link(0, Names::Other(9), AUTHOR),
            link(3, Names::Removed, AUTHOR),
            link(5, Names::Kept, AUTHOR),
        ];
        let after = [
            link(0, Names::Other(9), AUTHOR),
            link(3, Names::Kept, AUTHOR),
        ];
        assert_eq!(links_apart(&before, &after, &after), Some(before.to_vec()));
    }

    #[test]
    fn an_edited_work_keeps_the_edit_and_names_it_again_in_its_role() {
        let before = [
            link(0, Names::Removed, AUTHOR),
            link(1, Names::Kept, ILLUSTRATOR),
        ];
        let after = [
            link(0, Names::Kept, AUTHOR),
            link(1, Names::Kept, ILLUSTRATOR),
        ];
        let now = [
            link(0, Names::Kept, ILLUSTRATOR),
            link(1, Names::Other(7), AUTHOR),
            link(2, Names::Kept, AUTHOR),
        ];
        assert_eq!(
            who(&links_apart(&before, &after, &now).unwrap()),
            [
                (Names::Kept, ILLUSTRATOR),
                (Names::Other(7), AUTHOR),
                (Names::Removed, AUTHOR)
            ]
        );
    }

    #[test]
    fn a_joined_link_comes_back_beside_the_one_that_stayed_with_what_was_its_own() {
        let own = (1, "https://example.org/removed".to_owned());
        let kept = (1, "https://example.org/kept".to_owned());
        let mut before = [
            link(0, Names::Removed, AUTHOR),
            link(1, Names::Kept, AUTHOR),
        ];
        before[0].identifiers = vec![own.clone()];
        before[1].identifiers = vec![kept.clone()];
        let mut after = [link(0, Names::Kept, AUTHOR)];
        after[0].identifiers = vec![own.clone(), kept.clone()];
        let now = [after[0].clone(), link(1, Names::Other(7), AUTHOR)];
        let links = links_apart(&before, &after, &now).unwrap();
        assert_eq!(
            who(&links),
            [
                (Names::Kept, AUTHOR),
                (Names::Removed, AUTHOR),
                (Names::Other(7), AUTHOR)
            ]
        );
        assert_eq!(links[0].identifiers, [kept]);
        assert_eq!(links[1].identifiers, [own]);
        assert_eq!(
            links.iter().map(|link| link.primary).collect::<Vec<_>>(),
            [false, true, false],
            "the main entry was that of the one removed"
        );
        assert_eq!(
            links.iter().map(|link| link.position).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    #[test]
    fn a_list_loses_what_the_merge_added_and_keeps_what_was_changed_since() {
        let list = Joined {
            before: vec!["own", "taken out", "removed since"],
            after: vec!["own", "removed since", "added", "of two"],
        };
        assert_eq!(
            list.apart(&list.after, &["of two"]),
            ["own", "taken out", "removed since", "of two"]
        );
        assert_eq!(
            list.apart(&["typed since", "added", "own"], &[]),
            ["own", "taken out", "typed since"]
        );
    }

    #[test]
    fn what_an_undone_merge_had_added_goes_with_the_later_one() {
        let mut later = Joined {
            before: vec!["own", "of two"],
            after: vec!["own", "of two", "added"],
        };
        later.forget(&["of two"]);
        assert_eq!(later.apart(&later.after, &[]), ["own"]);
    }

    #[test]
    fn a_work_that_no_longer_names_the_one_kept_there_stays() {
        let before = [link(0, Names::Removed, AUTHOR)];
        let after = [link(0, Names::Kept, AUTHOR)];
        let now = [link(0, Names::Kept, ILLUSTRATOR)];
        assert_eq!(links_apart(&before, &after, &now), None);
        assert_eq!(links_apart(&before, &after, &[]), None);
    }
}
