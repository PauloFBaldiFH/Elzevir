// SPDX-License-Identifier: GPL-3.0-or-later
//! `find_subjects`: the subjects the library already has (docs/specs/interface/
//! assistant.md, section 5.10). A subject the assistant proposes is always one of them.

use elzevir_domain::catalog::SubjectKind;
use serde::Deserialize;
use serde_json::{Value, json};

use super::References;
use super::search::cut;
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use crate::authority_unlink::LinkedAuthority;
use crate::suggestions::{SUGGESTION_LIMIT, link_sources, lookup_prefix};

pub(super) const DESCRIPTION: &str = "Finds the subject headings the library already has, by \
the start of each word. Use it before prepare_subjects, and to say which subjects exist. It \
finds headings, not records: for the records about a subject, use search_catalog.";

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

pub(super) fn run(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let words = lookup_prefix(&asked.words)
        .filter(|words| words.chars().count() <= MAX_WORDS)
        .ok_or_else(|| Refused::because("words must have from 2 to 200 characters"))?;
    let found = tools
        .editing
        .suggestions
        .subjects(words, SUGGESTION_LIMIT)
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
