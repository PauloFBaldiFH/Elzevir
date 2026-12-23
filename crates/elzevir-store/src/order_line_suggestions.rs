// SPDX-License-Identifier: GPL-3.0-or-later
//! The purchase suggestion an order line is ordered for (docs/specs/acquisitions/
//! orders.md, item 14; suggestions.md, item 21): the line sets it to ordered and names
//! its record; removing the line sets it back to accepted.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::holds::HoldId;
use elzevir_app::order_lines::{FromSuggestion, LineChangeRefusal, LineId, SuggestionToOrder};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::purchase_suggestions::{COLUMNS, suggestion_of};
use crate::suggestion_worklist::set_status;
use crate::{CommandFailed, StoreError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: LineChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The status of suggestion `id`, or `None` when there is none.
fn status_of(connection: &Connection, id: SuggestionId) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(
            "SELECT status FROM suggestions WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
}

/// Whether an order line names suggestion `id`, whatever the suggestion's status: staff
/// may move an ordered suggestion back to pending or rejected while its line stays
/// (suggestions.md, items 15, 20 and 28).
pub(crate) fn has_line(connection: &Connection, id: SuggestionId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM order_line_suggestions WHERE suggestion_id = ?1)",
        [id.0],
        |row| row.get(0),
    )
}

/// Refuses an unknown suggestion and one that is not accepted.
///
/// Koha's `addorder.pl` sets any suggestion to ordered; its page lists only accepted ones
/// (`acqui/newordersuggestion.pl`), so a form that went stale is refused here.
pub(crate) fn check(connection: &Connection, from: &FromSuggestion) -> Checked<()> {
    match status_of(connection, from.suggestion).map_err(storage)? {
        None => Err(refused(LineChangeRefusal::UnknownSuggestion(
            from.suggestion,
        ))),
        Some(status) if status == SuggestionStatus::Accepted.as_str() => Ok(()),
        Some(_) => Err(refused(LineChangeRefusal::SuggestionNotAccepted)),
    }
}

/// Links `line` to the suggestion, which becomes ordered and names `instance`, and queues
/// the reader's notice. Answers the hold placed for the reader, by the library's choice.
///
/// Koha: `acqui/addorder.pl`, `ModSuggestion` with `STATUS => 'ORDERED'` and the
/// `biblionumber`.
pub(crate) fn order(
    tx: &WriteTx<'_>,
    line: LineId,
    instance: InstanceId,
    from: &FromSuggestion,
) -> Checked<Vec<HoldId>> {
    let connection = tx.connection();
    connection
        .execute(
            "INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (?1, ?2)",
            params![line.0, from.suggestion.0],
        )
        .map_err(storage)?;
    connection
        .execute(
            "UPDATE suggestions SET instance_id = ?2 WHERE id = ?1",
            params![from.suggestion.0, instance.0],
        )
        .map_err(storage)?;
    set_status(
        tx,
        &[(from.suggestion, SuggestionStatus::Accepted)],
        (SuggestionStatus::Ordered, None, None),
        &from.at,
    )
}

/// Sets the suggestion `line` was ordered for back to accepted while it is still ordered,
/// and queues the reader's notice; the link goes with the line.
///
/// Koha: `Koha::Acquisition::Order::cancel`, `ModSuggestion` with `STATUS => 'ACCEPTED'`.
pub(crate) fn unorder(tx: &WriteTx<'_>, line: LineId, at: &Zoned) -> Checked<()> {
    let ordered: Option<i64> = tx
        .connection()
        .query_row(
            "SELECT s.id FROM order_line_suggestions l
             JOIN suggestions s ON s.id = l.suggestion_id
             WHERE l.line_id = ?1 AND s.status = 'ordered'",
            [line.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let Some(id) = ordered else {
        return Ok(());
    };
    set_status(
        tx,
        &[(SuggestionId(id), SuggestionStatus::Ordered)],
        (SuggestionStatus::Accepted, None, None),
        at,
    )
    .map(drop)
}

/// Suggestion `id` with its cost; `None` when there is none.
pub(crate) fn to_order(
    connection: &Connection,
    id: SuggestionId,
) -> rusqlite::Result<Option<SuggestionToOrder>> {
    let suggestion = connection
        .query_row(
            &format!("SELECT {COLUMNS} WHERE id = ?1"),
            [id.0],
            suggestion_of,
        )
        .optional()?;
    suggestion
        .map(|suggestion| {
            let cost = crate::suggestion_costs::read(connection, suggestion.id)?.cost;
            Ok(SuggestionToOrder { suggestion, cost })
        })
        .transpose()
}

/// The accepted suggestions not archived, newest first, at most `limit`.
pub(crate) fn accepted(
    connection: &Connection,
    limit: usize,
) -> rusqlite::Result<Vec<SuggestionToOrder>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} WHERE status = 'accepted' AND archived = 0
         ORDER BY suggested_on DESC, id DESC LIMIT ?1"
    ))?;
    let suggestions = statement
        .query_map([i64::try_from(limit).unwrap_or(i64::MAX)], suggestion_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    suggestions
        .into_iter()
        .map(|suggestion| {
            let cost = crate::suggestion_costs::read(connection, suggestion.id)?.cost;
            Ok(SuggestionToOrder { suggestion, cost })
        })
        .collect()
}
