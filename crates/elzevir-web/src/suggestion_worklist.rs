// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff worklist of purchase suggestions: tabs by status, filters, and the changes
//! of selected rows (docs/specs/acquisitions/suggestions.md, items 15 to 17, 19 and 20).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::material::ContentKind;
use elzevir_app::purchase_suggestions::{
    PurchaseSuggestions, ReasonList, SuggestionId, SuggestionRefusal,
};
use elzevir_app::staff::StaffId;
use elzevir_app::suggestion_record::ManagerChoice;
use elzevir_app::suggestion_worklist::{
    StaffChange, SuggestionBatch, Worklist, WorklistQuery, WorklistRow,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_web_templates::{
    I18n, Notice, StaffSuggestions, SuggestionChoice, WorklistLine, WorklistReader, WorklistTab,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::icons::content_badge;
use crate::opac_suggestions::refusal_text;
use crate::patrons::{full_name, shown};
use crate::purchase_suggestions::open;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The worklist's address.
const WORKLIST: &str = "/equipe/aquisicao/sugestoes";

/// The filters of the worklist, as its address carries them (item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Filters {
    status: SuggestionStatus,
    branch: Option<BranchId>,
    archived: bool,
}

impl Filters {
    /// The filters a query string or a posted form names; unknown values fall back to
    /// the pending tab, every branch and no archived rows.
    fn read(status: Option<&str>, branch: Option<&str>, archived: Option<&str>) -> Self {
        Self {
            status: status
                .and_then(SuggestionStatus::from_name)
                .unwrap_or(SuggestionStatus::Pending),
            branch: branch
                .and_then(|branch| branch.trim().parse().ok())
                .map(BranchId),
            archived: archived == Some("1"),
        }
    }

    /// The worklist's address with these filters, on the tab `status`.
    fn url(self, status: SuggestionStatus, notice: Option<&str>) -> String {
        let mut pairs = vec![format!("estado={}", status.as_str())];
        if let Some(branch) = self.branch {
            pairs.push(format!("biblioteca={}", branch.0));
        }
        if self.archived {
            pairs.push("arquivadas=1".to_owned());
        }
        if let Some(notice) = notice {
            pairs.push(format!("aviso={notice}"));
        }
        format!("{WORKLIST}?{}", pairs.join("&"))
    }

    const fn query(self) -> WorklistQuery {
        WorklistQuery {
            status: self.status,
            branch: self.branch,
            archived: self.archived,
        }
    }
}

/// Query string of the worklist.
#[derive(Deserialize)]
pub(crate) struct WorklistParams {
    estado: Option<String>,
    biblioteca: Option<String>,
    arquivadas: Option<String>,
    aviso: Option<String>,
}

/// The notice a redirect after a change names.
fn notice_of(t: &I18n, name: Option<&str>) -> Option<Notice> {
    let key = match name? {
        "salva" => "staff-suggestion-saved",
        "estado" => "worklist-saved-status",
        "arquivadas" => "worklist-saved-archive",
        "desarquivadas" => "worklist-saved-unarchive",
        "apagadas" => "worklist-saved-delete",
        "responsavel" => "worklist-saved-manager",
        _ => return None,
    };
    Some(ok(t.get(key)))
}

/// A status as the worklist names it.
fn status_label(t: &I18n, status: SuggestionStatus) -> String {
    t.get(&format!("worklist-status-{}", status.as_str()))
}

/// One row as the page shows it.
fn line(t: &I18n, row: WorklistRow) -> WorklistLine {
    WorklistLine {
        id: row.id.0,
        title: row.title,
        author: row.author,
        isbn: row.isbn,
        format: row
            .format
            .as_deref()
            .and_then(ContentKind::from_name)
            .map(|kind| {
                let badge = content_badge(kind);
                (badge.icon, t.get(badge.label_key))
            }),
        reader: row.patron.map(|patron| WorklistReader {
            name: full_name(&patron.surname, patron.first_name.as_deref()),
            card: patron.card,
            url: format!("/equipe/leitores/{}", patron.id.0),
        }),
        branch: row.branch,
        suggested_on: shown(t, row.suggested_on),
        manager: row.manager,
        reason: row.staff_reason,
        archived: row.archived,
    }
}

/// What the page reads besides the rows: the branches, the staff reasons and the
/// managers.
struct Choices {
    branches: Vec<(BranchId, String)>,
    reasons: Vec<String>,
    managers: Vec<ManagerChoice>,
}

/// Reads the worklist, the branches and the staff reasons.
async fn read(
    state: &AppState,
    port: Arc<dyn PurchaseSuggestions>,
    filters: Filters,
) -> Option<(Worklist, Choices)> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let worklist = port.worklist(filters.query()).ok()?;
        let reasons = port.reasons().ok()?;
        let codes = catalog.codes().ok()?;
        let choices = Choices {
            branches: codes
                .branches
                .into_iter()
                .map(|branch| (branch.id, branch.name))
                .collect(),
            reasons: reasons
                .into_iter()
                .filter(|reason| reason.list == ReasonList::Staff)
                .map(|reason| reason.name)
                .collect(),
            managers: port.managers().ok()?,
        };
        Some((worklist, choices))
    });
    read.await.ok().flatten()
}

/// The page for `filters`, with `notice` above the rows.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: Arc<dyn PurchaseSuggestions>,
    filters: Filters,
    notice: Option<Notice>,
) -> Response {
    let Some((worklist, choices)) = read(state, port, filters).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let tabs = worklist
        .counts
        .iter()
        .map(|&(status, count)| WorklistTab {
            label: status_label(t, status),
            count,
            url: filters.url(status, None),
            current: status == filters.status,
        })
        .collect();
    let refusal = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&StaffSuggestions {
        t,
        csrf: &session.csrf,
        notice,
        tabs,
        status: filters.status.as_str(),
        branches: choices
            .branches
            .into_iter()
            .map(|(id, name)| SuggestionChoice {
                value: id.0.to_string(),
                label: name,
                icon: None,
                selected: filters.branch == Some(id),
            })
            .collect(),
        archived: filters.archived,
        rows: worklist.rows.into_iter().map(|row| line(t, row)).collect(),
        statuses: SuggestionStatus::ALL
            .into_iter()
            .filter(|status| status.set_by_staff())
            .map(|status| SuggestionChoice {
                value: status.as_str().to_owned(),
                label: t.get(&format!("worklist-set-{}", status.as_str())),
                icon: None,
                selected: false,
            })
            .collect(),
        reasons: choices.reasons,
        managers: manager_choices(&choices.managers, None),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The managers as a select offers them, `chosen` selected (item 19).
pub(crate) fn manager_choices(
    managers: &[ManagerChoice],
    chosen: Option<StaffId>,
) -> Vec<SuggestionChoice> {
    managers
        .iter()
        .map(|manager| SuggestionChoice {
            value: manager.id.0.to_string(),
            label: manager.login.clone(),
            icon: None,
            selected: chosen == Some(manager.id),
        })
        .collect()
}

/// A manager as a form posts it: empty for none, `Err` when not a number.
pub(crate) fn posted_manager(text: &str) -> Result<Option<StaffId>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(|id| Some(StaffId(id))).map_err(|_| ())
}

/// `GET /equipe/aquisicao/sugestoes` (items 15 and 16).
pub(crate) async fn worklist(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<WorklistParams>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let filters = Filters::read(
        params.estado.as_deref(),
        params.biblioteca.as_deref(),
        params.arquivadas.as_deref(),
    );
    let notice = notice_of(&state.inner.i18n, params.aviso.as_deref());
    page(&state, &session, port, filters, notice).await
}

/// The posted worklist form, read from its pairs since `id` repeats.
#[derive(Default)]
struct Posted {
    csrf: String,
    ids: Vec<SuggestionId>,
    unreadable_id: bool,
    action: String,
    status: String,
    reason: String,
    typed_reason: String,
    note: String,
    manager: String,
    filters: Filters,
}

impl Default for Filters {
    fn default() -> Self {
        Self::read(None, None, None)
    }
}

impl Posted {
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut posted = Self::default();
        let (mut tab, mut branch, mut archived) = (None, None, None);
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "id" => match value.trim().parse() {
                    Ok(id) => posted.ids.push(SuggestionId(id)),
                    Err(_) => posted.unreadable_id = true,
                },
                "acao" => posted.action = value,
                "novo_estado" => posted.status = value,
                "motivo" => posted.reason = value,
                "outro_motivo" => posted.typed_reason = value,
                "nota" => posted.note = value,
                "responsavel" => posted.manager = value,
                "estado" => tab = Some(value),
                "biblioteca" => branch = Some(value),
                "arquivadas" => archived = Some(value),
                // Other fields belong to no page of ours; ignoring them is harmless.
                _ => {}
            }
        }
        posted.filters = Filters::read(tab.as_deref(), branch.as_deref(), archived.as_deref());
        posted
    }

    /// The change the pressed button asks for and the notice it ends with; `None` for a
    /// form no page sends.
    fn change(&self) -> Option<(StaffChange, &'static str)> {
        let given = |text: &str| (!text.trim().is_empty()).then(|| text.to_owned());
        Some(match self.action.as_str() {
            "estado" => {
                let reason = match self.reason.as_str() {
                    "outro" => given(&self.typed_reason),
                    other => given(other),
                };
                let change = StaffChange::Status {
                    status: SuggestionStatus::from_name(&self.status)?,
                    reason,
                    note: given(&self.note),
                };
                (change, "estado")
            }
            "arquivar" => (StaffChange::Archive(true), "arquivadas"),
            "desarquivar" => (StaffChange::Archive(false), "desarquivadas"),
            "apagar" => (StaffChange::Delete, "apagadas"),
            "responsavel" => (
                StaffChange::Manager(posted_manager(&self.manager).ok()?),
                "responsavel",
            ),
            _ => return None,
        })
    }
}

/// `POST /equipe/aquisicao/sugestoes` (items 17, 19 and 20).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = Posted::read(pairs);
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some((change, done)) = posted.change() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if posted.unreadable_id {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let filters = posted.filters;
    let t = &state.inner.i18n;
    let batch = match SuggestionBatch::checked(posted.ids, change, crate::circulation::now(&state))
    {
        Ok(batch) => batch,
        Err(refusal) => return refused_page(&state, &session, port, filters, refusal).await,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&port);
    match tokio::task::spawn_blocking(move || writer.change_many(actor, batch)).await {
        Ok(Ok(Ok(_))) => Redirect::to(&filters.url(filters.status, Some(done))).into_response(),
        Ok(Ok(Err(refusal))) => {
            let notice = Some(refused(refusal_text(t, refusal)));
            page(&state, &session, port, filters, notice).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The page again with the refusal above the rows.
async fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    port: Arc<dyn PurchaseSuggestions>,
    filters: Filters,
    refusal: SuggestionRefusal,
) -> Response {
    let notice = Some(refused(refusal_text(&state.inner.i18n, refusal)));
    page(state, session, port, filters, notice).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
        values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_filters_fall_back_and_keep_themselves_in_the_address() {
        let filters = Filters::read(Some("nope"), Some("x"), None);
        assert_eq!(filters, Filters::default());
        let filters = Filters::read(Some("accepted"), Some("3"), Some("1"));
        assert_eq!(
            filters.url(SuggestionStatus::Rejected, Some("estado")),
            "/equipe/aquisicao/sugestoes?estado=rejected&biblioteca=3&arquivadas=1&aviso=estado"
        );
    }

    #[test]
    fn the_other_reason_is_the_typed_one() {
        let posted = Posted::read(pairs(&[
            ("id", "2"),
            ("id", "5"),
            ("acao", "estado"),
            ("novo_estado", "rejected"),
            ("motivo", "outro"),
            ("outro_motivo", "  Fora do acervo "),
            ("nota", ""),
        ]));
        assert_eq!(posted.ids, vec![SuggestionId(2), SuggestionId(5)]);
        let Some((
            StaffChange::Status {
                status,
                reason,
                note,
            },
            "estado",
        )) = posted.change()
        else {
            panic!("a status change");
        };
        assert_eq!(status, SuggestionStatus::Rejected);
        assert_eq!(reason.as_deref(), Some("  Fora do acervo "));
        assert_eq!(note, None);
        let posted = Posted::read(pairs(&[("acao", "estado"), ("novo_estado", "lost")]));
        assert_eq!(posted.change(), None);
    }
}
