// SPDX-License-Identifier: GPL-3.0-or-later
//! The online access of a record on the OPAC
//! (docs/specs/acquisitions/electronic-resources.md, section 8).

/// What can be read online of a record, besides the library's own files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnlineAccess {
    /// The addresses of the record itself (docs/specs/opac/search-and-record.md, item 22).
    pub addresses: Vec<OnlineAddress>,
    /// What the library subscribes to, a line for each platform.
    pub subscribed: Vec<SubscribedLine>,
    /// Where the reader signs in, when that may open one more line.
    pub sign_in: Option<String>,
}

impl OnlineAccess {
    /// Whether there is nothing in it.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.addresses.is_empty() && self.subscribed.is_empty()
    }
}

/// The titles of packages without a record that a search found
/// (docs/specs/acquisitions/electronic-resources.md, item 73).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LooseTitles {
    /// Those shown.
    pub titles: Vec<SubscribedTitle>,
    /// Whether there are others.
    pub has_more: bool,
}

/// A title the library subscribes to and has no record of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribedTitle {
    /// Its name.
    pub name: String,
    /// The first author of a book; empty when the vendor says none.
    pub author: String,
    /// Where it is read.
    pub lines: Vec<SubscribedLine>,
}

/// An address of the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineAddress {
    /// The address, which is also the link's text.
    pub address: String,
    /// Whether the address may be a link; otherwise it shows as text.
    pub link: bool,
    /// The way through the institution's proxy (docs/specs/opac/full-text.md, item 2).
    pub through: Option<String>,
    /// The player, for a recording kept in a site of the library.
    pub view: Option<crate::FileView>,
}

/// What the library subscribes to on one platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribedLine {
    /// The name of the platform.
    pub name: String,
    /// Which issues are there; empty when the vendor does not say.
    pub covers: Vec<String>,
    /// The way to it; `None` for who may not open it.
    pub way: Option<String>,
    /// Whom it is for, for who may not open it.
    pub whom: Vec<String>,
}
