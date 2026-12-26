// SPDX-License-Identifier: GPL-3.0-or-later
//! The ways to the full text: the group of the appearance page and the link of a record
//! (docs/specs/opac/full-text.md).

/// The "Full text by subscription" group of the appearance page (item 10).
pub struct FullTextGroup {
    /// The address of the proxy.
    pub proxy: String,
    /// The sites that go through it, one to a line.
    pub sites: String,
    /// The address of the resolver.
    pub resolver: String,
    /// The words of its link.
    pub label: String,
    /// The kinds of title it may be offered for.
    pub kinds: Vec<FullTextKind>,
}

/// A kind of title.
pub struct FullTextKind {
    /// Its value in the form.
    pub value: &'static str,
    /// Its name.
    pub label: String,
    /// Whether the resolver is offered for it.
    pub chosen: bool,
}

/// The link that asks the resolver for a record (item 6).
pub struct ResolverLink {
    /// Where it goes.
    pub address: String,
    /// Its words.
    pub label: String,
}

/// A link that looks for the title of a record in another catalog
/// (docs/specs/opac/title-elsewhere.md, item 1).
pub struct ElsewhereLink {
    /// The name of the place.
    pub name: &'static str,
    /// Where it goes.
    pub address: String,
}
