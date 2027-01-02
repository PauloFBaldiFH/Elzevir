// SPDX-License-Identifier: GPL-3.0-or-later
//! `read_record`: one record, read again from the catalog (section 5.3). The projection of
//! the fields began in pull request 1514, by Codex.

use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{Value, json};

use super::search::{RecordLine, cut};
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::catalog::{CodeLists, InstanceView, ItemView, LoanedUntil, ShelfSignal};
use crate::listing::{FamilyHead, FamilyInstance};

pub(super) const DESCRIPTION: &str = "Reads one record in full: subjects, summary, publication, \
series, the other editions the library has, and where each Item is and whether it can be lent. \
Use it when a search result does not answer the question.";

const MAX_LIST: usize = 20;
const MAX_EDITIONS: usize = 10;
const MAX_GROUPS: usize = 20;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["record"],
        "properties": {
            "record": { "type": "string", "description": "A reference from this conversation, such as r1." }
        }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    record: String,
}

/// Items that share a place, a call number and a state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Holding {
    /// Name of the branch.
    pub branch: String,
    /// Name of the shelving location.
    pub location: Option<String>,
    /// Call number.
    pub call_number: Option<String>,
    /// State.
    pub signal: ShelfSignal,
    /// How many Items.
    pub items: usize,
    /// The first day one of them is due, when they are on loan. Never who has it.
    pub due: Option<Date>,
}

/// One record for the screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordShown {
    /// The record, as in a list.
    pub line: RecordLine,
    /// Its publisher.
    pub publisher: Option<String>,
    /// Its Items, grouped.
    pub holdings: Vec<Holding>,
    /// The other editions the model was told of, which it may name in its answer.
    pub editions: Vec<RecordLine>,
}

pub(super) fn run(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let instance = references
        .record(asked.record.trim())
        .ok_or_else(|| Refused::because("no record of this conversation has this reference"))?;
    let unavailable = |_| Stopped::Unavailable;
    let Some(view) = tools.catalog.instance(instance).map_err(unavailable)? else {
        return Err(Refused::because("this record is no longer in the catalog").into());
    };
    let mut items = tools.catalog.items(instance).map_err(unavailable)?;
    for item in &mut items {
        item.stand_on(tools.today);
    }
    let codes = tools.catalog.codes().map_err(unavailable)?;
    let head = view
        .hub
        .map_or(FamilyHead::Work(view.work), FamilyHead::Hub);
    let family = tools
        .listing
        .family_with(head, &[view.work])
        .map_err(unavailable)?;
    let editions: Vec<FamilyInstance> = family
        .into_iter()
        .flat_map(|family| family.works)
        .flat_map(|work| work.instances)
        .filter(|one| one.id != instance)
        .collect();
    let holdings = grouped(&items, &codes);
    let content = content(
        references,
        instance,
        &view,
        &editions,
        &holdings,
        items.len(),
    );
    let shown = RecordShown {
        line: line(&view, &items),
        publisher: view.publisher.clone(),
        holdings,
        editions: editions
            .iter()
            .take(MAX_EDITIONS)
            .map(|one| RecordLine {
                instance: one.id,
                title: one.title.clone(),
                contributor: None,
                date: one.date.clone(),
                items: one.items.len(),
                available: lendable(&one.items),
            })
            .collect(),
    };
    Ok((content, Some(Shown::Record(Box::new(shown)))))
}

pub(super) fn line(view: &InstanceView, items: &[ItemView]) -> RecordLine {
    RecordLine {
        instance: view.id,
        title: view.title.clone(),
        contributor: view.contributors.first().map(|main| main.name.clone()),
        date: view.date.clone(),
        items: items.len(),
        available: lendable(items),
    }
}

fn lendable(items: &[ItemView]) -> usize {
    items
        .iter()
        .filter(|item| item.state().is_available())
        .count()
}

/// The Items by place, call number and state, in the order they were found.
pub(super) fn grouped(items: &[ItemView], codes: &CodeLists) -> Vec<Holding> {
    let mut groups: Vec<Holding> = Vec::new();
    for item in items {
        let one = Holding {
            branch: codes.branch(item.home_branch).to_owned(),
            location: item.location.map(|id| codes.location(id).to_owned()),
            call_number: item.call_number.clone(),
            signal: item.signal(),
            items: 1,
            due: item.due.and_then(LoanedUntil::day),
        };
        let same = groups.iter_mut().find(|group| {
            (
                &group.branch,
                &group.location,
                &group.call_number,
                group.signal,
            ) == (&one.branch, &one.location, &one.call_number, one.signal)
        });
        match same {
            Some(group) => {
                group.items += 1;
                group.due = [group.due, one.due].into_iter().flatten().min();
            }
            None => groups.push(one),
        }
    }
    groups
}

fn content(
    references: &mut References,
    instance: InstanceId,
    view: &InstanceView,
    editions: &[FamilyInstance],
    holdings: &[Holding],
    items: usize,
) -> Value {
    let short = |text: &Option<String>, limit| {
        text.as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(|text| cut(text, limit))
    };
    let identifiers: Vec<String> = view
        .identifiers
        .iter()
        .filter_map(|(kind, value)| {
            let name = match kind {
                IdentifierKind::Isbn => "ISBN",
                IdentifierKind::Issn => "ISSN",
                _ => return None,
            };
            Some(format!("{name} {}", cut(value, 40)))
        })
        .take(MAX_LIST)
        .collect();
    let others: Vec<Value> = editions
        .iter()
        .take(MAX_EDITIONS)
        .map(|one| {
            json!({
                "record": references.of(one.id),
                "title": cut(&one.title, 200),
                "edition": short(&one.edition, 80),
                "publisher": short(&one.publisher, 120),
                "date": short(&one.date, 40),
                "items": one.items.len(),
                "available": lendable(&one.items),
            })
        })
        .collect();
    let groups: Vec<Value> = holdings
        .iter()
        .take(MAX_GROUPS)
        .map(|group| {
            json!({
                "branch": cut(&group.branch, 80),
                "location": short(&group.location, 80),
                "call_number": short(&group.call_number, 80),
                "state": state(group.signal),
                "items": group.items,
                "next_due": group.due.map(|date| date.to_string()),
            })
        })
        .collect();
    json!({
        "record": references.of(instance),
        "title": cut(&view.title, 300),
        "work_title": (view.work_title != view.title).then(|| cut(&view.work_title, 300)),
        "contributors": list(view.contributors.iter().map(|other| other.name.as_str())),
        "subjects": list(view.subjects.iter().map(|(_, name)| name.as_str())),
        "genres": list(view.genres.iter().map(String::as_str)),
        "languages": list(view.languages.iter().map(String::as_str)),
        "summary": short(&view.summary, 1_200),
        "series": short(&view.series, 200),
        "place": short(&view.place, 80),
        "publisher": short(&view.publisher, 120),
        "date": short(&view.date, 40),
        "classification": short(&view.classification, 80),
        "identifiers": identifiers,
        "online": crate::description::has_online_access(&view.electronic_locations),
        "other_editions": editions.len(),
        "editions": others,
        "items": items,
        "holdings": groups,
        "more_holdings": holdings.len().saturating_sub(MAX_GROUPS),
    })
}

fn list<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    values.take(MAX_LIST).map(|one| cut(one, 160)).collect()
}

const fn state(signal: ShelfSignal) -> &'static str {
    match signal {
        ShelfSignal::Available => "available",
        ShelfSignal::OnLoan => "on_loan",
        ShelfSignal::OnHold => "on_hold_shelf",
        ShelfSignal::InTransit => "in_transit",
        ShelfSignal::NotForLoan => "not_for_loan",
        ShelfSignal::OutOfCirculation => "lost_or_damaged",
        ShelfSignal::Withdrawn => "withdrawn",
    }
}
