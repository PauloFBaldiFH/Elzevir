// SPDX-License-Identifier: GPL-3.0-or-later
//! The filled fields of a Work or Instance block in the overview
//! (docs/specs/catalog/listing.md, items 45a to 45e).

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::NewRecord;
use elzevir_app::description::content_warnings;
use elzevir_app::description::{other_summaries, other_titles, physical_description, typed_notes};
use elzevir_domain::catalog::{InstanceId, NoteKind, WorkId};
use elzevir_domain::statement::{
    Description, Statement, Value, is_other_provision, is_other_summary, is_other_title,
    is_typed_note,
};
use elzevir_web_templates::{CardSummary, FieldValue, I18n, SummaryRow, SummaryShape};

use crate::concepts;
use crate::form_sections::class_label;
use crate::link_lines::{Reader, block_links};
use crate::record_fields::{
    FieldsParams, Level, agent_key, identifier_key, joined, note_key, plain, read_record,
    related_titles, relation_values, subject_key, unknown_level,
};
use crate::staff::current_session;
use crate::{AppState, render};

/// Where the statements of a property go in a block: its rank, label and shape.
type Placed = (&'static str, u16, &'static str, SummaryShape);

/// Work properties read as statements, in the order of item 45b. The ranks leave room
/// for the typed fields between them.
const WORK_PROPERTIES: &[Placed] = &[
    (
        "originDate",
        2,
        "staff-summary-origin-date",
        SummaryShape::Pair,
    ),
    ("content", 5, "staff-summary-content", SummaryShape::Pair),
    (
        "classification",
        8,
        "staff-fields-classification",
        SummaryShape::Pair,
    ),
    (
        "intendedAudience",
        6,
        "staff-fields-audience",
        SummaryShape::Pair,
    ),
    ("genreForm", 9, "staff-summary-genre", SummaryShape::Pair),
    (
        "geographicCoverage",
        10,
        "staff-summary-geographic",
        SummaryShape::Pair,
    ),
    (
        "temporalCoverage",
        11,
        "staff-summary-temporal",
        SummaryShape::Pair,
    ),
];

/// Instance properties read as statements, in the order of item 45b.
const INSTANCE_PROPERTIES: &[Placed] = &[
    (
        "responsibilityStatement",
        1,
        "staff-summary-responsibility",
        SummaryShape::Wide,
    ),
    (
        "provisionActivity",
        2,
        "staff-summary-provision",
        SummaryShape::Pair,
    ),
    (
        "copyrightDate",
        3,
        "staff-summary-copyright",
        SummaryShape::Pair,
    ),
    ("media", 5, "staff-summary-media", SummaryShape::Pair),
    ("carrier", 6, "staff-fields-carrier", SummaryShape::Pair),
    (
        "illustrativeContent",
        8,
        "staff-summary-illustrative",
        SummaryShape::Pair,
    ),
    ("colorContent", 8, "staff-summary-color", SummaryShape::Pair),
    (
        "acquisitionTerms",
        9,
        "staff-summary-acquisition",
        SummaryShape::Pair,
    ),
    (
        "seriesStatement",
        10,
        "staff-summary-series",
        SummaryShape::Pair,
    ),
    (
        "tableOfContents",
        12,
        "staff-summary-contents",
        SummaryShape::Text,
    ),
];

/// Statements a block leaves out: the record's administrative metadata, which the
/// History shows, and the dimensions, which the physical description already gives.
const LEFT_OUT: &[&str] = &["adminMetadata", "dimensions"];

/// Rank of the statements no list places: after every ordered field, in stored order.
const OTHERS: u16 = 100;

/// `GET /equipe/acervo/instancia/{id}/resumo?level=work|instance`: the filled fields of
/// the Instance, or of its Work, read-only, for its block in the overview.
pub(crate) async fn card_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<FieldsParams>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let Some(level) = Level::parse(params.level.as_deref()) else {
        return unknown_level();
    };
    let (record, _) = match read_record(&state, InstanceId(id)).await {
        Ok(read) => read,
        Err(refused) => return refused,
    };
    let t = &state.inner.i18n;
    let rows = match level {
        Level::Work => work_rows(t, &record, &related_titles(&state, &record).await),
        Level::Instance => instance_rows(t, &record),
    };
    let reading = state.clone();
    // Links that cannot be read leave the block with its fields.
    let links =
        tokio::task::spawn_blocking(move || block_links(&reading, InstanceId(id), Reader::Staff))
            .await
            .unwrap_or_default();
    let links = match level {
        Level::Work => links.work,
        Level::Instance => links.instance,
    };
    render(&CardSummary { rows, links })
}

/// A row in the making: its rank, then the row.
struct Ranked(u16, SummaryRow);

fn row(rank: u16, label: String, values: Vec<FieldValue>, shape: SummaryShape) -> Option<Ranked> {
    (!values.is_empty()).then_some(Ranked(
        rank,
        SummaryRow {
            label,
            values,
            shape,
        },
    ))
}

fn texts<'a>(values: impl IntoIterator<Item = &'a String>) -> Vec<FieldValue> {
    values.into_iter().map(|text| plain(text)).collect()
}

/// Each contribution with its role, or else with what kind of agent it is.
fn contribution_values(t: &I18n, record: &NewRecord) -> Vec<FieldValue> {
    (record.contributions.iter())
        .map(|contribution| FieldValue {
            text: contribution.heading.clone(),
            qualifier: joined(
                [
                    contribution.role.clone(),
                    contribution.primary.then(|| t.get("staff-fields-primary")),
                ]
                .into_iter()
                .flatten(),
            )
            .or_else(|| Some(t.get(agent_key(contribution.kind)))),
        })
        .collect()
}

/// The Work's fields in the order of item 45b, after its title, which the block keeps.
pub(crate) fn work_rows(
    t: &I18n,
    record: &NewRecord,
    titles: &[(WorkId, String)],
) -> Vec<SummaryRow> {
    let label = |key: &str| t.get(key);
    let mut rows: Vec<Ranked> = [
        row(
            1,
            label("staff-summary-other-titles"),
            texts(&other_titles(&[&record.work_description])),
            SummaryShape::Pair,
        ),
        row(
            3,
            label("staff-fields-relations"),
            relation_values(t, record, titles),
            SummaryShape::Pair,
        ),
        row(
            4,
            label("staff-fields-contributions"),
            contribution_values(t, record),
            SummaryShape::Chips,
        ),
        row(
            6,
            label("staff-fields-audience"),
            texts(&record.audience),
            SummaryShape::Pair,
        ),
        row(
            7,
            label("staff-fields-languages"),
            record
                .languages
                .iter()
                .map(|code| plain(&concepts::name_and_code(t, "languages", code)))
                .collect(),
            SummaryShape::Pair,
        ),
        row(
            8,
            label("staff-fields-classification"),
            record
                .classification
                .iter()
                .map(|number| FieldValue {
                    text: number.clone(),
                    qualifier: record.classification_scheme.clone(),
                })
                .collect(),
            SummaryShape::Pair,
        ),
        row(
            12,
            label("staff-fields-subjects"),
            record
                .subjects
                .iter()
                .map(|subject| FieldValue {
                    text: subject.heading.clone(),
                    qualifier: Some(t.get(subject_key(subject.kind))),
                })
                .collect(),
            SummaryShape::Chips,
        ),
        row(
            13,
            label("opac-record-content-warning"),
            texts(&content_warnings(&[&record.work_description])),
            SummaryShape::Text,
        ),
        row(
            13,
            label("staff-fields-summary"),
            texts(
                record
                    .summary
                    .iter()
                    .chain(&other_summaries(&record.work_description)),
            ),
            SummaryShape::Text,
        ),
        row(
            14,
            label("staff-summary-notes"),
            note_values(t, &record.work_description),
            SummaryShape::Text,
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    rows.extend(statement_rows(t, &record.work_description, WORK_PROPERTIES));
    finish(rows)
}

/// The name of a type of note, for the types that the notes of a record have.
pub(crate) fn note_kind_label(t: &I18n, kind: &str) -> Option<String> {
    elzevir_domain::hidden_notes::NOTE_KINDS
        .contains(&kind)
        .then(|| t.get(&format!("choice-hidden-notes-{kind}")))
}

/// The typed notes of `description`, each with its type.
fn note_values(t: &I18n, description: &Description) -> Vec<FieldValue> {
    typed_notes(&[description])
        .into_iter()
        .map(|note| FieldValue {
            qualifier: note.kind.and_then(|kind| note_kind_label(t, kind)),
            text: note.text,
        })
        .collect()
}

/// The Instance's fields in the order of item 45b, after its title, which the block keeps
/// as the link to the record.
pub(crate) fn instance_rows(t: &I18n, record: &NewRecord) -> Vec<SummaryRow> {
    let instance = &record.instance;
    let label = |key: &str| t.get(key);
    let mut rows: Vec<Ranked> = [
        row(
            2,
            label("staff-summary-provision"),
            crate::catalog::imprint(
                instance.place.as_deref(),
                instance.publisher.as_deref(),
                instance.date.as_deref(),
            )
            .iter()
            .map(|text| plain(text))
            .collect(),
            SummaryShape::Pair,
        ),
        row(
            3,
            label("staff-fields-edition"),
            texts(&instance.edition),
            SummaryShape::Pair,
        ),
        row(
            4,
            label("staff-fields-identifiers"),
            instance
                .identifiers
                .iter()
                .map(|identifier| FieldValue {
                    text: identifier.value.clone(),
                    qualifier: joined(
                        [
                            Some(t.get(identifier_key(identifier.kind))),
                            identifier.qualifier.clone(),
                        ]
                        .into_iter()
                        .flatten(),
                    ),
                })
                .collect(),
            SummaryShape::Wide,
        ),
        row(
            7,
            label("staff-fields-extent"),
            texts(&physical_description(
                instance.extent.as_deref(),
                &instance.description,
            )),
            SummaryShape::Pair,
        ),
        row(
            10,
            label("staff-summary-series"),
            texts(&instance.series),
            SummaryShape::Pair,
        ),
        row(
            11,
            label("opac-record-content-warning"),
            texts(&content_warnings(&[&instance.description])),
            SummaryShape::Text,
        ),
        row(
            11,
            label("staff-summary-notes"),
            note_values(t, &instance.description),
            SummaryShape::Text,
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    rows.extend(NoteKind::ALL.iter().filter_map(|kind| {
        row(
            11,
            label(note_key(*kind)),
            instance
                .notes
                .iter()
                .filter(|note| note.kind == *kind)
                .map(|note| plain(&note.text))
                .collect(),
            SummaryShape::Text,
        )
    }));
    rows.extend(statement_rows(
        t,
        &instance.description,
        INSTANCE_PROPERTIES,
    ));
    finish(rows)
}

/// One row per property of `description`'s statements, placed by `placed` or, for any
/// other property, after the ordered fields under its ontology label (item 45c). Other
/// titles and typed notes have their own rows.
fn statement_rows(t: &I18n, description: &Description, placed: &[Placed]) -> Vec<Ranked> {
    let mut properties: Vec<(&str, Vec<FieldValue>)> = Vec::new();
    let shown = description
        .statements
        .iter()
        .filter(|statement| {
            !is_other_title(statement) && !is_typed_note(statement) && !is_other_summary(statement)
        })
        .filter(|statement| !LEFT_OUT.contains(&statement.property.as_str()))
        // Host entries and named parts have their "In:" lines and the parts dialog
        // (parts-and-host.md, items 19 and 20).
        .filter(|statement| {
            elzevir_app::hosts::described_host(statement).is_none()
                && elzevir_app::hosts::described_part(statement).is_none()
                // So have the links to other records (linking-entries.md, item 19).
                && !elzevir_app::linking::is_link(statement)
        })
        // The publication has its own fields; production, distribution and manufacture
        // are statements.
        .filter(|statement| {
            statement.property != "provisionActivity" || is_other_provision(statement)
        });
    for statement in shown {
        let Some(text) = value_text(t, &statement.value) else {
            continue;
        };
        // A number and an activity say little without their kind (editing.md, item 59a).
        let value = FieldValue {
            text,
            qualifier: kind_name(t, statement),
        };
        match properties
            .iter_mut()
            .find(|(property, _)| *property == statement.property)
        {
            Some((_, values)) => values.push(value),
            None => properties.push((&statement.property, vec![value])),
        }
    }
    let mut others = OTHERS;
    properties
        .into_iter()
        .filter_map(|(property, values)| {
            let (rank, label, shape) = if let Some((_, rank, key, shape)) =
                placed.iter().find(|(name, ..)| *name == property)
            {
                (*rank, t.get(key), *shape)
            } else {
                others = others.saturating_add(1);
                let label = elzevir_data::bibframe::property(property).map_or_else(
                    || property.to_owned(),
                    |known| t.ontology(known.name, known.label),
                );
                (others, label, SummaryShape::Pair)
            };
            row(rank, label, values, shape)
        })
        .collect()
}

/// The kind of an identifier or of a provision activity.
fn kind_name(t: &I18n, statement: &Statement) -> Option<String> {
    match (statement.property.as_str(), &statement.value) {
        ("identifiedBy" | "provisionActivity", Value::Resource(resource)) => {
            elzevir_data::bibframe::class(&resource.class).map(|class| class_label(t, class))
        }
        _ => None,
    }
}

/// The text a value shows (item 45c); `None` for a link to another catalog entity, which
/// the cords show.
pub(crate) fn value_text(t: &I18n, value: &Value) -> Option<String> {
    match value {
        Value::Literal { text, .. } => Some(text.clone()),
        Value::Concept { scheme, code } => {
            Some(concepts::name(t, scheme, code).unwrap_or_else(|| code.clone()))
        }
        Value::Iri(iri) => Some(elzevir_data::vocabulary::genre_form(iri).map_or_else(
            || iri_name(iri).to_owned(),
            |concept| concept.label.to_owned(),
        )),
        Value::Resource(resource) => resource
            .label
            .clone()
            .or_else(|| resource_text(t, &resource.statements)),
        Value::Entity(_) => None,
    }
}

/// What an outside IRI with no known label shows: its last path segment, such as
/// `n-us` for `http://id.loc.gov/vocabulary/geographicAreas/n-us`.
fn iri_name(iri: &str) -> &str {
    iri.trim_end_matches('/')
        .rsplit(['/', '#'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(iri)
}

/// A resource without a label shows its own values, joined with ", ".
fn resource_text(t: &I18n, statements: &[Statement]) -> Option<String> {
    let parts: Vec<String> = statements
        .iter()
        .filter_map(|statement| value_text(t, &statement.value))
        .filter(|text| !text.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Sorts the rows by rank, keeping their order within a rank, and joins the values of
/// neighbouring rows that share a label.
fn finish(mut rows: Vec<Ranked>) -> Vec<SummaryRow> {
    rows.sort_by_key(|Ranked(rank, _)| *rank);
    let mut done: Vec<SummaryRow> = Vec::with_capacity(rows.len());
    for Ranked(_, row) in rows {
        match done.last_mut() {
            Some(last) if last.label == row.label => last.values.extend(row.values),
            _ => done.push(row),
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_iri_without_a_label_shows_its_last_segment() {
        assert_eq!(
            iri_name("http://id.loc.gov/vocabulary/geographicAreas/n-us"),
            "n-us"
        );
        assert_eq!(iri_name("http://example.org/terms#tag"), "tag");
        assert_eq!(iri_name("urn"), "urn");
    }

    #[test]
    fn a_resource_without_a_label_shows_its_values() {
        let value = Value::Resource(elzevir_domain::statement::Resource {
            class: "Publication".to_owned(),
            label: None,
            statements: vec![
                Statement {
                    property: "place".to_owned(),
                    value: Value::Literal {
                        text: "Lisboa".to_owned(),
                        language: None,
                    },
                },
                Statement {
                    property: "date".to_owned(),
                    value: Value::Literal {
                        text: "1901".to_owned(),
                        language: None,
                    },
                },
            ],
        });
        assert_eq!(
            value_text(&I18n::english().unwrap(), &value).as_deref(),
            Some("Lisboa, 1901")
        );
    }

    #[test]
    fn a_number_and_an_activity_say_their_kind() {
        use elzevir_domain::statement::Resource;

        let of = |property: &str, class: &str, label: &str| Statement {
            property: property.to_owned(),
            value: Value::Resource(Resource {
                class: class.to_owned(),
                label: Some(label.to_owned()),
                statements: Vec::new(),
            }),
        };
        let description = Description {
            classes: Vec::new(),
            statements: vec![
                of("identifiedBy", "Isrc", "BR-ABC-12-00001"),
                of("provisionActivity", "Manufacture", "Gráfica Fictícia"),
                of("genreForm", "GenreForm", "Contos"),
            ],
        };
        let kinds: Vec<_> = statement_rows(&I18n::portuguese().unwrap(), &description, &[])
            .into_iter()
            .map(|Ranked(_, row)| row.values[0].qualifier.clone())
            .collect();
        assert_eq!(
            kinds,
            [
                Some("ISRC".to_owned()),
                Some("Fabricação (a gráfica, por exemplo)".to_owned()),
                None
            ]
        );
    }

    #[test]
    fn host_entries_leave_the_summary_to_their_in_lines() {
        use elzevir_app::hosts::{PART_OF, RELATIONSHIP_SCHEME};
        use elzevir_domain::statement::{Description, Resource};

        let relation = |code: &str| Statement {
            property: "relation".to_owned(),
            value: Value::Resource(Resource {
                class: "Relation".to_owned(),
                label: None,
                statements: vec![
                    Statement {
                        property: "relationship".to_owned(),
                        value: Value::Concept {
                            scheme: RELATIONSHIP_SCHEME.to_owned(),
                            code: code.to_owned(),
                        },
                    },
                    Statement {
                        property: "associatedResource".to_owned(),
                        value: Value::Resource(Resource {
                            class: "Instance".to_owned(),
                            label: Some("Revista".to_owned()),
                            statements: Vec::new(),
                        }),
                    },
                ],
            }),
        };
        let t = I18n::english().unwrap();
        let host = Description {
            classes: Vec::new(),
            statements: vec![relation(PART_OF)],
        };
        assert!(statement_rows(&t, &host, &[]).is_empty());
        // Any other relation of the Instance keeps its row.
        let other = Description {
            classes: Vec::new(),
            statements: vec![relation("reproductionof")],
        };
        assert_eq!(statement_rows(&t, &other, &[]).len(), 1);
    }
}
