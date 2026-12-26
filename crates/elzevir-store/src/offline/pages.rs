// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the offline desks read (docs/specs/circulation/offline.md, items 31, 32,
//! and 34).

use elzevir_app::loans::LoanId;
use elzevir_app::offline::{
    ActKind, LineNow, LineState, LinesAsked, NamedPatron, OfflineFileId, OfflineFileView,
    OfflineLineId, OfflineLineView, PassedRule, WaitReason, split,
};
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::hold::HoldMatch;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

const COLUMNS: &str = "l.id, l.file_id, l.branch_id, l.made_at, l.act, coalesce(l.card, ''),
                       l.barcode, l.amount, l.state, l.waits, l.passed, l.patron_id, l.item_id,
                       l.loan_id, l.reason, l.settled_at,
                       (SELECT s.login FROM staff_accounts s WHERE s.id = l.settled_by)";

fn view(row: &Row<'_>) -> rusqlite::Result<OfflineLineView> {
    let text = |column: usize| row.get::<_, String>(column);
    let unknown = |column: usize| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, "an unknown name".into())
    };
    Ok(OfflineLineView {
        id: OfflineLineId(row.get(0)?),
        file: OfflineFileId(row.get(1)?),
        branch: BranchId(row.get(2)?),
        made_at: text(3)?.parse().map_err(|error: jiff::Error| {
            rusqlite::Error::FromSqlConversionFailure(3, Type::Text, error.into())
        })?,
        act: ActKind::parse(&text(4)?).ok_or_else(|| unknown(4))?,
        card: text(5)?,
        barcode: text(6)?,
        amount: row.get::<_, Option<i64>>(7)?.map(Money),
        state: LineState::parse(&text(8)?).ok_or_else(|| unknown(8))?,
        waits: split(&text(9)?, WaitReason::parse),
        passed: split(&text(10)?, PassedRule::parse),
        patron: row.get::<_, Option<i64>>(11)?.map(PatronId),
        item: row.get::<_, Option<i64>>(12)?.map(ItemId),
        loan: row.get::<_, Option<i64>>(13)?.map(LoanId),
        reason: text(14)?,
        settled_at: row.get(15)?,
        settled_by: row.get(16)?,
    })
}

pub(super) fn one(
    connection: &Connection,
    line: OfflineLineId,
) -> rusqlite::Result<Option<OfflineLineView>> {
    connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM offline_lines l WHERE l.id = ?1"
        ))?
        .query_row([line.0], view)
        .optional()
}

/// A count, which is never negative.
fn counted(count: i64) -> u64 {
    u64::try_from(count).unwrap_or(0)
}

fn bound(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

pub(super) fn lines(
    connection: &Connection,
    asked: LinesAsked<'_>,
) -> rusqlite::Result<(Vec<OfflineLineView>, usize)> {
    let names: Vec<_> = asked.states.iter().map(|state| state.as_str()).collect();
    let states = serde_json::json!(names).to_string();
    let file = asked.file.map(|file| file.0);
    let branch = asked.branch.map(|branch| branch.0);
    let of_file = if file.is_some() {
        "l.file_id = ?2"
    } else {
        "?2 IS NULL"
    };
    let from = format!(
        "offline_lines l WHERE {of_file} AND l.state IN (SELECT value FROM json_each(?1))
         AND (?3 IS NULL OR l.branch_id = ?3)"
    );
    let lines = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM {from} ORDER BY l.made_at, l.id LIMIT ?4 OFFSET ?5"
        ))?
        .query_map(
            params![states, file, branch, bound(asked.most), bound(asked.offset)],
            view,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let total: i64 = connection
        .prepare_cached(&format!("SELECT count(*) FROM {from}"))?
        .query_row(params![states, file, branch], |row| row.get(0))?;
    Ok((lines, usize::try_from(total).unwrap_or(0)))
}

pub(super) fn next_waiting(
    connection: &Connection,
    line: OfflineLineId,
) -> rusqlite::Result<Option<OfflineLineId>> {
    connection
        .prepare_cached(
            "SELECT w.id FROM offline_lines w
             JOIN offline_lines this ON this.id = ?1 AND this.branch_id = w.branch_id
             WHERE w.state = 'waiting' AND w.id <> ?1
             ORDER BY (w.made_at, w.id) > (this.made_at, this.id) DESC,
                      w.made_at, w.id
             LIMIT 1",
        )?
        .query_row([line.0], |row| row.get(0).map(OfflineLineId))
        .optional()
}

const FILE: &str = "SELECT f.id, f.branch_id, f.sent_at, f.lines_read, f.lines_new, f.unread,
                           (SELECT s.login FROM staff_accounts s WHERE s.id = f.sent_by)
                    FROM offline_files f";

fn file_view(row: &Row<'_>) -> rusqlite::Result<OfflineFileView> {
    Ok(OfflineFileView {
        id: OfflineFileId(row.get(0)?),
        branch: BranchId(row.get(1)?),
        sent_at: row.get(2)?,
        read: counted(row.get(3)?),
        new: counted(row.get(4)?),
        unread: counted(row.get(5)?),
        sent_by: row.get(6)?,
        states: Vec::new(),
    })
}

fn with_states(
    connection: &Connection,
    mut file: OfflineFileView,
) -> rusqlite::Result<OfflineFileView> {
    file.states = connection
        .prepare_cached(
            "SELECT state, count(*) FROM offline_lines WHERE file_id = ?1 GROUP BY state",
        )?
        .query_map([file.id.0], |row| {
            Ok((row.get::<_, String>(0)?, counted(row.get(1)?)))
        })?
        .filter_map(|read| {
            read.map(|(state, count)| Some((LineState::parse(&state)?, count)))
                .transpose()
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(file)
}

pub(super) fn files(
    connection: &Connection,
    branch: Option<BranchId>,
    offset: usize,
    most: usize,
) -> rusqlite::Result<(Vec<OfflineFileView>, usize)> {
    let branch = branch.map(|branch| branch.0);
    let read = connection
        .prepare_cached(&format!(
            "{FILE} WHERE ?1 IS NULL OR f.branch_id = ?1 ORDER BY f.id DESC LIMIT ?2 OFFSET ?3"
        ))?
        .query_map(params![branch, bound(most), bound(offset)], file_view)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let files = read
        .into_iter()
        .map(|file| with_states(connection, file))
        .collect::<rusqlite::Result<_>>()?;
    let total: i64 = connection
        .prepare_cached("SELECT count(*) FROM offline_files WHERE ?1 IS NULL OR branch_id = ?1")?
        .query_row([branch], |row| row.get(0))?;
    Ok((files, usize::try_from(total).unwrap_or(0)))
}

pub(super) fn file(
    connection: &Connection,
    file: OfflineFileId,
) -> rusqlite::Result<Option<OfflineFileView>> {
    connection
        .prepare_cached(&format!("{FILE} WHERE f.id = ?1"))?
        .query_row([file.0], file_view)
        .optional()?
        .map(|file| with_states(connection, file))
        .transpose()
}

pub(super) fn made_offline(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Vec<(ItemId, String)>> {
    connection
        .prepare_cached(
            "SELECT loan.item_id, f.sent_at FROM loans loan
             JOIN offline_lines l ON l.loan_id = loan.id
                                 AND l.act = 'checkout' AND l.state = 'applied'
             JOIN offline_files f ON f.id = l.file_id
             WHERE loan.patron_id = ?1",
        )?
        .query_map([patron.0], |row| Ok((ItemId(row.get(0)?), row.get(1)?)))?
        .collect()
}

fn named(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<NamedPatron>> {
    connection
        .prepare_cached(
            "SELECT surname || coalesce(', ' || nullif(coalesce(preferred_name, first_name), ''),
                                        '')
             FROM patrons WHERE id = ?1",
        )?
        .query_row([patron.0], |row| {
            Ok(NamedPatron {
                id: patron,
                name: row.get(0)?,
            })
        })
        .optional()
}

/// What the library knows now of who and what `line` names (item 32).
pub(super) fn known_now(
    connection: &Connection,
    line: &OfflineLineView,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<LineNow> {
    let mut now = LineNow::default();
    if let Some(patron) = super::evidence::patron(connection, &line.card)? {
        now.patron = named(connection, patron)?;
        if line.act == ActKind::Payment {
            let owing = crate::accounts::owing(connection, patron, &[])?.unwrap_or_default();
            now.owed = Some(Money(owing.iter().map(|(_, owed)| owed.0).sum()));
        }
    }
    let Some(item) = crate::loans::find_item(connection, &line.barcode, today)? else {
        return Ok(now);
    };
    let title = connection
        .prepare_cached("SELECT title FROM instances WHERE id = ?1")?
        .query_row([item.instance], |row| row.get(0))?;
    now.item = Some((ItemId(item.id), title));
    if let Some(loan) = super::evidence::loan(connection, item.id)? {
        now.loan = named(connection, loan.patron)?.map(|who| (who, loan.issued.to_string()));
    }
    let rules = crate::circulation_rules::read_rules(connection)?;
    let (_, answered) = crate::loans::item_hold(connection, (&rules, today, policy), &item)?;
    now.aside = answered
        .filter(|hold| !matches!(hold.found, HoldMatch::Reserved(_)))
        .map(|hold| named(connection, hold.patron))
        .transpose()?
        .flatten();
    Ok(now)
}
