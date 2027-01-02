// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of the focused Work or Instance (docs/specs/catalog/history.md): who
//! changed what and when, read from the `audit_log`, for cataloguers only.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::history::{
    Change, HISTORY_LIMIT, HistoryEntry, ImportOrigin, ORIGIN_LIMIT, Part, entry,
};
use elzevir_app::spine_labels::LabelNews;
use elzevir_app::staff::Permission;
use elzevir_app::undo::Saved;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    FormSection, History, HistoryLine, I18n, ImportOriginPanel, OriginLine,
};

use crate::form_sections::work_sections;
use crate::new_record::blank;
use crate::patrons::logged_text;
use crate::staff::current_session;
use crate::{AppState, render};

/// `GET /equipe/acervo/obra/{id}/historico`.
pub(crate) async fn work_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    history(&state, &headers, EntityKind::Work, id).await
}

/// `GET /equipe/acervo/instancia/{id}/historico`.
pub(crate) async fn instance_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    history(&state, &headers, EntityKind::Instance, id).await
}

/// `GET /equipe/acervo/instancia/{id}/origem`: the source rows an import kept for the
/// Instance, with their preserved cells (import-recipe.md, Keeping preserved cells and
/// lineage, point 7). Cataloguers only, like the history beside it.
pub(crate) async fn instance_origin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let port = Arc::clone(&state.inner.staff_ports.history);
    let read =
        tokio::task::spawn_blocking(move || port.import_origin(InstanceId(id), ORIGIN_LIMIT)).await;
    let Ok(Ok(rows)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let rows = rows.into_iter().map(|row| origin_line(t, row)).collect();
    let mut response = render(&ImportOriginPanel { t, rows });
    // Preserved cells may hold what a library chose to keep about the row; never cache it.
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

fn origin_line(t: &I18n, row: ImportOrigin) -> OriginLine {
    let pairs = |cells: Vec<[String; 2]>| {
        cells
            .into_iter()
            .map(|[header, value]| (header, value))
            .collect()
    };
    OriginLine {
        when: logged_text(t, &row.at),
        at: row.at,
        who: row.staff.unwrap_or_else(|| t.get("history-system")),
        origin: row.origin,
        identity: pairs(row.identity),
        preserved: pairs(row.preserved),
    }
}

async fn history(state: &AppState, headers: &HeaderMap, entity: EntityKind, id: i64) -> Response {
    let Some(session) = current_session(state, headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let port = Arc::clone(&state.inner.staff_ports.history);
    let subject = EntityRef { entity, id };
    let merges = session.identity.can(Permission::MergeRecords);
    let read = tokio::task::spawn_blocking(move || {
        let logged = port.history(subject, HISTORY_LIMIT)?;
        let mut undone = Vec::from_iter(crate::undoing::last_of(
            port.as_ref(),
            Saved::Block(subject),
        ));
        if merges {
            undone.extend(port.merges_of(subject)?);
        }
        Ok::<_, CatalogReadError>((logged, undone))
    })
    .await;
    let Ok(Ok((logged, undone))) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let blank = blank();
    let sections = match entity {
        EntityKind::Work => work_sections(t, &blank),
        _ => crate::host_field::edited_instance_sections(t, &blank),
    };
    let lines = logged
        .into_iter()
        .map(|logged| {
            let undo = undone
                .contains(&logged.seq)
                .then(|| crate::undoing::address(logged.seq));
            line(t, &sections, entry(logged), undo)
        })
        .collect();
    render(&History { t, lines })
}

fn line(
    t: &I18n,
    sections: &[FormSection],
    entry: HistoryEntry,
    undo: Option<String>,
) -> HistoryLine {
    let when = entry
        .at
        .as_deref()
        .map_or_else(|| t.get("history-unknown-time"), |at| logged_text(t, at));
    HistoryLine {
        at: entry.at.unwrap_or_default(),
        when,
        who: entry.actor.unwrap_or_else(|| t.get("history-system")),
        what: what(t, sections, &entry.change),
        undo,
    }
}

/// What a change was, in words.
pub(crate) fn what(t: &I18n, sections: &[FormSection], change: &Change) -> String {
    match change {
        Change::Created => t.get("history-created"),
        Change::Copied(source) => t.get_with("history-copied", "source", source),
        Change::Imported => t.get("history-imported"),
        Change::Edited(parts) if parts.is_empty() => t.get("history-edited-whole"),
        Change::Edited(parts) => {
            let labels: Vec<String> = parts.iter().map(|part| label(t, sections, part)).collect();
            t.get_with("history-edited", "parts", &labels.join(", "))
        }
        Change::Items(count) => t.get_numbers(
            "history-items",
            &[("count", u64::try_from(*count).unwrap_or(u64::MAX))],
        ),
        Change::BatchItems => t.get("history-batch-items"),
        Change::ListItems => t.get("history-list-items"),
        Change::TakenElsewhere {
            reason,
            first,
            last,
        } => t.get_texts(
            "history-taken",
            &[
                ("reason", reason),
                ("days", &crate::courses::days(t, *first, *last)),
            ],
        ),
        Change::TemporaryPlaceUntil(Some(last)) => t.get_with(
            "history-taken-until",
            "date",
            &crate::patrons::shown(t, *last),
        ),
        Change::TemporaryPlaceUntil(None) => t.get("history-taken-open"),
        Change::TemporaryPlaceEnded => t.get("history-taken-ended"),
        Change::BackInPlace => t.get("history-taken-back"),
        Change::ItemsDeleted(labels) => {
            t.get_with("history-items-deleted", "items", &labels.join(", "))
        }
        Change::ItemsPurged(labels) => {
            t.get_with("history-items-purged", "items", &labels.join(", "))
        }
        Change::BlockDeleted(block) => t.get_with(
            "history-block-deleted",
            "block",
            &crate::block_deletion::number_text(t, *block),
        ),
        Change::Restored => t.get("history-restored"),
        Change::ItemRestored => t.get("history-item-restored"),
        Change::DeletionRestored => t.get("history-deletion-restored"),
        Change::Undone => t.get("history-undone"),
        Change::Merged { absorbed, kept } => t.get_texts(
            "history-merged",
            &[
                (
                    "absorbed",
                    &crate::block_deletion::number_text(t, *absorbed),
                ),
                ("kept", &crate::block_deletion::number_text(t, *kept)),
            ],
        ),
        Change::MergeUndone => t.get("history-merge-undone"),
        Change::BatchUndone(batch) => {
            t.get_with("history-batch-undone", "batch", &batch.0.to_string())
        }
        Change::NumberKept(true) => t.get("history-number-kept"),
        Change::NumberKept(false) => t.get("history-number-not-kept"),
        Change::LabelTold(LabelNews::OnTheBook) => t.get("history-label-replaced"),
        Change::LabelTold(LabelNews::SetAside) => t.get("history-label-set-aside"),
        Change::LabelTold(LabelNews::Waits) => t.get("history-label-waits"),
        Change::ImportUndone(batch) => {
            t.get_with("history-import-undone", "batch", &batch.0.to_string())
        }
        Change::InBatch(batch) => t.get_with("history-in-batch", "batch", &batch.0.to_string()),
        Change::AuthorityMergeUndone => t.get("trail-catalog-undo-authority-merge"),
        Change::ToldApart => t.get("history-told-apart"),
        Change::ListedAgain => t.get("history-listed-again"),
        Change::ItemMoved => t.get("history-item-moved"),
        Change::InstanceMoved => t.get("history-instance-moved"),
        Change::WorkMoved => t.get("history-work-moved"),
        Change::CatalogingFinished => t.get("history-cataloging-finished"),
        Change::MistakeReported => t.get("history-mistake-reported"),
        Change::MistakeReportedByStaff => t.get("history-mistake-reported-by-staff"),
        Change::ReportSolved { solved: true } => t.get("history-report-solved"),
        Change::ReportSolved { solved: false } => t.get("history-report-reopened"),
        Change::CreatedFromPhotographs => t.get("history-created-from-photographs"),
        Change::CreatedAtDesk => t.get("history-created-at-desk"),
        Change::DeskRecordReviewed { shown: true } => t.get("history-desk-record-shown"),
        Change::DeskRecordReviewed { shown: false } => t.get("history-desk-record-kept"),
        Change::Other => t.get("history-other"),
    }
}

/// The label the form shows for `part`; its own name when the form has no such field.
fn label(t: &I18n, sections: &[FormSection], part: &Part) -> String {
    let fields = || sections.iter().flat_map(|section| &section.fields);
    let found = match part {
        Part::Field(change) => fields().find(|field| field.change == change),
        Part::Property(property) => fields().find(|field| field.property == property),
    };
    match (found, part) {
        (Some(field), _) => field.label(t),
        (None, Part::Field(name) | Part::Property(name)) => name.clone(),
    }
}
