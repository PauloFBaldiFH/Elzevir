// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of cords: every relation of a block of the canvas, as text
//! (docs/specs/catalog/cord-list.md).

use elzevir_domain::catalog::{
    AgentId, AgentKind, HubId, InstanceId, ItemId, SubjectId, SubjectKind, WorkId, WorkRelationKind,
};

use crate::catalog::{CatalogReadError, ShelfSignal};
use crate::listing::FamilyHead;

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

/// The family a block belongs to, and the title that places it in the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CordFamily {
    /// The Hub or the Work that heads it.
    pub head: FamilyHead,
    /// The title of that head.
    pub title: String,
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
}
