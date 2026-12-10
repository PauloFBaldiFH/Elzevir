// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a page (docs/specs/interface/page-builder.md, item 35): each save keeps
//! what the page said before, with who wrote it and when, so a librarian can view an
//! earlier version and put it back into the form. Only the words are kept (title, format
//! and body); the address, state, window and links stay as the page has them now.

use jiff::Timestamp;

use crate::contents::{ContentBody, ContentTitle};

/// Most versions kept for one page; a save past it drops the oldest.
pub const KEPT_VERSIONS: usize = 20;

/// The number of a kept version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VersionId(pub i64);

/// What a page said before a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageVersion {
    /// Which version.
    pub id: VersionId,
    /// The title it had.
    pub title: ContentTitle,
    /// The text it had, in its format.
    pub body: ContentBody,
    /// The login of who wrote this version, if that account still exists.
    pub author: Option<String>,
    /// When this version was saved.
    pub saved_at: Timestamp,
}

/// A kept version as the form lists it, without its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionLine {
    /// Which version.
    pub id: VersionId,
    /// The login of who wrote it, if that account still exists.
    pub author: Option<String>,
    /// When it was saved.
    pub saved_at: Timestamp,
}
