// SPDX-License-Identifier: GPL-3.0-or-later
//! The focused block of an authority, an agent or a subject: its form, which says how
//! many records saving it changes, and its edit (docs/specs/catalog/authorities.md).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authorities::{
    LinkRequest, MAX_SEARCH_TERM, link_request, validate_agent_changes,
};
use elzevir_app::authority_identity::MAX_IDENTIFIER_CHARS;
use elzevir_app::authority_impact::{AuthorityImpact, ImpactScope};
use elzevir_app::authority_relatives::{Relative, Relatives};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, AuthorityLink, CatalogReadError, SubjectUpdate,
};
use elzevir_app::editing::{Edit, FieldError};
use elzevir_app::source_servers::ServerRecords;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId, WorkId};
use elzevir_web_templates::{
    AuthorityNote, AuthorityStation, FieldAsked, FormField, FormInput, FormPart, FormSection,
    IdentifierChip, NewRecordForm, RecordForm, RelativesLine,
};
use serde::Deserialize;

use crate::editing::{apply, authorize, invalid};
use crate::record_form::link_field;
use crate::source_servers::station_sources;
use crate::staff::current_session;
use crate::{AppState, render};

/// `GET /equipe/acervo/autoridade/{id}/campos`.
pub(crate) async fn agent_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let authorities = Arc::clone(&state.inner.staff_ports.authorities);
    let named = LinkedAuthority::Agent(AgentId(id));
    let read = move || {
        let agent = authorities.agent(AgentId(id))?;
        let impact = authorities.impact(named, ImpactScope::Correction)?;
        let relatives = authorities.relatives(named)?;
        Ok::<_, CatalogReadError>(agent.zip(impact.map(|impact| (impact, relatives))))
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some((agent, impact)))) => heading_block(
            &state,
            named,
            agent.heading,
            agent.version,
            (&impact.0, &impact.1),
            &agent.identifiers,
            (agent.search_terms, agent.own_identifiers),
        ),
        Ok(Ok(None)) => {
            let removed = named;
            crate::authority_merge::redirect(&state, removed)
                .await
                .unwrap_or_else(|| (StatusCode::NOT_FOUND, "no such agent").into_response())
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// `GET /equipe/acervo/assunto/{id}/campos`.
pub(crate) async fn subject_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let authorities = Arc::clone(&state.inner.staff_ports.authorities);
    let named = LinkedAuthority::Subject(SubjectId(id));
    let read = move || {
        let subject = authorities.subject(SubjectId(id))?;
        let impact = authorities.impact(named, ImpactScope::Correction)?;
        let relatives = authorities.relatives(named)?;
        Ok::<_, CatalogReadError>(subject.zip(impact.map(|impact| (impact, relatives))))
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some((subject, impact)))) => heading_block(
            &state,
            named,
            subject.heading,
            subject.version,
            (&impact.0, &impact.1),
            &subject.identifiers,
            (subject.search_terms, subject.own_identifiers),
        ),
        Ok(Ok(None)) => {
            let removed = named;
            crate::authority_merge::redirect(&state, removed)
                .await
                .unwrap_or_else(|| (StatusCode::NOT_FOUND, "no such subject").into_response())
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// No session: the login; no cataloguing permission: 403.
fn refused(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    let Some(session) = current_session(state, headers) else {
        return Some(Redirect::to("/equipe/login").into_response());
    };
    (!session.identity.can(Permission::Cataloguing)).then(|| StatusCode::FORBIDDEN.into_response())
}

fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
}

/// The block of an authority: its heading, search-only terms and own identifiers, what
/// saving it changes and what else shows it, and all its identifiers in other datasets.
fn heading_block(
    state: &AppState,
    authority: LinkedAuthority,
    heading: String,
    version: i64,
    (impact, relatives): (&AuthorityImpact, &Relatives),
    identifiers: &[AuthorityLink],
    (search_terms, own_identifiers): (Vec<String>, Vec<String>),
) -> Response {
    let t = &state.inner.i18n;
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let endpoint = match authority {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}", id.0),
    };
    let history = format!("{endpoint}/historico");
    let works = ("works", count(impact.works));
    let note = AuthorityNote {
        reach: t.get_numbers(
            "authority-reach",
            &[works, ("instances", count(impact.instances))],
        ),
        identifiers: identifiers.iter().map(identifier_chip).collect(),
        relatives: relatives_lines(state.technical().authority_hierarchy().value, relatives),
        more_relatives: relatives.more,
        page: crate::authority_page::address(authority),
        history,
        works: impact.works,
        impact: crate::authority_impact::note(t, authority, &heading, impact),
        in_work: (impact.works > 1).then(|| format!("{endpoint}/so-esta-obra")),
        submit: t.get_numbers("authority-correct", &[works]),
    };
    let fields = block_fields(
        heading,
        impact.same_name > 0,
        (search_terms, own_identifiers),
    );
    render(&RecordForm {
        borrowed: None,
        t,
        endpoint,
        version,
        sections: vec![FormSection {
            heading_key: None,
            name: None,
            folded: false,
            out: false,
            fields,
        }],
        history: None,
        authority: Some(note),
        missing: None,
        lens: None,
    })
}

/// The fields of the block; the one of the same name on the other side only when there is one
/// (docs/specs/catalog/authorities.md, item 46a).
fn block_fields(
    heading: String,
    same_name: bool,
    (search_terms, own_identifiers): (Vec<String>, Vec<String>),
) -> Vec<FormField> {
    let field = |change, label_key, input| FormField {
        change,
        error: "heading",
        label_key,
        input,
        property: "",
        ontology_label: "",
        term: "",
        inherited: None,
        expected: false,
        tucked: false,
        asked: FieldAsked::default(),
    };
    let mut fields = vec![
        field(
            "Heading",
            "staff-field-authorized-name",
            FormInput::Text {
                value: heading,
                required: true,
            },
        ),
        FormField {
            error: "old-form",
            ..field(
                "DropOldForm",
                "authority-drop-old",
                FormInput::Check { checked: false },
            )
        },
        FormField {
            error: "same-name",
            ..field(
                "SameName",
                "authority-same-name",
                FormInput::Check { checked: false },
            )
        },
        FormField {
            error: "search-terms",
            ..field(
                "SearchTerms",
                "staff-field-search-terms",
                FormInput::Texts {
                    values: search_terms,
                    max_length: MAX_SEARCH_TERM,
                },
            )
        },
        FormField {
            error: "identifiers",
            ..field(
                "Identifiers",
                "staff-field-own-identifiers",
                FormInput::Texts {
                    values: own_identifiers,
                    max_length: MAX_IDENTIFIER_CHARS,
                },
            )
        },
    ];
    fields.retain(|field| same_name || field.change != "SameName");
    fields
}

/// The authorities one leads to, a line for each relation there is; with `tree`, also each
/// way down to it from the top (docs/specs/catalog/authorities.md, items 77 and 78).
fn relatives_lines(tree: bool, relatives: &Relatives) -> Vec<RelativesLine> {
    let line = |label_key, path, all: &[Relative]| RelativesLine {
        label_key,
        path,
        links: all
            .iter()
            .map(|one| {
                let url = crate::authority_impact::catalog_of(one.authority, &one.heading);
                (one.heading.clone(), url)
            })
            .collect(),
    };
    let ways = relatives.paths.iter().filter(|_| tree);
    let mut lines: Vec<RelativesLine> = ways.map(|way| line("authority-tree", true, way)).collect();
    lines.extend([
        line("authority-broader", false, &relatives.broader),
        line("authority-narrower", false, &relatives.narrower),
        line("authority-related", false, &relatives.related),
    ]);
    lines.retain(|line| !line.links.is_empty());
    lines
}

/// The datasets whose identifiers are known by their web address.
const DATASETS: &[(&str, &str)] = &[
    ("id.loc.gov", "LC"),
    ("viaf.org", "VIAF"),
    ("wikidata.org", "Wikidata"),
    ("isni.org", "ISNI"),
    ("orcid.org", "ORCID"),
    ("d-nb.info", "GND"),
    ("id.worldcat.org", "WorldCat"),
];

/// The dataset a web address belongs to, by its name or its host; `None` when the text is no
/// web address.
pub(crate) fn dataset(address: &str) -> Option<String> {
    let host = ["https://", "http://"]
        .iter()
        .find_map(|scheme| address.strip_prefix(scheme))
        .and_then(|rest| rest.split('/').next())
        .filter(|host| !host.is_empty())?;
    let known = DATASETS
        .iter()
        .find(|(domain, _)| host == *domain || host.ends_with(&format!(".{domain}")));
    Some(known.map_or_else(|| host.to_owned(), |(_, name)| (*name).to_owned()))
}

/// A chip for an identifier: a web address opens, under the dataset's name or its host;
/// any other value, such as a control number, is shown as it is.
fn identifier_chip(link: &AuthorityLink) -> IdentifierChip {
    let value = link.value.clone();
    let Some(label) = dataset(&value) else {
        return IdentifierChip {
            label: value.clone(),
            value,
            href: None,
        };
    };
    IdentifierChip {
        label,
        href: Some(value.clone()),
        value,
    }
}

/// An edit of a heading, with the Works the form said it changes (item 47).
#[derive(Deserialize)]
pub(crate) struct HeadingBody {
    version: i64,
    changes: Vec<AgentChange>,
    #[serde(default)]
    works: Option<usize>,
}

/// `POST /equipe/acervo/autoridade/{id}`.
pub(crate) async fn edit_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<HeadingBody>,
) -> Response {
    edit_heading(&state, &headers, body, |row_version, changes, works| {
        Edit::Agent(Box::new(AgentUpdate {
            agent: AgentId(id),
            row_version,
            changes,
            works,
        }))
    })
    .await
}

/// `POST /equipe/acervo/assunto/{id}`.
pub(crate) async fn edit_subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<HeadingBody>,
) -> Response {
    edit_heading(&state, &headers, body, |row_version, changes, works| {
        Edit::Subject(Box::new(SubjectUpdate {
            subject: SubjectId(id),
            row_version,
            changes,
            works,
        }))
    })
    .await
}

async fn edit_heading(
    state: &AppState,
    headers: &HeaderMap,
    body: HeadingBody,
    edit: impl FnOnce(i64, Vec<AgentChange>, Option<usize>) -> Edit,
) -> Response {
    let session = match authorize(state, headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let mut changes = body.changes;
    if let Err(errors) = validate_agent_changes(&mut changes) {
        return invalid(state, &errors);
    }
    apply(state, &session, edit(body.version, changes, body.works)).await
}

/// Which Instance of the Work a place of publication goes to.
#[derive(Deserialize)]
pub(crate) struct LinkTarget {
    instancia: Option<i64>,
}

/// `GET /equipe/acervo/obra/{id}/autoridade/nova?instancia=`: the "+ Authority" form of a
/// Work, with the Instance in focus, if any, for a place of publication.
pub(crate) async fn link_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(target): Query<LinkTarget>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let sources = current_session(&state, &headers)
        .and_then(|session| station_sources(&state, session.identity.id, ServerRecords::Authority));
    let t = &state.inner.i18n;
    render(&NewRecordForm {
        t,
        endpoint: match target.instancia {
            Some(instance) => format!("/equipe/acervo/obra/{id}/autoridades?instancia={instance}"),
            None => format!("/equipe/acervo/obra/{id}/autoridades"),
        },
        create: "authority",
        heading_key: "link-heading",
        submit_key: "link-submit",
        parts: vec![FormPart {
            name: "authority",
            heading_key: "link-heading",
            sections: vec![FormSection {
                heading_key: None,
                name: None,
                folded: false,
                out: false,
                fields: vec![link_field(t)],
            }],
        }],
        station: None,
        draft: None,
        authority_station: sources.map(|sources| AuthorityStation { sources }),
        relation: None,
        starts: Vec::new(),
        lens: None,
        keeps_defaults: false,
    })
}

/// What the "+ Authority" form sends: its one field, as every form sends its changes.
#[derive(Deserialize)]
pub(crate) struct LinkBody {
    changes: Vec<LinkChange>,
}

#[derive(Deserialize)]
enum LinkChange {
    Link(LinkRequest),
}

/// `POST /equipe/acervo/obra/{id}/autoridades?instancia=`: links the authority by its role.
pub(crate) async fn link_authority(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(target): Query<LinkTarget>,
    Json(body): Json<LinkBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let Some(LinkChange::Link(request)) = body.changes.into_iter().next() else {
        return invalid(
            &state,
            &[FieldError {
                field: "link",
                message_key: "edit-error-heading-empty",
            }],
        );
    };
    match link_request(WorkId(id), target.instancia.map(InstanceId), request) {
        Ok(link) => apply(&state, &session, Edit::Link(Box::new(link))).await,
        Err(errors) => invalid(&state, &errors),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::AuthorityLinkKind;

    use super::*;

    fn chip(value: &str) -> IdentifierChip {
        identifier_chip(&AuthorityLink {
            kind: AuthorityLinkKind::RealWorldObject,
            value: value.to_owned(),
        })
    }

    #[test]
    fn a_web_identifier_opens_under_its_dataset_and_a_number_shows_as_it_is() {
        let viaf = chip("http://viaf.org/viaf/108304418");
        assert_eq!(viaf.label, "VIAF");
        assert_eq!(viaf.href.as_deref(), Some("http://viaf.org/viaf/108304418"));
        assert_eq!(
            chip("https://www.wikidata.org/wiki/Q5360231").label,
            "Wikidata"
        );
        assert_eq!(
            chip("http://id.loc.gov/authorities/names/n79039850").label,
            "LC"
        );
        assert_eq!(chip("https://example.org/a/1").label, "example.org");
        let number = chip("(DLC)n  79021164");
        assert_eq!(number.label, "(DLC)n  79021164");
        assert_eq!(number.href, None);
        assert_eq!(chip("javascript:alert(1)").href, None);
    }
}
