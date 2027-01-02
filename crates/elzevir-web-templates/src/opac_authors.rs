// SPDX-License-Identifier: GPL-3.0-or-later
//! What the record in the OPAC tells of its authors
//! (docs/specs/catalog/authorities.md, items 86 to 88).

/// Who contributes to the Work of the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorBlock {
    /// Their heading.
    pub heading: String,
    /// Their page (authorities.md, item 125).
    pub url: String,
    /// What is told of them, one line for each kind.
    pub facts: Vec<AuthorFactLine>,
}

/// The facts of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorFactLine {
    /// The Fluent key of the kind.
    pub label_key: String,
    /// Each fact in words, with the address it leads to when it has one.
    pub values: Vec<(String, Option<String>)>,
}
