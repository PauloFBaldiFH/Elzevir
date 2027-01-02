// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging an agent or a subject into another of the same class from its block
//! (docs/specs/catalog/authority-merge.md, items 13 to 16 and 49).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::authorities::{AgentView, AuthorityReader, SubjectView};
use elzevir_app::authority_duplicates::likely;
use elzevir_app::authority_impact::{AuthorityImpact, ImpactScope};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair, TwoRecords};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::editing::Edit;
use elzevir_app::suggestions::{AuthoritySuggestions, MIN_PREFIX};
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_web_templates::{
    AuthorityMergeDialog, I18n, ImpactNote, MergeSide, MergeSwap, MoveChoice,
};
use serde::Deserialize;

use crate::authority_impact::note;
use crate::editing::{apply, authorize};
use crate::icons::{agent_icon, subject_icon};
use crate::item_move::{Destination, MAX_QUERY_CHARS};
use crate::new_record::refused;
use crate::{AppState, render};

/// Most authorities the search suggests.
const MAX_MERGE_CHOICES: usize = 8;

/// The merge command, as the dialog sends it (item 16).
#[derive(Debug, Deserialize)]
pub(crate) struct MergeBody {
    /// The authority kept.
    into: i64,
    /// The version of the authority removed when the dialog read it.
    from_version: i64,
    /// The version of the authority kept when the dialog read it.
    into_version: i64,
}

/// `GET /equipe/acervo/autoridade/{id}/fundir?para=…` (items 13 and 14).
pub(crate) async fn agent_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(destination): Query<Destination>,
) -> Response {
    dialog(
        state,
        &headers,
        LinkedAuthority::Agent(AgentId(id)),
        destination,
    )
    .await
}

/// `GET /equipe/acervo/assunto/{id}/fundir?para=…` (items 13 and 14).
pub(crate) async fn subject_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(destination): Query<Destination>,
) -> Response {
    let authority = LinkedAuthority::Subject(SubjectId(id));
    dialog(state, &headers, authority, destination).await
}

/// `POST /equipe/acervo/autoridade/{id}/fundir` (item 16).
pub(crate) async fn merge_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MergeBody>,
) -> Response {
    let pair = MergedPair::Agents {
        from: AgentId(id),
        into: AgentId(body.into),
    };
    merge(state, &headers, pair, &body).await
}

/// `POST /equipe/acervo/assunto/{id}/fundir` (item 16).
pub(crate) async fn merge_subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MergeBody>,
) -> Response {
    let pair = MergedPair::Subjects {
        from: SubjectId(id),
        into: SubjectId(body.into),
    };
    merge(state, &headers, pair, &body).await
}

/// The dialog's path for `authority`.
pub(crate) fn endpoint(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}/fundir", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}/fundir", id.0),
    }
}

/// What a choice sends back: `bf:Agent/12` or `bf:Subject/12`.
pub(crate) fn chosen(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("bf:Agent/{}", id.0),
        LinkedAuthority::Subject(id) => format!("bf:Subject/{}", id.0),
    }
}

/// The authority a choice names, of the same class as `from`.
fn parse_chosen(from: LinkedAuthority, text: &str) -> Option<LinkedAuthority> {
    match from {
        LinkedAuthority::Agent(_) => text
            .strip_prefix("bf:Agent/")
            .and_then(|id| id.parse().ok())
            .map(|id| LinkedAuthority::Agent(AgentId(id))),
        LinkedAuthority::Subject(_) => text
            .strip_prefix("bf:Subject/")
            .and_then(|id| id.parse().ok())
            .map(|id| LinkedAuthority::Subject(SubjectId(id))),
    }
}

/// An authority as the dialog reads it: its kind's icon and class, its kind to compare,
/// and its side.
struct Read {
    icon: &'static str,
    kind_key: &'static str,
    kind: u8,
    side: MergeSide,
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn from_agent(agent: AgentView) -> Read {
    Read {
        icon: agent_icon(agent.kind),
        kind_key: "staff-badge-agent",
        kind: agent.kind.code(),
        side: MergeSide {
            id: agent.id.0,
            heading: agent.heading,
            version: agent.version,
            works: count(agent.works),
            records: count(agent.instances),
        },
    }
}

fn from_subject(subject: SubjectView) -> Read {
    Read {
        icon: subject_icon(subject.kind),
        kind_key: "staff-badge-subject",
        kind: subject.kind.code(),
        side: MergeSide {
            id: subject.id.0,
            heading: subject.heading,
            version: subject.version,
            works: count(subject.works),
            records: count(subject.instances),
        },
    }
}

fn read(
    reader: &dyn AuthorityReader,
    authority: LinkedAuthority,
) -> Result<Option<Read>, CatalogReadError> {
    Ok(match authority {
        LinkedAuthority::Agent(id) => reader.agent(id)?.map(from_agent),
        LinkedAuthority::Subject(id) => reader.subject(id)?.map(from_subject),
    })
}

/// The authorities of the same kind whose heading or variant starts with `query`, with
/// their usage, but the one removed (item 14).
fn choices(
    suggestions: &dyn AuthoritySuggestions,
    t: &I18n,
    from: LinkedAuthority,
    kind: u8,
    query: &str,
) -> Result<Vec<MoveChoice>, CatalogReadError> {
    if query.chars().count() < MIN_PREFIX {
        return Ok(Vec::new());
    }
    let found: Vec<(LinkedAuthority, String, u64)> = match from {
        LinkedAuthority::Agent(_) => suggestions
            .agents(query, MAX_MERGE_CHOICES + 1)?
            .into_iter()
            .filter(|agent| agent.kind.code() == kind)
            .map(|agent| (LinkedAuthority::Agent(agent.id), agent.heading, agent.works))
            .collect(),
        LinkedAuthority::Subject(_) => suggestions
            .subjects(query, MAX_MERGE_CHOICES + 1)?
            .into_iter()
            .filter(|subject| subject.kind.code() == kind)
            .map(|subject| {
                let id = LinkedAuthority::Subject(subject.id);
                (id, subject.heading, subject.works)
            })
            .collect(),
    };
    Ok(found
        .into_iter()
        .filter(|(authority, _, _)| *authority != from)
        .take(MAX_MERGE_CHOICES)
        .map(|(authority, heading, works)| MoveChoice {
            value: chosen(authority),
            title: heading,
            detail: None,
            number: t.get_numbers("merge-works", &[("count", works)]),
        })
        .collect())
}

/// The likely duplicates of the authority removed, most used first, and the line that says
/// how many there are (item 49).
fn likely_choices(
    reader: &dyn AuthorityReader,
    t: &I18n,
    from: LinkedAuthority,
) -> Result<(Vec<MoveChoice>, String), CatalogReadError> {
    let found = likely(reader.duplicate_groups()?, from);
    let line = if found.is_empty() {
        t.get("merge-likely-none")
    } else if found.len() > MAX_MERGE_CHOICES {
        let shown = [
            ("count", count(found.len())),
            ("shown", count(MAX_MERGE_CHOICES)),
        ];
        t.get_numbers("merge-likely-more", &shown)
    } else {
        t.get_numbers("merge-likely", &[("count", count(found.len()))])
    };
    let choices = found.into_iter().take(MAX_MERGE_CHOICES);
    let choices = choices
        .map(|row| MoveChoice {
            value: chosen(row.authority),
            title: row.heading,
            detail: row.source,
            number: t.get_numbers("merge-works", &[("count", row.works)]),
        })
        .collect();
    Ok((choices, line))
}

/// What the dialog shows once the authority kept is read.
struct Chosen {
    into: Option<MergeSide>,
    problem: Option<&'static str>,
    both: u64,
    records: Option<TwoRecords>,
}

fn choose(
    reader: &dyn AuthorityReader,
    from: LinkedAuthority,
    kind: u8,
    into: LinkedAuthority,
) -> Result<Chosen, CatalogReadError> {
    let refused = |problem| Chosen {
        into: None,
        problem: Some(problem),
        both: 0,
        records: None,
    };
    if into == from {
        return Ok(refused("merge-error-itself"));
    }
    let Some(kept) = read(reader, into)? else {
        return Ok(refused("merge-not-found"));
    };
    if kept.kind != kind {
        return Ok(refused("merge-error-kind"));
    }
    let pair = match (from, into) {
        (LinkedAuthority::Agent(from), LinkedAuthority::Agent(into)) => {
            MergedPair::Agents { from, into }
        }
        (LinkedAuthority::Subject(from), LinkedAuthority::Subject(into)) => {
            MergedPair::Subjects { from, into }
        }
        _ => return Ok(refused("merge-error-kind")),
    };
    let records = reader.two_records(pair)?;
    if records.is_some_and(|both| !both.same_class) {
        return Ok(refused("merge-error-kind"));
    }
    Ok(Chosen {
        into: Some(kept.side),
        problem: None,
        both: count(reader.named_by_both(pair)?),
        records,
    })
}

async fn dialog(
    state: AppState,
    headers: &HeaderMap,
    from: LinkedAuthority,
    destination: Destination,
) -> Response {
    if let Some(refused) = refused(&state, headers) {
        return refused;
    }
    let query: String = destination
        .para
        .trim()
        .chars()
        .take(MAX_QUERY_CHARS)
        .collect();
    let shared = state.clone();
    let text = query.clone();
    let built = tokio::task::spawn_blocking(move || {
        let ports = &shared.inner.staff_ports;
        build(
            &*ports.authorities,
            &*ports.suggestions,
            &shared.inner.i18n,
            from,
            &text,
        )
    })
    .await;
    let Ok(Ok(built)) = built else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(built) = built else {
        return (StatusCode::NOT_FOUND, "no such authority").into_response();
    };
    render(&built.dialog(&state.inner.i18n, from, query))
}

/// The dialog's reading, before it is drawn.
struct Built {
    impact: AuthorityImpact,
    from: Read,
    chosen: Option<(LinkedAuthority, Chosen)>,
    choices: Vec<MoveChoice>,
    likely: Option<String>,
    not_found: bool,
}

fn build(
    reader: &dyn AuthorityReader,
    suggestions: &dyn AuthoritySuggestions,
    t: &I18n,
    from: LinkedAuthority,
    query: &str,
) -> Result<Option<Built>, CatalogReadError> {
    let Some(removed) = read(reader, from)? else {
        return Ok(None);
    };
    let impact = reader.impact(from, ImpactScope::Merge)?.unwrap_or_default();
    let chosen = match parse_chosen(from, query) {
        Some(into) => Some((into, choose(reader, from, removed.kind, into)?)),
        None => None,
    };
    let (choices, likely) = match (&chosen, query) {
        (Some(_), _) => (Vec::new(), None),
        (None, "") => {
            let (choices, line) = likely_choices(reader, t, from)?;
            (choices, Some(line))
        }
        (None, query) => (choices(suggestions, t, from, removed.kind, query)?, None),
    };
    Ok(Some(Built {
        not_found: chosen.is_none() && !query.is_empty() && choices.is_empty(),
        impact,
        from: removed,
        chosen,
        choices,
        likely,
    }))
}

impl Built {
    /// The dialog; the field keeps what was typed, never a chosen authority's number.
    fn dialog(self, t: &I18n, from: LinkedAuthority, query: String) -> AuthorityMergeDialog<'_> {
        let records = self.chosen.as_ref().and_then(|(_, picked)| picked.records);
        let (into, problem, both, swap) = match self.chosen {
            Some((authority, picked)) => {
                let swap = picked.into.as_ref().map(|_| MergeSwap {
                    endpoint: endpoint(authority),
                    choose: chosen(from),
                });
                (picked.into, picked.problem, picked.both, swap)
            }
            None => (None, self.not_found.then_some("merge-not-found"), 0, None),
        };
        let query = if parse_chosen(from, &query).is_some() {
            String::new()
        } else {
            query
        };
        AuthorityMergeDialog {
            t,
            // A merge changes no name, so the same one elsewhere is not its matter.
            impact: ImpactNote {
                same_name: None,
                ..note(t, from, &self.from.side.heading, &self.impact)
            },
            endpoint: endpoint(from),
            icon: self.from.icon,
            kind_key: self.from.kind_key,
            from: self.from.side,
            into,
            query,
            choices: self.choices,
            likely: self.likely,
            problem,
            both,
            other_half: records.map(|both| count(both.other_works)),
            swap,
        }
    }
}

async fn merge(
    state: AppState,
    headers: &HeaderMap,
    pair: MergedPair,
    body: &MergeBody,
) -> Response {
    let session = match authorize(&state, headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let merge = AuthorityMerge {
        pair,
        from_version: body.from_version,
        into_version: body.into_version,
    };
    apply(&state, &session, Edit::Merge(Box::new(merge))).await
}

/// The kept authority's block, for a block of an authority a merge removed (item 7):
/// `None` when no merge removed it.
pub(crate) async fn redirect(state: &AppState, removed: LinkedAuthority) -> Option<Response> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    let kept = tokio::task::spawn_blocking(move || reader.merged_into(removed))
        .await
        .ok()?
        .ok()??;
    let path = match kept {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}/campos", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}/campos", id.0),
    };
    // Undoing the merge brings the removed one back, and browsers keep a 301 for good unless
    // told to ask again (item 7).
    Some(
        (
            StatusCode::MOVED_PERMANENTLY,
            [
                (LOCATION, path),
                (CACHE_CONTROL, "private, no-cache".to_owned()),
            ],
        )
            .into_response(),
    )
}
