// SPDX-License-Identifier: GPL-3.0-or-later
//! Authorities: the agents that records share, edited once for all of them
//! (docs/specs/catalog/authorities.md).

use elzevir_domain::catalog::{AgentId, AgentKind, InstanceId, SubjectId, SubjectKind, WorkId};
use serde::Deserialize;

use crate::catalog::{
    AgentChange, AuthorityLink, AuthorityRole, CatalogReadError, NamePart, WorkAuthority,
};
use crate::editing::FieldError;

/// Most characters of an agent's heading.
pub const MAX_HEADING: usize = 2000;

/// Most characters of a search-only term, and most terms of an authority.
pub const MAX_SEARCH_TERM: usize = 200;
/// Most search-only terms one edit gives an authority.
pub const MAX_SEARCH_TERMS: usize = 50;

/// Most identifiers an authority's block shows, and one edit gives it.
pub const MAX_IDENTIFIERS: usize = 50;

/// An agent as its focused block shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentView {
    /// The agent.
    pub id: AgentId,
    /// Its kind.
    pub kind: AgentKind,
    /// Its authorized heading.
    pub heading: String,
    /// Its version, which an edit names.
    pub version: i64,
    /// How many Works name it as a contributor.
    pub works: usize,
    /// How many Instances those Works have: the records an edit changes.
    pub instances: usize,
    /// Its identifiers in other datasets (LC, VIAF, Wikidata), each once, as the Works
    /// that name it carry them.
    pub identifiers: Vec<AuthorityLink>,
    /// Its search-only terms, in order.
    pub search_terms: Vec<String>,
    /// Those of [`Self::identifiers`] that are the authority's own, which its block edits.
    pub own_identifiers: Vec<String>,
}

/// A subject as its focused block shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectView {
    /// The subject.
    pub id: SubjectId,
    /// What it names.
    pub kind: SubjectKind,
    /// Its heading, its subdivisions after ` -- `.
    pub heading: String,
    /// Its thesaurus code, such as `lcsh`.
    pub thesaurus: Option<String>,
    /// Its version, which an edit names.
    pub version: i64,
    /// How many Works have it as subject.
    pub works: usize,
    /// How many Instances those Works have: the records an edit changes.
    pub instances: usize,
    /// Its identifiers in other datasets (LC, VIAF, Wikidata), each once, as the Works
    /// that name it carry them.
    pub identifiers: Vec<AuthorityLink>,
    /// Its search-only terms, in order.
    pub search_terms: Vec<String>,
    /// Those of [`Self::identifiers`] that are the authority's own, which its block edits.
    pub own_identifiers: Vec<String>,
}

/// Port: reads the authorities records share. The store implements it.
pub trait AuthorityReader: Send + Sync {
    /// The agent, or `None` when no agent has this id.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn agent(&self, id: AgentId) -> Result<Option<AgentView>, CatalogReadError>;

    /// The subject, or `None` when no subject has this id.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn subject(&self, id: SubjectId) -> Result<Option<SubjectView>, CatalogReadError>;

    /// The authority and those of `works` that name it, in the order given, each once,
    /// as the unlink dialog shows them (authorities.md, item 18); `None` when the
    /// authority does not exist.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn unlinking(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
        works: &[WorkId],
    ) -> Result<Option<crate::authority_unlink::UnlinkingAuthority>, CatalogReadError>;

    /// The authority and the Works that name it, for its Works dialog (authorities.md,
    /// items 28 to 32); `None` when the authority does not exist.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn works_of(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
    ) -> Result<Option<crate::authority_works::AuthorityWorks>, CatalogReadError>;

    /// The broader, narrower and related terms of the authority (authorities.md, items 74 to
    /// 80); none when it does not exist or has no record.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn relatives(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
    ) -> Result<crate::authority_relatives::Relatives, CatalogReadError> {
        let _ = authority;
        Ok(crate::authority_relatives::Relatives::default())
    }

    /// What a reader may be told of `authority` (authorities.md, item 127); `None` when there
    /// is none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn public_authority(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
    ) -> Result<Option<crate::authority_public::PublicAuthority>, CatalogReadError> {
        let _ = authority;
        Ok(None)
    }

    /// The uses the records of these authorities say their headings are appropriate for
    /// (authorities.md, items 81 to 84), without those whose record says none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn heading_uses(
        &self,
        authorities: &[crate::authority_unlink::LinkedAuthority],
    ) -> Result<
        Vec<(
            crate::authority_unlink::LinkedAuthority,
            elzevir_domain::heading_use::HeadingUse,
        )>,
        CatalogReadError,
    > {
        let _ = authorities;
        Ok(Vec::new())
    }

    /// What is known of who contributes to the Work of `instance`, besides their names
    /// (authorities.md, item 86).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn author_facts(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<crate::author_facts::AuthorFacts>, CatalogReadError> {
        let _ = instance;
        Ok(Vec::new())
    }

    /// What an operation of `scope` on the authority changes and what else shows its name
    /// (authorities.md, items 42 to 49); `None` when the authority does not exist.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn impact(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
        scope: crate::authority_impact::ImpactScope,
    ) -> Result<Option<crate::authority_impact::AuthorityImpact>, CatalogReadError>;

    /// How many Works name both authorities of `pair`: those that keep one link where
    /// they had two (authority-merge.md, items 4 and 14).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn named_by_both(
        &self,
        pair: crate::authority_merge::MergedPair,
    ) -> Result<usize, CatalogReadError>;

    /// What the merge of `pair` does to their records when both have one (authority-merge.md,
    /// items 70 to 75).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn two_records(
        &self,
        pair: crate::authority_merge::MergedPair,
    ) -> Result<Option<crate::authority_merge::TwoRecords>, CatalogReadError>;

    /// The authority a merge kept for `removed`, following later merges, or `None` when
    /// no merge removed it (authority-merge.md, item 7).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn merged_into(
        &self,
        removed: crate::authority_unlink::LinkedAuthority,
    ) -> Result<Option<crate::authority_unlink::LinkedAuthority>, CatalogReadError>;

    /// Every agent and subject, the identifiers they carry and the pairs marked "Not the
    /// same": what the list of likely duplicates is computed from (authority-merge.md,
    /// items 17 and 18).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn duplicate_input(
        &self,
    ) -> Result<crate::authority_duplicates::DuplicateInput, CatalogReadError>;

    /// The groups of likely duplicates ([`crate::authority_duplicates::groups`]). Every
    /// heading of the catalog is compared, so a store may keep the answer until a command
    /// that may change it.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn duplicate_groups(
        &self,
    ) -> Result<Vec<crate::authority_duplicates::DuplicateGroup>, CatalogReadError> {
        self.duplicate_input()
            .map(|input| crate::authority_duplicates::groups(&input))
    }

    /// The part of [`AuthorityReader::duplicate_input`] that tells which authorities carry
    /// one identifier: their rows alone, so it is read in the time a hub page has
    /// (authority-merge.md, items 47 and 48).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn shared_identifiers(
        &self,
    ) -> Result<crate::authority_duplicates::DuplicateInput, CatalogReadError>;

    /// The agents and subjects that no Work names, in no order, and how many an authority
    /// record keeps (authority-merge.md, items 23 and 24).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn unused(&self) -> Result<crate::authority_unused::UnusedAuthorities, CatalogReadError>;

    /// An authority as its own page shows it; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authority_page(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
    ) -> Result<Option<crate::authority_page::AuthorityPage>, CatalogReadError>;

    /// The relations of an authority: broader, narrower and related, each by heading.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authority_relations(
        &self,
        authority: crate::authority_unlink::LinkedAuthority,
    ) -> Result<Vec<crate::authority_own_relations::ShownRelation>, CatalogReadError>;

    /// The authorities with this whole name or variant form, case and accents ignored, up
    /// to [`crate::authority_own_relations::MAX_NAMED`].
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authorities_named(
        &self,
        name: &str,
    ) -> Result<Vec<crate::authority_own_relations::NamedAuthority>, CatalogReadError>;

    /// How many authority records the library has, and how many headings its Works use
    /// that no record names (authority-merge.md, item 50).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn unrecorded_count(
        &self,
    ) -> Result<crate::authority_unrecorded::UnrecordedCount, CatalogReadError>;

    /// Page `page`, from 1, of those headings, the most used first (item 51).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn unrecorded(
        &self,
        page: usize,
    ) -> Result<Vec<crate::authority_unrecorded::UnrecordedHeading>, CatalogReadError>;

    /// The authorities independent records name, with their variant forms, and the catalog
    /// headings no record names (authority-merge.md, item 29).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn link_input(&self) -> Result<crate::authority_linking::LinkInput, CatalogReadError>;

    /// The headings to link ([`crate::authority_linking::plan`]). Every heading of the
    /// catalog is compared with every form of the records, so a store may keep the answer
    /// until a command that may change it.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn link_plan(&self) -> Result<crate::authority_linking::LinkPlan, CatalogReadError> {
        self.link_input()
            .map(|input| crate::authority_linking::plan(&input))
    }
}

/// Validates and normalizes the changes of an agent edit; every error at once.
///
/// # Errors
///
/// The fields that cannot be stored.
pub fn validate_agent_changes(changes: &mut [AgentChange]) -> Result<(), Vec<FieldError>> {
    let mut errors = Vec::new();
    for change in changes.iter_mut() {
        match change {
            AgentChange::Heading(heading) => {
                let trimmed = heading.trim();
                if trimmed.is_empty() || trimmed.chars().count() > MAX_HEADING {
                    errors.push(FieldError {
                        field: "heading",
                        message_key: "edit-error-heading-empty",
                    });
                }
                *heading = trimmed.to_owned();
            }
            AgentChange::DropOldForm(_) | AgentChange::SameName(_) => {}
            AgentChange::SearchTerms(terms) => {
                let mut seen = Vec::with_capacity(terms.len());
                *terms = std::mem::take(terms)
                    .iter()
                    .map(|term| term.split_whitespace().collect::<Vec<_>>().join(" "))
                    .filter(|term| {
                        let key = crate::authority_duplicates::folded(term);
                        let new = !key.is_empty() && !seen.contains(&key);
                        seen.push(key);
                        new
                    })
                    .collect();
                if terms.len() > MAX_SEARCH_TERMS
                    || terms
                        .iter()
                        .any(|term| term.chars().count() > MAX_SEARCH_TERM)
                {
                    errors.push(FieldError {
                        field: "search-terms",
                        message_key: "edit-error-search-terms",
                    });
                }
            }
            AgentChange::Identifiers(values) => {
                let mut seen = Vec::with_capacity(values.len());
                *values = std::mem::take(values)
                    .iter()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| {
                        let new = !value.is_empty() && !seen.contains(value);
                        seen.push(value.clone());
                        new
                    })
                    .collect();
                if values.len() > MAX_IDENTIFIERS {
                    errors.push(FieldError {
                        field: "identifiers",
                        message_key: "edit-error-identifiers",
                    });
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Where the parts of a name start after it is renamed from `old` to `new`
/// (docs/specs/catalog/authority-export.md, item 17): a part stays where it is when all
/// before it and its first character are the same, moves with the end of the name when that
/// is the same, and is forgotten otherwise.
///
/// Only the name counts: a subject's subdivisions, after ` -- `, are not in its parts.
#[must_use]
pub fn renamed_parts(old: &str, new: &str, parts: &[NamePart]) -> Vec<NamePart> {
    let name = |heading: &str| -> Vec<char> {
        let name = heading.split_once(" -- ").map_or(heading, |(name, _)| name);
        name.chars().collect()
    };
    let (old, new) = (name(old), name(new));
    let same_start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let mut kept: Vec<NamePart> = Vec::with_capacity(parts.len());
    for part in parts {
        let start = if part.start < same_start {
            part.start
        } else {
            let Some(end) = old.get(part.start..).filter(|end| !end.is_empty()) else {
                continue;
            };
            let Some(before) = new.strip_suffix(end) else {
                continue;
            };
            if !before.last().is_some_and(|c| c.is_whitespace()) {
                continue;
            }
            before.len()
        };
        if kept.last().is_none_or(|last| last.start < start) {
            kept.push(NamePart { start, ..*part });
        }
    }
    kept
}

/// What the "+ Authority" form sends: the authority by its class and heading, and the
/// role it takes in the Work.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LinkRequest {
    /// The class of the authority; the agent classes are also subject classes.
    pub kind: SubjectKind,
    /// The heading, stored or new.
    pub heading: String,
    /// The role in the Work.
    pub role: LinkRoleName,
    /// The relator code of a contributor.
    #[serde(default)]
    pub relator: Option<String>,
    /// The thesaurus code of a subject.
    #[serde(default)]
    pub thesaurus: Option<String>,
    /// The control number of the authority record approved from a source
    /// (fontes-de-autoridade.md, items 19 to 21).
    #[serde(default)]
    pub identifier: Option<String>,
}

/// Most characters of an approved authority's identifier (fontes-de-autoridade.md,
/// item 21).
pub const MAX_IDENTIFIER: usize = 256;

/// The roles the form offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkRoleName {
    /// Contributor of the Work.
    Contribution,
    /// Contributor of one of its Instances only.
    EditionContribution,
    /// Who published one of its Instances (item 98).
    Publisher,
    /// Who printed it.
    Printer,
    /// Who distributes it.
    Distributor,
    /// Subject of the Work.
    Subject,
    /// Place of publication of one of its Instances.
    Place,
}

impl LinkRoleName {
    /// The relator a role of the publication says by itself (item 98).
    const fn relator(self) -> Option<&'static str> {
        match self {
            Self::Publisher => Some("pbl"),
            Self::Printer => Some("prt"),
            Self::Distributor => Some("dst"),
            Self::Contribution | Self::EditionContribution | Self::Subject | Self::Place => None,
        }
    }
}

/// The link of `request` to `work`, validated by role: a contributor must be an agent,
/// and a place of publication a place, of `instance` (docs/specs/catalog/authorities.md).
/// Every error at once.
///
/// # Errors
///
/// The fields that cannot be stored.
pub fn link_request(
    work: WorkId,
    instance: Option<InstanceId>,
    request: LinkRequest,
) -> Result<WorkAuthority, Vec<FieldError>> {
    let mut errors = Vec::new();
    let heading = request.heading.trim().to_owned();
    if heading.is_empty() || heading.chars().count() > MAX_HEADING {
        errors.push(FieldError {
            field: "link",
            message_key: "edit-error-heading-empty",
        });
    }
    let code = |value: Option<String>| {
        value
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let identifier = code(request.identifier);
    if identifier
        .as_ref()
        .is_some_and(|identifier| identifier.chars().count() > MAX_IDENTIFIER)
    {
        errors.push(FieldError {
            field: "link",
            message_key: "link-error-identifier",
        });
    }
    let relator = request.role.relator().map(str::to_owned);
    let relator = relator.or_else(|| code(request.relator));
    let (agent, place) = (
        request.kind.agent().ok_or("link-error-not-an-agent"),
        request.kind == SubjectKind::Place,
    );
    let role = match request.role {
        LinkRoleName::Contribution => agent.map(|kind| AuthorityRole::Contribution {
            kind,
            heading,
            relator,
            identifier,
        }),
        LinkRoleName::EditionContribution
        | LinkRoleName::Publisher
        | LinkRoleName::Printer
        | LinkRoleName::Distributor => agent.and_then(|kind| {
            Ok(AuthorityRole::EditionContribution {
                instance: instance.ok_or("link-error-no-edition")?,
                kind,
                heading,
                relator,
                identifier,
            })
        }),
        LinkRoleName::Place if !place => Err("link-error-not-a-place"),
        LinkRoleName::Place => instance.ok_or("link-error-no-instance").map(|instance| {
            AuthorityRole::PublicationPlace {
                instance,
                heading,
                identifier,
            }
        }),
        LinkRoleName::Subject => Ok(AuthorityRole::Subject {
            kind: request.kind,
            heading,
            thesaurus: code(request.thesaurus),
            identifier,
        }),
    };
    match role {
        Ok(role) if errors.is_empty() => Ok(WorkAuthority { work, role }),
        Ok(_) => Err(errors),
        Err(message_key) => {
            errors.push(FieldError {
                field: "link",
                message_key,
            });
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::NamePartKind;

    use super::*;

    fn request(kind: SubjectKind, heading: &str, role: LinkRoleName) -> LinkRequest {
        LinkRequest {
            kind,
            heading: heading.to_owned(),
            role,
            relator: Some(" ill ".to_owned()),
            thesaurus: Some(String::new()),
            identifier: None,
        }
    }

    #[test]
    fn a_contributor_must_be_an_agent_and_a_subject_can_be_anything() {
        let work = WorkId(7);
        let link = link_request(
            work,
            None,
            request(
                SubjectKind::Person,
                " Portinari, Candido ",
                LinkRoleName::Contribution,
            ),
        )
        .unwrap();
        assert_eq!(
            link.role,
            AuthorityRole::Contribution {
                kind: AgentKind::Person,
                heading: "Portinari, Candido".to_owned(),
                relator: Some("ill".to_owned()),
                identifier: None,
            }
        );
        let topic = link_request(
            work,
            None,
            request(SubjectKind::Topic, "Cafe", LinkRoleName::Subject),
        )
        .unwrap();
        assert_eq!(
            topic.role,
            AuthorityRole::Subject {
                kind: SubjectKind::Topic,
                heading: "Cafe".to_owned(),
                thesaurus: None,
                identifier: None,
            }
        );
        let errors = link_request(
            work,
            None,
            request(SubjectKind::Topic, " ", LinkRoleName::Contribution),
        )
        .unwrap_err();
        let keys: Vec<_> = errors.iter().map(|error| error.message_key).collect();
        assert_eq!(
            keys,
            ["edit-error-heading-empty", "link-error-not-an-agent"]
        );
    }

    #[test]
    fn who_publishes_prints_or_distributes_is_a_contributor_of_the_edition() {
        for (role, relator) in [
            (LinkRoleName::Publisher, "pbl"),
            (LinkRoleName::Printer, "prt"),
            (LinkRoleName::Distributor, "dst"),
        ] {
            let asked = request(SubjectKind::Organization, "Casa Exemplo", role);
            let link = link_request(WorkId(7), Some(InstanceId(3)), asked).unwrap();
            assert_eq!(
                link.role,
                AuthorityRole::EditionContribution {
                    instance: InstanceId(3),
                    kind: AgentKind::Organization,
                    heading: "Casa Exemplo".to_owned(),
                    relator: Some(relator.to_owned()),
                    identifier: None,
                }
            );
            let none = request(SubjectKind::Organization, "Casa Exemplo", role);
            assert!(link_request(WorkId(7), None, none).is_err());
            let place = request(SubjectKind::Place, "Curitiba (PR)", role);
            assert!(link_request(WorkId(7), Some(InstanceId(3)), place).is_err());
        }
    }

    #[test]
    fn a_heading_is_trimmed_and_cannot_be_empty() {
        let mut changes = vec![AgentChange::Heading("  Assis, Machado de ".to_owned())];
        assert!(validate_agent_changes(&mut changes).is_ok());
        assert_eq!(
            changes,
            [AgentChange::Heading("Assis, Machado de".to_owned())]
        );
        let mut empty = vec![AgentChange::Heading(" ".to_owned())];
        let errors = validate_agent_changes(&mut empty).unwrap_err();
        assert_eq!(errors[0].field, "heading");
    }

    /// The parts of `name`, written `First|d 1900|t Title`, and the name itself.
    fn parts(name: &str) -> (String, Vec<NamePart>) {
        let mut pieces = name.split('|');
        let mut heading = pieces.next().unwrap().to_owned();
        let mut parts = Vec::new();
        for piece in pieces {
            let (code, text) = piece.split_once(' ').unwrap();
            heading.push(' ');
            parts.push(NamePart {
                kind: match code {
                    "d" => NamePartKind::Date,
                    _ => NamePartKind::Subordinate,
                },
                start: heading.chars().count(),
            });
            heading.push_str(text);
        }
        (heading, parts)
    }

    #[test]
    fn the_parts_of_a_name_follow_its_rename() {
        for (old, new) in [
            // The name before the dates changes; accents count as one character.
            (
                "Assis, Joaquim,|d 1839-1908",
                "Machado de Assis, João,|d 1839-1908",
            ),
            // The dates themselves are completed, or corrected.
            ("Lima, Ana,|d 1950-", "Lima, Ana,|d 1950-2020"),
            ("Lima, Ana,|d 1950-2020", "Lima, Ana,|d 1951-2020"),
            // The first name changes over two subordinate units, then only the last unit.
            ("Brasil.|b Órgão A.|b Setor", "Brazil.|b Órgão A.|b Setor"),
            ("Brasil.|b Órgão A.|b Setor", "Brasil.|b Órgão A.|b Sala"),
            ("Lima, Ana,|d 1950-", "Lima, Ana"),
            ("Lima, Ana,|d 1950-", "Lima-Prado, A."),
        ] {
            let (old, before) = parts(old);
            let (new, after) = parts(new);
            assert_eq!(renamed_parts(&old, &new, &before), after, "{old} to {new}");
        }
    }

    #[test]
    fn a_part_never_starts_a_name_nor_repeats_a_place() {
        let (old, before) = parts("A|b B|b B");
        let (new, after) = parts("A|b B");
        assert_eq!(renamed_parts(&old, &new, &before), after);
        let (old, before) = parts("Lima|d 1950");
        assert!(renamed_parts(&old, "1950", &before).is_empty());
        assert!(renamed_parts(&old, "Ana1950", &before).is_empty());
        // A part the store kept beyond the name is forgotten.
        let stray = [NamePart {
            kind: NamePartKind::Date,
            start: 99,
        }];
        assert!(renamed_parts("Lima", "Lima, Ana", &stray).is_empty());
    }

    #[test]
    fn the_subdivisions_are_not_part_of_the_name() {
        let (old, before) = parts("Lima, Ana,|d 1950-");
        let (new, after) = parts("Lima, Bia,|d 1950-");
        let old = format!("{old} -- Crítica");
        let new = format!("{new} -- Estudo");
        assert_eq!(renamed_parts(&old, &new, &before), after);
    }
}
