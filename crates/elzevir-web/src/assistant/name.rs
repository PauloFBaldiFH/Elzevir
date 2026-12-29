// SPDX-License-Identifier: GPL-3.0-or-later
//! The proposal to correct the name of an authority (docs/specs/interface/assistant.md,
//! sections 5.14 and 7): its card, and the correction once the person confirmed it.

use std::sync::Arc;

use elzevir_app::assistant::{NameShown, Named, Shown};
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::EditFailed;
use elzevir_web_templates::{AssistantNameCard, I18n, ImpactNote, Notice};
use jiff::Zoned;
use tokio::task::spawn_blocking;

use super::answering::Asker;
use super::proposal::{Outcome, until};
use crate::authority_impact::{catalog_of, note};
use crate::editing::field_refusal;
use crate::record_fields::{agent_key, subject_key};
use crate::{AppState, undoing};

/// The corrections a turn prepared, the last one of each authority.
pub(super) fn prepared(shown: &[Shown]) -> Vec<NameShown> {
    let mut names: Vec<NameShown> = Vec::new();
    for one in shown {
        if let Shown::Name(name) = one {
            names.retain(|other| other.authority != name.authority);
            names.push((**name).clone());
        }
    }
    names
}

/// The card as it was prepared at `made`.
pub(super) fn draw(t: &I18n, shown: &NameShown, made: &Zoned) -> AssistantNameCard {
    let kind = match shown.named {
        Named::Agent(kind) => agent_key(kind),
        Named::Subject(kind) => subject_key(kind),
    };
    let detail: Vec<String> = [t.get(kind)]
        .into_iter()
        .chain(shown.thesaurus.clone())
        .collect();
    AssistantNameCard {
        href: catalog_of(shown.authority, &shown.before),
        detail: detail.join(" · "),
        before: shown.before.clone(),
        after: shown.after.clone(),
        works: shown.impact.works,
        instances: shown.impact.instances,
        // Correcting the same name on the other side is asked for in the block, not here.
        impact: ImpactNote {
            same_name: None,
            ..note(t, shown.authority, &shown.before, &shown.impact)
        },
        until: until(t, made),
    }
}

/// Corrects the name as the card shows it, if it still is as it was, and says what came of
/// it. The command compares the version and the number of Works again.
pub(super) async fn carry_out(state: &AppState, asker: &Asker, shown: NameShown) -> Outcome {
    let (ports, actor) = (Arc::clone(&state.inner), asker.identity.id);
    let done = spawn_blocking(move || {
        let staff = &ports.staff_ports;
        let edit = shown.edit(&*staff.authorities);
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
                text: t.get("assistant-name-saved"),
            }],
            undo: save.map(undoing::address),
        },
        Ok(
            Ok(None)
            | Err(EditFailed::Refused(
                CatalogRefusal::Stale { .. }
                | CatalogRefusal::ReachChanged { .. }
                | CatalogRefusal::UnknownAgent(_)
                | CatalogRefusal::UnknownSubject(_),
            )),
        ) => none("assistant-name-changed"),
        Ok(Err(EditFailed::Refused(CatalogRefusal::AgentHeadingTaken { .. }))) => {
            none("edit-error-heading-taken")
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::SubjectHeadingTaken { .. }))) => {
            none("edit-error-subject-taken")
        }
        Ok(Err(EditFailed::Refused(refusal))) => {
            none(field_refusal(&refusal).map_or("assistant-name-refused", |(_, key)| key))
        }
        Ok(Err(EditFailed::Busy)) => none("assistant-edit-busy"),
        Ok(Err(EditFailed::Unavailable(_))) | Err(_) => none("assistant-name-unsure"),
    }
}
