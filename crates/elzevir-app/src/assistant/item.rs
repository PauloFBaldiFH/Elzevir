// SPDX-License-Identifier: GPL-3.0-or-later
//! `item_situation`: one Item by its barcode (docs/specs/interface/assistant.md, section
//! 5.7). It never says who has the Item or who waits for it.

use elzevir_domain::catalog::InstanceId;
use serde::Deserialize;
use serde_json::{Value, json};

use super::record::{RecordShown, grouped, line};
use super::search::cut;
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::catalog::{ItemView, LoanedUntil};
use crate::listing::{MAX_CODE_CHARS, ScanCode};
use crate::loans::LoanDesk;

/// Longest title told, in characters.
const MAX_TITLE: usize = 200;
/// Longest date of publication told, in characters.
const MAX_DATE: usize = 40;

pub(super) const DESCRIPTION: &str = "Reads one Item (one physical copy) by its barcode: whether \
it can be lent, its statuses (an empty list when there is nothing to note), when it is due, where it belongs and where it is, and how many holds \
wait for the title. Use it only with a barcode that the person wrote. It never says who has it.";

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["barcode"],
        "properties": { "barcode": { "type": "string", "maxLength": MAX_CODE_CHARS } }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    barcode: String,
}

/// What circulation knows of an Item, for the operator who asks.
#[derive(Clone, Copy)]
pub struct ItemSide<'a> {
    /// Where the Items are, and the holds.
    pub loans: &'a dyn LoanDesk,
    /// Whether the operator may open the hold queues.
    pub sees_holds: bool,
}

fn unavailable<E>(_: E) -> Stopped {
    Stopped::Unavailable
}

pub(super) fn run(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let barcode = asked.barcode.trim();
    let unknown = || {
        Stopped::from(Refused::because(
            "no Item has this barcode: ask the person to check it, and do not guess another",
        ))
    };
    if barcode.is_empty() || barcode.chars().count() > MAX_CODE_CHARS {
        return Err(unknown());
    }
    let owner = tools
        .listing
        .scanned(ScanCode::Barcode(barcode))
        .map_err(unavailable)?
        .ok_or_else(unknown)?;
    let view = tools
        .catalog
        .instance(owner.instance)
        .map_err(unavailable)?
        .ok_or_else(unknown)?;
    let mut items = tools.catalog.items(owner.instance).map_err(unavailable)?;
    for item in &mut items {
        item.stand_on(tools.today);
    }
    let item: &ItemView = items
        .iter()
        .find(|item| Some(item.id) == owner.item)
        .ok_or_else(unknown)?;
    let codes = tools.catalog.codes().map_err(unavailable)?;
    // Without circulation there is neither a place other than the home branch nor a hold.
    let (at, holds) = match tools.items {
        Some(side) => (
            side.loans.holding_branch(item.id).map_err(unavailable)?,
            waiting(&side, owner.instance)?,
        ),
        None => (None, Value::Null),
    };
    let told = json!({
        "record": references.of(owner.instance),
        "title": cut(&view.title, MAX_TITLE),
        "date": view.date.as_deref().map(|date| cut(date, MAX_DATE)),
        "can_be_lent": item.state().is_available(),
        "statuses": item.statuses(),
        "due": item.due.and_then(LoanedUntil::day),
        "home_branch": codes.branch(item.home_branch),
        "branch_where_it_is": at.map(|id| codes.branch(id)),
        "location": item.location.map(|id| codes.location(id)),
        "call_number": item.call_number,
        "holds_in_queue": holds,
    });
    let shown = RecordShown {
        line: line(&view, &items),
        publisher: view.publisher.clone(),
        holdings: grouped(std::slice::from_ref(item), &codes),
        editions: Vec::new(),
    };
    Ok((told, Some(Shown::Record(Box::new(shown)))))
}

/// How many holds wait for the title, for whoever may open its queue. A hold may be for any
/// of its Items, so the number is the title's.
fn waiting(side: &ItemSide<'_>, title: InstanceId) -> Result<Value, Stopped> {
    if !side.sees_holds {
        return Ok(json!({ "not_shown": "this account may not open the hold queues" }));
    }
    let queue = side.loans.title_queue(title).map_err(unavailable)?;
    Ok(json!({ "of_the_title": queue.map_or(0, |queue| queue.queued()) }))
}
