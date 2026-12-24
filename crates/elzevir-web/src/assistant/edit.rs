// SPDX-License-Identifier: GPL-3.0-or-later
//! The proposals to edit a record (docs/specs/interface/assistant.md, sections 5.11, 5.12
//! and 7): their card, and the edit once the person confirmed it.

use std::sync::Arc;

use axum::http::StatusCode;
use elzevir_app::assistant::{EditField, EditShown, EditSide, Edited, Shown};
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::EditFailed;
use elzevir_domain::catalog::SubjectKind;
use elzevir_web_templates::{
    AssistantEditCard, AssistantEditRow, AssistantEdits, AssistantSubject, I18n, Notice,
};
use jiff::Zoned;
use tokio::task::spawn_blocking;

use super::answering::Asker;
use super::proposal::{Outcome, until};
use crate::catalog::StaffPorts;
use crate::editing::field_refusal;
use crate::record_form::subject_names;
use crate::{AppState, facets, undoing};

/// The edits a turn prepared, the last one of each thing it would change.
pub(super) fn prepared(shown: &[Shown]) -> Vec<EditShown> {
    let mut edits: Vec<EditShown> = Vec::new();
    for one in shown {
        if let Shown::Edit(edit) = one {
            edits.retain(|other| !edit.replaces(other));
            edits.push((**edit).clone());
        }
    }
    edits
}

/// What the edits of the assistant need of the catalog.
pub(super) fn side(ports: &StaffPorts) -> EditSide<'_> {
    EditSide {
        records: &*ports.records,
        suggestions: &*ports.suggestions,
        authorities: &*ports.authorities,
    }
}

/// The card as it was prepared at `made`.
pub(super) fn draw(t: &I18n, shown: &EditShown, made: &Zoned) -> AssistantEditCard {
    let edits = match &shown.edited {
        Edited::Fields(changes) => AssistantEdits::Fields(
            changes
                .iter()
                .map(|one| AssistantEditRow {
                    label: t.get(label(one.field)),
                    before: one.before.clone(),
                    after: one.after.clone(),
                })
                .collect(),
        ),
        Edited::Subjects { added, existing } => AssistantEdits::Subjects {
            added: added
                .iter()
                .map(|one| AssistantSubject {
                    heading: one.heading.clone(),
                    detail: subject_detail(t, one.kind, one.thesaurus.as_deref()),
                })
                .collect(),
            existing: existing.iter().map(|one| one.heading.clone()).collect(),
        },
    };
    AssistantEditCard {
        // The search by the record's own number, which opens its family in the catalog.
        href: format!("{}?q={}&in=record", facets::STAFF_LISTING, shown.instance.0),
        title: shown.title.clone(),
        edits,
        editions: shown.of_work().then_some(shown.editions),
        until: until(t, made),
    }
}

/// What a subject names, and the list it comes from.
pub(crate) fn subject_detail(t: &I18n, kind: SubjectKind, thesaurus: Option<&str>) -> String {
    let kind = subject_names(kind).map(|(_, key)| t.get(key));
    let parts: Vec<String> = kind
        .into_iter()
        .chain(thesaurus.map(str::to_owned))
        .collect();
    parts.join(" · ")
}

/// The name of a field, as in the form of the record.
const fn label(field: EditField) -> &'static str {
    match field {
        EditField::Title => "staff-fields-title",
        EditField::Edition => "staff-fields-edition",
        EditField::Place => "staff-fields-place",
        EditField::Publisher => "staff-fields-publisher",
        EditField::Date => "staff-fields-date",
        EditField::Extent => "staff-fields-extent",
        EditField::Series => "staff-fields-series",
        EditField::WorkTitle => "staff-fields-preferred-title",
        EditField::Summary => "staff-fields-summary",
        EditField::Audience => "staff-fields-audience",
        EditField::Classification => "staff-fields-classification",
    }
}

/// Edits the record as the card shows it, if it still is as it was, and says what came of
/// it. The command compares the version again.
pub(super) async fn carry_out(state: &AppState, asker: &Asker, shown: EditShown) -> Outcome {
    let (ports, actor) = (Arc::clone(&state.inner), asker.identity.id);
    let done = spawn_blocking(move || {
        let staff = &ports.staff_ports;
        let edit = shown.edit(&*ports.opac.catalog, &*staff.listing, side(staff));
        let Some(edit) = edit.map_err(|error| EditFailed::Unavailable(error.to_string()))? else {
            return Ok(None);
        };
        let (outcome, save) =
            undoing::applied(staff.editor.as_ref(), staff.history.as_ref(), actor, edit);
        outcome.map(|_| Some(save))
    })
    .await;
    let t = &state.inner.i18n;
    let none = |key| Outcome::refused(t, key);
    match done {
        Ok(Ok(Some(save))) => Outcome {
            notices: vec![Notice {
                refused: false,
                text: t.get("assistant-edit-saved"),
            }],
            undo: save.map(undoing::address),
        },
        Ok(Ok(None)) => none("assistant-edit-changed"),
        Ok(Err(error)) => none(failed_edit(&error).1),
        Err(_) => none("assistant-edit-unsure"),
    }
}

/// The status and the message of an edit that did not go in.
pub(crate) fn failed_edit(error: &EditFailed) -> (StatusCode, &'static str) {
    match error {
        EditFailed::Refused(
            CatalogRefusal::Stale { .. }
            | CatalogRefusal::UnknownWork(_)
            | CatalogRefusal::UnknownInstance(_),
        ) => (StatusCode::CONFLICT, "assistant-edit-changed"),
        EditFailed::Refused(refusal) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            field_refusal(refusal).map_or("assistant-edit-refused", |(_, key)| key),
        ),
        EditFailed::Busy => (StatusCode::SERVICE_UNAVAILABLE, "assistant-edit-busy"),
        EditFailed::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, "assistant-edit-unsure"),
    }
}
