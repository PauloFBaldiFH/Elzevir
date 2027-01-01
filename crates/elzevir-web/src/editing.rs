// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing a Work or an Instance from the staff screen (docs/specs/catalog/editing.md,
//! items 16 to 24). The routes turn a JSON edit into a command; the writer applies it.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::batch::ItemRefusal;
use elzevir_app::catalog::{
    CatalogOutput, CatalogRefusal, InstanceChange, InstanceUpdate, NewHeading, PropertyEdit,
    PropertyStatements, WorkChange, WorkUpdate,
};
use elzevir_app::classification_rows::{ClassificationRow, changes_of};
use elzevir_app::editing::{
    Edit, EditFailed, FieldError, IsbnCheck, check_isbn, review_isbn, validate_instance_changes,
    validate_work_changes,
};
use elzevir_app::host_editing::{HostRefusal, HostRow};
use elzevir_app::instance_move::Removed;
use elzevir_app::items::RowRefusal;
use elzevir_app::listing::FamilyHead;
use elzevir_app::staff::Permission;
use elzevir_app::statement_rows::{RowRefused, StatementRows, statements_of};
use elzevir_app::worklist::SavedListRefusal;
use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::form_templates::demands::{refused_instance, refused_item, refused_work};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// Header that carries the session's CSRF token on a script's request.
pub(crate) const CSRF_HEADER: &str = "x-elzevir-csrf";

/// An edit as the screen sends it: the version read and the changes, in the command's
/// own JSON form.
#[derive(Deserialize)]
pub(crate) struct EditBody<C> {
    pub(crate) version: i64,
    pub(crate) changes: Vec<C>,
    /// The Instance whose form edits its Work, which says by which record template
    /// (docs/specs/catalog/record-templates.md, item 8a).
    #[serde(default)]
    pub(crate) instance: Option<i64>,
}

/// One change as the screen sends it: the rows of a BIBFRAME property, or a change in
/// the command's own JSON form.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum FormChange<C> {
    /// `{"Statements": {"property": ..., "rows": [...]}}`.
    Statements {
        #[serde(rename = "Statements")]
        rows: StatementRows,
    },
    /// `{"Classifications": [...]}`: a Work's classifications (editing.md, item 50).
    Classifications {
        #[serde(rename = "Classifications")]
        rows: Vec<ClassificationRow>,
    },
    /// `{"Hosts": [...]}`: an Instance's "Contained in" rows (parts-and-host.md, item 21).
    Hosts {
        #[serde(rename = "Hosts")]
        rows: Vec<HostRow>,
    },
    /// Any other change.
    Model(C),
}

/// The changes of a Work or an Instance, with the rows of each property read into its
/// statements (bibframe-completo.md, items 24 to 26).
fn read_rows<M, C>(
    kind: EntityKind,
    changes: Vec<FormChange<M>>,
    model: fn(M) -> C,
    statements: fn(String, Vec<Statement>) -> C,
    classifications: fn(&[ClassificationRow]) -> Result<Vec<C>, FieldError>,
    hosts: fn(Vec<HostRow>) -> Result<C, FieldError>,
) -> Result<Vec<C>, Vec<RowRefused>> {
    let mut errors = Vec::new();
    let mut read = Vec::new();
    for change in changes {
        match change {
            FormChange::Model(change) => read.push(model(change)),
            FormChange::Classifications { rows } => match classifications(&rows) {
                Ok(changes) => read.extend(changes),
                Err(error) => errors.push(error.into()),
            },
            FormChange::Hosts { rows } => match hosts(rows) {
                Ok(change) => read.push(change),
                Err(error) => errors.push(error.into()),
            },
            FormChange::Statements { rows } => match statements_of(kind, &rows) {
                Ok((property, list)) => read.push(statements(property.to_owned(), list)),
                Err(error) => errors.push(error),
            },
        }
    }
    if errors.is_empty() {
        Ok(read)
    } else {
        Err(errors)
    }
}

/// The changes of a Work as the screen sends them, the rows of each property read.
pub(crate) fn work_changes(
    changes: Vec<FormChange<WorkChange>>,
) -> Result<Vec<WorkChange>, Vec<RowRefused>> {
    read_rows(
        EntityKind::Work,
        changes,
        |change| change,
        |property, statements| WorkChange::Statements {
            property,
            statements,
        },
        |rows| changes_of(rows).map(Vec::from),
        not_of_an_instance,
    )
}

/// Classification rows sent for anything but a Work: only the Work's form has them, and
/// the rows of other entities' classifications are statements.
fn not_of_a_work<C>(_: &[ClassificationRow]) -> Result<Vec<C>, FieldError> {
    Err(FieldError {
        field: "classification",
        message_key: "edit-error-statement",
    })
}

/// "Contained in" rows sent for anything but an Instance: only an Instance has a host
/// (parts-and-host.md, item 1).
fn not_of_an_instance<C>(_: Vec<HostRow>) -> Result<C, FieldError> {
    Err(FieldError {
        field: "hosts",
        message_key: "edit-error-statement",
    })
}

/// The changes of an Instance as the screen sends them, the rows of each property read.
pub(crate) fn instance_changes(
    changes: Vec<FormChange<InstanceChange>>,
) -> Result<Vec<InstanceChange>, Vec<RowRefused>> {
    read_rows(
        EntityKind::Instance,
        changes,
        |change| change,
        |property, statements| InstanceChange::Statements {
            property,
            statements,
        },
        not_of_a_work,
        |rows| {
            Ok(InstanceChange::Hosts(
                rows.into_iter().map(HostRow::choice).collect(),
            ))
        },
    )
}

/// One refused field, with its message in the interface language.
#[derive(Serialize)]
struct FieldMessage {
    field: &'static str,
    key: &'static str,
    message: String,
    /// The refused row of a field of rows, from 0, when the refusal names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    row: Option<usize>,
    /// The entity whose field it is, when a form has two blocks with fields of one name.
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<EntityKind>,
}

/// The answer to an accepted edit: the new version of what was edited.
#[derive(Serialize)]
struct Accepted {
    version: i64,
}

/// The answer to a creation: the new Instance, if one was made, and, for a new family, the listing page
/// that starts at it, for the screen to focus it (docs/specs/catalog/record-creation.md, item 10).
#[derive(Serialize)]
struct Created {
    #[serde(skip_serializing_if = "Option::is_none")]
    instance: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    family: Option<String>,
}

/// The listing page that starts at a family, with the family named in the fragment: the
/// store knows where its title puts it (docs/specs/catalog/title-order.md, item 11).
pub(crate) fn family_page(family: FamilyHead) -> String {
    let name = family.name();
    format!("/equipe/acervo?at={name}#f-{name}")
}

/// The answer to a saved batch of Items (docs/specs/catalog/items.md, item 14).
#[derive(Serialize)]
struct SavedItems {
    version: i64,
    ids: Vec<i64>,
    /// The automatic barcode each row was given, `null` where it kept its own
    /// (automatic-barcodes.md, item 8).
    barcodes: Vec<Option<String>>,
}

/// The answer to a moved Item (docs/specs/catalog/moving.md, item 12): both records and
/// the holds that went with it.
#[derive(Serialize)]
struct MovedItem {
    from: i64,
    to: i64,
    holds: usize,
}

/// The answer to a Hub turned into a series (docs/specs/catalog/series.md, item 6).
#[derive(Serialize)]
struct SeriesMade {
    /// The Works, now volumes of the series.
    works: Vec<i64>,
}

/// The answer to a moved Instance (docs/specs/catalog/moving.md, item 25).
#[derive(Serialize)]
struct MovedInstance {
    from: i64,
    to: i64,
    /// Whether the emptied source Work was removed.
    removed: bool,
}

/// The answer to a moved Work (docs/specs/catalog/moving.md, item 42).
#[derive(Serialize)]
struct MovedWork {
    /// The Hub it left.
    from: Option<i64>,
    /// The Hub it is in now.
    to: Option<i64>,
    /// Whether the emptied Hub was removed.
    removed: bool,
}

/// The answer to an unlinked authority (docs/specs/catalog/authorities.md, item 24).
#[derive(Serialize)]
struct UnlinkedAuthority {
    /// How many Works no longer name it.
    works: usize,
    /// How many Instances no longer name it themselves (item 95).
    editions: usize,
}

/// The answer to a merge (docs/specs/catalog/authority-merge.md, item 16).
#[derive(Serialize)]
struct MergedAuthorities {
    /// How many Works now name the kept authority instead of the removed one.
    works: usize,
    /// Where the kept authority's block is read.
    kept: String,
}

/// One refused cell of a batch of Items, with its message in the interface language.
#[derive(Serialize)]
struct CellMessage {
    row: usize,
    field: &'static str,
    key: &'static str,
    message: String,
}

/// The answer to a batch of Items with refused cells.
#[derive(Serialize)]
struct InvalidCells {
    errors: Vec<CellMessage>,
}

/// 422 with every refused cell of a batch of Items (exemplares.md, item 14).
pub(crate) fn invalid_cells(state: &AppState, refusals: &[RowRefusal]) -> Response {
    let t = &state.inner.i18n;
    let errors = refusals
        .iter()
        .map(|refusal| CellMessage {
            row: refusal.row,
            field: refusal.column.name(),
            key: refusal.problem.message_key(),
            message: t.get(refusal.problem.message_key()),
        })
        .collect();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(InvalidCells { errors }),
    )
        .into_response()
}

/// A cell of the grid that the record template requires and that is empty.
pub(crate) struct CellDemanded {
    pub(crate) row: usize,
    pub(crate) column: &'static str,
    pub(crate) key: &'static str,
    pub(crate) message: String,
}

/// 422 with the cells a record template requires (record-templates.md, item 30).
pub(crate) fn invalid_cell_demands(demanded: Vec<CellDemanded>) -> Response {
    let errors = demanded.into_iter().map(|one| CellMessage {
        row: one.row,
        field: one.column,
        key: one.key,
        message: one.message,
    });
    let errors = errors.collect();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(InvalidCells { errors }),
    )
        .into_response()
}

/// The answer to a batch change of Items (docs/specs/catalog/batch.md, item 14).
#[derive(Serialize)]
struct ChangedItems {
    instances: usize,
    items: usize,
}

/// One Item a batch change refused, with its column and message in the interface
/// language.
#[derive(Serialize)]
struct ItemMessage {
    item: String,
    field: &'static str,
    column: String,
    message: String,
}

/// 422 with every Item a batch change refused (lote.md, item 11).
fn invalid_items(state: &AppState, refusals: &[ItemRefusal]) -> Response {
    let t = &state.inner.i18n;
    let errors: Vec<ItemMessage> = refusals
        .iter()
        .map(|refusal| ItemMessage {
            item: refusal.label.clone(),
            field: refusal.column.name(),
            column: t.get(&format!(
                "items-column-{}",
                refusal.column.name().replace('_', "-")
            )),
            message: t.get(refusal.problem.message_key()),
        })
        .collect();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(InvalidItems { errors }),
    )
        .into_response()
}

/// The answer to a batch change with refused Items.
#[derive(Serialize)]
struct InvalidItems {
    errors: Vec<ItemMessage>,
}

/// The answer to a stale edit: the version stored now.
#[derive(Serialize)]
struct Conflict {
    current: i64,
}

/// The answer to an invalid edit.
#[derive(Serialize)]
struct Invalid {
    errors: Vec<FieldMessage>,
    /// For a rename to another authority's heading, the merge dialog with that authority
    /// chosen (docs/specs/catalog/authority-merge.md, item 15).
    #[serde(skip_serializing_if = "Option::is_none")]
    merge: Option<MergeLink>,
}

/// "Merge with it…": the dialog of the renamed authority, the one that has the heading
/// chosen to be kept.
#[derive(Serialize)]
struct MergeLink {
    endpoint: String,
    choose: String,
    label: String,
}

/// `POST /equipe/acervo/obra/{id}`.
pub(crate) async fn edit_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<EditBody<FormChange<WorkChange>>>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let mut changes = match work_changes(body.changes) {
        Ok(changes) => changes,
        Err(errors) => return invalid(&state, &errors),
    };
    if let Err(errors) = validate_work_changes(&mut changes) {
        return invalid(&state, &errors);
    }
    let to_itself = changes.iter().any(|change| {
        matches!(change, WorkChange::Relations(relations)
            if relations.iter().any(|relation| relation.work == WorkId(id)))
    });
    if to_itself {
        return invalid(
            &state,
            &[FieldError {
                field: "relations",
                message_key: "edit-error-relation-itself",
            }],
        );
    }
    if let Some(instance) = body.instance.map(InstanceId)
        && let Some(refused) = refused_work(&state, WorkId(id), instance, &changes).await
    {
        return refused;
    }
    let edit = Edit::Work(WorkUpdate {
        work: WorkId(id),
        row_version: body.version,
        changes,
    });
    apply(&state, &session, edit).await
}

/// `POST /equipe/acervo/instancia/{id}`.
pub(crate) async fn edit_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<EditBody<FormChange<InstanceChange>>>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let mut changes = match instance_changes(body.changes) {
        Ok(changes) => changes,
        Err(errors) => return invalid(&state, &errors),
    };
    if let Err(errors) = validate_instance_changes(&mut changes) {
        return invalid(&state, &errors);
    }
    if let Some(refused) = refused_instance(&state, InstanceId(id), &changes).await {
        return refused;
    }
    let edit = Edit::Instance(InstanceUpdate {
        instance: InstanceId(id),
        row_version: body.version,
        changes,
    });
    apply(&state, &session, edit).await
}

/// No change but the rows of a property: what a Hub or an Item form sends.
#[derive(Deserialize)]
pub(crate) enum NoTypedPart {}

/// `POST /equipe/acervo/matriz/{id}` and `POST /equipe/acervo/exemplar/{id}`: the
/// statements of a Hub or an Item, by property (bibframe-completo.md, items 24 to 26).
pub(crate) async fn edit_described(
    state: &AppState,
    headers: &HeaderMap,
    subject: EntityRef,
    body: EditBody<FormChange<NoTypedPart>>,
) -> Response {
    let session = match authorize(state, headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let edit = match property_edit(state, subject, body) {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    apply(state, &session, Edit::Statements(Box::new(edit))).await
}

/// What a form of statements sends for `subject`, or the fields that cannot be read.
#[expect(clippy::result_large_err, reason = "the error is the answer itself")]
fn property_edit(
    state: &AppState,
    subject: EntityRef,
    body: EditBody<FormChange<NoTypedPart>>,
) -> Result<PropertyEdit, Response> {
    let read = read_rows(
        subject.entity,
        body.changes,
        |never| match never {},
        |property, statements| PropertyStatements {
            property,
            statements,
        },
        not_of_a_work,
        not_of_an_instance,
    );
    let changes = read.map_err(|errors| invalid(state, &errors))?;
    Ok(PropertyEdit {
        subject,
        row_version: body.version,
        changes,
    })
}

/// `POST /equipe/acervo/matriz/{id}`.
pub(crate) async fn edit_hub(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<EditBody<FormChange<NoTypedPart>>>,
) -> Response {
    let subject = EntityRef {
        entity: EntityKind::Hub,
        id,
    };
    edit_described(&state, &headers, subject, body).await
}

/// `POST /equipe/acervo/exemplar/{id}`.
pub(crate) async fn edit_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<EditBody<FormChange<NoTypedPart>>>,
) -> Response {
    let subject = EntityRef {
        entity: EntityKind::Item,
        id,
    };
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let edit = match property_edit(&state, subject, body) {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    // What the record template asks of a copy (record-templates.md, item 31).
    if let Some(refusal) = refused_item(&state, ItemId(id), &edit.changes).await {
        return refusal;
    }
    apply(&state, &session, Edit::Statements(Box::new(edit))).await
}

/// Item 17: a session, its CSRF token, and the cataloguing permission.
pub(crate) fn authorize(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<ActiveSession, StatusCode> {
    let Some(session) = current_session(state, headers) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !tokens_match(&session.csrf, token) || !session.identity.can(Permission::Cataloguing) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(session)
}

pub(crate) fn invalid<E: Copy + Into<RowRefused>>(state: &AppState, errors: &[E]) -> Response {
    let t = &state.inner.i18n;
    let errors: Vec<FieldMessage> = errors
        .iter()
        .map(|error| {
            let RowRefused { error, row, entity } = (*error).into();
            let message = t.get(error.message_key);
            FieldMessage {
                field: error.field,
                key: error.message_key,
                message: match row {
                    Some(row) => format!("{} {message}", row_name(t, row)),
                    None => message,
                },
                row,
                part: entity,
            }
        })
        .collect();
    let invalid = Invalid {
        errors,
        merge: None,
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// A field that the record template requires and a form left empty.
pub(crate) struct Demanded {
    pub(crate) field: &'static str,
    pub(crate) part: EntityKind,
    pub(crate) key: &'static str,
    pub(crate) message: String,
}

/// 422 with the fields a record template requires, each beside its own on the form
/// (docs/specs/catalog/record-templates.md, item 8).
pub(crate) fn invalid_demands(demanded: Vec<Demanded>) -> Response {
    let errors = demanded.into_iter().map(|one| FieldMessage {
        field: one.field,
        key: one.key,
        message: one.message,
        row: None,
        part: Some(one.part),
    });
    let invalid = Invalid {
        errors: errors.collect(),
        merge: None,
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// "Row 2:", before what is wrong in the row at `row`, from 0.
fn row_name(t: &elzevir_web_templates::I18n, row: usize) -> String {
    let row = u64::try_from(row).unwrap_or(u64::MAX).saturating_add(1);
    t.get_numbers("edit-error-host-row", &[("row", row)])
}

/// Host rows the store refused, each beside the "Contained in" field with its row
/// (parts-and-host.md, items 4 and 22).
fn invalid_hosts(state: &AppState, refusals: &[HostRefusal]) -> Response {
    let t = &state.inner.i18n;
    let errors = refusals
        .iter()
        .map(|refusal| {
            let key = refusal.problem.message_key();
            FieldMessage {
                field: "hosts",
                key,
                message: format!("{} {}", row_name(t, refusal.row), t.get(key)),
                row: Some(refusal.row),
                part: None,
            }
        })
        .collect();
    let invalid = Invalid {
        errors,
        merge: None,
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// The headings of no authority, each beside its row (docs/specs/catalog/quality-rules.md,
/// item 39).
fn invalid_headings(state: &AppState, headings: &[NewHeading]) -> Response {
    let key = "edit-error-heading-not-in-catalog";
    let errors = headings
        .iter()
        .map(|new| FieldMessage {
            field: if new.subject {
                "subjects"
            } else {
                "contributions"
            },
            key,
            message: (state.inner.i18n).get_texts(key, &[("heading", &new.heading)]),
            row: Some(new.row),
            part: None,
        })
        .collect();
    let invalid = Invalid {
        errors,
        merge: None,
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// The answer to a block moved: where it was and where it is.
fn moved(output: &CatalogOutput) -> Response {
    match output {
        CatalogOutput::ItemMoved {
            from, to, holds, ..
        } => Json(MovedItem {
            from: from.0,
            to: to.0,
            holds: *holds,
        })
        .into_response(),
        CatalogOutput::InstanceMoved {
            from, to, removed, ..
        } => Json(MovedInstance {
            from: from.0,
            to: to.0,
            removed: *removed != Removed::Nothing,
        })
        .into_response(),
        CatalogOutput::WorkMoved {
            from, to, removed, ..
        } => Json(MovedWork {
            from: from.map(|hub| hub.0),
            to: to.map(|hub| hub.0),
            removed: *removed,
        })
        .into_response(),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
    }
}

/// The answer to a stored edit; `new_family` when a new record starts a family to show.
fn accepted(output: CatalogOutput, new_family: bool) -> Response {
    match output {
        CatalogOutput::WorkUpdated { row_version, .. }
        | CatalogOutput::InstanceUpdated { row_version, .. }
        | CatalogOutput::StatementsSet { row_version, .. }
        | CatalogOutput::AgentUpdated { row_version, .. }
        | CatalogOutput::SubjectUpdated { row_version, .. } => Json(Accepted {
            version: row_version,
        })
        .into_response(),
        CatalogOutput::Record { work, instance, .. } => (
            StatusCode::CREATED,
            Json(Created {
                instance: Some(instance.0),
                family: new_family.then(|| family_page(FamilyHead::Work(work))),
            }),
        )
            .into_response(),
        CatalogOutput::ItemsSaved {
            row_version,
            items,
            automatic,
            ..
        } => Json(SavedItems {
            version: row_version,
            ids: items.into_iter().map(|item| item.0).collect(),
            barcodes: automatic,
        })
        .into_response(),
        CatalogOutput::SavedListChanged(list) => {
            Json(crate::batch::list_answer(list)).into_response()
        }
        CatalogOutput::IdentifiersConfirmed(instances) => {
            Json(serde_json::json!({"instances": instances.len()})).into_response()
        }
        CatalogOutput::ItemsChanged { instances, items } => Json(ChangedItems {
            instances: instances.len(),
            items,
        })
        .into_response(),
        CatalogOutput::WorkAdded { work } => (
            StatusCode::CREATED,
            Json(Created {
                instance: None,
                family: Some(family_page(FamilyHead::Work(work))),
            }),
        )
            .into_response(),
        CatalogOutput::ExpressionAdded { hub, instance, .. } => (
            StatusCode::CREATED,
            Json(Created {
                instance: Some(instance.0),
                family: Some(family_page(FamilyHead::Hub(hub))),
            }),
        )
            .into_response(),
        CatalogOutput::ItemMoved { .. }
        | CatalogOutput::InstanceMoved { .. }
        | CatalogOutput::WorkMoved { .. } => moved(&output),
        CatalogOutput::AuthorityUnlinked { works, editions } => Json(UnlinkedAuthority {
            works: works.len(),
            editions: editions.len(),
        })
        .into_response(),
        CatalogOutput::AuthoritiesMerged { kept, works, .. } => Json(MergedAuthorities {
            works: works.len(),
            kept: match kept {
                LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}/campos", id.0),
                LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}/campos", id.0),
            },
        })
        .into_response(),
        CatalogOutput::HubTurnedSeries { works, .. } => Json(SeriesMade {
            works: works.into_iter().map(|work| work.0).collect(),
        })
        .into_response(),
        CatalogOutput::InstanceAdded { instance, .. } => (
            StatusCode::CREATED,
            Json(Created {
                instance: Some(instance.0),
                family: None,
            }),
        )
            .into_response(),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
    }
}

pub(crate) async fn apply(state: &AppState, session: &ActiveSession, edit: Edit) -> Response {
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let renamed = match &edit {
        Edit::Agent(update) => Some(LinkedAuthority::Agent(update.agent)),
        Edit::Subject(update) => Some(LinkedAuthority::Subject(update.subject)),
        _ => None,
    };
    let new_family = matches!(&edit, Edit::NewRecord(_) | Edit::NewRelatedWork(_));
    let history = Arc::clone(&state.inner.staff_ports.history);
    let outcome = tokio::task::spawn_blocking(move || {
        let (outcome, save) =
            crate::undoing::applied(editor.as_ref(), history.as_ref(), actor, edit);
        outcome.map(|output| (output, save))
    })
    .await;
    match outcome {
        Ok(Ok((output, save))) => {
            let undo = crate::authority_unmerging::made(&output)
                .map(crate::authority_unmerging::address)
                .or_else(|| save.map(crate::undoing::address));
            crate::undoing::offering_at(accepted(output, new_family), undo)
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::Stale { current, .. }))) => {
            (StatusCode::CONFLICT, Json(Conflict { current })).into_response()
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::ItemRows(refusals)))) => {
            invalid_cells(state, &refusals)
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::SavedList(SavedListRefusal::Unknown)))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::SavedList(refusal)))) => invalid(
            state,
            &[FieldError {
                field: "name",
                message_key: refusal.message_key(),
            }],
        ),
        Ok(Err(EditFailed::Refused(CatalogRefusal::Hosts(refusals)))) => {
            invalid_hosts(state, &refusals)
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::HeadingsNotInCatalog(headings)))) => {
            invalid_headings(state, &headings)
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::BatchItems(refusals)))) => {
            invalid_items(state, &refusals)
        }
        Ok(Err(EditFailed::Refused(
            CatalogRefusal::UnknownWork(_)
            | CatalogRefusal::UnknownInstance(_)
            | CatalogRefusal::UnknownEntity(_)
            | CatalogRefusal::UnknownAgent(_)
            | CatalogRefusal::UnknownSubject(_)
            | CatalogRefusal::UnknownItem(_)
            | CatalogRefusal::UnknownHub(_),
        ))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(EditFailed::Refused(
            CatalogRefusal::HubWorksChanged(_) | CatalogRefusal::IdentifierConflict,
        ))) => StatusCode::CONFLICT.into_response(),
        Ok(Err(EditFailed::Refused(
            refusal @ (CatalogRefusal::AgentHeadingTaken { .. }
            | CatalogRefusal::SubjectHeadingTaken { .. }),
        ))) => heading_taken(state, &refusal, renamed),
        Ok(Err(EditFailed::Refused(CatalogRefusal::ReachChanged { read, current }))) => {
            reach_changed(state, read, current)
        }
        Ok(Err(EditFailed::Refused(refusal))) => refused_beside_field(state, &refusal),
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(axum::http::header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Err(EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// A rename refused because another authority has the heading: joining two authorities
/// is a merge, not a rename (docs/specs/catalog/authorities.md). The message goes beside the
/// field, with "Merge with it…" when the renamed authority is known (item 15).
fn heading_taken(
    state: &AppState,
    refusal: &CatalogRefusal,
    renamed: Option<LinkedAuthority>,
) -> Response {
    let t = &state.inner.i18n;
    let (key, other) = match refusal {
        CatalogRefusal::AgentHeadingTaken { other, .. } => {
            ("edit-error-heading-taken", LinkedAuthority::Agent(*other))
        }
        CatalogRefusal::SubjectHeadingTaken { other, .. } => {
            ("edit-error-subject-taken", LinkedAuthority::Subject(*other))
        }
        _ => return (StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()).into_response(),
    };
    let invalid = Invalid {
        errors: vec![FieldMessage {
            field: "heading",
            key,
            message: t.get(key),
            row: None,
            part: None,
        }],
        merge: renamed.map(|renamed| MergeLink {
            endpoint: crate::authority_merge::endpoint(renamed),
            choose: crate::authority_merge::chosen(other),
            label: t.get("merge-with-it"),
        }),
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// The authority names another number of Works than the form said: both numbers go beside
/// the heading (docs/specs/catalog/authorities.md, item 47).
fn reach_changed(state: &AppState, read: usize, current: usize) -> Response {
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let key = "authority-reach-changed";
    let invalid = Invalid {
        errors: vec![FieldMessage {
            field: "heading",
            key,
            message: state
                .inner
                .i18n
                .get_numbers(key, &[("read", count(read)), ("current", count(current))]),
            row: None,
            part: None,
        }],
        merge: None,
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// A refusal beside a field of an authority's block whose message names what was typed
/// (docs/specs/catalog/authorities.md, items 59 and 67).
fn field_message(
    state: &AppState,
    field: &'static str,
    key: &'static str,
    texts: &[(&str, &str)],
) -> Response {
    let invalid = Invalid {
        errors: vec![FieldMessage {
            field,
            key,
            message: state.inner.i18n.get_texts(key, texts),
            row: None,
            part: None,
        }],
        merge: None,
    };
    (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response()
}

/// The answer to a refusal shown beside a field, some with a message that quotes what was
/// typed or stored; the others say it in the log's words.
fn refused_beside_field(state: &AppState, refusal: &CatalogRefusal) -> Response {
    match refusal {
        CatalogRefusal::SearchTermIsAName { term, name } => field_message(
            state,
            "search-terms",
            "edit-error-search-term-name",
            &[("term", term), ("name", name)],
        ),
        CatalogRefusal::NotAnIdentifier(value) => field_message(
            state,
            "identifiers",
            "edit-error-identifier",
            &[("value", value)],
        ),
        CatalogRefusal::PlaceAlreadyStated(place) => field_message(
            state,
            "link",
            "link-error-place-stated",
            &[("place", place)],
        ),
        _ => match field_refusal(refusal) {
            Some((field, message_key)) => invalid(state, &[FieldError { field, message_key }]),
            None => (StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()).into_response(),
        },
    }
}

/// The field a refusal belongs to and its message, for the refusals shown beside a field
/// of the form or the dialog.
pub(crate) const fn field_refusal(
    refusal: &CatalogRefusal,
) -> Option<(&'static str, &'static str)> {
    Some(match refusal {
        CatalogRefusal::SubdivisionsChanged(_) => ("heading", "edit-error-subdivisions"),
        CatalogRefusal::NotAWordOfTheTitle(_) => ("title-order", "edit-error-title-order"),
        CatalogRefusal::ItemAlreadyThere(_) => ("to", "move-already-there"),
        CatalogRefusal::InstanceAlreadyThere(_) => ("to", "move-instance-already-there"),
        CatalogRefusal::WorkAlreadyThere => ("to", "work-move-already-there"),
        CatalogRefusal::HubStillNamed(_) => ("emptied", "work-move-hub-named"),
        CatalogRefusal::OfPartner => ("to", "move-of-partner"),
        CatalogRefusal::WorkStillRelated(_) => ("emptied", "move-work-related"),
        CatalogRefusal::NotLinked(_) => ("works", "unlink-error-not-linked"),
        CatalogRefusal::NothingToUnlink => ("works", "unlink-error-nothing"),
        CatalogRefusal::SameName(_) => ("heading", "in-work-error-same"),
        CatalogRefusal::SeveralNamed(_) => ("heading", "in-work-error-several"),
        CatalogRefusal::HeadingsNotInCatalog(_) => ("heading", "assistant-edit-new-heading"),
        CatalogRefusal::AlreadyLinked(_) => ("link", "link-error-already-linked"),
        CatalogRefusal::MergeIntoItself => ("para", "merge-error-itself"),
        CatalogRefusal::MergeKindDiffers => ("para", "merge-error-kind"),
        CatalogRefusal::MergeBothHaveRecords => ("para", "merge-error-records"),
        _ => return None,
    })
}

/// Instance identifier checks for the form and the staff selection.
pub(crate) fn identifier_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/lote/identificadores/proposta",
            post(crate::batch::identifiers::proposal).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/equipe/acervo/lote/identificadores",
            post(crate::batch::identifiers::review).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/equipe/acervo/isbn", get(check_isbn_field))
        .route(
            "/equipe/acervo/issn",
            post(check_issn_field).layer(DefaultBodyLimit::max(
                elzevir_app::editing::ISSN_REVIEW_LIMIT,
            )),
        )
}

/// What the ISBN field shows when the cataloguer leaves it: the value it holds, and a
/// note or a refusal, already in the screen's language.
#[derive(Serialize, Default)]
struct IsbnAnswer {
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// The stored Instance with this ISBN, for a new Instance (record-creation.md, item 35).
    #[serde(skip_serializing_if = "Option::is_none")]
    existing: Option<StoredIsbn>,
}

/// The stored Instance an ISBN already names.
#[derive(Serialize)]
struct StoredIsbn {
    /// "Already in the catalog:", in the screen's language.
    label: String,
    title: String,
    /// The listing page of its family.
    page: String,
    /// "Open", in the screen's language.
    open: String,
}

/// The query of the ISBN check.
#[derive(Deserialize)]
struct IsbnParams {
    #[serde(default)]
    q: String,
    /// Present for a new Instance, which also asks for a stored one (item 35).
    #[serde(default)]
    nova: Option<String>,
}

/// `GET /equipe/acervo/isbn?q=` (docs/specs/catalog/editing.md, item 38): the check the
/// field runs when the cataloguer leaves it, by the rule of the edit command.
async fn check_isbn_field(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<IsbnParams>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let t = &state.inner.i18n;
    let mut answer = match check_isbn(&params.q) {
        IsbnCheck::Empty => IsbnAnswer::default(),
        IsbnCheck::Invalid => IsbnAnswer {
            error: Some(review_isbn(&params.q).map_or_else(
                || t.get("edit-error-isbn"),
                |review| {
                    t.get_texts(
                        "edit-isbn-review",
                        &[
                            ("entered", &review.entered),
                            ("expected", &review.expected.to_string()),
                            ("candidate", &review.candidate),
                        ],
                    )
                },
            )),
            ..IsbnAnswer::default()
        },
        IsbnCheck::Valid {
            isbn13,
            typed_isbn10,
            isbn10,
        } => IsbnAnswer {
            note: match (typed_isbn10, isbn10) {
                (Some(typed), _) => Some(t.get_with("edit-isbn-converted", "isbn10", &typed)),
                (None, Some(ten)) => Some(t.get_with("edit-isbn-ten", "isbn10", &ten)),
                (None, None) => None,
            },
            value: Some(isbn13),
            error: None,
            existing: None,
        },
    };
    if params.nova.is_some()
        && let Some(isbn) = answer.value.clone()
        && let Some((title, page)) = crate::duplicates::stored_isbn(&state, &isbn).await
    {
        answer.existing = Some(StoredIsbn {
            label: t.get("isbn-existing"),
            title,
            page,
            open: t.get("duplicates-open"),
        });
    }
    Json(answer).into_response()
}

/// Review one serial identifier without loading or modifying an Instance.
async fn check_issn_field(
    State(state): State<AppState>,
    headers: HeaderMap,
    typed: String,
) -> Result<impl IntoResponse, StatusCode> {
    use elzevir_app::editing::{IssnReview, review_issn};
    use serde_json::json;

    authorize(&state, &headers)?;
    let t = &state.inner.i18n;
    let answer = match review_issn(&typed) {
        IssnReview::Clear => json!({}),
        IssnReview::Placeholder => json!({"note": t.get("edit-issn-placeholder")}),
        IssnReview::Invalid => json!({"error": t.get("edit-error-issn")}),
        IssnReview::Mismatch {
            entered,
            expected,
            candidate,
        } => json!({
            "error": t.get_texts("edit-issn-review", &[
                ("entered", &entered),
                ("expected", &expected.to_string()),
                ("candidate", &candidate),
            ])
        }),
    };
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        Json(answer),
    ))
}
