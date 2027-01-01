// SPDX-License-Identifier: GPL-3.0-or-later
//! The check of what a record template requires, when a person creates or saves a record
//! (docs/specs/catalog/record-templates.md, items 8 to 9).

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{InstanceChange, WorkChange};
use elzevir_app::creating::{with_instance_changes, with_work_changes};
use elzevir_app::form_demands::{Left, emptied, missing_in_new};
use elzevir_app::form_templates::KeptTemplate;
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::form_template::{RecordKinds, TemplateField};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::FormField;

use super::lens::Lenses;
use super::starting::Blank;
use crate::AppState;
use crate::editing::{Demanded, invalid_demands};
use crate::new_record::read;

/// The refusal of a new record that lacks what its template requires; none when it may be
/// created. `template` is the choice of its form, and `parts` are the blocks it has.
pub(crate) async fn refused_new(
    state: &AppState,
    template: Option<String>,
    kinds: &RecordKinds,
    parts: &[EntityKind],
    left: Left<'_>,
) -> Option<Response> {
    let lenses = Lenses::load(state, None, template).await;
    let kept = lenses.in_force(kinds)?;
    let missing = parts
        .iter()
        .flat_map(|entity| missing_in_new(&kept.template, *entity, left));
    refusal(state, kept, missing.collect(), "form-demand-missing")
}

/// The same for a new Instance of the stored `work`.
pub(crate) async fn refused_new_instance(
    state: &AppState,
    template: Option<String>,
    work: WorkId,
    left: Left<'_>,
) -> Option<Response> {
    if Lenses::load(state, None, None).await.is_empty() {
        return None;
    }
    let described = Arc::clone(&state.inner.staff_ports.statements);
    let subject = EntityRef {
        entity: EntityKind::Work,
        id: work.0,
    };
    let read = tokio::task::spawn_blocking(move || described.description(subject)).await;
    let Ok(Ok(work)) = read else {
        return Some(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let kinds = RecordKinds::of(&work, &left.record.instance.description);
    refused_new(state, template, &kinds, &[EntityKind::Instance], left).await
}

/// The refusal of an edit of the Work of `instance` that empties what its template requires.
pub(crate) async fn refused_work(
    state: &AppState,
    work: WorkId,
    instance: InstanceId,
    changes: &[WorkChange],
) -> Option<Response> {
    let lenses = Lenses::load(state, Some(instance), None).await;
    if lenses.is_empty() {
        return None;
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let view = tokio::task::spawn_blocking(move || catalog.instance(instance)).await;
    match view {
        // The record went to another Work: the save itself says what is stale.
        Ok(Ok(view)) if view.as_ref().is_none_or(|view| view.work != work) => return None,
        Ok(Ok(_)) => {}
        _ => return Some(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
    let before = match read(state, instance).await {
        Ok(record) => record?,
        Err(response) => return Some(response),
    };
    let after = with_work_changes(before.clone(), changes.to_vec());
    let kinds = RecordKinds::of(&before.work_description, &before.instance.description);
    let kept = lenses.in_force(&kinds)?;
    let (before, after) = (Left::stored(&before), Left::stored(&after));
    let emptied = emptied(&kept.template, EntityKind::Work, before, after);
    refusal(state, kept, emptied, "form-demand-emptied")
}

/// The same for an edit of `instance`.
pub(crate) async fn refused_instance(
    state: &AppState,
    instance: InstanceId,
    changes: &[InstanceChange],
) -> Option<Response> {
    let lenses = Lenses::load(state, Some(instance), None).await;
    if lenses.is_empty() {
        return None;
    }
    let before = match read(state, instance).await {
        Ok(record) => record?,
        Err(response) => return Some(response),
    };
    let kinds = RecordKinds::of(&before.work_description, &before.instance.description);
    let kept = lenses.in_force(&kinds)?;
    let stored = Left::stored(&before);
    let mut hosts = changes.iter().rev().filter_map(|change| match change {
        InstanceChange::Hosts(rows) => Some(!rows.is_empty()),
        _ => None,
    });
    let host = hosts.next().unwrap_or(stored.host);
    let after = with_instance_changes(before.clone(), changes.to_vec());
    let left = Left {
        record: &after,
        host,
    };
    let emptied = emptied(&kept.template, EntityKind::Instance, stored, left);
    refusal(state, kept, emptied, "form-demand-emptied")
}

/// What is said of the fields `of` the template `kept`, each beside its own on the form.
fn refusal(
    state: &AppState,
    kept: &KeptTemplate,
    of: Vec<&TemplateField>,
    key: &'static str,
) -> Option<Response> {
    if of.is_empty() {
        return None;
    }
    let t = &state.inner.i18n;
    let blank = Blank::new(t);
    let said = |asked: &TemplateField, field: &FormField| {
        let name = asked.label.clone().unwrap_or_else(|| field.label(t));
        Demanded {
            field: field.error,
            part: asked.field.entity(),
            key,
            message: t.get_texts(key, &[("field", &name), ("template", &kept.template.name)]),
        }
    };
    let errors: Vec<_> = of
        .into_iter()
        .filter_map(|asked| Some(said(asked, blank.field(asked.field)?)))
        .collect();
    (!errors.is_empty()).then(|| invalid_demands(errors))
}
