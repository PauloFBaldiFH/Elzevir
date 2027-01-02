// SPDX-License-Identifier: GPL-3.0-or-later
//! What a MARC export of a record, or of the selected ones, leaves out
//! (docs/specs/catalog/marc-left-out.md, items 7 to 12).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::batch::{instances_of, selection};
use elzevir_app::catalog::{CatalogReadError, NewContribution};
use elzevir_app::export::{ExportOptions, LeftOut, RecordFormat, left_out_of, left_out_of_each};
use elzevir_data::bibframe;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{Description, Statement, Value};
use elzevir_web_templates::{
    FieldValue, I18n, MarcLeftOutNote, MarcLeftOutPage, MarcLeftOutRecord, MarcLeftOutRow,
};

use crate::card_summary::value_text;
use crate::form_sections::class_label;
use crate::staff::current_session;
use crate::{AppState, concepts, render};

/// The page.
const PAGE: &str = "/equipe/acervo/fora-do-marc";

/// The route of the page and that of the note in the export menu.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(page))
        .route("/equipe/acervo/instancia/{id}/fora-do-marc", get(note))
}

/// The two families of format the page speaks of; MARCXML carries what MARC21 carries.
const FORMATS: [(RecordFormat, &str, &str); 2] = [
    (RecordFormat::Marc21, "marc21", "MARC21"),
    (RecordFormat::Unimarc, "unimarc", "UNIMARC"),
];

/// `GET /equipe/acervo/instancia/{id}/fora-do-marc`: the note at the top of the export menu
/// (items 7 and 8).
async fn note(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let records = Arc::clone(&state.inner.staff_ports.records);
    let read = tokio::task::spawn_blocking(move || {
        FORMATS.map(|(format, ..)| {
            let limits = ExportOptions::default().limits;
            left_out_of(&*records, InstanceId(id), format, &limits)
        })
    })
    .await;
    let t = &state.inner.i18n;
    let mut unnumbered = false;
    let lines = read.ok().and_then(|each| {
        let lines: Option<Vec<_>> = each
            .into_iter()
            .zip(FORMATS)
            .map(|(left, (_, name, label))| {
                let left = left.ok().flatten()?;
                unnumbered |= left.unnumbered;
                let rows = rows(t, &left);
                Some((
                    count_line(t, label, &rows),
                    format!("{PAGE}?instancia={id}&format={name}"),
                    !rows.is_empty(),
                ))
            })
            .collect();
        lines
    });
    match lines {
        Some(lines) => render(&MarcLeftOutNote {
            t,
            lines,
            unnumbered,
        }),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// "3 fields of this record do not go in MARC21: …", with the first names.
fn count_line(t: &I18n, format: &str, rows: &[MarcLeftOutRow]) -> String {
    /// The names a line gives before "and others".
    const NAMED: usize = 3;
    if rows.is_empty() {
        return t.get_with("marc-left-out-all-goes", "format", format);
    }
    let mut names: Vec<&str> = Vec::new();
    for row in rows {
        if !names.contains(&row.label.as_str()) {
            names.push(&row.label);
        }
    }
    let more = names.len() > NAMED;
    names.truncate(NAMED);
    let names = names.join(", ");
    let key = if more {
        "marc-left-out-some-more"
    } else {
        "marc-left-out-some"
    };
    t.get_texts(key, &[("format", format), ("fields", &names)])
}

/// What was asked, read once.
struct Asked {
    format: (RecordFormat, &'static str, &'static str),
    instance: Option<InstanceId>,
    heads: Vec<elzevir_app::listing::FamilyHead>,
}

fn asked(pairs: &[(String, String)]) -> Option<Asked> {
    let last = |wanted: &str| {
        (pairs.iter().rev())
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value.as_str())
    };
    let name = last("format").unwrap_or("marc21");
    let format = FORMATS.into_iter().find(|(_, known, _)| *known == name)?;
    let instance = match last("instancia") {
        Some(id) => Some(InstanceId(id.parse().ok()?)),
        None => None,
    };
    let heads = selection(
        (pairs.iter())
            .filter(|(name, _)| name == "head")
            .map(|(_, value)| value.as_str()),
    );
    Some(Asked {
        format,
        instance,
        heads,
    })
}

/// A record that loses something, with its title and where the catalog shows it.
type Named = (LeftOut, String, Option<String>);

/// What the database says of the records asked.
struct Read {
    checked: usize,
    poorer: Vec<Named>,
    failed: Vec<InstanceId>,
    unnumbered: usize,
}

fn read(state: &AppState, asked: &Asked) -> Result<Read, CatalogReadError> {
    let records = &*state.inner.staff_ports.records;
    let catalog = &*state.inner.opac.catalog;
    let instances = match asked.instance {
        Some(id) => vec![id],
        None => instances_of(&*state.inner.staff_ports.listing, &asked.heads)?,
    };
    let limits = ExportOptions::default().limits;
    let left = left_out_of_each(records, &instances, asked.format.0, &limits)?;
    let poorer = left
        .poorer
        .into_iter()
        .map(|(id, left)| {
            let found = catalog.instance(id)?;
            let href = found
                .as_ref()
                .and_then(|record| crate::titles_to_catalog::record_href(catalog, record.work, id));
            let title = found.map_or_else(|| id.0.to_string(), |record| record.title);
            Ok((left, title, href))
        })
        .collect::<Result<_, CatalogReadError>>()?;
    Ok(Read {
        checked: instances.len(),
        poorer,
        failed: left.failed,
        unnumbered: left.unnumbered,
    })
}

/// `GET /equipe/acervo/fora-do-marc?format=marc21|unimarc&instancia=…` or `&head=…`
/// (items 9 to 12).
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let Some(asked) = asked(&pairs) else {
        return (StatusCode::BAD_REQUEST, "unknown format").into_response();
    };
    let format = asked.format;
    let chosen = asked.instance.is_some() || !asked.heads.is_empty();
    let worker = state.clone();
    let Ok(Ok(read)) = tokio::task::spawn_blocking(move || read(&worker, &asked)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    // The same records in the other format.
    let others = FORMATS
        .into_iter()
        .map(|(_, name, label)| {
            let query: Vec<(&str, &str)> = std::iter::once(("format", name))
                .chain(
                    (pairs.iter())
                        .filter(|(name, _)| name != "format")
                        .map(|(name, value)| (name.as_str(), value.as_str())),
                )
                .collect();
            (
                label,
                format!(
                    "{PAGE}?{}",
                    serde_urlencoded::to_string(query).unwrap_or_default()
                ),
                name == format.1,
            )
        })
        .collect();
    render(&MarcLeftOutPage {
        t,
        format: format.2,
        others,
        total: if chosen {
            t.get_numbers(
                "marc-left-out-total",
                &[
                    ("records", count(read.poorer.len())),
                    ("checked", count(read.checked)),
                ],
            )
        } else {
            t.get("marc-left-out-none-chosen")
        },
        failed: (!read.failed.is_empty()).then(|| {
            let numbers: Vec<String> = read.failed.iter().map(|id| id.0.to_string()).collect();
            t.get_with("marc-left-out-failed", "records", &numbers.join(", "))
        }),
        unnumbered: (read.unnumbered > 0).then(|| {
            let records = [("records", count(read.unnumbered))];
            t.get_numbers("marc-left-out-unnumbered", &records)
        }),
        records: read
            .poorer
            .iter()
            .map(|(left, title, href)| MarcLeftOutRecord {
                title: title.clone(),
                href: href.clone(),
                rows: rows(t, left),
            })
            .collect(),
    })
}

/// Contributors, each with its role.
fn named(contributors: &[NewContribution]) -> Vec<FieldValue> {
    contributors
        .iter()
        .map(|contributor| FieldValue {
            text: contributor.heading.clone(),
            qualifier: (contributor.role_term.clone()).or_else(|| contributor.role.clone()),
        })
        .collect()
}

/// What one record loses, a row for each field of the Work and of the Instance.
fn rows(t: &I18n, left: &LeftOut) -> Vec<MarcLeftOutRow> {
    let mut rows = Vec::new();
    let roles = named(&left.roles);
    let work = t.get("staff-badge-work");
    if !roles.is_empty() {
        rows.push(MarcLeftOutRow {
            entity: work.clone(),
            label: t.get("marc-left-out-role"),
            values: roles,
        });
    }
    if left.relations > 0 {
        let number = u64::try_from(left.relations).unwrap_or(u64::MAX);
        rows.push(MarcLeftOutRow {
            entity: work.clone(),
            label: t.get("staff-fields-relations"),
            values: vec![FieldValue {
                text: t.get_numbers("marc-left-out-relations", &[("works", number)]),
                qualifier: None,
            }],
        });
    }
    described(t, &work, &left.work, &mut rows);
    let instance = t.get("staff-badge-instance");
    if !left.edition_contributions.is_empty() {
        rows.push(MarcLeftOutRow {
            entity: instance.clone(),
            label: t.get("staff-fields-contributions"),
            values: named(&left.edition_contributions),
        });
    }
    if !left.edition_places.is_empty() {
        let places = left.edition_places.iter().map(|place| FieldValue {
            text: place.heading.clone(),
            qualifier: None,
        });
        rows.push(MarcLeftOutRow {
            entity: instance.clone(),
            label: t.get("link-role-place"),
            values: places.collect(),
        });
    }
    described(t, &instance, &left.instance, &mut rows);
    rows
}

fn described(t: &I18n, entity: &str, left: &Description, rows: &mut Vec<MarcLeftOutRow>) {
    let first = rows.len();
    let mut put = |label: String, value: FieldValue| {
        let known = rows.iter_mut().skip(first).find(|row| row.label == label);
        match known {
            Some(row) => row.values.push(value),
            None => rows.push(MarcLeftOutRow {
                entity: entity.to_owned(),
                label,
                values: vec![value],
            }),
        }
    };
    for class in &left.classes {
        let text = bibframe::class(class).map_or_else(|| class.clone(), |it| class_label(t, it));
        put(
            t.get("marc-left-out-class"),
            FieldValue {
                text,
                qualifier: None,
            },
        );
    }
    for statement in &left.statements {
        let label = bibframe::property(&statement.property).map_or_else(
            || statement.property.clone(),
            |known| t.ontology(known.name, known.label),
        );
        put(
            label,
            FieldValue {
                text: value_text(t, &statement.value)
                    .unwrap_or_else(|| t.get("marc-left-out-in-catalog")),
                qualifier: kind(t, statement),
            },
        );
    }
}

/// The kind of a note, of a number, of an activity or of a relation, which the value alone
/// does not say.
fn kind(t: &I18n, statement: &Statement) -> Option<String> {
    let Value::Resource(resource) = &statement.value else {
        return None;
    };
    let said = |property: &str| {
        (resource.statements.iter())
            .find(|inner| inner.property == property)
            .map(|inner| &inner.value)
    };
    match statement.property.as_str() {
        "identifiedBy" | "provisionActivity" => {
            bibframe::class(&resource.class).map(|class| class_label(t, class))
        }
        "note" => match said("noteType")? {
            Value::Literal { text, .. } => Some(text.clone()),
            Value::Concept { scheme, code } => concepts::name(t, scheme, code),
            _ => None,
        },
        _ => None,
    }
}
