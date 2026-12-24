// SPDX-License-Identifier: GPL-3.0-or-later
//! The keys a link index joins on, for the N:1 and N:N link mappings of a
//! complete recipe (spec `import-recipe.md`, Writing links, points 3 and 7).
//!
//! The index gives each title the rows of other members that its links
//! read. Its caller reads the members; this module only says, for one row,
//! which authority row and which title it refers to. A key is written as
//! the subject's `external_id` is: the `[header, value]` pairs of the
//! referenced primary key, in key order, with the referring row's values,
//! so a reference and the row it points to give the same text.

use std::borrow::Cow;

use super::links::{LinkMapping, LinkShape, shape};
use super::project::{ProjectionError, Projector};
use super::rehearse::present;
use super::{Column, Member};

/// One N:1 or N:N link mapping, compiled for the link index.
#[derive(Debug)]
pub struct LinkSource<'r> {
    mapping: usize,
    /// 1-based member that holds the headings.
    authority: usize,
    /// 1-based junction member; `None` for N:1, whose references are on
    /// the subject.
    via: Option<usize>,
    authority_columns: &'r [Column],
    authority_key: &'r [usize],
    referring_columns: &'r [Column],
    /// Zero-based referring columns of the junction or the subject, each
    /// with the header of the authority key column it refers to.
    to_authority: Vec<(usize, &'r str)>,
    /// As `to_authority`, the junction's reference to the subject.
    to_subject: Vec<(usize, &'r str)>,
}

impl LinkSource<'_> {
    /// The 0-based place of the mapping in `mapping.links`.
    #[must_use]
    pub fn mapping(&self) -> usize {
        self.mapping
    }

    /// The 1-based member that holds the headings.
    #[must_use]
    pub fn authority(&self) -> usize {
        self.authority
    }

    /// The 1-based junction member of an N:N mapping.
    #[must_use]
    pub fn via(&self) -> Option<usize> {
        self.via
    }

    /// The key of one row of the authority member, `None` when a component
    /// is blank.
    #[must_use]
    pub fn authority_key(&self, cells: &[String]) -> Option<String> {
        let pairs = self
            .authority_key
            .iter()
            .map(|&position| {
                let index = position.checked_sub(1)?;
                let column = self.authority_columns.get(index)?;
                Some([
                    Cow::Borrowed(column.header.as_str()),
                    present(column, cells.get(index)?)?,
                ])
            })
            .collect::<Option<Vec<_>>>()?;
        pairs_text(&pairs)
    }

    /// The authority key a row of the junction (N:N) or of the subject
    /// (N:1) refers to; `None` for a blank reference, which gives no link.
    #[must_use]
    pub fn refers_to_authority(&self, cells: &[String]) -> Option<String> {
        self.reference(&self.to_authority, cells)
    }

    /// The `external_id` of the title a junction row refers to; `None` for
    /// N:1 and for a blank reference.
    #[must_use]
    pub fn refers_to_title(&self, cells: &[String]) -> Option<String> {
        self.via?;
        self.reference(&self.to_subject, cells)
    }

    fn reference(&self, link: &[(usize, &str)], cells: &[String]) -> Option<String> {
        if link.is_empty() {
            return None;
        }
        let pairs = link
            .iter()
            .map(|&(index, header)| {
                Some([
                    Cow::Borrowed(header),
                    present(self.referring_columns.get(index)?, cells.get(index)?)?,
                ])
            })
            .collect::<Option<Vec<_>>>()?;
        pairs_text(&pairs)
    }
}

fn pairs_text(pairs: &[[Cow<'_, str>; 2]]) -> Option<String> {
    // An array of string pairs serializes the same way every time.
    serde_json::to_string(pairs).ok()
}

fn member(members: &[Member], number: usize) -> Option<&Member> {
    members.get(number.checked_sub(1)?)
}

/// The columns of `from`'s foreign key to `to`'s primary key, zero-based,
/// each with the header of the key column it refers to. Validation leaves
/// exactly one such key for the N:1 and N:N shapes.
fn reference(members: &[Member], from: usize, to: usize) -> Option<Vec<(usize, &str)>> {
    let target = member(members, to)?;
    let key = target.primary_key.as_deref()?;
    let found = member(members, from)?
        .foreign_keys
        .iter()
        .flatten()
        .find(|foreign| foreign.member == to && foreign.key == key)?;
    found
        .columns
        .iter()
        .zip(key)
        .map(|(&column, &position)| {
            let header = target.columns.get(position.checked_sub(1)?)?;
            Some((column.checked_sub(1)?, header.header.as_str()))
        })
        .collect()
}

impl<'r> Projector<'r> {
    /// The N:1 and N:N link mappings, in mapping order, for a link index.
    /// # Errors
    /// Refuses a mapping whose keys validation should have left in place.
    pub fn link_sources(&self) -> Result<Vec<LinkSource<'r>>, ProjectionError> {
        let (subject, members) = (self.subject_number(), self.sources());
        let mut found = Vec::new();
        for (index, link) in self.link_mappings().iter().enumerate() {
            let shaped = shape(subject, link);
            if shaped == LinkShape::Subject {
                continue;
            }
            found.push(compile(index, link, shaped, subject, members).ok_or(
                ProjectionError::LinkHeader {
                    member: link.member,
                },
            )?);
        }
        Ok(found)
    }

    /// Checks the decoded header of a member that a link mapping reads.
    /// # Errors
    /// Refuses a header that differs from the recipe's columns.
    pub fn check_link_header(
        &self,
        number: usize,
        header: &[String],
    ) -> Result<(), ProjectionError> {
        let same = member(self.sources(), number).is_some_and(|found| {
            header.len() == found.columns.len()
                && header
                    .iter()
                    .zip(&found.columns)
                    .all(|(text, column)| *text == column.header)
        });
        if same {
            Ok(())
        } else {
            Err(ProjectionError::LinkHeader { member: number })
        }
    }
}

fn compile<'r>(
    index: usize,
    link: &LinkMapping,
    shaped: LinkShape,
    subject: usize,
    members: &'r [Member],
) -> Option<LinkSource<'r>> {
    let authority = member(members, link.member)?;
    let (via, from) = match shaped {
        LinkShape::Junction { via } => (Some(via), via),
        LinkShape::Subject | LinkShape::ToOne => (None, subject),
    };
    Some(LinkSource {
        mapping: index,
        authority: link.member,
        via,
        authority_columns: &authority.columns,
        authority_key: authority.primary_key.as_deref()?,
        referring_columns: &member(members, from)?.columns,
        to_authority: reference(members, from, link.member)?,
        to_subject: match via {
            Some(_) => reference(members, from, subject)?,
            None => Vec::new(),
        },
    })
}
