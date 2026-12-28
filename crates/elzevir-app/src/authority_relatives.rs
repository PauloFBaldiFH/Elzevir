// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities one leads to: broader, narrower and related terms, and the tree above it
//! (docs/specs/catalog/authorities.md, items 74 to 80).

use crate::authority_unlink::LinkedAuthority;

/// How far up the tree of an authority is read, and how many ways to the top at most.
pub const MAX_DEPTH: usize = 12;
/// See [`MAX_DEPTH`].
pub const MAX_PATHS: usize = 20;
/// How many authorities of each relation are read at most.
pub const MAX_RELATIVES: usize = 200;

/// An authority another leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relative {
    /// The authority: the agent it names when that is what was asked and it names one,
    /// else its subject.
    pub authority: LinkedAuthority,
    /// Its heading.
    pub heading: String,
}

/// Where an authority leads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relatives {
    /// The broader terms.
    pub broader: Vec<Relative>,
    /// The narrower terms.
    pub narrower: Vec<Relative>,
    /// The terms to see also.
    pub related: Vec<Relative>,
    /// Each way from a term with none broader down to the authority, which it leaves out.
    /// Empty when it has no broader term.
    pub paths: Vec<Vec<Relative>>,
    /// Whether there are more than the limits above let through.
    pub more: bool,
}

impl Relatives {
    /// Whether it leads nowhere.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.broader.is_empty() && self.narrower.is_empty() && self.related.is_empty()
    }
}
