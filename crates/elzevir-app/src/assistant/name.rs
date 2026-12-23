// SPDX-License-Identifier: GPL-3.0-or-later
//! `prepare_name_correction`: what a new heading of one authority would change
//! (docs/specs/interface/assistant.md, section 5.14). It writes nothing: what it leaves is
//! a proposal, and [`NameShown::edit`] gives the command only while the authority is as
//! the card showed it.

use elzevir_domain::catalog::{AgentKind, SubjectKind};
use serde::Deserialize;
use serde_json::{Value, json};

use super::search::cut;
use super::subjects::{kind_of_agent, names};
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::authorities::{AuthorityReader, validate_agent_changes};
use crate::authority_impact::{AuthorityImpact, ImpactScope};
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::{AgentChange, AgentUpdate, CatalogReadError, SubjectUpdate};
use crate::editing::Edit;
use crate::suggestions::{AuthoritySuggestions, SUGGESTION_LIMIT};

pub(super) const DESCRIPTION: &str = "Prepares the correction of the name of one contributor or \
subject, in every work that has it. The name is a reference that find_names or find_subjects \
gave. It changes nothing: Elzevir shows the person a card with the name before and after and how \
many works change, and only the button of that card corrects it.";

/// What an authority names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Named {
    /// A contributor.
    Agent(AgentKind),
    /// A subject.
    Subject(SubjectKind),
}

/// The correction of a name as it would be, for the screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameShown {
    /// The authority.
    pub authority: LinkedAuthority,
    /// What it names.
    pub named: Named,
    /// The thesaurus of a subject.
    pub thesaurus: Option<String>,
    /// Its heading now.
    pub before: String,
    /// Its heading after.
    pub after: String,
    /// What the correction reaches.
    pub impact: AuthorityImpact,
}

/// An authority as it is now.
struct Stored {
    named: Named,
    thesaurus: Option<String>,
    heading: String,
    version: i64,
    impact: AuthorityImpact,
}

fn stored(
    authorities: &dyn AuthorityReader,
    authority: LinkedAuthority,
) -> Result<Option<Stored>, CatalogReadError> {
    let view = match authority {
        LinkedAuthority::Agent(id) => authorities
            .agent(id)?
            .map(|agent| (Named::Agent(agent.kind), None, agent.heading, agent.version)),
        LinkedAuthority::Subject(id) => authorities.subject(id)?.map(|subject| {
            let named = Named::Subject(subject.kind);
            (named, subject.thesaurus, subject.heading, subject.version)
        }),
    };
    let Some((named, thesaurus, heading, version)) = view else {
        return Ok(None);
    };
    let impact = authorities.impact(authority, ImpactScope::Correction)?;
    Ok(impact.map(|impact| Stored {
        named,
        thesaurus,
        heading,
        version,
        impact,
    }))
}

impl NameShown {
    /// The edit to apply, or `None` when the authority or its reach is no longer as this
    /// shows it. The command counts the Works again.
    ///
    /// # Errors
    /// When the catalog cannot be read.
    pub fn edit(
        &self,
        authorities: &dyn AuthorityReader,
    ) -> Result<Option<Edit>, CatalogReadError> {
        let same = |now: &Stored| {
            (now.named, &now.thesaurus, &now.heading) == (self.named, &self.thesaurus, &self.before)
                && (now.impact.works, now.impact.instances)
                    == (self.impact.works, self.impact.instances)
        };
        let now = stored(authorities, self.authority)?.filter(same);
        Ok(now.map(|now| {
            let changes = vec![AgentChange::Heading(self.after.clone())];
            let (row_version, works) = (now.version, Some(self.impact.works));
            match self.authority {
                LinkedAuthority::Agent(agent) => Edit::Agent(Box::new(AgentUpdate {
                    agent,
                    row_version,
                    changes,
                    works,
                })),
                LinkedAuthority::Subject(subject) => Edit::Subject(Box::new(SubjectUpdate {
                    subject,
                    row_version,
                    changes,
                    works,
                })),
            }
        }))
    }

    /// What the model reads.
    fn told(&self, reference: &str) -> Value {
        json!({
            "name": reference,
            "names": match self.named {
                Named::Agent(kind) => kind_of_agent(kind),
                Named::Subject(kind) => names(kind),
            },
            "now": cut(&self.before, 300),
            "after": cut(&self.after, 300),
            "works_that_change": self.impact.works,
            "records_that_change": self.impact.instances,
            "changed_so_far": 0,
        })
    }
}

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["name", "heading"],
        "properties": {
            "name": { "type": "string", "description": "A reference from this conversation, such as a1." },
            "heading": { "type": "string", "description": "The whole new name, as the person gave it, in the form the catalog uses, such as \"Assis, Machado de, 1839-1908\"." }
        }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    name: String,
    heading: String,
}

/// Whether another authority of the same class has this very heading.
fn taken(
    suggestions: &dyn AuthoritySuggestions,
    now: &Stored,
    heading: &str,
) -> Result<bool, CatalogReadError> {
    Ok(match now.named {
        Named::Agent(kind) => suggestions
            .agents(heading, SUGGESTION_LIMIT)?
            .iter()
            .any(|one| one.kind == kind && one.heading == heading),
        Named::Subject(kind) => {
            suggestions
                .subjects(heading, SUGGESTION_LIMIT)?
                .iter()
                .any(|one| {
                    (one.kind, one.heading.as_str(), &one.thesaurus)
                        == (kind, heading, &now.thesaurus)
                })
        }
    })
}

pub(super) fn run(tools: &Toolbox<'_>, references: &References, asked: &Asked) -> Outcome {
    let reference = asked.name.trim();
    let authority = references.authority(reference).ok_or_else(|| {
        Refused::because(
            "no name of this conversation has this reference: find_names and find_subjects give them",
        )
    })?;
    let heading: Vec<&str> = asked.heading.split_whitespace().collect();
    let after = heading.join(" ");
    let mut changes = [AgentChange::Heading(after.clone())];
    if validate_agent_changes(&mut changes).is_err() {
        return Err(Refused::because("the heading is empty or too long").into());
    }
    let unavailable = |_| Stopped::Unavailable;
    let now = stored(tools.editing.authorities, authority)
        .map_err(unavailable)?
        .ok_or_else(|| Refused::because("this name is no longer in the library"))?;
    if now.heading == after {
        return Err(Refused::because("it already has this name").into());
    }
    if taken(tools.editing.suggestions, &now, &after).map_err(unavailable)? {
        return Err(Refused::because(
            "another entry of the same kind already has this name: joining the two is a merge, \
             which a person does in the authorities",
        )
        .into());
    }
    let shown = NameShown {
        authority,
        named: now.named,
        thesaurus: now.thesaurus,
        before: now.heading,
        after,
        impact: now.impact,
    };
    Ok((shown.told(reference), Some(Shown::Name(Box::new(shown)))))
}
