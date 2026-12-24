// SPDX-License-Identifier: GPL-3.0-or-later
//! The labels to replace after a change of call numbers: what waits, printing the ones picked,
//! and what a person says of each (docs/specs/catalog/call-number.md, section 47).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::call_batches::{CallBatchRefusal, CallBatches};
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::spine_labels::{
    LabelNews, LabelQuery, LabelStanding, LabelsTold, PAGE, SpineLabel, SpineLabelPage, TellLabels,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BatchId, BranchId, ItemId};
use elzevir_web_templates::{
    I18n, Notice, PrintChoice, SpineLabelRow, SpineLabelView, StaffSpineLabels,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::item_batches::number;
use crate::label_batches::open;
use crate::label_print::LISTED;
use crate::patron_batches::about;
use crate::print_adjustments::tabs;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The queue.
pub(crate) const LIST: &str = "/equipe/etiquetas/trocar";

/// The field that tells the print form that its Items come from here, and its value.
pub(crate) const FROM: (&str, &str) = ("de", "trocar");

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(LIST, get(list).post(tell))
}

/// What the page asks for.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Asked {
    /// A [`LabelStanding`]; another word is the ones that wait.
    #[serde(default)]
    situacao: String,
    /// A home branch, or empty for all.
    #[serde(default)]
    filial: String,
    /// A batch of call numbers, or empty for all.
    #[serde(default)]
    lote: String,
    /// The page, from 1.
    #[serde(default)]
    pagina: String,
}

impl Asked {
    fn standing(&self) -> LabelStanding {
        LabelStanding::from_name(&self.situacao).unwrap_or(LabelStanding::Waiting)
    }

    fn query(&self) -> LabelQuery {
        LabelQuery {
            standing: self.standing(),
            branch: self.filial.parse().ok().map(BranchId),
            batch: self.lote.parse().ok().map(BatchId),
            page: self.pagina.parse().unwrap_or(1).max(1),
        }
    }

    /// The address of page `page` of the labels that stand as `standing`, in the same branch
    /// and batch.
    fn to(&self, standing: LabelStanding, page: usize) -> String {
        let asked = self.query();
        let field = |name: &str, value: Option<i64>| {
            value.map_or_else(String::new, |value| format!("&{name}={value}"))
        };
        format!(
            "{LIST}?situacao={}{}{}{}",
            standing.name(),
            field("filial", asked.branch.map(|branch| branch.0)),
            field("lote", asked.batch.map(|batch| batch.0)),
            field("pagina", i64::try_from(page).ok().filter(|page| *page > 1)),
        )
    }
}

/// The labels of batch `batch` that a person still has to see to: those that wait and those
/// left for later. `None` when there is none, or the queue cannot be read.
pub(crate) fn left_by(batches: &dyn CallBatches, batch: BatchId) -> Option<usize> {
    let asked = LabelQuery {
        standing: LabelStanding::Waiting,
        branch: None,
        batch: Some(batch),
        page: 1,
    };
    let [waiting, aside, ..] = batches.spine_labels(&asked).ok()?.counts;
    Some(waiting + aside).filter(|count| *count > 0)
}

/// The queue of the labels batch `batch` left.
pub(crate) fn of_batch(batch: i64) -> String {
    format!("{LIST}?lote={batch}")
}

fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CallBatches>), Box<Response>> {
    let (session, _) = open(state, headers)?;
    match state.batches.call_numbers.clone() {
        Some(batches) => Ok((session, batches)),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// `GET /equipe/etiquetas/trocar`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, batches) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    page(&state, &session, batches, &asked, None).await
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn CallBatches>,
    asked: &Asked,
    notice: Option<Notice>,
) -> Response {
    let asked_for = asked.query();
    let read = move || last_page(&*batches, asked_for);
    let Ok(Ok((query, found))) = tokio::task::spawn_blocking(read).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let standing = query.standing;
    let views = views(t, asked, &found);
    let total = standing_in(&found, standing);
    render(&StaffSpineLabels {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notice,
        views,
        standing: standing.name(),
        branches: branches(t, &query, &found),
        branch: asked.filial.clone(),
        batch: query.batch.map(|batch| batch.0),
        page: query.page,
        told: matches!(standing, LabelStanding::Replaced | LabelStanding::SetAside),
        rows: found
            .labels
            .iter()
            .map(|label| row(state, label, standing))
            .collect(),
        previous_url: (query.page > 1).then(|| asked.to(standing, query.page - 1)),
        next_url: (query.page < total.div_ceil(PAGE)).then(|| asked.to(standing, query.page + 1)),
    })
}

fn standing_in(found: &SpineLabelPage, standing: LabelStanding) -> usize {
    LabelStanding::ALL
        .iter()
        .zip(found.counts)
        .find_map(|(stands, count)| (*stands == standing).then_some(count))
        .unwrap_or(0)
}

/// The page asked for, or the last one when there are no longer so many: the labels a person
/// tells of leave the page.
fn last_page(
    batches: &dyn CallBatches,
    mut query: LabelQuery,
) -> Result<(LabelQuery, SpineLabelPage), CatalogReadError> {
    let found = batches.spine_labels(&query)?;
    let last = standing_in(&found, query.standing).div_ceil(PAGE).max(1);
    if query.page <= last {
        return Ok((query, found));
    }
    query.page = last;
    Ok((query, batches.spine_labels(&query)?))
}

fn views(t: &I18n, asked: &Asked, found: &SpineLabelPage) -> Vec<SpineLabelView> {
    LabelStanding::ALL
        .into_iter()
        .zip(found.counts)
        .map(|(standing, count)| SpineLabelView {
            url: asked.to(standing, 1),
            label: t.get(match standing {
                LabelStanding::Waiting => "spine-labels-waiting",
                LabelStanding::SetAside => "spine-labels-set-aside",
                LabelStanding::Replaced => "spine-labels-replaced",
                LabelStanding::CameBack => "spine-labels-came-back",
            }),
            count: number(count),
            chosen: standing == asked.standing(),
        })
        .collect()
}

/// Every branch, then each home branch with a label in the queue. One is no choice.
fn branches(t: &I18n, query: &LabelQuery, found: &SpineLabelPage) -> Vec<PrintChoice> {
    if found.branches.len() < 2 && query.branch.is_none() {
        return Vec::new();
    }
    let every = PrintChoice {
        value: String::new(),
        label: t.get("spine-labels-every-branch"),
        selected: query.branch.is_none(),
    };
    let named = found.branches.iter().map(|(branch, name)| PrintChoice {
        value: branch.0.to_string(),
        label: name.clone(),
        selected: query.branch == Some(*branch),
    });
    std::iter::once(every).chain(named).collect()
}

fn row(state: &AppState, label: &SpineLabel, standing: LabelStanding) -> SpineLabelRow {
    let t = &state.inner.i18n;
    let told = label
        .told
        .as_ref()
        .filter(|_| standing != LabelStanding::Waiting);
    SpineLabelRow {
        pick: format!(
            "{} {}",
            label.item.0,
            label.number.as_deref().unwrap_or_default()
        ),
        barcode: label
            .barcode
            .clone()
            .unwrap_or_else(|| format!("#{}", label.item.0)),
        title: label.title.clone(),
        branch: label.branch.clone(),
        on_book: label
            .on_book
            .clone()
            .unwrap_or_else(|| t.get("spine-labels-no-label")),
        number: label.number.clone(),
        batch: label.batch.0,
        told: told.map(|(at, who)| about(state, *at, who.as_ref())),
    }
}

/// What the form of the queue sends.
#[derive(Debug, Default)]
struct Sent {
    csrf: String,
    asked: Asked,
    action: String,
    /// The Items picked, each with the number the page showed.
    picked: Vec<(ItemId, Option<String>)>,
}

impl Sent {
    fn of(pairs: Vec<(String, String)>) -> Self {
        let mut sent = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => sent.csrf = value,
                "action" => sent.action = value,
                "situacao" => sent.asked.situacao = value,
                "filial" => sent.asked.filial = value,
                "lote" => sent.asked.lote = value,
                "pagina" => sent.asked.pagina = value,
                "item" => sent.picked.extend(pick(&value)),
                _ => {}
            }
        }
        sent
    }
}

fn pick(value: &str) -> Option<(ItemId, Option<String>)> {
    let (item, number) = value.split_once(' ')?;
    let number = (!number.is_empty()).then(|| number.to_owned());
    Some((ItemId(item.parse().ok()?), number))
}

/// `POST /equipe/etiquetas/trocar`: prints the labels picked, sends them to a label batch, or
/// records what a person says of them.
async fn tell(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, batches) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let sent = Sent::of(pairs);
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let notice = match sent.action.as_str() {
        "print" | "batch" => match print_address(&sent) {
            Some(address) => return Redirect::to(&address).into_response(),
            None => Notice {
                refused: true,
                text: t.get("spine-labels-none-to-print"),
            },
        },
        name => match LabelNews::from_name(name) {
            Some(news) => said(&state, session.identity.id, sent.picked, news).await,
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    page(&state, &session, batches, &sent.asked, Some(notice)).await
}

/// Where the labels picked are printed, or added to a label batch. An Item without a number has
/// no label to print.
fn print_address(sent: &Sent) -> Option<String> {
    let with_number = sent.picked.iter().filter(|(_, number)| number.is_some());
    let items: Vec<String> = with_number
        .map(|(item, _)| format!("item={}", item.0))
        .collect();
    let items = items.join("&");
    if items.is_empty() {
        return None;
    }
    Some(if sent.action == "print" {
        format!("{LISTED}?{}={}&{items}", FROM.0, FROM.1)
    } else {
        format!("{}?{items}", crate::label_batch_ways::CHOOSE)
    })
}

async fn said(
    state: &AppState,
    actor: StaffId,
    items: Vec<(ItemId, Option<String>)>,
    news: LabelNews,
) -> Notice {
    let command = TellLabels {
        items,
        news,
        at: Timestamp::now(),
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let run = move || editor.apply(actor, Edit::TellLabels(command));
    let t = &state.inner.i18n;
    match tokio::task::spawn_blocking(run).await {
        Ok(Ok(CatalogOutput::LabelsTold(done))) => Notice {
            refused: false,
            text: told_words(t, news, &done),
        },
        Ok(Err(EditFailed::Refused(CatalogRefusal::CallNumbers(CallBatchRefusal::Size {
            asked: 0,
            ..
        })))) => Notice {
            refused: true,
            text: t.get("spine-labels-none-picked"),
        },
        _ => Notice {
            refused: true,
            text: t.get("spine-labels-failed"),
        },
    }
}

fn told_words(t: &I18n, news: LabelNews, done: &LabelsTold) -> String {
    let first = match news {
        LabelNews::OnTheBook => "spine-labels-done-replaced",
        LabelNews::SetAside => "spine-labels-done-set-aside",
        LabelNews::Waits => "spine-labels-done-waits",
    };
    // What another person had said already stands, and is counted with what was asked.
    let mut said =
        vec![t.get_numbers(first, &[("count", number(done.changed.len() + done.right))])];
    if !done.other.is_empty() {
        said.push(t.get_numbers(
            "spine-labels-done-other",
            &[("count", number(done.other.len()))],
        ));
    }
    said.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_picked_with_the_number_the_page_showed() {
        let with = Some((ItemId(7), Some("340 A 2".to_owned())));
        assert_eq!(pick("7 340 A 2"), with);
        assert_eq!(pick("7 "), Some((ItemId(7), None)));
        assert_eq!(pick("7"), None);
        assert_eq!(pick("x 340"), None);
    }

    #[test]
    fn only_items_with_a_number_are_printed() {
        let sent = |action: &str, picked: &[&str]| {
            let mut pairs = vec![("action".to_owned(), action.to_owned())];
            pairs.extend(picked.iter().map(|p| ("item".to_owned(), (*p).to_owned())));
            print_address(&Sent::of(pairs))
        };
        assert_eq!(
            sent("print", &["7 340 A", "8 ", "9 341"]).as_deref(),
            Some("/equipe/etiquetas/impressao?de=trocar&item=7&item=9")
        );
        assert_eq!(
            sent("batch", &["7 340 A"]).as_deref(),
            Some("/equipe/etiquetas/lotes/adicionar?item=7")
        );
        assert_eq!(sent("print", &["8 "]), None);
    }

    #[test]
    fn an_address_keeps_only_what_reads() {
        let asked = Asked {
            situacao: "nothing".to_owned(),
            filial: "2".to_owned(),
            lote: "x&y".to_owned(),
            pagina: "0".to_owned(),
        };
        assert_eq!(asked.query().page, 1);
        assert_eq!(
            asked.to(asked.standing(), 3),
            "/equipe/etiquetas/trocar?situacao=waiting&filial=2&pagina=3"
        );
    }
}
