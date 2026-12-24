// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends the records a report lists to the tool that works on many of them
//! (docs/specs/operations/reports.md, "From a result to a tool"). Nothing is written here: the
//! tool gets the numbers as if they were typed in it, and has its own permission and preview.

use std::sync::Arc;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::item_list::MAX_LIST;
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::{Checked, Show};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::run::Listed;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{ReportRunLines, ReportSend, ReportSendPart, ReportSent};

use super::{Opened, Refused, Running, Runs, Stopped, View};
use crate::item_batches::number;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The button of a tool.
pub(super) const TO: &str = "to";

/// Parts one page has at most, each a form with its numbers.
const MAX_PARTS: usize = 50;

/// A tool that takes many records at once.
pub(super) struct Destination {
    /// How the button names it.
    name: &'static str,
    /// What it takes.
    of: EntityId,
    /// The Fluent message of its button.
    label: &'static str,
    /// An account needs one of them.
    permissions: &'static [Permission],
    /// Whether this server has it.
    is_here: fn(&AppState) -> bool,
    /// Where it takes them.
    action: &'static str,
    /// Whether it is asked with a form that is posted, or by its address.
    posts: bool,
    /// Records it takes at a time.
    most: usize,
    /// The fields it takes them in.
    fields: fn(&[i64]) -> Vec<(&'static str, String)>,
}

/// Every tool, in the order they are offered.
static DESTINATIONS: [Destination; 2] = [
    Destination {
        name: "item-batch",
        of: EntityId::Item,
        label: "studio-send-item-batch",
        permissions: &[Permission::Cataloguing, Permission::DeleteItems],
        is_here: |_| true,
        action: "/equipe/acervo/exemplares/lote/leitura",
        posts: true,
        most: MAX_LIST,
        fields: |items| {
            let lines: Vec<_> = items.iter().map(i64::to_string).collect();
            vec![("kind", "numbers".to_owned()), ("list", lines.join("\n"))]
        },
    },
    Destination {
        name: "item-labels",
        of: EntityId::Item,
        label: "studio-send-item-labels",
        permissions: &[Permission::Cataloguing],
        is_here: |state| state.label_batches.is_some(),
        action: crate::label_batch_ways::CHOOSE,
        posts: false,
        // They go in the address.
        most: MAX_LIST,
        fields: |items| {
            (items.iter())
                .map(|item| ("item", item.to_string()))
                .collect()
        },
    },
];

impl Destination {
    fn is_for(&self, session: &ActiveSession) -> bool {
        (self.permissions.iter()).any(|one| session.identity.can(*one))
    }
}

/// What the report lists, when it is a list of records.
fn lists(report: &Checked) -> Option<EntityId> {
    let definition = report.definition();
    matches!(definition.show, Show::Rows(_)).then_some(definition.entity)
}

impl Opened {
    /// The tools of this server for what the report lists.
    fn tools(&self, state: &AppState) -> impl Iterator<Item = &'static Destination> {
        let of = match &self.running.report {
            Runs::Blocks(report) => lists(report),
            Runs::Sql(_) => None,
        };
        (DESTINATIONS.iter()).filter(move |tool| Some(tool.of) == of && (tool.is_here)(state))
    }

    /// Puts on the page the buttons of the tools this account can use.
    pub(super) fn offer(&self, state: &AppState, shown: &mut ReportRunLines) {
        let Some(blocks) = &self.running.blocks else {
            return;
        };
        let t = &state.inner.i18n;
        shown.sends = (self.tools(state))
            .filter(|tool| tool.is_for(&self.session))
            .map(|tool| ReportSend {
                name: tool.name,
                label: t.get(tool.label),
            })
            .collect();
        // The rows of a number carry their report already.
        if !shown.sends.is_empty() && !shown.carried.iter().any(|(name, _)| name == "definition") {
            shown.carried.extend([
                ("name".to_owned(), self.running.name.clone()),
                ("definition".to_owned(), blocks.clone()),
            ]);
        }
    }

    /// The tool a button names, or why it is not for this report or this account.
    pub(super) fn destination(
        &self,
        state: &AppState,
        name: &str,
    ) -> Result<&'static Destination, Refused> {
        let t = &state.inner.i18n;
        let tool = (self.tools(state).find(|tool| tool.name == name))
            .ok_or_else(|| (StatusCode::BAD_REQUEST, t.get("studio-send-none")))?;
        if tool.is_for(&self.session) {
            return Ok(tool);
        }
        let needs: Vec<_> = (tool.permissions.iter())
            .map(|one| t.get(&format!("staff-permission-{}", one.as_str())))
            .collect();
        let texts = [
            ("tool", &*t.get(tool.label)),
            ("permission", &needs.join(" · ")),
        ];
        Err((
            StatusCode::FORBIDDEN,
            t.get_texts("studio-send-forbidden", &texts),
        ))
    }

    /// The page with the records in parts the tool takes, and how many did not go.
    pub(super) fn sent(&self, state: &AppState, to: &Destination, listed: &Listed) -> Response {
        let t = &state.inner.i18n;
        let sent = listed.numbers.len();
        let left = listed.total.saturating_sub(number(sent));
        let parts: Vec<_> = (listed.numbers.chunks(to.most).enumerate())
            .map(|(at, part)| {
                let first = at * to.most;
                ReportSendPart {
                    label: t.get_numbers(
                        "studio-sent-part",
                        &[
                            ("first", number(first + 1)),
                            ("last", number(first + part.len())),
                        ],
                    ),
                    fields: (to.fields)(part),
                }
            })
            .collect();
        let page = ReportSent {
            t,
            csrf: &self.session.csrf,
            name: &self.running.name,
            tool: t.get(to.label),
            count: t.get_numbers("studio-sent-items", &[("count", number(sent))]),
            left: (left > 0).then(|| {
                let numbers = [("left", left), ("total", listed.total)];
                t.get_numbers("studio-sent-left", &numbers)
            }),
            in_parts: (parts.len() > 1).then(|| {
                let numbers = [("most", number(to.most)), ("parts", number(parts.len()))];
                t.get_numbers("studio-sent-parts", &numbers)
            }),
            action: to.action,
            posts: to.posts,
            parts,
        };
        ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
    }
}

impl Running {
    /// The numbers of the records of the whole report, in the order of the page.
    pub(super) async fn listed(
        &self,
        state: &AppState,
        answers: Vec<Vec<Given>>,
        view: View,
    ) -> Result<Listed, Stopped> {
        let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
            return Err(Stopped::Busy);
        };
        let Runs::Blocks(report) = self.sorted(view).1 else {
            return Err(Stopped::Failed);
        };
        let Some(report) = report.numbered() else {
            return Err(Stopped::Failed);
        };
        let reader = Arc::clone(&self.reader);
        let operator = self.operator;
        let today = crate::patrons::today(state);
        let funds = state.inner.config.fund_values;
        let ran = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let numbered = Filled {
                report: &report,
                answers: &answers,
                today,
                funds,
            };
            reader.list_records(operator, numbered, number(MAX_PARTS * MAX_LIST))
        })
        .await;
        ran.map_or(Err(Stopped::Failed), |ran| ran.map_err(Stopped::Blocks))
    }
}
