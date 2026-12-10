// SPDX-License-Identifier: GPL-3.0-or-later
//! Existing agents and subjects suggested while cataloguing (docs/specs/catalog/editing.md,
//! items 33 to 37), so that a name links to the entity already there instead of creating a
//! duplicate.

use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};

use crate::catalog::{AuthorityLink, CatalogReadError};

/// How many suggestions a lookup returns at most.
pub const SUGGESTION_LIMIT: usize = 10;

/// Fewer characters than this suggest nothing.
pub const MIN_PREFIX: usize = 2;

/// An existing agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSuggestion {
    /// The stored Agent, which the row links when chosen (editing.md, item 43).
    pub id: AgentId,
    /// Authorized name.
    pub heading: String,
    /// Person, organization, meeting or family.
    pub kind: AgentKind,
    /// The links that tell it apart from a homonym; empty for a local heading.
    pub links: Vec<AuthorityLink>,
    /// How many Works it contributes to.
    pub works: u64,
}

/// An existing subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectSuggestion {
    /// The stored Subject, which the row links when chosen (editing.md, item 43).
    pub id: SubjectId,
    /// Heading.
    pub heading: String,
    /// What it names.
    pub kind: SubjectKind,
    /// Thesaurus code, when it has one.
    pub thesaurus: Option<String>,
    /// What its last subdivisions name, as [`crate::catalog::NewSubject::subdivisions`].
    pub subdivisions: Vec<SubjectKind>,
    /// The links that tell it apart from a homonym; empty for a local heading.
    pub links: Vec<AuthorityLink>,
    /// How many Works it is a subject of.
    pub works: u64,
}

/// Port: the suggestions of authorities known by id, in any order, without those that no
/// longer exist (editing.md, item 62).
pub trait SuggestionsById: Send + Sync {
    /// The agents among `ids` still stored.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn agents_by_id(&self, ids: &[AgentId]) -> Result<Vec<AgentSuggestion>, CatalogReadError>;

    /// The controlled subjects among `ids` still stored.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn subjects_by_id(&self, ids: &[SubjectId])
    -> Result<Vec<SubjectSuggestion>, CatalogReadError>;
}

/// Where an authority's links come from, for telling homonyms apart (editing.md,
/// item 42): LCNAF, LCSH, VIAF and Wikidata by their addresses, another address by its
/// host, and a control number by the organization code in its parentheses (`(DLC)` is LC).
/// Each source once, in the links' order; empty for a local heading.
#[must_use]
pub fn link_sources(links: &[AuthorityLink]) -> Vec<String> {
    let mut sources: Vec<String> = Vec::new();
    for link in links {
        if let Some(source) = link_source(link.value.trim())
            && !sources.contains(&source)
        {
            sources.push(source);
        }
    }
    sources
}

fn link_source(value: &str) -> Option<String> {
    if let Some(rest) = value.strip_prefix('(') {
        let code = rest.split_once(')')?.0.trim();
        return match code {
            "" => None,
            "DLC" => Some("LC".to_owned()),
            _ => Some(code.to_owned()),
        };
    }
    let address = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?;
    let (host, path) = address.split_once('/').unwrap_or((address, ""));
    let host = host.strip_prefix("www.").unwrap_or(host);
    Some(
        match (host, path) {
            ("id.loc.gov", path) if path.starts_with("authorities/names") => "LCNAF",
            ("id.loc.gov", path) if path.starts_with("authorities/subjects") => "LCSH",
            ("viaf.org", _) => "VIAF",
            ("wikidata.org", _) => "Wikidata",
            ("", _) => return None,
            (host, _) => host,
        }
        .to_owned(),
    )
}

/// Port: looks up existing agents and subjects by the start of their name. The store
/// implements it.
pub trait AuthoritySuggestions {
    /// Agents whose name starts with `prefix`, ignoring ASCII case, in name order.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn agents(&self, prefix: &str, limit: usize) -> Result<Vec<AgentSuggestion>, CatalogReadError>;

    /// Subjects whose heading starts with `prefix`, ignoring ASCII case, in heading order.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn subjects(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<SubjectSuggestion>, CatalogReadError>;
}

/// The prefix to look up, trimmed; `None` when it is too short to suggest anything.
#[must_use]
pub fn lookup_prefix(typed: &str) -> Option<&str> {
    let prefix = typed.trim();
    (prefix.chars().count() >= MIN_PREFIX).then_some(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_domain::catalog::AuthorityLinkKind;

    #[test]
    fn sources_are_read_from_the_links() {
        let links: Vec<AuthorityLink> = [
            "http://id.loc.gov/authorities/names/n79029745",
            "https://viaf.org/viaf/49225309",
            "(DLC)n  79029745",
            "(BR-RjBN)000012345",
            "http://www.wikidata.org/entity/Q311145",
            "https://id.loc.gov/authorities/subjects/sh85076502",
            "http://example.org/a/1",
            "() 12",
            "n 1234",
            "https://viaf.org/viaf/2",
        ]
        .into_iter()
        .map(|value| AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: value.to_owned(),
        })
        .collect();
        assert_eq!(
            link_sources(&links),
            [
                "LCNAF",
                "VIAF",
                "LC",
                "BR-RjBN",
                "Wikidata",
                "LCSH",
                "example.org"
            ]
        );
        assert!(link_sources(&[]).is_empty());
    }

    #[test]
    fn short_or_blank_input_suggests_nothing() {
        assert_eq!(lookup_prefix(" a "), None);
        assert_eq!(lookup_prefix("   "), None);
        assert_eq!(lookup_prefix(" Ma "), Some("Ma"));
        assert_eq!(lookup_prefix("Ão"), Some("Ão"));
    }
}
