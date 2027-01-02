// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last change of a block or of an authority's name (docs/specs/catalog/undo.md,
//! section 5): the offer that goes with the answer to a save, the page a History leads to,
//! and what came of it in words.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::header::ACCEPT;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::cords::Block;
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::history::HistoryReader;
use elzevir_app::record_bin::MissingPlace;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::undo::{KeptSave, Left, LeftWhy, Saved, UndoRefusal, UndoSave, Undone, saved_by};
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{I18n, UndoPage, UndonePage};
use serde::{Deserialize, Serialize};

use crate::bin_pages::{unfit_text, who};
use crate::block_deletion::number_text;
use crate::editing::CSRF_HEADER;
use crate::patrons::logged_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where a change is undone.
const PATH: &str = "/equipe/acervo/desfazer";

/// Tells the page where to undo what it has just saved (item 24).
const OFFER: HeaderName = HeaderName::from_static("x-elzevir-undo");

/// Most blocks, or reasons, one answer names; the rest are counted.
const NAMED: usize = 20;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/desfazer/{save}", get(confirm).post(undo))
        .route(
            "/equipe/acervo/desfazer/{save}/{removed}",
            get(crate::authority_unmerging::confirm).post(crate::authority_unmerging::undo),
        )
}

/// The page that undoes `save`.
pub(crate) fn address(save: i64) -> String {
    format!("{PATH}/{save}")
}

/// Applies `edit`, and says which save it made when it can be undone.
pub(crate) fn applied(
    editor: &dyn CatalogEditor,
    history: &dyn HistoryReader,
    actor: StaffId,
    edit: Edit,
) -> (Result<CatalogOutput, EditFailed>, Option<i64>) {
    let saved = saved_by(&edit);
    // Without the read there is only no offer: the save itself went through.
    let last = || history.last_save(&saved).ok().flatten();
    let before = last();
    let outcome = editor.apply(actor, edit);
    let made = outcome
        .is_ok()
        .then(last)
        .flatten()
        .filter(|save| Some(*save) != before);
    (outcome, made)
}

/// The answer to a save, with the offer to undo it.
pub(crate) fn offering(answer: Response, save: Option<i64>) -> Response {
    offering_at(answer, save.map(address))
}

/// The answer to a change, with where to undo it.
pub(crate) fn offering_at(mut answer: Response, address: Option<String>) -> Response {
    if let Some(address) = address
        && let Ok(value) = HeaderValue::from_str(&address)
    {
        answer.headers_mut().insert(OFFER, value);
    }
    answer
}

/// The save to offer to undo in the History of `saved`: the last one of it.
pub(crate) fn last_of(history: &dyn HistoryReader, saved: Saved) -> Option<i64> {
    // A History without its "Undo…" is still the History.
    history.last_save(&[saved]).ok().flatten()
}

pub(crate) fn admitted(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    Ok(session)
}

/// What undoing `found` asks for: whoever may do a thing may undo it.
const fn needed(found: &KeptSave) -> Permission {
    if found.merge.is_some() {
        Permission::MergeRecords
    } else {
        Permission::Cataloguing
    }
}

/// `GET /equipe/acervo/desfazer/{save}`: what would go back.
async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(save): Path<i64>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(answer) => return *answer,
    };
    let history = Arc::clone(&state.inner.staff_ports.history);
    let read = tokio::task::spawn_blocking(move || history.save(save)).await;
    let t = &state.inner.i18n;
    match read {
        Ok(Ok(Some(found))) if !session.identity.can(needed(&found)) => {
            crate::refusal::lacks(&[needed(&found)])
        }
        Ok(Ok(Some(found))) => render(&page(t, &session, &found)),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn page<'a>(t: &'a I18n, session: &'a ActiveSession, found: &KeptSave) -> UndoPage<'a> {
    let kept: Vec<String> = match &found.merge {
        Some(merge) => crate::record_unmerging::goes_back(t, merge),
        None => found
            .kept
            .iter()
            .take(NAMED)
            .map(|(saved, name)| named(t, *saved, Some(name)))
            .collect(),
    };
    UndoPage {
        t,
        hint: t.get(if found.merge.is_some() {
            "undo-merge-hint"
        } else {
            "undo-hint"
        }),
        csrf: &session.csrf,
        endpoint: address(found.save),
        about: about(t, found),
        more: more(t, found.kept.len()),
        kept,
    }
}

/// Who made the change, and when.
pub(crate) fn about(t: &I18n, entry: &KeptSave) -> String {
    t.get_texts(
        "undo-about",
        &[
            ("who", &who(t, entry.by.as_deref())),
            ("when", &when(t, entry)),
        ],
    )
}

fn when(t: &I18n, entry: &KeptSave) -> String {
    entry
        .at
        .as_deref()
        .map_or_else(|| t.get("history-unknown-time"), |at| logged_text(t, at))
}

fn more(t: &I18n, all: usize) -> Option<String> {
    let rest = all.checked_sub(NAMED).filter(|rest| *rest > 0)?;
    Some(t.get_numbers("undo-more", &[("count", count(rest))]))
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// "Instance 12 · Vilas", "Item FICT-1", or the heading of an authority.
fn named(t: &I18n, saved: Saved, name: Option<&String>) -> String {
    match (saved, name) {
        (
            Saved::Block(EntityRef {
                entity: EntityKind::Item,
                ..
            }),
            Some(code),
        ) => t.get_with("bin-item", "item", code),
        (Saved::Block(block), Some(title)) => format!("{} · {title}", number_text(t, block)),
        (Saved::Block(block), None) => number_text(t, block),
        (Saved::Authority(_), Some(heading)) => t.get_with("undo-heading", "heading", heading),
        (Saved::Authority(_), None) => t.get("undo-the-authority"),
    }
}

/// The form of the page.
#[derive(Deserialize)]
struct UndoForm {
    #[serde(default)]
    csrf: String,
}

/// What came of undoing a change, in words.
#[derive(Default, Serialize)]
pub(crate) struct Outcome {
    /// Whether something went back.
    pub(crate) done: bool,
    /// What did, or that nothing did.
    pub(crate) said: String,
    /// What stays as it is and what no longer fits.
    pub(crate) lines: Vec<String>,
    /// Where to undo the undoing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) redo: Option<String>,
    /// What went back, with the name each has now, for a page that stays open.
    pub(crate) shown: Vec<Shown>,
}

/// A block of the canvas and its name.
#[derive(Serialize)]
pub(crate) struct Shown {
    /// Such as `obra-12`.
    block: String,
    name: String,
}

fn canvas(saved: Saved) -> Block {
    match saved {
        Saved::Block(EntityRef { entity, id }) => match entity {
            EntityKind::Hub => Block::Hub(HubId(id)),
            EntityKind::Work => Block::Work(WorkId(id)),
            EntityKind::Instance => Block::Instance(InstanceId(id)),
            EntityKind::Item => Block::Item(ItemId(id)),
        },
        Saved::Authority(LinkedAuthority::Agent(agent)) => Block::Agent(agent),
        Saved::Authority(LinkedAuthority::Subject(subject)) => Block::Subject(subject),
    }
}

/// `POST /equipe/acervo/desfazer/{save}`: `catalog.undo_save`.
async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(save): Path<i64>,
    body: Bytes,
) -> Response {
    undoing(&state, &headers, &body, move |t, ports, session| {
        run(t, ports.editor, ports.history, session, save)
    })
    .await
}

/// What an undoing reads and writes with.
pub(crate) struct Ports<'a> {
    pub(crate) editor: &'a dyn CatalogEditor,
    pub(crate) history: &'a dyn HistoryReader,
}

/// Runs an undoing and answers it. The notice of the catalog asks for JSON and sends the
/// token in its header; the page sends a form.
pub(crate) async fn undoing<Run>(
    state: &AppState,
    headers: &HeaderMap,
    body: &Bytes,
    run: Run,
) -> Response
where
    Run: FnOnce(&I18n, Ports<'_>, &ActiveSession) -> Result<Outcome, StatusCode> + Send + 'static,
{
    let scripted = headers
        .get(ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("application/json"));
    let session = if scripted {
        let Some(session) = current_session(state, headers) else {
            return StatusCode::UNAUTHORIZED.into_response();
        };
        let token = headers
            .get(CSRF_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        if !tokens_match(&session.csrf, token) {
            return StatusCode::FORBIDDEN.into_response();
        }
        session
    } else {
        let session = match admitted(state, headers) {
            Ok(session) => session,
            Err(answer) => return *answer,
        };
        let sent = serde_urlencoded::from_bytes::<UndoForm>(body);
        if !sent.is_ok_and(|form| tokens_match(&session.csrf, &form.csrf)) {
            return StatusCode::FORBIDDEN.into_response();
        }
        session
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let history = Arc::clone(&state.inner.staff_ports.history);
    let words = state.clone();
    let ran = tokio::task::spawn_blocking(move || {
        let ports = Ports {
            editor: editor.as_ref(),
            history: history.as_ref(),
        };
        run(&words.inner.i18n, ports, &session)
    })
    .await;
    let outcome = match ran {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(status)) => return status.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let status = if outcome.done {
        StatusCode::OK
    } else {
        StatusCode::CONFLICT
    };
    if scripted {
        return (status, Json(outcome)).into_response();
    }
    let mut answer = render(&UndonePage {
        t: &state.inner.i18n,
        done: outcome.done,
        said: outcome.said,
        lines: outcome.lines,
        redo: outcome.redo,
    });
    *answer.status_mut() = status;
    answer
}

fn run(
    t: &I18n,
    editor: &dyn CatalogEditor,
    history: &dyn HistoryReader,
    session: &ActiveSession,
    save: i64,
) -> Result<Outcome, StatusCode> {
    let actor = session.identity.id;
    let unavailable = |_: CatalogReadError| StatusCode::SERVICE_UNAVAILABLE;
    let Some(found) = history.save(save).map_err(unavailable)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    if !session.identity.can(needed(&found)) {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(merge) = &found.merge {
        return crate::record_unmerging::undo(t, editor, actor, merge);
    }
    let words = Words {
        t,
        history,
        names: found
            .kept
            .into_iter()
            .filter_map(|(saved, name)| match saved {
                Saved::Block(block) => Some((block, name)),
                Saved::Authority(_) => None,
            })
            .collect(),
    };
    match editor.apply(actor, Edit::UndoSave(UndoSave { save })) {
        Ok(CatalogOutput::Undone(undone)) => Ok(words.undone(&undone)),
        Ok(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
        Err(EditFailed::Refused(CatalogRefusal::Undo(refusal))) => Ok(words.refused(refusal)),
        Err(EditFailed::Refused(_)) => Err(StatusCode::CONFLICT),
        Err(EditFailed::Busy | EditFailed::Unavailable(_)) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// What puts the outcome in words.
struct Words<'a> {
    t: &'a I18n,
    history: &'a dyn HistoryReader,
    /// The names of the blocks, as the save left them.
    names: HashMap<EntityRef, String>,
}

impl Words<'_> {
    fn undone(&self, undone: &Undone) -> Outcome {
        let t = self.t;
        let mut saved: Vec<Saved> = undone.blocks.iter().copied().map(Saved::Block).collect();
        saved.extend(undone.authority.map(Saved::Authority));
        let mut lines = self.left(&undone.left);
        if !undone.created.is_empty() {
            let created = count(undone.created.len());
            lines.push(t.get_numbers("undo-created", &[("count", created)]));
        }
        lines.extend(undone.unfit.iter().map(|unfit| unfit_text(t, unfit)));
        // Without the read there is only no offer to redo, and nothing to show again.
        let redo = self.history.last_save(&saved).ok().flatten();
        let made = redo.and_then(|save| self.history.save(save).ok().flatten());
        Outcome {
            done: true,
            said: match undone.authority {
                Some(_) => t.get("undo-done-heading"),
                None => t.get_numbers("undo-done", &[("count", count(undone.blocks.len()))]),
            },
            lines,
            redo: redo.map(address),
            shown: made.map_or_else(Vec::new, |made| {
                let shown = |(saved, name)| Shown {
                    block: canvas(saved).name(),
                    name,
                };
                made.kept.into_iter().map(shown).collect()
            }),
        }
    }

    fn refused(&self, refusal: UndoRefusal) -> Outcome {
        let t = self.t;
        let (said, lines) = match refusal {
            UndoRefusal::NothingKept(_) => ("undo-nothing", Vec::new()),
            UndoRefusal::AllLeft(left) => ("undo-refused", self.left(&left)),
            UndoRefusal::Authority { why, .. } => (
                "undo-refused",
                vec![self.why(&t.get("undo-the-authority"), &why)],
            ),
        };
        Outcome {
            done: false,
            said: t.get(said),
            lines,
            redo: None,
            shown: Vec::new(),
        }
    }

    fn left(&self, left: &[Left]) -> Vec<String> {
        let mut lines: Vec<String> = left
            .iter()
            .take(NAMED)
            .map(|left| {
                let name = self.names.get(&left.block);
                self.why(&named(self.t, Saved::Block(left.block), name), &left.why)
            })
            .collect();
        lines.extend(more(self.t, left.len()));
        lines
    }

    /// Why `block` stays as it is, and what to do about it.
    fn why(&self, block: &str, why: &LeftWhy) -> String {
        let t = self.t;
        match why {
            LeftWhy::Changed(by) => {
                // Without its entry, the change is told without who and when.
                match by.and_then(|seq| self.history.save(seq).ok().flatten()) {
                    Some(entry) => t.get_texts(
                        "undo-left-changed",
                        &[
                            ("block", block),
                            ("who", &who(t, entry.by.as_deref())),
                            ("when", &when(t, &entry)),
                        ],
                    ),
                    None => t.get_with("undo-left-changed-unknown", "block", block),
                }
            }
            LeftWhy::Gone => t.get_with("undo-left-gone", "block", block),
            LeftWhy::BarcodeTaken(barcode) => t.get_texts(
                "undo-left-barcode",
                &[("block", block), ("barcode", barcode)],
            ),
            LeftWhy::InCourse => t.get_with("undo-left-in-course", "block", block),
            LeftWhy::TakenSomewhere => t.get_with("undo-left-taken", "block", block),
            LeftWhy::PlaceMissing(missing) => {
                let (key, name) = match missing {
                    MissingPlace::Branch(name) => ("undo-left-branch", name),
                    MissingPlace::Policy(name) => ("undo-left-policy", name),
                    MissingPlace::Record(name) => ("undo-left-record", name),
                };
                t.get_texts(key, &[("block", block), ("name", name)])
            }
            LeftWhy::HeadingTaken { heading, other } => heading_taken(t, heading, *other),
        }
    }
}

/// Another authority has the heading that would go back.
pub(crate) fn heading_taken(t: &I18n, heading: &str, other: LinkedAuthority) -> String {
    t.get_with(
        match other {
            LinkedAuthority::Agent(_) => "undo-left-heading-agent",
            LinkedAuthority::Subject(_) => "undo-left-heading-subject",
        },
        "heading",
        heading,
    )
}
