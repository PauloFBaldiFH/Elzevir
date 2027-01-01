// SPDX-License-Identifier: GPL-3.0-or-later
//! Links chosen on the screen, one column at a time (spec `import-recipe.md`,
//! "Writing links", point 11). A column of the title's own row that gives
//! headings of one kind has a name of its own, such as
//! `link.subject.topic.local`, so a person chooses it where every other
//! destination is chosen. A mapping that says more keeps the plain `link`
//! and is edited in the recipe.
use std::collections::BTreeMap;

use super::links::{
    LINK, LinkKind, LinkMapping, LinkRole, LinkShape, VERSION_LINKS, agent_kind, shape,
    subject_kind,
};
use super::{Decision, PENDING, Recipe, VERSION, VERSION_ITEMS, VERSION_PATRONS, is_item_target};

/// What every name of this module begins with.
const PREFIX: &str = "link.";
/// The list of subjects taken from none.
pub const UNCONTROLLED: &str = "uncontrolled";
/// The library's own list of subjects.
pub const LOCAL: &str = "local";

/// A column's heading, its kind and, for a subject, the list it is from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnLink {
    /// A contribution of this agent kind; the main entry when `main`.
    Contribution {
        /// The agent kind.
        kind: String,
        /// Whether its first link is the main entry.
        main: bool,
    },
    /// A subject of this kind, from a list, from none, or still undecided.
    Subject {
        /// The subject kind.
        kind: String,
        /// The thesaurus code, or [`UNCONTROLLED`]; `None` while undecided.
        list: Option<String>,
    },
    /// The place of publication.
    Place,
    /// The publisher.
    Publisher,
    /// A note only staff see.
    Note,
}

const AGENTS: [&str; 4] = ["person", "organization", "meeting", "family"];
const SUBJECTS: [&str; 9] = [
    "topic",
    "place",
    "person",
    "organization",
    "meeting",
    "family",
    "title",
    "genre_form",
    "temporal",
];

/// The links on offer, in the order the screen lists them. Another list of
/// subjects takes its code in the place of [`LOCAL`].
#[must_use]
pub fn offered() -> Vec<OwnLink> {
    let agents = [true, false].into_iter().flat_map(|main| {
        AGENTS.map(|kind| OwnLink::Contribution {
            kind: kind.to_owned(),
            main,
        })
    });
    let subjects = SUBJECTS.into_iter().flat_map(|kind| {
        [LOCAL, UNCONTROLLED].map(|list| OwnLink::Subject {
            kind: kind.to_owned(),
            list: Some(list.to_owned()),
        })
    });
    let others = [OwnLink::Place, OwnLink::Publisher, OwnLink::Note];
    agents.chain(subjects).chain(others).collect()
}

impl OwnLink {
    /// Reads a name; `None` for one this module does not give.
    fn read(name: &str) -> Option<Self> {
        let mut parts = name.strip_prefix(PREFIX)?.split('.');
        let role = parts.next()?;
        let (kind, list) = (parts.next(), parts.next());
        if parts.next().is_some() {
            return None;
        }
        match (role, kind, list) {
            ("main" | "contribution", Some(kind), None) => {
                agent_kind(kind).map(|_| Self::Contribution {
                    kind: kind.to_owned(),
                    main: role == "main",
                })
            }
            ("subject", Some(kind), list) => subject_kind(kind).map(|_| Self::Subject {
                kind: kind.to_owned(),
                list: list.map(str::to_owned),
            }),
            ("place", None, None) => Some(Self::Place),
            ("publisher", None, None) => Some(Self::Publisher),
            ("note", None, None) => Some(Self::Note),
            _ => None,
        }
    }

    /// The name of a mapping that says no more than a name can.
    fn of(link: &LinkMapping) -> Option<Self> {
        if link.relator.is_some() || link.identifier.is_some() || link.label.is_some() {
            return None;
        }
        let kind = match &link.kind {
            None => None,
            Some(LinkKind::Fixed(kind)) => Some(kind.clone()),
            Some(LinkKind::Column(_)) => return None,
        };
        match (link.role, kind) {
            (LinkRole::Contribution, Some(kind)) => Some(Self::Contribution {
                kind,
                main: link.primary,
            }),
            (LinkRole::Subject, Some(kind)) => Some(Self::Subject {
                kind,
                list: if link.uncontrolled {
                    Some(UNCONTROLLED.to_owned())
                } else {
                    link.thesaurus.clone()
                },
            }),
            (LinkRole::Place, None) => Some(Self::Place),
            (LinkRole::Publisher, None) => Some(Self::Publisher),
            (LinkRole::Note, None) => Some(Self::Note),
            _ => None,
        }
    }

    /// Its name, as the screen sends it.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Contribution { kind, main: true } => format!("{PREFIX}main.{kind}"),
            Self::Contribution { kind, main: false } => format!("{PREFIX}contribution.{kind}"),
            Self::Subject { kind, list: None } => format!("{PREFIX}subject.{kind}"),
            Self::Subject {
                kind,
                list: Some(list),
            } => format!("{PREFIX}subject.{kind}.{list}"),
            Self::Place => format!("{PREFIX}place"),
            Self::Publisher => format!("{PREFIX}publisher"),
            Self::Note => format!("{PREFIX}note"),
        }
    }

    fn mapping(self, member: usize, heading: usize) -> LinkMapping {
        let (role, kind, list, primary) = match self {
            Self::Contribution { kind, main } => (LinkRole::Contribution, Some(kind), None, main),
            Self::Subject { kind, list } => (LinkRole::Subject, Some(kind), list, false),
            Self::Place => (LinkRole::Place, None, None, false),
            Self::Publisher => (LinkRole::Publisher, None, None, false),
            Self::Note => (LinkRole::Note, None, None, false),
        };
        let uncontrolled = list.as_deref() == Some(UNCONTROLLED);
        LinkMapping {
            role,
            member,
            via: None,
            heading,
            kind: kind.map(LinkKind::Fixed),
            thesaurus: list.filter(|_| !uncontrolled),
            uncontrolled,
            relator: None,
            identifier: None,
            primary,
            label: None,
        }
    }
}

impl Recipe {
    /// The destination of a subject column as the screen shows it: a link of
    /// its own by name, and any other decision as the recipe writes it.
    #[must_use]
    pub fn shown_target(&self, position: usize) -> String {
        let decided = self
            .mapping
            .columns
            .iter()
            .find(|decision| decision.position == position)
            .map(|decision| decision.target.clone())
            .unwrap_or_default();
        if decided != LINK {
            return decided;
        }
        self.named_link(position)
            .map_or(decided, |link| link.name())
    }

    /// The link a subject column gives, when a name says all of it.
    #[must_use]
    pub fn named_link(&self, position: usize) -> Option<OwnLink> {
        self.own_link(position)
            .and_then(|(_, link)| OwnLink::of(link))
    }

    /// The mapping whose heading is this subject column, with its place.
    fn own_link(&self, position: usize) -> Option<(usize, &LinkMapping)> {
        let subject = self.mapping.subject;
        self.links().iter().enumerate().find(|(_, link)| {
            link.heading == position && shape(subject, link) == LinkShape::Subject
        })
    }

    /// Gives subject columns, by position, the destinations chosen on the
    /// screen, links by their names included. The caller validates the
    /// recipe.
    ///
    /// Sending back what [`Self::shown_target`] shows changes nothing, and
    /// `link` keeps the link a column has. A link that is taken away or
    /// replaced leaves `pending` the other columns it read, so nothing is
    /// dropped without a word.
    pub fn choose_targets(&mut self, chosen: &BTreeMap<usize, String>) {
        let changed: Vec<(usize, &str)> = chosen
            .iter()
            .filter(|&(&position, target)| {
                let keeps = target == LINK && self.own_columns().contains(&position);
                !keeps && self.shown_target(position) != *target
            })
            .map(|(&position, target)| (position, target.as_str()))
            .collect();
        for (position, target) in changed {
            self.choose_target(position, target);
        }
        self.settle_version();
    }

    /// Subject columns a link reads.
    fn own_columns(&self) -> Vec<usize> {
        let linked = |decision: &&Decision| decision.target == LINK;
        let columns = self.mapping.columns.iter().filter(linked);
        columns.map(|decision| decision.position).collect()
    }

    fn choose_target(&mut self, position: usize, target: &str) {
        let chosen = OwnLink::read(target);
        let old = self
            .own_link(position)
            .map(|(place, link)| (place, link.clone()));
        if let Some((_, link)) = &old {
            let read: Vec<usize> = link.columns().iter().map(|column| column.column).collect();
            for decision in &mut self.mapping.columns {
                if decision.target == LINK && read.contains(&decision.position) {
                    PENDING.clone_into(&mut decision.target);
                }
            }
        }
        let linked = chosen.is_some();
        let links = self.mapping.links.get_or_insert_default();
        let added = chosen.map(|link| link.mapping(self.mapping.subject, position));
        match (old, added) {
            (Some((place, _)), added) => {
                links.splice(place..=place, added);
            }
            (None, added) => links.extend(added),
        }
        if links.is_empty() {
            self.mapping.links = None;
        }
        if let Some(decision) = self
            .mapping
            .columns
            .iter_mut()
            .find(|decision| decision.position == position)
        {
            if linked { LINK } else { target }.clone_into(&mut decision.target);
        }
    }

    /// The version that holds what the recipe maps: a choice on the screen
    /// can add the first link or take the last one away.
    fn settle_version(&mut self) {
        let mapping = &self.mapping;
        let items = mapping.items.is_some()
            || mapping
                .columns
                .iter()
                .any(|decision| is_item_target(&decision.target));
        self.version = if mapping.patrons.is_some() {
            VERSION_PATRONS
        } else if mapping.links.is_some() {
            VERSION_LINKS
        } else if items {
            VERSION_ITEMS
        } else {
            VERSION
        };
    }
}
