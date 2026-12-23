// SPDX-License-Identifier: GPL-3.0-or-later
//! `find_subjects` and `find_names`: the subjects and the contributors the library already
//! has (docs/specs/interface/assistant.md, sections 5.10 and 5.13). What the assistant
//! proposes about an authority is always about one of them.

use elzevir_domain::catalog::{AgentKind, SubjectKind};
use serde::Deserialize;
use serde_json::{Value, json};

use super::References;
use super::search::cut;
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use crate::authority_unlink::LinkedAuthority;
use crate::suggestions::{SUGGESTION_LIMIT, link_sources, lookup_prefix};

pub(super) const SUBJECTS: &str = "Finds the subject headings the library already has, by \
the start of each word. Use it before prepare_subjects, and to say which subjects exist. It \
finds headings, not records: for the records about a subject, use search_catalog.";

pub(super) const NAMES: &str = "Finds the names of contributors the library already has \
(people, families, organizations and meetings), by the start of each word. Use it before \
prepare_name_correction. It finds names, not records: for the records of an author, use \
search_catalog.";

/// Longest text searched, in characters.
const MAX_WORDS: usize = 200;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["words"],
        "properties": {
            "words": { "type": "string", "description": "One heading or the start of its words, in the language of the catalog, such as \"saude publ\"." }
        }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    words: String,
}

fn words(asked: &Asked) -> Result<&str, Refused> {
    lookup_prefix(&asked.words)
        .filter(|words| words.chars().count() <= MAX_WORDS)
        .ok_or_else(|| Refused::because("words must have from 2 to 200 characters"))
}

pub(super) fn contributors(
    tools: &Toolbox<'_>,
    references: &mut References,
    asked: &Asked,
) -> Outcome {
    let found = tools
        .editing
        .suggestions
        .agents(words(asked)?, SUGGESTION_LIMIT)
        .map_err(|_| Stopped::Unavailable)?;
    let names: Vec<Value> = found
        .into_iter()
        .map(|one| {
            json!({
                "name": references.of_authority(LinkedAuthority::Agent(one.id)),
                "heading": cut(&one.heading, 200),
                "names": kind_of_agent(one.kind),
                "works": one.works,
                "sources": link_sources(&one.links),
            })
        })
        .collect();
    let content = if names.is_empty() {
        json!({ "names": names, "note": "the library has no contributor with these words" })
    } else {
        json!({ "names": names, "more_may_exist": names.len() == SUGGESTION_LIMIT })
    };
    Ok((content, None))
}

pub(super) fn subjects(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let found = tools
        .editing
        .suggestions
        .subjects(words(asked)?, SUGGESTION_LIMIT)
        .map_err(|_| Stopped::Unavailable)?;
    let subjects: Vec<Value> = found
        .into_iter()
        .map(|one| {
            json!({
                "subject": references.of_authority(LinkedAuthority::Subject(one.id)),
                "heading": cut(&one.heading, 200),
                "names": names(one.kind),
                "thesaurus": one.thesaurus,
                "works": one.works,
                "sources": link_sources(&one.links),
            })
        })
        .collect();
    let content = if subjects.is_empty() {
        json!({ "subjects": subjects, "note": "the library has no subject with these words" })
    } else {
        json!({ "subjects": subjects, "more_may_exist": subjects.len() == SUGGESTION_LIMIT })
    };
    Ok((content, None))
}

/// What a contributor is, for the model.
pub(super) const fn kind_of_agent(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Person => "person",
        AgentKind::Family => "family",
        AgentKind::Organization => "organization",
        AgentKind::Meeting => "meeting",
    }
}

/// What a subject names, for the model.
pub(super) const fn names(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Topic => "topic",
        SubjectKind::Place => "place",
        SubjectKind::Person => "person",
        SubjectKind::Title => "title",
        SubjectKind::GenreForm => "genre or form",
        SubjectKind::Temporal => "period",
        SubjectKind::Organization => "organization",
        SubjectKind::Meeting => "meeting",
        SubjectKind::Family => "family",
    }
}
