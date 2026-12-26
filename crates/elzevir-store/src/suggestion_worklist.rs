// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff worklist of purchase suggestions on SQLite: the rows of a tab and the changes
//! of selected rows (docs/specs/acquisitions/suggestions.md, items 15 to 17 and 20).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::HoldId;
use elzevir_app::purchase_suggestions::{SuggestionId, SuggestionOutput, SuggestionRefusal};
use elzevir_app::suggestion_cost::FundChoice;
use elzevir_app::suggestion_worklist::{
    FundFilter, StaffChange, SuggestionBatch, Worklist, WorklistFund, WorklistPatron,
    WorklistQuery, WorklistRow,
};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::suggestion::{SuggestionStatus, notice_for};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::suggestion_decisions::queue_decision_notice;
use crate::suggestion_holds::settle;
use crate::{CommandFailed, StoreError, WriteTx};

fn refused(refusal: SuggestionRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PurchaseSuggestions(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

fn status_at(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<SuggestionStatus> {
    let name: String = row.get(index)?;
    SuggestionStatus::from_name(&name)
        .ok_or_else(|| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, name.into()))
}

/// The status of each selected suggestion, refusing an unknown one.
fn statuses(
    connection: &Connection,
    ids: &[SuggestionId],
) -> Result<Vec<(SuggestionId, SuggestionStatus)>, CommandFailed<WriteRefusal>> {
    let mut statement = connection
        .prepare_cached("SELECT status FROM suggestions WHERE id = ?1")
        .map_err(storage)?;
    let mut found = Vec::with_capacity(ids.len());
    for id in ids {
        let mut rows = statement.query([id.0]).map_err(storage)?;
        let Some(row) = rows.next().map_err(storage)? else {
            return Err(refused(SuggestionRefusal::UnknownSuggestion));
        };
        found.push((*id, status_at(row, 0).map_err(storage)?));
    }
    Ok(found)
}

/// Sets a status on the rows not already in it, recording the day and account as managed,
/// and as accepted or rejected for those two; the reason and note go on every row given
/// one (item 17). A row that changes to a decision settles the reader's hold (item 24a)
/// and queues their notice, with the new reason (item 24). Answers the holds it placed.
///
/// Koha: `suggestion/suggestion.pl`, `cud-update_status`, which records the days again on
/// a row already in the status; the Elzevir keeps them (item 17).
pub(crate) fn set_status(
    tx: &WriteTx<'_>,
    rows: &[(SuggestionId, SuggestionStatus)],
    change: (SuggestionStatus, Option<&str>, Option<&str>),
    at: &Zoned,
) -> Result<Vec<HoldId>, CommandFailed<WriteRefusal>> {
    let (connection, actor) = (tx.connection(), tx.actor());
    let mut placed = Vec::new();
    let (status, reason, note) = change;
    let day = at.date().to_string();
    let accepted = status == SuggestionStatus::Accepted;
    let rejected = status == SuggestionStatus::Rejected;
    for (id, current) in rows {
        if *current != status {
            connection
                .execute(
                    "UPDATE suggestions SET status = ?2, managed_on = ?3, managed_by = ?4,
                     accepted_on = CASE WHEN ?5 THEN ?3 ELSE accepted_on END,
                     accepted_by = CASE WHEN ?5 THEN ?4 ELSE accepted_by END,
                     rejected_on = CASE WHEN ?6 THEN ?3 ELSE rejected_on END,
                     rejected_by = CASE WHEN ?6 THEN ?4 ELSE rejected_by END
                 WHERE id = ?1",
                    params![id.0, status.as_str(), day, actor, accepted, rejected],
                )
                .map_err(storage)?;
        }
        connection
            .execute(
                "UPDATE suggestions SET staff_reason = coalesce(?2, staff_reason),
                 staff_note = coalesce(?3, staff_note)
             WHERE id = ?1",
                params![id.0, reason, note],
            )
            .map_err(storage)?;
        if let Some(decision) = notice_for(*current, status) {
            let hold = settle(tx, *id, decision, at)?;
            placed.extend(hold.placed);
            queue_decision_notice(connection, *id, (decision, hold.told), at).map_err(storage)?;
        }
    }
    Ok(placed)
}

/// Applies a change of selected rows (items 17, 19 and 20).
///
/// Koha: `suggestion/suggestion.pl`, `cud-update_status`, `cud-update_manager`,
/// `cud-archive`, `cud-unarchive` and `cud-delete`.
pub(crate) fn apply_batch(
    tx: &WriteTx<'_>,
    batch: &SuggestionBatch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let rows = statuses(connection, &batch.ids)?;
    match &batch.change {
        StaffChange::Status {
            status,
            reason,
            note,
        } => {
            if !status.set_by_staff() {
                return Err(refused(SuggestionRefusal::NotSetByStaff));
            }
            let change = (*status, reason.as_deref(), note.as_deref());
            set_status(tx, &rows, change, &batch.at)?;
        }
        StaffChange::Archive(archived) => {
            for (id, _) in &rows {
                connection
                    .execute(
                        "UPDATE suggestions SET archived = ?2 WHERE id = ?1",
                        params![id.0, archived],
                    )
                    .map_err(storage)?;
            }
        }
        StaffChange::Manager(manager) => {
            crate::suggestion_record::check_manager(connection, *manager)?;
            for (id, _) in &rows {
                connection
                    .execute(
                        "UPDATE suggestions SET manager_id = ?2 WHERE id = ?1",
                        params![id.0, manager.map(|manager| manager.0)],
                    )
                    .map_err(storage)?;
            }
        }
        StaffChange::Delete => {
            for (id, status) in &rows {
                let ordered = matches!(
                    status,
                    SuggestionStatus::Ordered | SuggestionStatus::Available
                );
                if ordered
                    || crate::order_line_suggestions::has_line(connection, *id).map_err(storage)?
                {
                    return Err(refused(SuggestionRefusal::HasOrder));
                }
            }
            for (id, _) in &rows {
                connection
                    .execute("DELETE FROM suggestions WHERE id = ?1", [id.0])
                    .map_err(storage)?;
            }
        }
    }
    Ok(WriteOutput::PurchaseSuggestions(SuggestionOutput::Changed(
        rows.len(),
    )))
}

/// The filters of the worklist on the suggestion `s`: the search (item 25), with the found
/// ids as a JSON array in `?1` (NULL without a search) and the card number in `?2`; the
/// branch in `?3`, whether archived rows show in `?4`, whether only rows without a fund
/// show in `?5` and the fund rows must have in `?6` (budgets.md, item 21); the branches whose
/// patrons a card number may find in `?7` (staff-profiles.md, item 42c), and those whose
/// suggestions the account finds in `?8` (item 42e), besides the ones of no branch.
const FILTERED: &str = "(?1 IS NULL OR s.id IN (SELECT value FROM json_each(?1))
         OR s.patron_id IN (SELECT id FROM patrons WHERE cardnumber = ?2
             AND (?7 IS NULL OR branch_id IN (SELECT value FROM json_each(?7)))))
     AND (?3 IS NULL OR s.branch_id = ?3) AND (?4 OR s.archived = 0)
     AND (NOT ?5 OR NOT EXISTS (SELECT 1 FROM suggestion_costs c
         WHERE c.suggestion_id = s.id AND c.fund_id IS NOT NULL))
     AND (?6 IS NULL OR EXISTS (SELECT 1 FROM suggestion_costs c
         WHERE c.suggestion_id = s.id AND c.fund_id = ?6))
     AND (?8 IS NULL OR s.branch_id IS NULL OR s.branch_id IN (SELECT value FROM json_each(?8)))";

/// The rows of `query`'s tab, newest first, and every tab's count (items 16 and 25), with
/// the funds for the fund filter and the currency of the totals (budgets.md, item 21).
pub(crate) fn worklist(
    connection: &Connection,
    query: &WorklistQuery,
) -> Result<Worklist, StoreError> {
    let sight = (query.asked_by)
        .map(|actor| crate::patron_sight::seen_by(connection, actor))
        .transpose()?
        .flatten();
    let apart = (query.asked_by)
        .map(|actor| crate::branch_work::suggestions_seen_by(connection, actor.0))
        .transpose()?
        .flatten();
    let branch = query.branch.map(|branch| branch.0);
    let found_ids = query.search.as_ref().map(|search| {
        let ids: Vec<String> = search.found.iter().map(|id| id.0.to_string()).collect();
        format!("[{}]", ids.join(","))
    });
    let card = query.search.as_ref().map(|search| search.card.as_str());
    let without_fund = query.fund == FundFilter::Without;
    let fund_id = match query.fund {
        FundFilter::Fund(fund) => Some(fund.0),
        FundFilter::Any | FundFilter::Without => None,
    };
    // `FILTERED` is a constant of this module, never external text.
    let mut counted = connection.prepare_cached(&format!(
        "SELECT s.status, count(*) FROM suggestions s WHERE {FILTERED} GROUP BY s.status"
    ))?;
    let filters = params![
        found_ids,
        card,
        branch,
        query.archived,
        without_fund,
        fund_id,
        sight,
        apart
    ];
    let found: Vec<(SuggestionStatus, u32)> = counted
        .query_map(filters, |row| Ok((status_at(row, 0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let counts = SuggestionStatus::ALL
        .into_iter()
        .map(|status| {
            let count = found
                .iter()
                .find(|(of, _)| *of == status)
                .map_or(0, |(_, count)| *count);
            (status, count)
        })
        .collect();
    let mut statement = connection.prepare_cached(&format!(
        "SELECT s.id, s.title, s.author, s.isbn, s.format, p.id, p.surname,
                coalesce(p.preferred_name, p.first_name), p.cardnumber, b.name, s.suggested_on, a.login, s.staff_reason,
                s.archived, f.code, f.name, c.total
         FROM suggestions s
         LEFT JOIN patrons p ON p.id = s.patron_id
         LEFT JOIN branches b ON b.id = s.branch_id
         LEFT JOIN staff_accounts a ON a.id = s.manager_id
         LEFT JOIN suggestion_costs c ON c.suggestion_id = s.id
         LEFT JOIN funds f ON f.id = c.fund_id
         WHERE {FILTERED} AND s.status = ?9
         ORDER BY s.suggested_on DESC, s.id DESC"
    ))?;
    let rows = statement
        .query_map(
            params![
                found_ids,
                card,
                branch,
                query.archived,
                without_fund,
                fund_id,
                sight,
                apart,
                query.status.as_str()
            ],
            row_of,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Worklist {
        counts,
        rows,
        funds: named_funds(connection, fund_id)?,
        currency: active_currency(connection)?,
    })
}

/// The funds suggestions name, with `filtered` though none names it any more, ordered as
/// the cost fields offer them: active budgets first, newest first, then by code.
fn named_funds(
    connection: &Connection,
    filtered: Option<i64>,
) -> rusqlite::Result<Vec<FundChoice>> {
    let mut statement = connection.prepare_cached(
        "SELECT f.id, f.code, f.name, b.description, b.active
         FROM funds f JOIN budgets b ON b.id = f.budget_id
         WHERE f.id IN (SELECT fund_id FROM suggestion_costs) OR f.id = ?1
         ORDER BY b.active DESC, b.first_day DESC, b.id, f.code_key",
    )?;
    statement
        .query_map([filtered], |row| {
            Ok(FundChoice {
                id: FundId(row.get(0)?),
                code: row.get(1)?,
                name: row.get(2)?,
                budget: row.get(3)?,
                active: row.get(4)?,
            })
        })?
        .collect()
}

/// The library's active currency, which totals are in; `None` without currencies.
fn active_currency(connection: &Connection) -> rusqlite::Result<Option<CurrencyCode>> {
    let code: Option<String> = connection
        .query_row(
            "SELECT code FROM currencies WHERE state = 'active'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    code.map(|code| {
        CurrencyCode::parse(&code)
            .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
    })
    .transpose()
}

fn row_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorklistRow> {
    let patron = match row.get::<_, Option<i64>>(5)? {
        Some(id) => Some(WorklistPatron {
            id: PatronId(id),
            surname: row.get(6)?,
            first_name: row.get(7)?,
            card: row.get(8)?,
        }),
        None => None,
    };
    let suggested_on = row
        .get::<_, String>(10)?
        .parse::<Date>()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(10, Type::Text, error.into()))?;
    Ok(WorklistRow {
        id: SuggestionId(row.get(0)?),
        title: row.get(1)?,
        author: row.get(2)?,
        isbn: row.get(3)?,
        format: row.get(4)?,
        patron,
        branch: row.get(9)?,
        suggested_on,
        manager: row.get(11)?,
        staff_reason: row.get(12)?,
        archived: row.get(13)?,
        fund: match row.get::<_, Option<String>>(14)? {
            Some(code) => Some(WorklistFund {
                code,
                name: row.get(15)?,
            }),
            None => None,
        },
        total: row
            .get::<_, Option<i64>>(16)?
            .map(|total| {
                Amount::from_millionths(total).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(16, Type::Integer, error.into())
                })
            })
            .transpose()?,
    })
}
