// SPDX-License-Identifier: GPL-3.0-or-later
//! Unlinking a shared authority from Works (docs/specs/catalog/authorities.md, items 17
//! to 27): the Works lose their edge to the agent or subject, which stays.

use elzevir_domain::catalog::{AgentId, AgentKind, InstanceId, SubjectId, SubjectKind, WorkId};
use serde::{Deserialize, Serialize};

/// Most Works one dialog lists and one command unlinks (item 17).
pub const MAX_UNLINK_WORKS: usize = 64;

/// The authority being unlinked: an agent, from contributions, or a subject, from subject
/// entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkedAuthority {
    /// An agent (`bf:agent` of a `bf:contribution`).
    Agent(AgentId),
    /// A subject (`bf:subject`).
    Subject(SubjectId),
}

/// A Work to unlink the authority from, at the `row_version` the dialog read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlinkedWork {
    /// The Work.
    pub work: WorkId,
    /// Its `row_version` when the dialog read it.
    pub version: i64,
}

/// `catalog.unlink_authority`: every link of `authority` in each of `works` goes, in one
/// transaction (item 20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityUnlink {
    /// The authority.
    pub authority: LinkedAuthority,
    /// The Works, each once.
    pub works: Vec<UnlinkedWork>,
    /// The Instances whose own link goes, each once (item 95).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub editions: Vec<UnlinkedEdition>,
}

/// An Instance to unlink the agent from, at the `row_version` the dialog read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlinkedEdition {
    /// The Instance.
    pub instance: InstanceId,
    /// Its `row_version` when the dialog read it.
    pub version: i64,
}

/// A Work as the unlink dialog lists it (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkingWork {
    /// The Work.
    pub work: WorkId,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// The roles the agent has in it, as catalogued (`author`, `illustrator`), in order;
    /// empty for a subject or a contribution without a role.
    pub roles: Vec<String>,
    /// Whether the agent is its main entry (item 19).
    pub main: bool,
    /// How many Instances it has: the records the unlink reindexes.
    pub instances: usize,
    /// Whether the Work itself names the authority, and not only an Instance of it.
    pub named: bool,
    /// Its Instances that name the agent, in id order (item 95).
    pub editions: Vec<UnlinkingEdition>,
}

/// An Instance that names the agent, as the dialogs list it (item 95).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkingEdition {
    /// The Instance.
    pub instance: InstanceId,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// Its edition statement.
    pub edition: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// The roles the agent has in it, each once, in order.
    pub roles: Vec<String>,
}

/// The authority and the Works that name it, as the unlink dialog shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkingAuthority {
    /// What it is, for its icon.
    pub kind: UnlinkingKind,
    /// Its heading.
    pub heading: String,
    /// The Works, in the order asked.
    pub works: Vec<UnlinkingWork>,
}

/// What the authority being unlinked is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlinkingKind {
    /// An agent of this kind.
    Agent(AgentKind),
    /// A subject of this kind.
    Subject(SubjectKind),
}

/// The Work ids of a `?obras=` list: numbers separated by commas, each once, at most
/// [`MAX_UNLINK_WORKS`]; anything else is left out.
#[must_use]
pub fn work_list(text: &str) -> Vec<WorkId> {
    let mut works: Vec<WorkId> = Vec::new();
    for id in text
        .split(',')
        .filter_map(|part| part.trim().parse::<i64>().ok())
    {
        let work = WorkId(id);
        if id > 0 && !works.contains(&work) {
            works.push(work);
        }
        if works.len() == MAX_UNLINK_WORKS {
            break;
        }
    }
    works
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_work_list_keeps_numbers_once_in_order_up_to_the_limit() {
        assert_eq!(
            work_list("3, 1,x,3,-2,0,7"),
            vec![WorkId(3), WorkId(1), WorkId(7)]
        );
        let long = (1..=100)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(work_list(&long).len(), MAX_UNLINK_WORKS);
        assert!(work_list("").is_empty());
    }
}
