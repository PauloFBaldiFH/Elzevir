// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements of a nested resource as named lines (docs/specs/catalog/editing.md,
//! items 57 to 59): built from the stored statements, and one new line at a time as
//! "+ Detail" adds it.

use askama::Template;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use elzevir_app::statement_rows::{
    StatementRow, concept_choices, detail_properties, is_literal, nested_class, new_class,
};
use elzevir_data::bibframe::{self, Entity, Property};
use elzevir_domain::statement::{EntityKind, MAX_DEPTH, Statement, Value};
use elzevir_web_templates::{
    DetailCell, DetailLine, DetailLineFragment, DetailPicker, DetailValue, FormOption, I18n,
};
use serde::Deserialize;

use crate::AppState;
use crate::concepts;
use crate::staff::current_session;

/// The routes "+ Detail" asks (item 58).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/detalhes/{class}", get(picker))
        .route("/equipe/acervo/detalhe/{property}", get(new_line))
}

/// The lines of a row of `property` of an `entity`, drawn from `row`: its stored
/// resource's statements, and the class "+ Detail" offers properties of.
pub(crate) fn detail_cell(
    t: &I18n,
    entity: Entity,
    property: &Property,
    row: &StatementRow,
) -> DetailCell {
    let stored_class = row
        .kept
        .as_deref()
        .and_then(|json| serde_json::from_str::<Value>(json).ok())
        .and_then(|value| match value {
            Value::Resource(resource) => Some(resource.class),
            _ => None,
        });
    let class = stored_class
        .or_else(|| {
            EntityKind::ALL
                .into_iter()
                .find(|kind| kind.bibframe() == entity)
                .and_then(|kind| new_class(kind, property))
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let mut lines = Vec::new();
    if let Some(statements) = &row.details {
        push_lines(t, statements, 0, &mut lines);
    } else if property.name == "provisionActivity" && row.kept.is_none() {
        lines.extend(activity_lines());
    }
    DetailCell { class, lines }
}

/// The empty lines of a new activity: where, by whom and when, which is all it says
/// (editing.md, item 59a). The place is a name, as `264 $a` has it; "+ Detail" offers the
/// country, which is a code.
fn activity_lines() -> impl Iterator<Item = DetailLine> {
    let named = |class: &str| DetailValue::Named {
        class: class.to_owned(),
        name: String::new(),
    };
    let date = DetailValue::Literal {
        text: String::new(),
        language: String::new(),
    };
    [
        ("place", named("Place")),
        ("agent", named("Agent")),
        ("date", date),
    ]
    .into_iter()
    .map(|(property, value)| DetailLine {
        depth: 0,
        property: property.to_owned(),
        label: bibframe::property(property).map_or("", |known| known.label),
        value,
    })
}

fn push_lines(t: &I18n, statements: &[Statement], depth: usize, lines: &mut Vec<DetailLine>) {
    for statement in statements {
        let property = bibframe::property(&statement.property);
        let label = property.map_or("", |p| p.label);
        let value = match &statement.value {
            Value::Literal { text, language } => DetailValue::Literal {
                text: text.clone(),
                language: language.clone().unwrap_or_default(),
            },
            Value::Concept { scheme, code } => {
                let chosen = format!("{scheme}/{code}");
                DetailValue::Concept {
                    options: concept_options(t, &statement.property, &chosen),
                    chosen,
                }
            }
            Value::Iri(iri) => DetailValue::Named {
                class: property
                    .and_then(nested_class)
                    .unwrap_or_default()
                    .to_owned(),
                name: iri.clone(),
            },
            Value::Resource(resource) => DetailValue::Named {
                class: resource.class.clone(),
                name: resource.label.clone().unwrap_or_default(),
            },
            Value::Entity(entity) => DetailValue::Kept {
                shown: format!("{} {}", entity.entity.bibframe().class_name(), entity.id),
                // A value serializes; an error would only show the line empty.
                json: serde_json::to_string(&statement.value).unwrap_or_default(),
            },
        };
        lines.push(DetailLine {
            depth,
            property: statement.property.clone(),
            label,
            value,
        });
        if let Value::Resource(resource) = &statement.value {
            push_lines(t, &resource.statements, depth + 1, lines);
        }
    }
}

/// The concepts a line of `property` can choose, the empty one first; a stored one the
/// vocabulary no longer offers stays choosable.
fn concept_options(t: &I18n, property: &str, stored: &str) -> Vec<FormOption> {
    let mut options = vec![FormOption {
        value: String::new(),
        label: String::new(),
        icon: None,
    }];
    options.extend(concepts::options(t, property));
    if !stored.is_empty() && !options.iter().any(|option| option.value == stored) {
        options.push(FormOption {
            value: stored.to_owned(),
            label: concepts::stored(t, stored),
            icon: None,
        });
    }
    options
}

/// A new, empty line of `property`: the field its value takes.
fn blank_line(t: &I18n, property: &Property, depth: usize) -> DetailLine {
    let value = if is_literal(property) {
        DetailValue::Literal {
            text: String::new(),
            language: String::new(),
        }
    } else if concept_choices(property.name).next().is_some() {
        DetailValue::Concept {
            options: concept_options(t, property.name, ""),
            chosen: String::new(),
        }
    } else {
        DetailValue::Named {
            class: nested_class(property).unwrap_or_default().to_owned(),
            name: String::new(),
        }
    };
    DetailLine {
        depth,
        property: property.name.to_owned(),
        label: property.label,
        value,
    }
}

/// `GET /equipe/acervo/detalhes/{class}`: the properties "+ Detail" offers for a class
/// of the ontology, as a select (item 58).
async fn picker(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(class): Path<String>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(class) = bibframe::class(&class) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (own, anywhere) = detail_properties(class.name);
    let t = &state.inner.i18n;
    let named = |properties: Vec<&Property>| -> Vec<(String, String)> {
        let mut named: Vec<(String, String)> = properties
            .into_iter()
            .map(|property| {
                (
                    property.name.to_owned(),
                    t.ontology(property.name, property.label),
                )
            })
            .collect();
        named.sort_by_cached_key(|(_, label)| elzevir_domain::names::plain(label));
        named
    };
    let page = DetailPicker {
        t,
        class_label: t.ontology(class.name, class.label),
        own: named(own),
        anywhere: named(anywhere),
    };
    render(&page)
}

/// Where the new line goes.
#[derive(Deserialize)]
struct Depth {
    depth: usize,
}

/// `GET /equipe/acervo/detalhe/{property}?depth=`: one new, empty line (item 58).
async fn new_line(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(property): Path<String>,
    Query(Depth { depth }): Query<Depth>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(property) = bibframe::property(&property) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // The store refuses a resource nested deeper than this; the form does not offer it.
    if depth >= MAX_DEPTH {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    let page = DetailLineFragment {
        t: &state.inner.i18n,
        line: blank_line(&state.inner.i18n, property, depth),
    };
    render(&page)
}

fn render(page: &impl Template) -> Response {
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
