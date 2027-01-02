// SPDX-License-Identifier: GPL-3.0-or-later
//! An authority as the OPAC shows it (docs/specs/catalog/authorities.md, items 125 to 132).

use elzevir_domain::catalog::SubjectKind;

use crate::author_facts::Fact;
use crate::authority_unlink::LinkedAuthority;

/// What the library and the record say of an authority that a reader may be told. The facts
/// are all there is: the library's choice says which of them show (item 128).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicAuthority {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its class.
    pub kind: SubjectKind,
    /// Its name.
    pub heading: String,
    /// Its other names, each once.
    pub variants: Vec<String>,
    /// When to use it.
    pub scope: Vec<String>,
    /// What is known of who it names, by kind.
    pub facts: Vec<Fact>,
}
