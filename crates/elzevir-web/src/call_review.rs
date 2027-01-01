// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Items picked in the comparison would get from their profiles, and the batch that
//! writes it after a person confirms (docs/specs/catalog/call-number.md, section 45).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::call_batches::{NewNumber, Stopped, apply_all, check_slice, review_mark};
use elzevir_app::call_number::Standing;
use elzevir_app::item_list::{ItemList, ListKind};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use elzevir_web_templates::{CallReviewRow, I18n, StaffCallReview};
use jiff::Timestamp;

use super::{Asked, Audit, Line, SharedNumbers, read};
use crate::call_batches::{DONE, LIST, STOPPED};
use crate::item_batches::{number, refusal_text, session_of};
use crate::security::tokens_match;
use crate::{AppState, render};

/// What a change of the Items picked would do.
#[derive(Default)]
struct Review {
    /// The Items that change, with their record and the number to write.
    changes: Vec<(Line, InstanceId, NewNumber)>,
    /// The Items left as they are, and why.
    left: Vec<(Line, String)>,
    /// How many of the picked are deleted.
    gone: usize,
    /// The mark of the profiles and author tables.
    rules: String,
}

impl Review {
    /// What the person confirms.
    fn mark(&self) -> String {
        let changes: Vec<(ItemId, &str, &str)> = self
            .changes
            .iter()
            .map(|(line, _, new)| (new.item, line.stored.as_str(), new.number.as_str()))
            .collect();
        review_mark(&self.rules, &changes)
    }
}

/// Reads the Items of `list` against their profiles, on a blocking thread.
fn reviewed(state: &AppState, list: &ItemList, profile: &str) -> Result<Review, ()> {
    let batches = state.batches.call_numbers.as_ref().ok_or(())?;
    let numbers = list.entries.iter().filter_map(|entry| entry.parse().ok());
    let items: Vec<ItemId> = numbers.map(ItemId).collect();
    // Before the numbers are proposed: what changes after this is told by the writer.
    let versions = batches.versions(&items).map_err(drop)?;
    let Audit {
        lines,
        missing,
        pin,
        ..
    } = read(state, Some(list), profile, None)?;
    let mut review = Review {
        gone: missing.len(),
        rules: pin,
        ..Review::default()
    };
    let twice = proposed_twice(&lines);
    let mut numbers = SharedNumbers::default();
    for line in lines {
        let Some(read) = versions.get(&line.item) else {
            review.gone += 1;
            continue;
        };
        let new = NewNumber {
            item: line.item,
            item_version: read.item,
            record_version: read.record,
            number: line.proposed.clone(),
            shelf: line.area,
        };
        if let Some(why) = in_the_way(state, &line, &new, &twice, &mut numbers)? {
            review.left.push((line, why));
        } else {
            let record = line.instance;
            review.changes.push((line, record, new));
        }
    }
    // Read by the title, as the batch is shown afterwards.
    review
        .changes
        .sort_by(|(a, ..), (b, ..)| elzevir_domain::names::compare(&a.title, &b.title));
    Ok(review)
}

/// The Items whose number of the profile another book of the list gets too: neither is
/// changed, because nothing here tells which of the two should have it.
fn proposed_twice(lines: &[Line]) -> BTreeSet<ItemId> {
    let mut books: BTreeMap<_, BTreeSet<InstanceId>> = BTreeMap::new();
    let probed = || {
        lines
            .iter()
            .filter(|line| line.standing != Standing::Kept && !line.proposed.is_empty())
            .filter_map(|line| Some((line, line.probe.as_ref()?)))
    };
    for (line, probe) in probed() {
        books.entry(probe).or_default().insert(line.instance);
    }
    probed()
        .filter(|(_, probe)| books.get(probe).is_some_and(|books| books.len() > 1))
        .map(|(line, _)| line.item)
        .collect()
}

/// Why the Item keeps the number it has, if anything is in the way of `new`.
fn in_the_way(
    state: &AppState,
    line: &Line,
    new: &NewNumber,
    twice: &BTreeSet<ItemId>,
    numbers: &mut SharedNumbers,
) -> Result<Option<String>, ()> {
    let t = &state.inner.i18n;
    if line.standing == Standing::Kept {
        return Ok(Some(t.get("call-audit-kept")));
    }
    if line.proposed.is_empty() {
        return Ok(Some(line.reason.clone()));
    }
    if line.stored == line.proposed {
        return Ok(Some(t.get("call-review-same")));
    }
    if check_slice(std::slice::from_ref(new)).is_err() {
        return Ok(Some(t.get("call-review-unwritable")));
    }
    if twice.contains(&line.item) {
        return Ok(Some(t.get("call-review-twice")));
    }
    let Some(probe) = &line.probe else {
        return Ok(None);
    };
    let items = &*state.inner.staff_ports.items;
    let taken = numbers.others(items, line.instance, probe.clone(), false);
    Ok(taken
        .map_err(drop)?
        .map(|(_, title)| t.get_with("call-review-taken", "title", &title)))
}

/// `POST /equipe/acervo/exemplares/numeros/revisao`: what would change, or the change when the
/// button of the review sends its mark.
pub(crate) async fn review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let asked = Asked::of(pairs);
    if !session.identity.can(Permission::Cataloguing) || !tokens_match(&session.csrf, &asked.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if state.batches.call_numbers.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let t = &state.inner.i18n;
    let page = |refused: Option<String>, review: Option<&Review>, status: StatusCode| {
        let mut response = render(&page(t, &session.csrf, &asked, refused, review));
        *response.status_mut() = status;
        response
    };
    let picked: Vec<String> = asked
        .picked
        .iter()
        .map(|(item, _)| item.0.to_string())
        .collect();
    if picked.is_empty() {
        let none = Some(t.get("call-review-none"));
        return page(none, None, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let list = match ItemList::read(ListKind::ItemNumbers, &picked.join("\n")) {
        Ok(list) => list,
        Err(why) => {
            let why = Some(refusal_text(t, why));
            return page(why, None, StatusCode::UNPROCESSABLE_ENTITY);
        }
    };
    let (reading, profile) = (state.clone(), asked.profile.clone());
    let read = tokio::task::spawn_blocking(move || reviewed(&reading, &list, &profile)).await;
    let Ok(Ok(review)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    if asked.seen.is_empty() || review.changes.is_empty() {
        return page(None, Some(&review), StatusCode::OK);
    }
    if asked.seen != review.mark() {
        let moved = Some(t.get("call-review-moved"));
        return page(moved, Some(&review), StatusCode::CONFLICT);
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let (rules, numbers): (_, Vec<_>) = (
        review.rules.clone(),
        review
            .changes
            .iter()
            .map(|(_, record, new)| (*record, new.clone()))
            .collect(),
    );
    let run = move || apply_all(&*editor, actor, &rules, &numbers, Timestamp::now());
    let to = |BatchId(batch), said| {
        Redirect::to(&format!("{LIST}/{batch}?feito={said}")).into_response()
    };
    match tokio::task::spawn_blocking(run).await {
        Ok(Ok(batch)) => to(batch, DONE),
        // What the slices before wrote stays; the page of the batch says how many and undoes it.
        Ok(Err(Stopped {
            batch: Some(batch), ..
        })) => to(batch, STOPPED),
        Ok(Err(Stopped { batch: None, .. })) | Err(_) => page(
            Some(t.get("call-review-failed")),
            Some(&review),
            StatusCode::SERVICE_UNAVAILABLE,
        ),
    }
}

fn page<'a>(
    t: &'a I18n,
    csrf: &'a str,
    asked: &Asked,
    refused: Option<String>,
    review: Option<&Review>,
) -> StaffCallReview<'a> {
    let row = |line: &Line, reason: &str| CallReviewRow {
        barcode: line.barcode.clone(),
        title: line.title.clone(),
        branch: line.branch.clone(),
        before: line.stored.clone(),
        after: line.proposed.clone(),
        reason: reason.to_owned(),
    };
    let mut page = StaffCallReview {
        t,
        csrf,
        numbers: asked.kind == "numbers",
        list: asked.list.clone(),
        profile: asked.profile.clone(),
        show: asked.show.clone(),
        picked: Vec::new(),
        refused,
        reviewed: review.is_some(),
        gone: 0,
        changes: Vec::new(),
        left: Vec::new(),
        seen: String::new(),
        pin: String::new(),
    };
    if let Some(review) = review {
        page.picked = asked.picked.iter().map(|(item, _)| item.0).collect();
        page.gone = number(review.gone);
        page.changes = review
            .changes
            .iter()
            .map(|(line, ..)| row(line, ""))
            .collect();
        page.left = review
            .left
            .iter()
            .map(|(line, why)| row(line, why))
            .collect();
        page.seen = review.mark();
        page.pin.clone_from(&review.rules);
    }
    page
}
