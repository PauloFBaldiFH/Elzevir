// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of cords: every relation of a block of the canvas, as text
//! (docs/specs/catalog/cord-list.md).

use elzevir_domain::catalog::{
    AgentId, AgentKind, HubId, InstanceId, ItemId, SubjectId, SubjectKind, WorkId, WorkRelationKind,
};

use crate::catalog::{CatalogReadError, NewContribution, ShelfSignal};
use crate::listing::FamilyHead;

/// Most characters of a role given from the list (item 17).
pub const MAX_ROLE: usize = 100;

/// How many relations a page of the list shows (item 7).
pub const CORDS_PAGE_SIZE: usize = 50;

/// A block of the canvas, as its address and its `data-block` name it (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Block {
    /// A Hub.
    Hub(HubId),
    /// A Work.
    Work(WorkId),
    /// An Instance.
    Instance(InstanceId),
    /// An Item.
    Item(ItemId),
    /// An agent, in the Authorities column.
    Agent(AgentId),
    /// A subject, in the Authorities column.
    Subject(SubjectId),
}

impl Block {
    /// The block's name: its kind and its id, such as `obra-12`.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Hub(id) => format!("matriz-{}", id.0),
            Self::Work(id) => format!("obra-{}", id.0),
            Self::Instance(id) => format!("instancia-{}", id.0),
            Self::Item(id) => format!("exemplar-{}", id.0),
            Self::Agent(id) => format!("autoridade-{}", id.0),
            Self::Subject(id) => format!("assunto-{}", id.0),
        }
    }

    /// Reads a [`name`](Self::name); `None` when it is malformed.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let (kind, digits) = name.split_once('-')?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let id: i64 = digits.parse().ok()?;
        Some(match kind {
            "matriz" => Self::Hub(HubId(id)),
            "obra" => Self::Work(WorkId(id)),
            "instancia" => Self::Instance(InstanceId(id)),
            "exemplar" => Self::Item(ItemId(id)),
            "autoridade" => Self::Agent(AgentId(id)),
            "assunto" => Self::Subject(SubjectId(id)),
            _ => return None,
        })
    }
}

/// How the block of the list stands to the block at the other end (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// A Work, to its Hub.
    ExpressionOf,
    /// A Hub, to one of its Works.
    HasExpression,
    /// A Work, to the agent of its main entry.
    WrittenBy,
    /// A Work, to another contributor.
    Contribution,
    /// An agent, to a Work whose main entry it is.
    MainEntryOf,
    /// An agent, to a Work it contributes to.
    ContributesTo,
    /// A Work, to a subject.
    About,
    /// A subject, to a Work about it.
    SubjectOf,
    /// An Instance, to the authority of its place of publication.
    PublishedIn,
    /// A place, to an Instance published there.
    PlaceOfPublicationOf,
    /// A Work, to one of its Instances.
    HasInstance,
    /// An Instance, to its Work.
    InstanceOf,
    /// An Instance, to one of its Items.
    HasItem,
    /// An Item, to its Instance.
    ItemOf,
    /// An Instance, to a host.
    ContainedIn,
    /// A host, to one of its parts.
    HasPart,
    /// A Work, to another, in the stored direction.
    Work(WorkRelationKind),
    /// A Work, to another that has this relation to it.
    WorkInverse(WorkRelationKind),
    /// A Work, to the series it belongs to.
    InSeries,
    /// A Work or an Instance, to the resource a linking entry names, with the LC
    /// relationship seen from the block of the list
    /// (docs/specs/catalog/linking-entries.md, item 16).
    Linked(&'static str),
}

/// What is at the other end of a relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CordEnd {
    /// A Hub and its title.
    Hub(HubId, String),
    /// A Work and its title.
    Work(WorkId, String),
    /// An Instance.
    Instance {
        /// The Instance.
        id: InstanceId,
        /// Its title.
        title: String,
        /// Its edition statement.
        edition: Option<String>,
        /// Its date of publication.
        date: Option<String>,
    },
    /// An Item.
    Item {
        /// The Item.
        id: ItemId,
        /// Its barcode, by which an Item beyond the badges shown is reached (item 12).
        barcode: Option<String>,
        /// Its inventory number.
        inventory_number: Option<String>,
        /// Its call number.
        call_number: Option<String>,
        /// Its desk signal; never who has it (item 5).
        signal: ShelfSignal,
    },
    /// An agent, its kind and its heading.
    Agent(AgentId, AgentKind, String),
    /// A subject, its kind and its heading.
    Subject(SubjectId, SubjectKind, String),
    /// A resource the record only describes: a series, or a host outside the catalog.
    Described(String),
}

impl CordEnd {
    /// The block of the canvas at this end; `None` for a described resource.
    #[must_use]
    pub const fn block(&self) -> Option<Block> {
        Some(match self {
            Self::Hub(id, _) => Block::Hub(*id),
            Self::Work(id, _) => Block::Work(*id),
            Self::Instance { id, .. } => Block::Instance(*id),
            Self::Item { id, .. } => Block::Item(*id),
            Self::Agent(id, ..) => Block::Agent(*id),
            Self::Subject(id, ..) => Block::Subject(*id),
            Self::Described(_) => return None,
        })
    }
}

/// How an Item is named at the end of a relation (item 5); never who has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemName {
    /// The Item.
    pub id: ItemId,
    /// Its barcode, by which its place in the catalog is reached.
    pub barcode: Option<String>,
    /// Its inventory number.
    pub inventory_number: Option<String>,
    /// Its call number.
    pub call_number: Option<String>,
}

impl ItemName {
    /// Its barcode, else its inventory number, else its call number, else its own number.
    #[must_use]
    pub fn shown(&self) -> String {
        [&self.barcode, &self.inventory_number, &self.call_number]
            .into_iter()
            .flatten()
            .next()
            .cloned()
            .unwrap_or_else(|| format!("#{}", self.id.0))
    }
}

/// The family a block belongs to, and the title that places it in the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordFamily {
    /// The Hub or the Work that heads it.
    pub head: FamilyHead,
    /// The title of that head.
    pub title: String,
}

/// The one contribution a line is, which the list may give a role to (item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CordContribution {
    /// The Work.
    pub work: WorkId,
    /// The agent.
    pub agent: AgentId,
    /// The Work's `row_version`, sent back with the role.
    pub version: i64,
}

/// One relation of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cord {
    /// What the relation is, seen from the block of the list.
    pub relation: Relation,
    /// What is at the other end.
    pub to: CordEnd,
    /// The family where the other end is found; `None` for a described resource.
    pub family: Option<CordFamily>,
    /// The relator terms stored with a contribution, in order (item 3).
    pub roles: Vec<String>,
    /// A host entry's own relationship text (`$i`), shown in place of "in".
    pub relationship: Option<String>,
    /// The place in the host.
    pub place: Option<String>,
    /// The contribution it is, when the agent has only one in the Work (item 19).
    pub contribution: Option<CordContribution>,
}

impl Cord {
    /// A relation with neither roles nor a place.
    #[must_use]
    pub const fn new(relation: Relation, to: CordEnd, family: Option<CordFamily>) -> Self {
        Self {
            relation,
            to,
            family,
            roles: Vec::new(),
            relationship: None,
            place: None,
            contribution: None,
        }
    }

    /// Whether it is a contribution whose relator term was not given (item 3).
    #[must_use]
    pub fn lacks_role(&self) -> bool {
        matches!(
            self.relation,
            Relation::Contribution | Relation::ContributesTo
        ) && self.roles.is_empty()
    }
}

/// The contributors of a Work, as an edit of them replaces them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkContributors {
    /// The Work's `row_version`.
    pub version: i64,
    /// Each contribution with its agent, in order.
    pub contributions: Vec<(AgentId, NewContribution)>,
}

/// Why a role is not given (items 17 and 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RoleRefusal {
    /// Nothing was typed.
    #[error("no role was given")]
    Empty,
    /// The role has more than [`MAX_ROLE`] characters.
    #[error("the role has {length} characters")]
    TooLong {
        /// How many it has.
        length: usize,
    },
    /// The agent no longer contributes to the Work.
    #[error("agent {} does not contribute to the Work", agent.0)]
    NotAContributor {
        /// The agent.
        agent: AgentId,
    },
    /// The agent contributes more than once, so the role could go to the wrong one.
    #[error("agent {} contributes {contributions} times", agent.0)]
    Several {
        /// The agent.
        agent: AgentId,
        /// How many contributions it has.
        contributions: usize,
    },
}

/// The Work's contributions with `role` in the one of `agent`, and everything else as it
/// is: the change the existing edit of a Work makes (item 18).
///
/// # Errors
///
/// [`RoleRefusal`].
pub fn with_role(
    contributors: Vec<(AgentId, NewContribution)>,
    agent: AgentId,
    role: &str,
) -> Result<Vec<NewContribution>, RoleRefusal> {
    let role = role.trim();
    if role.is_empty() {
        return Err(RoleRefusal::Empty);
    }
    let length = role.chars().count();
    if length > MAX_ROLE {
        return Err(RoleRefusal::TooLong { length });
    }
    match contributors.iter().filter(|(own, _)| *own == agent).count() {
        0 => Err(RoleRefusal::NotAContributor { agent }),
        1 => Ok(contributors
            .into_iter()
            .map(|(own, mut contribution)| {
                if own == agent {
                    contribution.role = Some(role.to_owned());
                    contribution.role_term = None;
                }
                // Each keeps its own agent, also beside another of the same heading.
                contribution.authority = Some(own);
                contribution
            })
            .collect()),
        contributions => Err(RoleRefusal::Several {
            agent,
            contributions,
        }),
    }
}

/// The relations of a block, a page at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordList {
    /// The block itself.
    pub of: CordEnd,
    /// A family that shows the block; `None` for an authority no Work names.
    pub family: Option<CordFamily>,
    /// How many relations it has, on this page or not.
    pub total: usize,
    /// The relations of the page asked, in the order of item 2.
    pub cords: Vec<Cord>,
}

/// Port: reads the relations of a block. The store implements it.
pub trait CordReader: Send + Sync {
    /// The relations of `block`, from number `from` (0 is the first), at most `limit`;
    /// `None` when there is no such block.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn cords(
        &self,
        block: Block,
        from: usize,
        limit: usize,
    ) -> Result<Option<CordList>, CatalogReadError>;

    /// The contributors of `work`; `None` when there is no such Work.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn contributors(&self, work: WorkId) -> Result<Option<WorkContributors>, CatalogReadError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_name_reads_back() {
        for block in [
            Block::Hub(HubId(3)),
            Block::Work(WorkId(12)),
            Block::Instance(InstanceId(7)),
            Block::Item(ItemId(9)),
            Block::Agent(AgentId(4)),
            Block::Subject(SubjectId(5)),
        ] {
            assert_eq!(Block::from_name(&block.name()), Some(block));
        }
        for name in [
            "", "obra", "obra-", "obra--1", "obra-+1", "work-1", "obra-1x",
        ] {
            assert_eq!(Block::from_name(name), None, "{name}");
        }
    }

    #[test]
    fn only_a_contribution_without_a_term_lacks_its_role() {
        let agent = || CordEnd::Agent(AgentId(1), AgentKind::Person, "Gusmao, Iris".to_owned());
        let mut cord = Cord::new(Relation::Contribution, agent(), None);
        assert!(cord.lacks_role());
        cord.roles.push("illustrator".to_owned());
        assert!(!cord.lacks_role());
        assert!(!Cord::new(Relation::WrittenBy, agent(), None).lacks_role());
    }

    fn contribution(heading: &str, role_term: Option<&str>) -> NewContribution {
        NewContribution {
            kind: AgentKind::Person,
            heading: heading.to_owned(),
            role: None,
            role_term: role_term.map(str::to_owned),
            primary: false,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }
    }

    #[test]
    fn a_role_goes_to_the_one_contribution_of_the_agent_and_the_others_stay_as_they_are() {
        let (iris, davi) = (AgentId(1), AgentId(2));
        let current = vec![
            (iris, contribution("Gusmao, Iris", Some("illustrator"))),
            (davi, contribution("Quadros, Davi", None)),
        ];
        let changed = with_role(current.clone(), davi, " trl ").unwrap();
        assert_eq!(
            changed[0],
            NewContribution {
                authority: Some(iris),
                ..current[0].1.clone()
            }
        );
        assert_eq!(changed[1].role.as_deref(), Some("trl"));
        assert_eq!(changed[1].authority, Some(davi));
        // A term the record wrote gives way to the role chosen.
        let changed = with_role(current, iris, "aut").unwrap();
        assert_eq!(changed[0].role_term, None);
    }

    #[test]
    fn a_role_is_refused_when_empty_too_long_or_when_the_agent_is_not_there_once() {
        let (iris, davi) = (AgentId(1), AgentId(2));
        let twice = vec![
            (iris, contribution("Gusmao, Iris", None)),
            (iris, contribution("Gusmao, Iris", Some("editor"))),
        ];
        assert_eq!(
            with_role(twice.clone(), iris, "  "),
            Err(RoleRefusal::Empty)
        );
        assert_eq!(
            with_role(twice.clone(), iris, &"x".repeat(MAX_ROLE + 1)),
            Err(RoleRefusal::TooLong {
                length: MAX_ROLE + 1
            })
        );
        assert_eq!(
            with_role(twice.clone(), davi, "aut"),
            Err(RoleRefusal::NotAContributor { agent: davi })
        );
        assert_eq!(
            with_role(twice, iris, "aut"),
            Err(RoleRefusal::Several {
                agent: iris,
                contributions: 2
            })
        );
    }
}
