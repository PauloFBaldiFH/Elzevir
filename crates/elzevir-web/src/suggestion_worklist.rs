// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff worklist of purchase suggestions: tabs by status, filters, and the changes
//! of selected rows, and the search box (docs/specs/acquisitions/suggestions.md, items 15
//! to 17, 19, 20 and 25).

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
use elzevir_app::suggestion_figures;
use elzevir_app::suggestion_record::ManagerChoice;
use elzevir_app::suggestion_worklist::{
    FundFilter, StaffChange, SuggestionBatch, Worklist, WorklistPatron, WorklistQuery, WorklistRow,
    WorklistSearch,
};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_web_templates::{
    FigureRows, I18n, Notice, StaffSuggestions, SuggestedBy, SuggestionChoice, WorklistLine,
    WorklistReader, WorklistTab,
};
use serde::Deserialize;

use crate::budgets::amount_text;
use crate::circulation::{ok, refused};
use crate::icons::content_badge;
use crate::opac_suggestions::refusal_text;
use crate::patron_sight::Elsewhere;
use crate::patrons::{full_name, sees_patrons, shown};
use crate::purchase_suggestions::open;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// The worklist's address.
const WORKLIST: &str = "/equipe/aquisicao/sugestoes";

/// The longest search the box takes, in characters; longer text is cut.
const MAX_SEARCH_CHARS: usize = 200;

/// The filters of the worklist, as its address carries them (items 16 and 25).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Filters {
    status: SuggestionStatus,
    branch: Option<BranchId>,
    archived: bool,
    /// The search box's text, trimmed; `None` when empty.
    search: Option<String>,
    /// The fund filter (budgets.md, item 21).
    fund: FundFilter,
}

/// The fund filter's value for suggestions without a fund; the others are a fund's id or
/// empty for every suggestion.
const WITHOUT_FUND: &str = "nenhum";

impl Filters {
    /// The filters a query string or a posted form names; unknown values fall back to
    /// the pending tab, every branch and no archived rows.
    fn read(status: Option<&str>, branch: Option<&str>, archived: Option<&str>) -> Self {
        Self {
            search: None,
            fund: FundFilter::Any,
            status: status
                .and_then(SuggestionStatus::from_name)
                .unwrap_or(SuggestionStatus::Pending),
            branch: branch
                .and_then(|branch| branch.trim().parse().ok())
                .map(BranchId),
            archived: archived == Some("1"),
        }
    }

    /// These filters with the search box's `text`.
    fn searching(mut self, text: Option<&str>) -> Self {
        self.search = text
            .map(|text| {
                text.trim()
                    .chars()
                    .take(MAX_SEARCH_CHARS)
                    .collect::<String>()
            })
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        self
    }

    /// These filters with the fund filter's `value`; an unknown value filters nothing.
    fn funding(mut self, value: Option<&str>) -> Self {
        self.fund = match value.map(str::trim) {
            Some(WITHOUT_FUND) => FundFilter::Without,
            Some(id) => id
                .parse()
                .map_or(FundFilter::Any, |id| FundFilter::Fund(FundId(id))),
            None => FundFilter::Any,
        };
        self
    }

    /// The fund filter as its select and the address carry it.
    fn fund_value(&self) -> String {
        match self.fund {
            FundFilter::Any => String::new(),
            FundFilter::Without => WITHOUT_FUND.to_owned(),
            FundFilter::Fund(fund) => fund.0.to_string(),
        }
    }

    /// The worklist's address with these filters, on the tab `status`.
    fn url(&self, status: SuggestionStatus, notice: Option<&str>) -> String {
        let mut pairs = vec![format!("estado={}", status.as_str())];
        if let Some(branch) = self.branch {
            pairs.push(format!("biblioteca={}", branch.0));
        }
        if self.archived {
            pairs.push("arquivadas=1".to_owned());
        }
        if self.fund != FundFilter::Any {
            pairs.push(format!("fundo={}", self.fund_value()));
        }
        if let Some(search) = &self.search {
            // Encoding a pair of strings cannot fail.
            pairs.push(serde_urlencoded::to_string([("busca", search)]).unwrap_or_default());
        }
        if let Some(notice) = notice {
            pairs.push(format!("aviso={notice}"));
        }
        format!("{WORKLIST}?{}", pairs.join("&"))
    }

    /// The query of these filters, with what the index `found` for the search.
    fn query(&self, asked_by: Option<StaffId>, found: Vec<SuggestionId>) -> WorklistQuery {
        WorklistQuery {
            status: self.status,
            branch: self.branch,
            archived: self.archived,
            search: self.search.as_ref().map(|card| WorklistSearch {
                found,
                card: card.clone(),
            }),
            fund: self.fund,
            asked_by,
        }
    }
}

/// Query string of the worklist.
#[derive(Deserialize)]
pub(crate) struct WorklistParams {
    estado: Option<String>,
    biblioteca: Option<String>,
    arquivadas: Option<String>,
    busca: Option<String>,
    fundo: Option<String>,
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

/// One row as the page shows it, its total in `currency`.
/// Who made a suggestion, named only for staff who may see patrons: the worklist belongs to
/// Acquisitions, and outside Patrons and Circulation a patron is shown only to them (doc 05,
/// section 6, rule 3; docs/specs/circulation/lgpd.md, item 30).
pub(crate) fn suggested_by(
    session: &ActiveSession,
    elsewhere: &Elsewhere,
    patron: Option<&WorklistPatron>,
) -> SuggestedBy {
    let Some(patron) = patron else {
        return SuggestedBy::Library;
    };
    if !sees_patrons(session) {
        return SuggestedBy::Withheld;
    }
    if let Some(words) = elsewhere.words(patron.id) {
        return SuggestedBy::Elsewhere(words.to_owned());
    }
    SuggestedBy::Patron(WorklistReader {
        name: full_name(&patron.surname, patron.first_name.as_deref()),
        card: patron.card.clone(),
        url: format!("/equipe/leitores/{}", patron.id.0),
    })
}

fn line(
    t: &I18n,
    (session, elsewhere): (&ActiveSession, &Elsewhere),
    row: WorklistRow,
    currency: Option<CurrencyCode>,
) -> WorklistLine {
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
        reader: suggested_by(session, elsewhere, row.patron.as_ref()),
        branch: row.branch,
        suggested_on: shown(t, row.suggested_on),
        manager: row.manager,
        reason: row.staff_reason,
        archived: row.archived,
        fund: row
            .fund
            .map(|fund| format!("{} – {}", fund.code, fund.name)),
        total: row.total.map(|total| {
            let amount = amount_text(t, total);
            currency.map_or_else(
                || amount.clone(),
                |code| format!("{amount} {}", code.as_str()),
            )
        }),
    }
}

/// The rows of the tab as a report (item 16a). A search or a fund narrows the rows by what the
/// reports do not ask in the same way, so with one of them there is none.
fn rows_report(
    t: &I18n,
    session: &ActiveSession,
    filters: &Filters,
    count: usize,
) -> Option<FigureRows> {
    if count == 0 || filters.search.is_some() || filters.fund != FundFilter::Any {
        return None;
    }
    let may = &session.identity.permissions;
    let report = suggestion_figures::opened(filters.status, filters.branch, filters.archived, may)?;
    let name = format!(
        "{}: {}",
        t.get("worklist-title"),
        status_label(t, filters.status)
    );
    Some(FigureRows {
        about: name.clone(),
        name,
        definition: report.to_string(),
    })
}

/// What the page reads besides the rows: the branches, the staff reasons and the
/// managers.
struct Choices {
    branches: Vec<(BranchId, String)>,
    reasons: Vec<String>,
    managers: Vec<ManagerChoice>,
}

/// Reads the worklist, the branches and the staff reasons; a search asks the
/// acquisitions index first (item 25).
async fn read(
    state: &AppState,
    port: Arc<dyn PurchaseSuggestions>,
    actor: StaffId,
    filters: Filters,
) -> Option<(Worklist, Choices)> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let index = state.acquisitions.clone();
    let read = tokio::task::spawn_blocking(move || {
        let found = match (&filters.search, index) {
            (Some(text), Some(index)) => index.find_suggestions(text).ok()?,
            _ => Vec::new(),
        };
        let worklist = port.worklist(filters.query(Some(actor), found)).ok()?;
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
    let Some((worklist, choices)) = read(state, port, session.identity.id, filters.clone()).await
    else {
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
    let named = (worklist.rows.iter())
        .filter_map(|row| row.patron.as_ref())
        .map(|patron| patron.id)
        .collect();
    let elsewhere = match Elsewhere::among(state, session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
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
        search: filters.search.clone().unwrap_or_default(),
        clear_url: Filters {
            search: None,
            ..filters.clone()
        }
        .url(filters.status, None),
        funds: fund_groups(t, &worklist.funds, &filters.fund_value()),
        fund: filters.fund_value(),
        report: rows_report(t, session, &filters, worklist.rows.len()),
        rows: worklist
            .rows
            .into_iter()
            .map(|row| line(t, (session, &elsewhere), row, worklist.currency))
            .collect(),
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

/// The worklist's count as it opens for `actor`, on the pending tab with no filter: the tab's own
/// count, for the Acquisitions hub page (interface §22 item 19). `None` when it cannot be
/// read.
pub(crate) async fn opening_count(state: &AppState, actor: StaffId) -> Option<u64> {
    let port = state.suggestions.clone()?;
    let filters = Filters::read(None, None, None);
    let status = filters.status;
    let read =
        tokio::task::spawn_blocking(move || port.worklist(filters.query(Some(actor), Vec::new())));
    let worklist = read.await.ok()?.ok()?;
    worklist
        .counts
        .iter()
        .find(|(tab, _)| *tab == status)
        .map(|(_, count)| u64::from(*count))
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
    )
    .searching(params.busca.as_deref())
    .funding(params.fundo.as_deref());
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
        let (mut tab, mut branch, mut archived, mut search, mut fund) =
            (None, None, None, None, None);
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
                "busca" => search = Some(value),
                "fundo" => fund = Some(value),
                // Other fields belong to no page of ours; ignoring them is harmless.
                _ => {}
            }
        }
        posted.filters = Filters::read(tab.as_deref(), branch.as_deref(), archived.as_deref())
            .searching(search.as_deref())
            .funding(fund.as_deref());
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
        let searching = filters.clone().searching(Some("  São & Cia  "));
        assert_eq!(
            searching.url(SuggestionStatus::Accepted, None),
            "/equipe/aquisicao/sugestoes?estado=accepted&biblioteca=3&arquivadas=1\
             &busca=S%C3%A3o+%26+Cia"
        );
        assert_eq!(filters.clone().searching(Some("   ")).search, None);
        let long = "a".repeat(MAX_SEARCH_CHARS + 5);
        let cut = filters.searching(Some(&long)).search.unwrap();
        assert_eq!(cut.chars().count(), MAX_SEARCH_CHARS);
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
