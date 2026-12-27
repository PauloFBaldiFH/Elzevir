// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends the records a report lists to the tool that works on many of them
//! (docs/specs/operations/reports.md, "From a result to a tool"). Nothing is written here: the
//! tool gets the numbers as if they were typed in it, and has its own permission and preview.

use std::sync::Arc;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::batch::MAX_SELECTION;
use elzevir_app::item_list::MAX_LIST;
use elzevir_app::patron_batches::MAX_PATRONS;
use elzevir_app::record_batches::MAX_RECORDS;
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::{Checked, Show};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::run::Listed;
use elzevir_app::staff::Permission;
use elzevir_domain::record_list::MAX_ENTRIES;
use elzevir_web_templates::{ReportRunLines, ReportSend, ReportSendPart, ReportSent};

use super::{Opened, Refused, Running, Runs, Stopped, View};
use crate::item_batches::number;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The button of a tool.
pub(super) const TO: &str = "to";

/// Parts one page has at most, each a form with its numbers.
const MAX_PARTS: usize = 50;

/// What a form sends: each name with its value.
type Fields = Vec<(&'static str, String)>;

/// A tool that takes many records at once.
pub(super) struct Destination {
    /// How the button names it.
    name: &'static str,
    /// What it takes.
    of: &'static [EntityId],
    /// The Fluent message of its button.
    label: &'static str,
    /// An account needs one of them.
    permissions: &'static [Permission],
    /// Whether this server has it.
    is_here: fn(&AppState) -> bool,
    /// Where it takes them.
    action: &'static str,
    /// How it takes a form that is posted; nothing when it takes them in its address.
    posts: Option<&'static str>,
    /// Records it takes at a time.
    most: usize,
    /// The fields it takes them in.
    fields: fn(EntityId, &[i64]) -> Fields,
}

/// Every tool, in the order they are offered.
static DESTINATIONS: [Destination; 7] = [
    Destination {
        name: "item-batch",
        of: &[EntityId::Item],
        label: "studio-send-item-batch",
        permissions: &[Permission::Cataloguing, Permission::DeleteItems],
        is_here: |_| true,
        action: "/equipe/acervo/exemplares/lote/leitura",
        posts: Some("multipart/form-data"),
        most: MAX_LIST,
        fields: |_, items| {
            let lines: Vec<_> = items.iter().map(i64::to_string).collect();
            vec![("kind", "numbers".to_owned()), ("list", lines.join("\n"))]
        },
    },
    Destination {
        name: "item-labels",
        of: &[EntityId::Item],
        label: "studio-send-item-labels",
        permissions: &[Permission::Cataloguing],
        is_here: |state| state.label_batches.is_some(),
        action: crate::label_batch_ways::CHOOSE,
        posts: None,
        // They go in the address.
        most: MAX_LIST,
        fields: |_, items| {
            (items.iter())
                .map(|item| ("item", item.to_string()))
                .collect()
        },
    },
    Destination {
        name: "record-batch",
        of: &[EntityId::Instance, EntityId::Work],
        label: "studio-send-record-batch",
        permissions: &[Permission::Cataloguing],
        is_here: |state| state.batches.records.is_some(),
        action: crate::record_batches::CHOSEN,
        posts: Some("application/x-www-form-urlencoded"),
        most: MAX_RECORDS,
        fields: records_of,
    },
    Destination {
        name: "record-deletion",
        of: &[EntityId::Instance, EntityId::Work],
        label: "studio-send-record-deletion",
        permissions: &[Permission::DeleteRecords],
        is_here: |_| true,
        action: crate::record_deletion::CHOSEN,
        posts: Some("application/x-www-form-urlencoded"),
        // As many as the selection of the catalog, because each is a deletion of its own.
        most: MAX_SELECTION,
        fields: records_of,
    },
    Destination {
        name: "library-list",
        of: &[EntityId::Instance],
        label: "studio-send-library-list",
        permissions: &[Permission::PublicLists],
        is_here: |state| state.library_lists.is_some(),
        action: crate::library_list_adding::CHOSEN,
        posts: Some("application/x-www-form-urlencoded"),
        most: MAX_ENTRIES,
        fields: records_of,
    },
    Destination {
        name: "patron-batch",
        of: &[EntityId::Patron],
        label: "studio-send-patron-batch",
        permissions: &[Permission::EditPatrons],
        is_here: |state| state.batches.patrons.is_some(),
        action: crate::patron_batches::NEW,
        posts: Some("application/x-www-form-urlencoded"),
        most: MAX_PATRONS,
        fields: |_, patrons| {
            let numbers: Vec<_> = patrons.iter().map(i64::to_string).collect();
            vec![
                ("way", crate::patron_batch_change::SENT.to_owned()),
                ("patrons", numbers.join(" ")),
            ]
        },
    },
    Destination {
        name: "patron-cards",
        of: &[EntityId::Patron],
        label: "studio-send-patron-cards",
        permissions: &[Permission::SeePatrons, Permission::OperateDesk],
        is_here: |state| state.card_batches.is_some(),
        action: crate::card_batch_ways::CHOOSE,
        posts: None,
        // As many as a batch of cards holds, in the address.
        most: MAX_LIST,
        fields: |_, patrons| {
            (patrons.iter())
                .map(|patron| ("leitor", patron.to_string()))
                .collect()
        },
    },
];

/// The numbers of Works or of Instances, in the field that says which.
fn records_of(of: EntityId, records: &[i64]) -> Fields {
    let numbers: Vec<_> = records.iter().map(i64::to_string).collect();
    let name = if of == EntityId::Work {
        crate::record_batches::WORKS
    } else {
        crate::record_batches::INSTANCES
    };
    vec![(name, numbers.join(" "))]
}

/// The Fluent message of a tool, by the name the History keeps.
pub(crate) fn tool_label(name: &str) -> Option<&'static str> {
    (DESTINATIONS.iter())
        .find(|tool| tool.name == name)
        .map(|tool| tool.label)
}

/// What the pages say of the records that go.
struct Words {
    note: &'static str,
    count: &'static str,
    left: &'static str,
    part: &'static str,
}

const ITEMS: Words = Words {
    note: "studio-send-note",
    count: "studio-sent-items",
    left: "studio-sent-left",
    part: "studio-sent-part",
};

const PATRONS: Words = Words {
    note: "studio-send-note-patrons",
    count: "studio-sent-patrons",
    left: "studio-sent-left-patrons",
    part: "studio-sent-part-patrons",
};

const RECORDS: Words = Words {
    note: "studio-send-note-records",
    count: "studio-sent-records",
    left: "studio-sent-left-records",
    part: "studio-sent-part-records",
};

const fn words(of: EntityId) -> &'static Words {
    match of {
        EntityId::Patron => &PATRONS,
        EntityId::Instance | EntityId::Work => &RECORDS,
        _ => &ITEMS,
    }
}

impl Destination {
    /// The personal fields the History names: a list of patrons is one, whatever its columns.
    pub(super) fn noted(&self, read: &[&'static str]) -> Vec<&'static str> {
        let number = self.of.contains(&EntityId::Patron).then_some("id");
        number.into_iter().chain(read.iter().copied()).collect()
    }

    /// The name the History keeps.
    pub(super) const fn name(&self) -> &'static str {
        self.name
    }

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
    /// What the report lists, when it is a list of records.
    fn listing(&self) -> Option<EntityId> {
        match &self.running.report {
            Runs::Blocks(report) => lists(report),
            Runs::Sql(_) => None,
        }
    }

    /// The tools of this server for what the report lists.
    fn tools(&self, state: &AppState) -> impl Iterator<Item = &'static Destination> {
        let of = self.listing();
        (DESTINATIONS.iter())
            .filter(move |tool| of.is_some_and(|of| tool.of.contains(&of)) && (tool.is_here)(state))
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
        shown.sends_note = if shown.sends.is_empty() {
            // Koha changes many holds at once, and Elzevir does not yet.
            (self.listing() == Some(EntityId::Hold)).then(|| t.get("studio-send-none-holds"))
        } else {
            self.listing().map(|of| t.get(words(of).note))
        };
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
        let of = self.listing().unwrap_or(EntityId::Item);
        let words = words(of);
        let sent = listed.numbers.len();
        let left = listed.total.saturating_sub(number(sent));
        let parts: Vec<_> = (listed.numbers.chunks(to.most).enumerate())
            .map(|(at, part)| {
                let first = at * to.most;
                ReportSendPart {
                    label: t.get_numbers(
                        words.part,
                        &[
                            ("first", number(first + 1)),
                            ("last", number(first + part.len())),
                        ],
                    ),
                    fields: (to.fields)(of, part),
                }
            })
            .collect();
        let page = ReportSent {
            t,
            csrf: &self.session.csrf,
            name: &self.running.name,
            tool: t.get(to.label),
            count: t.get_numbers(words.count, &[("count", number(sent))]),
            left: (left > 0).then(|| {
                let numbers = [("left", left), ("total", listed.total)];
                t.get_numbers(words.left, &numbers)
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
        let funds = state.technical().fund_values();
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
