// SPDX-License-Identifier: GPL-3.0-or-later
//! An imported record's summary holdings attached to the subscriptions of the Instance it
//! replaces (docs/specs/serials/history-and-alerts.md, item 32).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::export::{RecordedSummary, recorded_summaries, remove_summaries};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::serial::history::HistoryForm;
use elzevir_marc::{Limits, Record, RecordRef};
use rusqlite::Connection;

use crate::subscription_history::{edit_history, read_history};
use crate::{CommandFailed, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// A subscription of the Instance, as a pair is matched with it.
struct Held {
    id: SubscriptionId,
    branch: String,
    shelving: Option<String>,
    call_number: Option<String>,
    manual: bool,
}

/// Attaches each `852`/`866` pair of `source`, the record that replaces `instance`'s, to
/// the one subscription of `instance` at the pair's branch (the shelving place and call
/// number choose among several), and takes the pair out of `source`: the subscription
/// exports it from then on. With manual history on, the pair's received list and notes
/// become the history's; otherwise receiving keeps the list. A pair no subscription takes,
/// or whose list or notes the history refuses, stays in the record as its own.
pub(crate) fn attach_summaries(
    connection: &Connection,
    instance: InstanceId,
    source: &mut Option<Vec<u8>>,
) -> Result<(), Failed> {
    let Some(bytes) = source.as_deref() else {
        return Ok(());
    };
    // A source the import stored always parses; one that does not keeps its pairs.
    let Ok(parsed) = RecordRef::parse(bytes, &Limits::default()) else {
        return Ok(());
    };
    let mut record = Record::from_ref(&parsed);
    let summaries = recorded_summaries(&record);
    if summaries.is_empty() {
        return Ok(());
    }
    let mut held = subscriptions(connection, instance).map_err(StoreError::from)?;
    let mut attached = Vec::new();
    let mut histories = Vec::new();
    for summary in &summaries {
        let Some(at) = chosen(&held, summary) else {
            continue;
        };
        let subscription = held.swap_remove(at);
        if subscription.manual {
            let Some(form) = history_form(connection, subscription.id, summary)? else {
                continue;
            };
            histories.push((subscription.id, form));
        }
        attached.push(summary.link);
    }
    if attached.is_empty() {
        return Ok(());
    }
    remove_summaries(&mut record, &attached);
    let mut rewritten = Vec::new();
    // A record the writer refuses but readers accept (see the export's `to_marc`) keeps
    // its pairs, and its subscriptions keep their histories.
    if record.write_iso2709(&mut rewritten).is_err() {
        return Ok(());
    }
    for (id, form) in &histories {
        edit_history(connection, *id, form, None)?;
    }
    *source = Some(rewritten);
    Ok(())
}

fn subscriptions(connection: &Connection, instance: InstanceId) -> rusqlite::Result<Vec<Held>> {
    connection
        .prepare_cached(
            "SELECT s.id, b.name, p.name, s.call_number, s.manual_history
             FROM subscriptions s
             JOIN branches b ON b.id = s.branch_id
             LEFT JOIN sublocations p ON p.id = s.sublocation_id
             WHERE s.instance_id = ?1
             ORDER BY s.id",
        )?
        .query_map([instance.0], |row| {
            Ok(Held {
                id: SubscriptionId(row.get(0)?),
                branch: row.get(1)?,
                shelving: row.get(2)?,
                call_number: row.get(3)?,
                manual: row.get(4)?,
            })
        })?
        .collect()
}

/// The position of the one subscription at the summary's branch, or of the one there
/// with its shelving place and call number when the branch has several.
fn chosen(held: &[Held], summary: &RecordedSummary) -> Option<usize> {
    let at_branch = held
        .iter()
        .enumerate()
        .filter(|(_, subscription)| subscription.branch == summary.branch)
        .collect::<Vec<_>>();
    let found = if at_branch.len() == 1 {
        at_branch
    } else {
        at_branch
            .into_iter()
            .filter(|(_, subscription)| {
                subscription.shelving == summary.shelving
                    && subscription.call_number == summary.call_number
            })
            .collect()
    };
    match found.as_slice() {
        [(at, _)] => Some(*at),
        _ => None,
    }
}

/// The history of `id` with the summary's received list and notes, keeping its dates and
/// missing list; none when the history's rules refuse them.
fn history_form(
    connection: &Connection,
    id: SubscriptionId,
    summary: &RecordedSummary,
) -> Result<Option<HistoryForm>, Failed> {
    let Some(history) = read_history(connection, id).map_err(StoreError::from)? else {
        return Ok(None);
    };
    let form = HistoryForm {
        start: history.start,
        end: history.end,
        received: summary.received.clone(),
        missing: history.lists.missing,
        staff_note: summary.staff_note.clone().unwrap_or_default(),
        public_note: summary.public_note.clone().unwrap_or_default(),
    };
    Ok(form.clone().checked().is_ok().then_some(form))
}
