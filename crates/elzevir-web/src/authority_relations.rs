// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related authorities on the page of an authority
//! (docs/specs/catalog/authorities.md, items 118 to 121).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_duplicates::folded;
use elzevir_app::authority_own_relations::{
    AuthorityRelating, HeadedAuthority, NamedAuthority, ShownRelation,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_web_templates::{
    AuthorityClassOption, AuthorityRelationChoice, AuthorityRelationGroup, AuthorityRelationRow,
    AuthorityRelationsView, I18n, url_encode,
};

use crate::AppState;
use crate::authority_page::{Fields, NEW, Stored, address, base, read, sent_by, shown};
use crate::record_form::subject_names;

/// Each relation with its name on the page.
const KINDS: [(AuthorityRelation, &str); 3] = [
    (AuthorityRelation::Broader, "authority-relation-broader"),
    (AuthorityRelation::Narrower, "authority-relation-narrower"),
    (AuthorityRelation::Related, "authority-relation-related"),
];

const fn name_of(relation: AuthorityRelation) -> &'static str {
    match relation {
        AuthorityRelation::Broader => "authority-relation-broader",
        AuthorityRelation::Narrower => "authority-relation-narrower",
        AuthorityRelation::Related => "authority-relation-related",
    }
}

/// How the form names an authority: `a12` for agent 12, `s7` for subject 7.
fn key(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("a{}", id.0),
        LinkedAuthority::Subject(id) => format!("s{}", id.0),
    }
}

/// What the form of a relation sent.
#[derive(Debug, Default, PartialEq, Eq)]
struct Asked {
    version: Option<i64>,
    relation: Option<AuthorityRelation>,
    name: String,
    /// The authority chosen among those with the name.
    which: Option<String>,
    /// The one whose relation goes.
    remove: Option<String>,
}

fn asked(pairs: Fields) -> Asked {
    let mut form = Asked::default();
    for (name, value) in pairs {
        match name.as_str() {
            "version" => form.version = value.parse().ok(),
            "relacao" => form.relation = AuthorityRelation::from_name(&value),
            "nome" => value.trim().clone_into(&mut form.name),
            "qual" => form.which = Some(value),
            "retirar" => form.remove = Some(value),
            // A field that is none of the form's changes nothing.
            _ => {}
        }
    }
    form
}

/// The section of the page of `authority`.
pub(crate) fn view(
    t: &I18n,
    authority: LinkedAuthority,
    relations: &[ShownRelation],
) -> AuthorityRelationsView {
    let groups = KINDS.into_iter().filter_map(|(relation, label)| {
        let rows: Vec<AuthorityRelationRow> = relations
            .iter()
            .filter(|shown| shown.relation == relation)
            .map(|shown| AuthorityRelationRow {
                heading: shown.other.heading.clone(),
                href: address(shown.other.authority),
                key: shown.own.then(|| key(shown.other.authority)),
                remove: t.get_with(
                    "authority-relation-remove-label",
                    "heading",
                    &shown.other.heading,
                ),
            })
            .collect();
        (!rows.is_empty()).then(|| AuthorityRelationGroup {
            label: t.get(label),
            kind: relation.name(),
            rows,
        })
    });
    AuthorityRelationsView {
        action: format!("{}/relacoes", base(authority)),
        groups: groups.collect(),
        kinds: kinds(t, AuthorityRelation::Broader),
        ..AuthorityRelationsView::default()
    }
}

fn kinds(t: &I18n, chosen: AuthorityRelation) -> Vec<AuthorityClassOption> {
    KINDS
        .into_iter()
        .map(|(relation, label)| AuthorityClassOption {
            value: relation.name(),
            label: t.get(label),
            chosen: relation == chosen,
        })
        .collect()
}

/// `POST /equipe/acervo/autoridade/{id}/relacoes`.
pub(crate) async fn relate_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    relate(&state, &headers, LinkedAuthority::Agent(AgentId(id)), &body).await
}

/// `POST /equipe/acervo/assunto/{id}/relacoes`.
pub(crate) async fn relate_subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    let authority = LinkedAuthority::Subject(SubjectId(id));
    relate(&state, &headers, authority, &body).await
}

/// Why nothing was written, with what the page needs to go on.
#[derive(Debug, Default)]
struct Refused {
    text: String,
    choices: Vec<NamedAuthority>,
    make: bool,
}

impl Refused {
    fn because(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

async fn relate(
    state: &AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    body: &Bytes,
) -> Response {
    let (pairs, csrf, actor) = match sent_by(state, headers, body) {
        Ok(sent) => sent,
        Err(response) => return response,
    };
    let form = asked(pairs);
    let Some((version, relation)) = form.version.zip(form.relation) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let stored = match read(state, authority).await {
        Ok(Some(stored)) => stored,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(unavailable) => return unavailable,
    };
    let t = &state.inner.i18n;
    let other = match &form.remove {
        Some(gone) => held(t, &stored, relation, gone),
        None => match named(state, &form.name).await {
            Ok(found) => one_of(t, found, form.which.as_deref()),
            Err(unavailable) => return unavailable,
        },
    };
    let other = match other {
        Ok(other) => other,
        Err(refused) => {
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return again(state, &csrf, &stored, &form, (status, refused));
        }
    };
    let edit = Edit::RelateAuthorities(Box::new(AuthorityRelating {
        one: HeadedAuthority {
            authority,
            heading: stored.page.heading.clone(),
        },
        version,
        relation,
        other,
        remove: form.remove.is_some(),
    }));
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(_)) => {
            Redirect::to(&format!("{}?salvo=1#relacoes", address(authority))).into_response()
        }
        Ok(Err(EditFailed::Refused(refusal))) => {
            let refused = Refused::because(refusal_text(t, &refusal));
            again(
                state,
                &csrf,
                &stored,
                &form,
                (StatusCode::CONFLICT, refused),
            )
        }
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Err(EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The authority of a relation the page shows, which goes.
fn held(
    t: &I18n,
    stored: &Stored,
    relation: AuthorityRelation,
    gone: &str,
) -> Result<HeadedAuthority, Refused> {
    stored
        .relations
        .iter()
        .find(|shown| shown.own && shown.relation == relation && key(shown.other.authority) == gone)
        .map(|shown| shown.other.clone())
        .ok_or_else(|| Refused::because(t.get("authority-relation-gone")))
}

async fn named(state: &AppState, name: &str) -> Result<Vec<NamedAuthority>, Response> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    let name = name.to_owned();
    match tokio::task::spawn_blocking(move || reader.authorities_named(&name)).await {
        Ok(Ok(found)) => Ok(found),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The one authority of the name typed: the one chosen, or the only one there is (item 119).
fn one_of(
    t: &I18n,
    mut found: Vec<NamedAuthority>,
    which: Option<&str>,
) -> Result<HeadedAuthority, Refused> {
    let chosen = which.and_then(|which| {
        found
            .iter()
            .position(|one| key(one.named.authority) == which)
    });
    match (chosen, found.len()) {
        (Some(at), _) => Ok(found.swap_remove(at).named),
        (None, 1) => Ok(found.swap_remove(0).named),
        (None, 0) => Err(Refused {
            text: t.get("authority-relation-unknown"),
            make: true,
            ..Refused::default()
        }),
        (None, _) => Err(Refused {
            text: t.get("authority-relation-many"),
            choices: found,
            make: false,
        }),
    }
}

fn refusal_text(t: &I18n, refusal: &CatalogRefusal) -> String {
    match refusal {
        CatalogRefusal::RelatedToItself => t.get("authority-relation-itself"),
        CatalogRefusal::AlreadyRelated(relation) => t.get_with(
            "authority-relation-already",
            "relation",
            &t.get(name_of(*relation)),
        ),
        CatalogRefusal::RelationCircle(way) => {
            t.get_with("authority-relation-circle", "way", &way.join(" › "))
        }
        CatalogRefusal::NotRelated => t.get("authority-relation-gone"),
        CatalogRefusal::TooManyRelations(most) => {
            let most = u64::try_from(*most).unwrap_or(u64::MAX);
            t.get_numbers("authority-relation-too-many", &[("count", most)])
        }
        CatalogRefusal::Stale { .. } => t.get("authority-relation-stale"),
        other => other.to_string(),
    }
}

/// The page again, with what was typed and why nothing was written.
fn again(
    state: &AppState,
    csrf: &str,
    stored: &Stored,
    form: &Asked,
    (status, refused): (StatusCode, Refused),
) -> Response {
    let t = &state.inner.i18n;
    let mut section = view(t, stored.page.authority, &stored.relations);
    if let Some(relation) = form.relation {
        section.kinds = kinds(t, relation);
    }
    section.make = (refused.make && !folded(&form.name).is_empty())
        .then(|| format!("{NEW}?nome={}", url_encode(&form.name)));
    section.name.clone_from(&form.name);
    section.choices = refused
        .choices
        .iter()
        .map(|one| AuthorityRelationChoice {
            key: key(one.named.authority),
            label: choice_label(t, one),
        })
        .collect();
    section.refused = Some(refused.text);
    let mut response = shown(state, csrf, stored, section);
    *response.status_mut() = status;
    response
}

fn choice_label(t: &I18n, one: &NamedAuthority) -> String {
    let class = subject_names(one.kind).map(|(_, label)| t.get(label));
    [
        Some(one.named.heading.clone()),
        class,
        one.thesaurus.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}
