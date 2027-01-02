// SPDX-License-Identifier: GPL-3.0-or-later
//! What the authority records say of those who contribute to a Work
//! (docs/specs/catalog/authorities.md, items 85 to 89).

pub use elzevir_domain::author_facts::FactKind;
use elzevir_domain::catalog::AgentId;

/// Most facts kept of one authority record.
pub const MAX_FACTS: usize = 100;

/// Most characters of a fact.
pub const MAX_FACT_CHARS: usize = 1_000;

/// One thing an authority record says of a person or an organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// What it is about.
    pub kind: FactKind,
    /// In words: a place, an occupation, an address.
    pub text: String,
    /// When it began, as the record says it.
    pub since: Option<String>,
    /// When it ended, as the record says it.
    pub until: Option<String>,
    /// The web address of what the words name.
    pub address: Option<String>,
}

/// Who contributes to a Work, with what their authority record says of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorFacts {
    /// Who they are.
    pub agent: AgentId,
    /// Their heading.
    pub heading: String,
    /// The facts, by kind and in the order of the record.
    pub facts: Vec<Fact>,
}
