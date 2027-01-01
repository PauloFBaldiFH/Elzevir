// SPDX-License-Identifier: GPL-3.0-or-later
//! Every filled field of a focused Work or Instance block
//! (docs/specs/catalog/listing.md, items 42 to 45).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CodeLists, ItemData, ItemStatus, NativeItem, NewRecord};
use elzevir_app::codes::CodeTable;
use elzevir_app::export::stored_record;
use elzevir_app::material::material_of;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{
    AgentKind, IdentifierKind, InstanceId, NoteKind, SubjectKind, WorkId, WorkRelationKind,
};
use elzevir_domain::form_template::RecordKinds;
use elzevir_domain::statement::EntityKind;
use elzevir_web_templates::{FieldEntry, FieldGroup, FieldValue, I18n, ItemFields, RecordFields};
use serde::Deserialize;

use crate::catalog::signal;
use crate::form_templates::lens::{Lenses, count};
use crate::icons::{carrier_badge, content_badge, signal_icon};
use crate::record_form::{instance_form, work_form};
use crate::staff::current_session;
use crate::{AppState, render};

/// Query string of the fields of a block.
#[derive(Deserialize)]
pub(crate) struct FieldsParams {
    pub(crate) level: Option<String>,
    /// The record template to draw the form by, before it is remembered
    /// (docs/specs/catalog/record-templates.md, item 1b).
    pub(crate) modelo: Option<String>,
}

/// Which block the fields are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Work,
    Instance,
}

impl Level {
    /// The level a query names: the Instance when it names none; `None` for an unknown
    /// one.
    pub(crate) fn parse(level: Option<&str>) -> Option<Self> {
        match level {
            None | Some("instance") => Some(Self::Instance),
            Some("work") => Some(Self::Work),
            Some(_) => None,
        }
    }
}

/// The answer to an unknown level.
pub(crate) fn unknown_level() -> Response {
    (StatusCode::BAD_REQUEST, "unknown level").into_response()
}

/// The stored record of Instance `id` and the code lists, or the response that refuses
/// it: 404 for an unknown Instance, 503 when the catalog cannot be read.
pub(crate) async fn read_record(
    state: &AppState,
    id: InstanceId,
) -> Result<(NewRecord, CodeLists), Response> {
    let records = Arc::clone(&state.inner.staff_ports.records);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let stored = stored_record(&*records, id).map_err(drop)?;
        let codes = catalog.codes().map_err(drop)?;
        Ok::<_, ()>(stored.map(|stored| (stored.record, codes)))
    })
    .await;
    match read {
        Ok(Ok(Some(read))) => Ok(read),
        Ok(Ok(None)) => Err((StatusCode::NOT_FOUND, "no such record").into_response()),
        Ok(Err(())) | Err(_) => {
            Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response())
        }
    }
}

/// `GET /equipe/acervo/instancia/{id}/campos?level=work|instance`: the fields of the
/// Instance, or of its Work, as an HTML fragment for the focused block.
pub(crate) async fn record_fields(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<FieldsParams>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(level) = Level::parse(params.level.as_deref()) else {
        return unknown_level();
    };
    let (record, codes) = match read_record(&state, InstanceId(id)).await {
        Ok(read) => read,
        Err(refused) => return refused,
    };
    let t = &state.inner.i18n;
    if session.identity.can(Permission::Cataloguing) {
        return form(&state, t, level, InstanceId(id), &record, params.modelo).await;
    }
    let page = match level {
        Level::Work => RecordFields {
            t,
            groups: vec![work_group(
                t,
                &record,
                &related_titles(&state, &record).await,
            )],
            items: Vec::new(),
        },
        Level::Instance => RecordFields {
            t,
            groups: vec![with_lender(
                instance_group(t, &record),
                crate::interlibrary::lender(&state, InstanceId(id)).await,
            )],
            items: record
                .items
                .marc()
                .iter()
                .map(|item| item_fields(item, &codes))
                .collect(),
        },
    };
    render(&page)
}

/// The fields of an Instance, first of them whose book it is when a partner library lent it
/// (docs/specs/circulation/interlibrary-loan.md, item 33).
fn with_lender(mut group: FieldGroup, lender: Option<String>) -> FieldGroup {
    if let Some(lender) = lender {
        group.fields.insert(
            0,
            FieldEntry {
                label_key: "ill-lender",
                values: vec![plain(&lender)],
            },
        );
    }
    group
}

/// The titles of the Works the record's Work relates to, for showing a relation by its
/// title; a Work that cannot be read is left out and shows by its number.
pub(crate) async fn related_titles(state: &AppState, record: &NewRecord) -> Vec<(WorkId, String)> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let works: Vec<WorkId> = record
        .relations
        .iter()
        .map(|relation| relation.work)
        .collect();
    if works.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        works
            .into_iter()
            .filter_map(|work| Some((work, catalog.work_title(work).ok()??)))
            .collect()
    })
    .await
    // A failed read only costs the titles: the relations still show, by number.
    .unwrap_or_default()
}

/// The record's relations to other Works: each by the related Work's title, or its number
/// when the title is not known, with the kind of relation.
pub(crate) fn relation_values(
    t: &I18n,
    record: &NewRecord,
    titles: &[(WorkId, String)],
) -> Vec<FieldValue> {
    record
        .relations
        .iter()
        .map(|relation| FieldValue {
            text: titles
                .iter()
                .find(|(work, _)| *work == relation.work)
                .map_or_else(
                    || {
                        t.get_numbers(
                            "staff-relation-work",
                            &[("id", u64::try_from(relation.work.0).unwrap_or_default())],
                        )
                    },
                    |(_, title)| title.clone(),
                ),
            qualifier: Some(t.get(relation_key(relation.kind))),
        })
        .collect()
}

pub(crate) fn plain(text: &str) -> FieldValue {
    FieldValue {
        text: text.to_owned(),
        qualifier: None,
    }
}

/// Adds the field when it has a value: the block shows only what is filled.
fn push(fields: &mut Vec<FieldEntry>, label_key: &'static str, values: Vec<FieldValue>) {
    if !values.is_empty() {
        fields.push(FieldEntry { label_key, values });
    }
}

pub(crate) fn joined(parts: impl IntoIterator<Item = String>) -> Option<String> {
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub(crate) fn work_group(t: &I18n, record: &NewRecord, titles: &[(WorkId, String)]) -> FieldGroup {
    let mut fields = Vec::new();
    push(
        &mut fields,
        "staff-fields-preferred-title",
        vec![plain(&record.work_title)],
    );
    let content = material_of(&record.work_description, &record.instance.description).content;
    push(
        &mut fields,
        "staff-fields-material",
        content
            .map(|kind| plain(&t.get(content_badge(kind).label_key)))
            .into_iter()
            .collect(),
    );
    push(
        &mut fields,
        "staff-fields-contributions",
        record
            .contributions
            .iter()
            .map(|contribution| FieldValue {
                text: contribution.heading.clone(),
                qualifier: joined(
                    [
                        Some(t.get(agent_key(contribution.kind))),
                        contribution.role.clone(),
                        contribution.primary.then(|| t.get("staff-fields-primary")),
                    ]
                    .into_iter()
                    .flatten(),
                ),
            })
            .collect(),
    );
    push(
        &mut fields,
        "staff-fields-classification",
        record
            .classification
            .iter()
            .map(|number| FieldValue {
                text: number.clone(),
                qualifier: record.classification_scheme.clone(),
            })
            .collect(),
    );
    push(
        &mut fields,
        "staff-fields-subjects",
        record
            .subjects
            .iter()
            .map(|subject| FieldValue {
                text: subject.heading.clone(),
                qualifier: joined(
                    [
                        Some(t.get(subject_key(subject.kind))),
                        subject.thesaurus.clone(),
                        subject
                            .uncontrolled
                            .then(|| t.get("staff-fields-uncontrolled")),
                    ]
                    .into_iter()
                    .flatten(),
                ),
            })
            .collect(),
    );
    push(
        &mut fields,
        "staff-fields-languages",
        record.languages.iter().map(|code| plain(code)).collect(),
    );
    push(
        &mut fields,
        "staff-fields-summary",
        record.summary.iter().map(|text| plain(text)).collect(),
    );
    push(
        &mut fields,
        "staff-fields-audience",
        record.audience.iter().map(|text| plain(text)).collect(),
    );
    push(
        &mut fields,
        "staff-fields-relations",
        relation_values(t, record, titles),
    );
    FieldGroup {
        heading_key: "staff-fields-work",
        fields,
    }
}

pub(crate) fn instance_group(t: &I18n, record: &NewRecord) -> FieldGroup {
    let instance = &record.instance;
    let optional = |value: &Option<String>| value.iter().map(|text| plain(text)).collect();
    let mut fields = Vec::new();
    push(
        &mut fields,
        "staff-fields-title",
        vec![plain(&instance.title)],
    );
    push(
        &mut fields,
        "staff-fields-edition",
        optional(&instance.edition),
    );
    push(&mut fields, "staff-fields-place", optional(&instance.place));
    push(
        &mut fields,
        "staff-fields-publisher",
        optional(&instance.publisher),
    );
    push(&mut fields, "staff-fields-date", optional(&instance.date));
    push(
        &mut fields,
        "staff-fields-extent",
        optional(&elzevir_app::description::physical_description(
            instance.extent.as_deref(),
            &instance.description,
        )),
    );
    push(
        &mut fields,
        "staff-fields-series",
        optional(&instance.series),
    );
    if instance.opac_hidden {
        push(
            &mut fields,
            "staff-fields-opac-hidden",
            vec![plain(&t.get("staff-fields-opac-hidden-yes"))],
        );
    }
    if let Some(carrier) = material_of(&record.work_description, &instance.description).carrier {
        push(
            &mut fields,
            "staff-fields-carrier",
            vec![plain(&t.get(carrier_badge(carrier).label_key))],
        );
    }
    push(
        &mut fields,
        "staff-fields-identifiers",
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
    );
    for kind in NoteKind::ALL {
        push(
            &mut fields,
            note_key(*kind),
            instance
                .notes
                .iter()
                .filter(|note| note.kind == *kind)
                .map(|note| plain(&note.text))
                .collect(),
        );
    }
    FieldGroup {
        heading_key: "staff-fields-instance",
        fields,
    }
}

/// One Item, with names in place of codes (exemplares.md, item 29).
pub(crate) fn item_fields(item: &ItemData, codes: &CodeLists) -> ItemFields {
    let (signal_class, signal_key) = signal(item.status.signal());
    ItemFields {
        barcode: item.barcode.clone(),
        inventory_number: item.inventory_number.clone(),
        home_branch: codes
            .edge_name(CodeTable::Branch, &item.home_branch)
            .to_owned(),
        holding_branch: (item.holding_branch != item.home_branch).then(|| {
            codes
                .edge_name(CodeTable::Branch, &item.holding_branch)
                .to_owned()
        }),
        policy: codes
            .edge_name(CodeTable::ItemType, &item.item_type)
            .to_owned(),
        call_number: item.call_number.clone(),
        location: item
            .location
            .as_deref()
            .map(|code| codes.edge_name(CodeTable::Location, code).to_owned()),
        collection: item
            .collection
            .as_deref()
            .map(|code| codes.edge_name(CodeTable::Collection, code).to_owned()),
        copy_number: item.copy_number.clone(),
        acquired_on: item.acquired_on.clone(),
        signal_class,
        signal_key,
        signal_icon: signal_icon(item.status.signal()),
    }
}

/// One Item of a native source (a sheet), with the registry names in place of the
/// identifiers the preparation resolved. A new Item has every status at 0.
pub(crate) fn native_item_fields(item: &NativeItem, codes: &CodeLists) -> ItemFields {
    let fields = &item.fields;
    let signal_of = ItemStatus::default().signal();
    let (signal_class, signal_key) = signal(signal_of);
    ItemFields {
        barcode: fields.barcode.clone(),
        inventory_number: fields.inventory_number.clone(),
        home_branch: codes.branch(fields.home_branch).to_owned(),
        holding_branch: (fields.holding_branch != fields.home_branch)
            .then(|| codes.branch(fields.holding_branch).to_owned()),
        policy: codes.policy(fields.policy).to_owned(),
        call_number: fields.call_number.clone(),
        location: fields.location.map(|id| codes.location(id).to_owned()),
        collection: fields.collection.map(|id| codes.collection(id).to_owned()),
        copy_number: fields.copy_number.clone(),
        acquired_on: item.acquired_on.clone(),
        signal_class,
        signal_key,
        signal_icon: signal_icon(signal_of),
    }
}

pub(crate) const fn agent_key(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Person => "staff-agent-person",
        AgentKind::Organization => "staff-agent-organization",
        AgentKind::Meeting => "staff-agent-meeting",
        AgentKind::Family => "staff-agent-family",
    }
}

pub(crate) const fn subject_key(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Topic => "staff-subject-topic",
        SubjectKind::Place => "staff-subject-place",
        SubjectKind::Person => "staff-subject-person",
        SubjectKind::Organization => "staff-subject-organization",
        SubjectKind::Meeting => "staff-subject-meeting",
        SubjectKind::Family => "staff-subject-family",
        SubjectKind::Title => "staff-subject-title",
        SubjectKind::GenreForm => "staff-subject-genre-form",
        SubjectKind::Temporal => "staff-subject-temporal",
    }
}

pub(crate) const fn identifier_key(kind: IdentifierKind) -> &'static str {
    match kind {
        IdentifierKind::Isbn => "staff-identifier-isbn",
        IdentifierKind::Issn => "staff-identifier-issn",
        IdentifierKind::Lccn => "staff-identifier-lccn",
        IdentifierKind::Ean => "staff-identifier-ean",
        IdentifierKind::SystemControlNumber => "staff-identifier-system-control-number",
        IdentifierKind::Doi => "staff-identifier-doi",
        IdentifierKind::Ismn => "staff-identifier-ismn",
        IdentifierKind::OclcNumber => "staff-identifier-oclc",
    }
}

pub(crate) const fn note_key(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::General => "staff-fields-note-general",
        NoteKind::Contents => "staff-fields-note-contents",
        NoteKind::Local => "staff-fields-note-local",
    }
}

pub(crate) const fn relation_key(kind: WorkRelationKind) -> &'static str {
    match kind {
        WorkRelationKind::TranslationOf => "staff-relation-translation-of",
        WorkRelationKind::AdaptationOf => "staff-relation-adaptation-of",
        WorkRelationKind::PartOf => "staff-relation-part-of",
        WorkRelationKind::SupplementTo => "staff-relation-supplement-to",
        WorkRelationKind::ContinuationOf => "staff-relation-continuation-of",
    }
}

/// The form for a cataloguer (docs/specs/catalog/editing.md, item 25), with the versions
/// the edit must cite.
async fn form(
    state: &AppState,
    t: &I18n,
    level: Level,
    instance: InstanceId,
    record: &NewRecord,
    asked: Option<String>,
) -> Response {
    let reading = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let view = reading.inner.opac.catalog.instance(instance);
        let missed = crate::incomplete::page_misses(&reading, true, &[instance]);
        let lenses = Lenses::read(&reading, Some(instance), asked.as_deref());
        view.map(|view| view.map(|view| (view, missed, lenses)))
    });
    let Ok(Ok(Some((view, mut missed, lenses)))) = read.await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let missed = missed.remove(&instance).unwrap_or_default();
    let (mut form, entity) = match level {
        Level::Work => (
            work_form(t, record, view.work.0, view.work_version),
            EntityKind::Work,
        ),
        Level::Instance => (
            instance_form(t, record, instance.0, view.version),
            EntityKind::Instance,
        ),
    };
    let own = crate::incomplete::filled_here(&missed, entity);
    crate::incomplete::mark_fields(&mut form.sections, &own);
    form.missing = crate::incomplete::mark(t, &own, entity);
    form.borrowed = crate::interlibrary::lender(state, instance).await;
    let kinds = RecordKinds::of(&record.work_description, &record.instance.description);
    let remember = format!("/equipe/acervo/instancia/{}/modelo", instance.0);
    form.lens = lenses.bar(t, &kinds, count(&form.sections), Some(remember));
    form.sections = lenses.arrange(entity, form.sections, &kinds);
    render(&form)
}

#[cfg(test)]
mod tests {
    use elzevir_app::catalog::{Named, Place};
    use elzevir_app::items::ItemFields as Fields;
    use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};

    use super::*;

    #[test]
    fn a_native_item_shows_registry_names_and_a_new_item_signal() {
        let codes = CodeLists {
            not_lent_in_koha: std::collections::BTreeSet::new(),
            branches: vec![
                Named {
                    id: BranchId(1),
                    name: "Central branch".into(),
                },
                Named {
                    id: BranchId(2),
                    name: "North branch".into(),
                },
            ],
            policies: vec![Named {
                id: PolicyId(3),
                name: "Two weeks".into(),
            }],
            locations: vec![Place {
                id: SublocationId(4),
                branch: BranchId(1),
                name: "Reading room".into(),
            }],
            collections: vec![Place {
                id: CollectionId(5),
                branch: BranchId(1),
                name: "Local authors".into(),
            }],
            ..CodeLists::default()
        };
        let item = NativeItem {
            acquired_on: None,
            fields: Fields {
                barcode: Some("000123".into()),
                inventory_number: None,
                home_branch: BranchId(1),
                holding_branch: BranchId(2),
                policy: PolicyId(3),
                call_number: Some("869.3 A123".into()),
                location: Some(SublocationId(4)),
                collection: Some(CollectionId(5)),
                copy_number: None,
                price: None,
            },
            description: elzevir_domain::statement::Description::default(),
        };
        let shown = native_item_fields(&item, &codes);
        assert_eq!(shown.home_branch, "Central branch");
        assert_eq!(shown.holding_branch.as_deref(), Some("North branch"));
        assert_eq!(shown.policy, "Two weeks");
        assert_eq!(shown.location.as_deref(), Some("Reading room"));
        assert_eq!(shown.collection.as_deref(), Some("Local authors"));
        assert_eq!(shown.barcode.as_deref(), Some("000123"));
        assert_eq!(
            (shown.signal_class, shown.signal_key),
            signal(ItemStatus::default().signal())
        );
    }
}
