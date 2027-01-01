// SPDX-License-Identifier: GPL-3.0-or-later
//! The check of what a record template requires, when a person creates or saves a record
//! (docs/specs/catalog/record-templates.md, items 8 to 9).

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogReadError, InstanceChange, PropertyStatements, WorkChange};
use elzevir_app::creating::{with_instance_changes, with_work_changes};
use elzevir_app::form_demands::{Left, emptied, missing_in_new};
use elzevir_app::form_items::CopyLeft;
use elzevir_app::form_sources::{Strayed, strayed};
use elzevir_app::form_templates::KeptTemplate;
use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
use elzevir_domain::form_template::{RecordKinds, TemplateField};
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::copies::Copies;
use super::lens::Lenses;
use super::starting::Blank;
use crate::AppState;
use crate::editing::{Demanded, invalid_demands};
use crate::new_record::{drafted, read};

/// The refusal of a new record that lacks what its template requires; none when it may be
/// created. `template` is the choice of its form, `parts` are the blocks it has, and `draft`
/// is the key of the draft it comes from, whose values are not refused (item 24).
pub(crate) async fn refused_new(
    state: &AppState,
    template: Option<String>,
    kinds: &RecordKinds,
    parts: &[EntityKind],
    left: Left<'_>,
    draft: Option<&str>,
) -> Option<Response> {
    let lenses = Lenses::load(state, None, template).await;
    let kept = lenses.in_force(kinds)?;
    // A draft that is gone is refused by the creation itself.
    let draft = draft.and_then(|key| drafted(state, key).ok());
    let before = draft.as_ref().map(|draft| Left::stored(&draft.start));
    let missing = parts
        .iter()
        .flat_map(|entity| missing_in_new(&kept.template, *entity, left));
    let strayed = parts
        .iter()
        .flat_map(|entity| strayed(&kept.template, *entity, lenses.lists(), before, left));
    let (missing, strayed) = (missing.collect(), strayed.collect());
    refusal(state, kept, missing, "form-demand-missing", strayed)
}

/// The same for a new Instance of the stored `work`.
pub(crate) async fn refused_new_instance(
    state: &AppState,
    template: Option<String>,
    work: WorkId,
    left: Left<'_>,
    draft: Option<&str>,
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
    refused_new(
        state,
        template,
        &kinds,
        &[EntityKind::Instance],
        left,
        draft,
    )
    .await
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
    let (template, entity) = (&kept.template, EntityKind::Work);
    let emptied = emptied(template, entity, before, after);
    let strayed = strayed(template, entity, lenses.lists(), Some(before), after);
    refusal(state, kept, emptied, "form-demand-emptied", strayed)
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
    let (template, entity) = (&kept.template, EntityKind::Instance);
    let emptied = emptied(template, entity, stored, left);
    let strayed = strayed(template, entity, lenses.lists(), Some(stored), left);
    refusal(state, kept, emptied, "form-demand-emptied", strayed)
}

/// The same for an edit of the statements of the copy `item`, in its own form (item 31).
pub(crate) async fn refused_item(
    state: &AppState,
    item: ItemId,
    changes: &[PropertyStatements],
) -> Option<Response> {
    let unavailable = || Some(StatusCode::SERVICE_UNAVAILABLE.into_response());
    let (asking, sent) = (state.clone(), changes.to_vec());
    let read = tokio::task::spawn_blocking(move || {
        let Some(copy) = Copies::of_item(&asking, item)? else {
            return Ok(None);
        };
        let ports = &asking.inner.staff_ports;
        let rows = ports.items.grid_items(copy.instance)?;
        let Some(row) = rows.into_iter().find(|row| row.id == item) else {
            return Ok(None);
        };
        let before = ports.statements.statements(EntityRef {
            entity: EntityKind::Item,
            id: item.0,
        })?;
        let mut after = before.clone();
        for change in sent {
            after.retain(|statement| statement.property != change.property);
            after.extend(change.statements);
        }
        Ok::<_, CatalogReadError>(Some((copy, row.fields, before, after)))
    });
    let (copy, fields, before, after) = match read.await {
        Ok(Ok(Some(read))) => read,
        // The save says that the copy is gone.
        Ok(Ok(None)) => return None,
        Ok(Err(_)) | Err(_) => return unavailable(),
    };
    let kept = copy.lenses.in_force(&copy.kinds)?;
    let left = |statements| CopyLeft {
        fields: &fields,
        statements,
    };
    let (before, after) = (left(before.as_slice()), left(after.as_slice()));
    let (template, entity) = (&kept.template, EntityKind::Item);
    let emptied = emptied(template, entity, before, after);
    let strayed = strayed(template, entity, copy.lenses.lists(), Some(before), after);
    refusal(state, kept, emptied, "form-demand-emptied", strayed)
}

/// What is said of the fields `empty` of the template `kept`, by the message `key`, and of
/// the `strayed` ones, each beside its own on the form.
fn refusal(
    state: &AppState,
    kept: &KeptTemplate,
    empty: Vec<&TemplateField>,
    key: &'static str,
    strayed: Vec<(&TemplateField, Strayed)>,
) -> Option<Response> {
    if empty.is_empty() && strayed.is_empty() {
        return None;
    }
    let t = &state.inner.i18n;
    let blank = Blank::new(t);
    let said = |asked: &TemplateField, key: &'static str, value: &str| {
        let field = blank.field(asked.field)?;
        let name = asked.label.clone().unwrap_or_else(|| field.label(t));
        let template = kept.template.name.as_str();
        Some(Demanded {
            field: field.error,
            part: asked.field.entity(),
            key,
            message: t.get_texts(
                key,
                &[("field", &name), ("template", template), ("value", value)],
            ),
        })
    };
    let strays = strayed.into_iter().map(|(asked, why)| match why {
        Strayed::NotListed(text) => said(asked, "form-source-not-listed", &text),
        Strayed::NotOfficial => said(asked, "form-source-not-official", ""),
        Strayed::WrongKind(heading) => said(asked, "form-source-wrong-kind", &heading),
        Strayed::Several => said(asked, "form-source-several", ""),
    });
    let empty = empty.into_iter().map(|asked| said(asked, key, ""));
    let errors: Vec<_> = empty.chain(strays).flatten().collect();
    (!errors.is_empty()).then(|| invalid_demands(errors))
}
