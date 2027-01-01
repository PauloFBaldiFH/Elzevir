// SPDX-License-Identifier: GPL-3.0-or-later
//! Link mappings of a version 3 recipe (ADR 0019, step 4n, increment 2).
//!
//! A link mapping says where the contributions, subjects or place of
//! publication of each title are: on the subject member, on a member the
//! subject points to (N:1), or on a member reached through a junction (N:N).
//! This module parses and validates them; it reads no rows.
use super::{Member, Recipe, RecipeError, is_false};
use elzevir_domain::catalog::{AgentKind, SubjectKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Format version of a recipe with link mappings (ADR 0019).
pub const VERSION_LINKS: u8 = 3;
/// Most link mappings one recipe may list.
pub const MAX_LINK_MAPPINGS: usize = 16;
/// Most values one agent kind map may list.
pub const MAX_KIND_VALUES: usize = 64;
/// Longest source value in an agent kind map, in bytes.
pub const MAX_KIND_VALUE_BYTES: usize = 64;
/// Longest thesaurus code.
pub const MAX_THESAURUS_CHARS: usize = 32;
/// Longest `label`, in characters.
pub const MAX_LABEL_CHARS: usize = 64;
/// The decision of a subject column that only a link mapping reads.
pub const LINK: &str = "link";

/// What a link mapping gives a title.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkRole {
    /// A contribution of the Work (`bf:contribution`).
    Contribution,
    /// A subject of the Work (`bf:subject`).
    Subject,
    /// The place of publication of the Instance.
    Place,
    /// The publisher of the Instance.
    Publisher,
    /// A note of the Instance.
    Note,
}

/// One link mapping.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LinkMapping {
    /// What the links are.
    pub role: LinkRole,
    /// 1-based member that holds the headings.
    pub member: usize,
    /// 1-based junction member, for the N:N shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<usize>,
    /// 1-based column of `member` with the headings.
    pub heading: usize,
    /// The agent or subject kind; the roles of the Instance have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<LinkKind>,
    /// Subject thesaurus code, such as `lcsh` or `local`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thesaurus: Option<String>,
    /// Subjects taken from no list.
    #[serde(default, skip_serializing_if = "is_false")]
    pub uncontrolled: bool,
    /// The contribution's relator, fixed or from a column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relator: Option<LinkRelator>,
    /// A column with one IRI or control number per heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<ColumnRef>,
    /// The first link this mapping gives a title is its main entry.
    #[serde(default, skip_serializing_if = "is_false")]
    pub primary: bool,
    /// Words written before each note, followed by `: `.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A column of the heading member or of the junction.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ColumnRef {
    /// 1-based member: the mapping's `member` or `via`.
    pub member: usize,
    /// 1-based column of that member.
    pub column: usize,
}

/// The kind of every link of a mapping.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum LinkKind {
    /// One kind for every link: an agent kind or a subject kind by name.
    Fixed(String),
    /// Agent kinds read from a column through the recipe's own map.
    Column(KindColumn),
}

/// Agent kinds read from a column: the source's codes stay in the recipe.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct KindColumn {
    /// 1-based member: the mapping's `member` or `via`.
    pub member: usize,
    /// 1-based column of that member.
    pub column: usize,
    /// Source value to agent kind; serialized in byte order.
    pub values: BTreeMap<String, AgentKind>,
}

/// A contribution's relator.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum LinkRelator {
    /// One LC relator code for every link, such as `aut`.
    Code(String),
    /// Relator codes or terms read from a column.
    Column(ColumnRef),
}

/// Where a mapping's headings are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkShape {
    /// On the subject member.
    Subject,
    /// On a member the subject has one foreign key to.
    ToOne,
    /// On a member reached through a junction member.
    Junction {
        /// 1-based junction member.
        via: usize,
    },
}

/// The shape of `link` in a recipe whose subject is member `subject`.
#[must_use]
pub fn shape(subject: usize, link: &LinkMapping) -> LinkShape {
    match link.via {
        Some(via) => LinkShape::Junction { via },
        None if link.member == subject => LinkShape::Subject,
        None => LinkShape::ToOne,
    }
}

/// Whether the reference a non-subject link mapping reads to its authority
/// member (the subject's in N:1, the junction's in N:N) leaves orphan rows
/// out (ADR 0022, spec "References with orphans", point 4).
#[must_use]
pub fn leaves_out_orphans(members: &[Member], subject: usize, link: &LinkMapping) -> bool {
    let from = match shape(subject, link) {
        LinkShape::Subject => return false,
        LinkShape::ToOne => subject,
        LinkShape::Junction { via } => via,
    };
    let key = link
        .member
        .checked_sub(1)
        .and_then(|index| members.get(index))
        .and_then(|member| member.primary_key.as_ref());
    from.checked_sub(1)
        .and_then(|index| members.get(index))
        .and_then(|member| member.foreign_keys.as_ref())
        .is_some_and(|keys| {
            keys.iter().any(|reference| {
                reference.member == link.member
                    && Some(&reference.key) == key
                    && reference.leaves_out_orphans()
            })
        })
}

/// A link mapping that breaks a rule of "Writing links".
#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone, Copy)]
pub enum LinkProblem {
    /// A version 3 recipe without links, links in another version, or more
    /// than [`MAX_LINK_MAPPINGS`].
    #[error("a version 3 recipe lists 1 to {MAX_LINK_MAPPINGS} link mappings")]
    Count,
    /// The role and the other fields do not go together.
    #[error("link mapping {index}: a field does not fit its role")]
    Role {
        /// 1-based link mapping.
        index: usize,
    },
    /// An unknown kind, a bad kind map or a fixed kind the role does not take.
    #[error("link mapping {index}: invalid kind")]
    Kind {
        /// 1-based link mapping.
        index: usize,
    },
    /// A thesaurus code outside the allowed form, or with `uncontrolled`.
    #[error("link mapping {index}: invalid thesaurus")]
    Thesaurus {
        /// 1-based link mapping.
        index: usize,
    },
    /// A fixed relator that is not on the LC relator list.
    #[error("link mapping {index}: the relator is not on the LC relator list")]
    Relator {
        /// 1-based link mapping.
        index: usize,
    },
    /// More than one mapping gives the main entry.
    #[error("link mapping {index}: only one mapping gives the main entry")]
    Primary {
        /// 1-based link mapping.
        index: usize,
    },
    /// None of the three shapes, or a member that cannot hold links.
    #[error("link mapping {index}: the members and keys fit none of the shapes")]
    Shape {
        /// 1-based link mapping.
        index: usize,
    },
    /// A column out of range, on another member, or named twice.
    #[error("link mapping {index}: invalid column")]
    Column {
        /// 1-based link mapping.
        index: usize,
    },
    /// A subject column decided `link` that no mapping names, or that the
    /// decision does not mark.
    #[error("subject column {position}: link decisions and link mappings disagree")]
    Decision {
        /// 1-based column of the subject member.
        position: usize,
    },
}

impl LinkMapping {
    /// Every column the mapping names, heading first.
    pub(super) fn columns(&self) -> Vec<ColumnRef> {
        let mut columns = vec![ColumnRef {
            member: self.member,
            column: self.heading,
        }];
        if let Some(LinkKind::Column(kind)) = &self.kind {
            columns.push(ColumnRef {
                member: kind.member,
                column: kind.column,
            });
        }
        if let Some(LinkRelator::Column(relator)) = &self.relator {
            columns.push(*relator);
        }
        columns.extend(self.identifier);
        columns
    }

    /// Whether the mapping still waits for a staff decision.
    #[must_use]
    pub fn pending(&self) -> bool {
        self.role == LinkRole::Subject && self.thesaurus.is_none() && !self.uncontrolled
    }
}

/// The agent kind named `name`.
#[must_use]
pub fn agent_kind(name: &str) -> Option<AgentKind> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

/// The subject kind named `name`; the old alias `agent` is not offered.
#[must_use]
pub fn subject_kind(name: &str) -> Option<SubjectKind> {
    (name != "agent")
        .then(|| serde_json::from_value(serde_json::Value::String(name.to_owned())).ok())
        .flatten()
}

/// Whether `code` is an offered code of the LC relator list.
#[must_use]
pub fn is_relator(code: &str) -> bool {
    elzevir_data::vocabulary::scheme("relators")
        .and_then(|scheme| scheme.concept(code))
        .is_some_and(|concept| !concept.deprecated)
}

fn valid_thesaurus(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= MAX_THESAURUS_CHARS
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn valid_kind_map(values: &BTreeMap<String, AgentKind>) -> bool {
    !values.is_empty()
        && values.len() <= MAX_KIND_VALUES
        && values
            .keys()
            .all(|value| !value.trim().is_empty() && value.len() <= MAX_KIND_VALUE_BYTES)
}

impl Recipe {
    /// The link mappings, empty below version 3.
    #[must_use]
    pub fn links(&self) -> &[LinkMapping] {
        self.mapping.links.as_deref().unwrap_or_default()
    }

    /// The shape of a link mapping of this valid recipe.
    #[must_use]
    pub fn link_shape(&self, link: &LinkMapping) -> LinkShape {
        shape(self.mapping.subject, link)
    }

    /// The version 3 rules on link mappings and `link` decisions.
    pub(super) fn validate_links(&self) -> Result<(), RecipeError> {
        let links = self.links();
        let count = match &self.mapping.links {
            Some(_) if self.version < VERSION_LINKS => true,
            Some(links) => links.is_empty() || links.len() > MAX_LINK_MAPPINGS,
            None => self.version == VERSION_LINKS,
        };
        if count {
            return Err(RecipeError::Links(LinkProblem::Count));
        }
        let mut subject_columns = BTreeSet::new();
        let mut primary = false;
        for (offset, link) in links.iter().enumerate() {
            let index = offset + 1;
            self.validate_link(index, link)?;
            if link.primary && std::mem::replace(&mut primary, true) {
                return Err(RecipeError::Links(LinkProblem::Primary { index }));
            }
            if self.link_shape(link) == LinkShape::Subject {
                for column in link.columns() {
                    if !subject_columns.insert(column.column) {
                        return Err(RecipeError::Links(LinkProblem::Column { index }));
                    }
                }
            }
        }
        for decision in &self.mapping.columns {
            if (decision.target == LINK) != subject_columns.contains(&decision.position) {
                return Err(RecipeError::Links(LinkProblem::Decision {
                    position: decision.position,
                }));
            }
        }
        Ok(())
    }

    fn validate_link(&self, index: usize, link: &LinkMapping) -> Result<(), RecipeError> {
        let problem = if !role_fits(link) {
            LinkProblem::Role { index }
        } else if !kind_fits(link) {
            LinkProblem::Kind { index }
        } else if link
            .thesaurus
            .as_deref()
            .is_some_and(|code| link.uncontrolled || !valid_thesaurus(code))
        {
            LinkProblem::Thesaurus { index }
        } else if matches!(&link.relator, Some(LinkRelator::Code(code)) if !is_relator(code)) {
            LinkProblem::Relator { index }
        } else if !self.shape_fits(link) {
            LinkProblem::Shape { index }
        } else if !self.columns_fit(link) {
            LinkProblem::Column { index }
        } else {
            return Ok(());
        };
        Err(RecipeError::Links(problem))
    }

    fn member(&self, number: usize) -> Option<&Member> {
        number
            .checked_sub(1)
            .and_then(|index| self.source.members.get(index))
    }

    /// The single foreign key of `from` whose `key` is the primary key of `to`.
    fn single_reference(&self, from: usize, to: usize) -> bool {
        let (Some(from), Some(primary)) = (
            self.member(from),
            self.member(to).and_then(|to| to.primary_key.as_deref()),
        ) else {
            return false;
        };
        from.foreign_keys
            .iter()
            .flatten()
            .filter(|reference| reference.member == to && reference.key == primary)
            .count()
            == 1
    }

    pub(super) fn shape_fits(&self, link: &LinkMapping) -> bool {
        let subject = self.mapping.subject;
        let items = self.mapping.items.as_ref().map(|items| items.member);
        let usable = |number: usize| self.member(number).is_some() && Some(number) != items;
        match link.via {
            None if link.member == subject => true,
            None => usable(link.member) && self.single_reference(subject, link.member),
            Some(via) => {
                usable(link.member)
                    && usable(via)
                    && link.member != subject
                    && via != subject
                    && via != link.member
                    && self.single_reference(via, subject)
                    && self.single_reference(via, link.member)
            }
        }
    }

    fn columns_fit(&self, link: &LinkMapping) -> bool {
        let mut seen = BTreeSet::new();
        link.columns().iter().all(|column| {
            let allowed = column.member == link.member || Some(column.member) == link.via;
            allowed
                && self
                    .member(column.member)
                    .is_some_and(|member| (1..=member.columns.len()).contains(&column.column))
                && seen.insert((column.member, column.column))
        })
    }
}

/// Whether each field is one the role takes.
fn role_fits(link: &LinkMapping) -> bool {
    let subject_only = link.thesaurus.is_some() || link.uncontrolled;
    let contribution_only = link.relator.is_some() || link.primary;
    let labelled = link.label.as_deref().is_some_and(|label| {
        link.role != LinkRole::Note
            || label.trim().is_empty()
            || label.chars().count() > MAX_LABEL_CHARS
            || label.chars().any(char::is_control)
    });
    if labelled {
        return false;
    }
    match link.role {
        LinkRole::Contribution => link.kind.is_some() && !subject_only,
        LinkRole::Subject => link.kind.is_some() && !contribution_only,
        LinkRole::Place | LinkRole::Publisher | LinkRole::Note => {
            link.kind.is_none() && !subject_only && !contribution_only && link.identifier.is_none()
        }
    }
}

/// Whether the kind is one the role takes.
fn kind_fits(link: &LinkMapping) -> bool {
    match (link.role, &link.kind) {
        (_, None) => true,
        (LinkRole::Contribution, Some(LinkKind::Fixed(name))) => agent_kind(name).is_some(),
        (LinkRole::Contribution, Some(LinkKind::Column(column))) => valid_kind_map(&column.values),
        (LinkRole::Subject, Some(LinkKind::Fixed(name))) => subject_kind(name).is_some(),
        (_, Some(_)) => false,
    }
}
