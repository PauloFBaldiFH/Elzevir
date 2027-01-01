// SPDX-License-Identifier: GPL-3.0-or-later
//! Creating a family or an Instance from the staff screen (docs/specs/catalog/record-creation.md,
//! items 5 to 12). The screen sends the same changes as an edit; the app turns them into
//! a new record and the writer stores it.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{InstanceChange, NewInstance, NewInstanceOfWork, NewRecord, WorkChange};
use elzevir_app::creating::{new_instance, new_part, new_record};
use elzevir_app::drafts::approved;
use elzevir_app::editing::{Edit, FieldError};
use elzevir_app::form_demands::Left;
use elzevir_app::host_editing::NewPart;
use elzevir_app::statement_rows::RowRefused;
use elzevir_domain::catalog::WorkId;
use elzevir_domain::form_template::RecordKinds;
use elzevir_domain::statement::EntityKind;
use serde::Deserialize;

use crate::AppState;
use crate::duplicates::Created;
use crate::editing::{FormChange, apply, authorize, instance_changes, invalid, work_changes};
use crate::form_templates::demands::{refused_new, refused_new_instance};

/// The blocks of a new family.
pub(crate) const BOTH: [EntityKind; 2] = [EntityKind::Work, EntityKind::Instance];

/// A new family as the screen sends it.
#[derive(Deserialize)]
pub(crate) struct NewFamilyBody {
    #[serde(default)]
    work: Vec<FormChange<WorkChange>>,
    #[serde(default)]
    instance: Vec<FormChange<InstanceChange>>,
    /// The key of the approved draft the family came from
    /// (docs/specs/catalog/capture-station.md, items 9 and 13).
    #[serde(default)]
    draft: Option<String>,
    /// "Create anyway": the possible duplicates were seen (item 33).
    #[serde(default)]
    confirmed: bool,
    /// The choice of its form, by which its record template is known
    /// (docs/specs/catalog/record-templates.md, item 8a).
    #[serde(default)]
    template: Option<String>,
}

/// A new Instance as the screen sends it.
#[derive(Deserialize)]
pub(crate) struct NewInstanceBody {
    changes: Vec<FormChange<InstanceChange>>,
    /// The key of the draft the Instance comes from (docs/specs/catalog/copy-cataloging.md,
    /// item 27b).
    #[serde(default)]
    draft: Option<String>,
    /// "Create anyway": the possible duplicates were seen (item 33).
    #[serde(default)]
    confirmed: bool,
    /// The choice of its form, by which its record template is known
    /// (docs/specs/catalog/record-templates.md, item 8a).
    #[serde(default)]
    template: Option<String>,
}

/// `POST /equipe/acervo/nova` (item 5).
pub(crate) async fn create_family(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<NewFamilyBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let NewFamilyBody {
        work,
        instance,
        draft,
        confirmed,
        template,
    } = body;
    let (work, instance) = match (work_changes(work), instance_changes(instance)) {
        (Ok(work), Ok(instance)) => (work, instance),
        (work, instance) => {
            let errors: Vec<_> = work
                .err()
                .into_iter()
                .chain(instance.err())
                .flatten()
                .collect();
            return invalid(&state, &errors);
        }
    };
    // A family with hosts is a new part (docs/specs/catalog/parts-and-host.md, item 23).
    let part = match new_part(work, instance) {
        Ok(part) => part,
        Err(errors) => return invalid(&state, &errors),
    };
    let (mut record, hosts) = (part.record, part.hosts);
    let kinds = RecordKinds::of(&record.work_description, &record.instance.description);
    let left = Left {
        record: &record,
        host: !hosts.is_empty(),
    };
    if let Some(refused) =
        refused_new(&state, template, &kinds, &BOTH, left, draft.as_deref()).await
    {
        return refused;
    }
    if let Some(key) = draft {
        record.source = match from_draft(&state, &key, &mut record.instance) {
            Ok(source) => source,
            Err(refused) => return *refused,
        };
    }
    if !confirmed
        && let Some(duplicates) =
            crate::duplicates::refused(&state, Created::Family(Box::new(record.clone()))).await
    {
        return duplicates;
    }
    let edit = if hosts.is_empty() {
        Edit::NewRecord(Box::new(record))
    } else {
        Edit::NewPart(Box::new(NewPart { record, hosts }))
    };
    apply(&state, &session, edit).await
}

/// A new Work with no Instance as the screen sends it.
#[derive(Deserialize)]
pub(crate) struct NewWorkAlone {
    changes: Vec<FormChange<WorkChange>>,
    /// The key of the draft the Work comes from.
    #[serde(default)]
    draft: Option<String>,
    /// "Create anyway": the possible duplicates were seen.
    #[serde(default)]
    confirmed: bool,
    /// The choice of its form, by which its record template is known
    /// (docs/specs/catalog/record-templates.md, item 8a).
    #[serde(default)]
    template: Option<String>,
}

/// `POST /equipe/acervo/obras` (docs/specs/catalog/copy-cataloging.md, item 27e).
pub(crate) async fn create_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<NewWorkAlone>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let made = work_changes(body.changes).and_then(|work| {
        new_record(work, Vec::new())
            .map_err(|errors| errors.into_iter().map(RowRefused::from).collect())
    });
    let mut record = match made {
        Ok(record) => record,
        Err(errors) => return invalid(&state, &errors),
    };
    let kinds = RecordKinds::of(&record.work_description, &record.instance.description);
    let (parts, left) = ([EntityKind::Work], Left::stored(&record));
    let draft = body.draft.as_deref();
    if let Some(refused) = refused_new(&state, body.template, &kinds, &parts, left, draft).await {
        return refused;
    }
    if !body.confirmed
        && let Some(duplicates) =
            crate::duplicates::refused(&state, Created::Work(Box::new(record.clone()))).await
    {
        return duplicates;
    }
    if let Some(key) = &body.draft {
        record.source = match from_draft(&state, key, &mut record.instance) {
            Ok(source) => source,
            Err(refused) => return *refused,
        };
    }
    apply(&state, &session, Edit::NewWork(Box::new(record))).await
}

/// Gives `instance` the origin of the draft kept under `key`, and the source record: as it
/// was received, never as the browser sent it (item 14 of capture-station.md).
pub(crate) fn from_draft(
    state: &AppState,
    key: &str,
    instance: &mut NewInstance,
) -> Result<Option<Vec<u8>>, Box<Response>> {
    let draft = state.drafts.as_ref().and_then(|drafts| drafts.kept(key));
    let Some(found) = draft.and_then(|draft| approved(&draft).ok()) else {
        let expired = FieldError {
            field: "draft",
            message_key: "draft-expired",
        };
        return Err(Box::new(invalid(state, &[expired])));
    };
    instance.origin = found.instance.origin;
    instance.original = found.instance.original;
    Ok(found.source)
}

/// `POST /equipe/acervo/obra/{id}/instancias` (item 6).
pub(crate) async fn create_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<NewInstanceBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let changes = match instance_changes(body.changes) {
        Ok(changes) => changes,
        Err(errors) => return invalid(&state, &errors),
    };
    let host = changes
        .iter()
        .any(|change| matches!(change, InstanceChange::Hosts(rows) if !rows.is_empty()));
    match new_instance(changes) {
        Ok(mut instance) => {
            let record = NewRecord {
                instance: instance.clone(),
                ..crate::new_record::blank()
            };
            let left = Left {
                record: &record,
                host,
            };
            let refused = refused_new_instance(
                &state,
                body.template,
                WorkId(id),
                left,
                body.draft.as_deref(),
            );
            if let Some(refused) = refused.await {
                return refused;
            }
            let source = match &body.draft {
                Some(key) => match from_draft(&state, key, &mut instance) {
                    Ok(source) => source,
                    Err(refused) => return *refused,
                },
                None => None,
            };
            if !body.confirmed
                && let Some(duplicates) = crate::duplicates::refused(
                    &state,
                    Created::Instance(Box::new(instance.clone())),
                )
                .await
            {
                return duplicates;
            }
            let new = NewInstanceOfWork {
                work: WorkId(id),
                instance,
                source,
            };
            apply(&state, &session, Edit::NewInstance(Box::new(new))).await
        }
        Err(errors) => invalid(&state, &errors),
    }
}
