// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve source-scoped events and revalidate them on the institution writer.
use crate::{CommandFailed, ReadPool, StoreError, WriteTx};
use elzevir_app::{
    commands::{WriteOutput, WriteRefusal},
    import::{
        independent::fingerprint,
        movements::{Command, MAX_ROWS, Review, Row},
    },
    loans::RenewalChannel,
};
use jiff::{Timestamp, Zoned};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::Path,
};

const UNAVAILABLE: &str = "circulation ledger unavailable";

/// Read one native snapshot, without creating an institution or touching circulation.
/// # Errors
/// Refuses unresolved identities, contradictory intervals and unauthorized access.
pub fn review_movements(path: &Path, actor: i64, cmd: &Command) -> Result<Review, String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            observe(&tx, actor, cmd).map(|(review, _)| review)
        })
}

#[derive(Clone, Copy, serde::Serialize)]
struct Target {
    patron: i64,
    item: i64,
    patron_version: i64,
    item_version: i64,
    category: i64,
    keep_reader: bool,
}

#[derive(serde::Serialize)]
struct Decision {
    key: String,
    target: Resolution,
}

// Keep the existing null and object encodings for strict review fingerprints.
#[derive(Clone, Copy, serde::Serialize)]
#[serde(untagged)]
enum Resolution {
    Recorded,
    Ready(Target),
    Deferred(Missing),
}

#[derive(Clone, Copy, serde::Serialize)]
enum Missing {
    Patron { item: i64, version: i64 },
    Item { patron: i64, version: i64 },
    Both,
    SameItem(Target),
}

fn resolve(
    c: &Connection,
    cmd: &Command,
    r: &Row,
    cutoff: Option<&str>,
) -> Result<Resolution, String> {
    let patron = c
        .query_row(
            "SELECT p.id,p.row_version,p.category_id,p.reading_history
         FROM patron_origins k JOIN patrons p ON k.patron_id=p.id
         WHERE k.origin=?1 AND k.agency=?2 AND k.external_id=?3 AND p.anonymized_at IS NULL",
            params![cmd.origin, cmd.document.plan().patron_agency, r.patron],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, bool>(3)?)),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    let defer = cmd.document.plan().defer_missing_references;
    if !defer && patron.is_none() {
        return Err(format!("row {}: unresolved patron identity", r.number));
    }
    let item = c
        .query_row(
            "SELECT i.id,i.row_version, i.withdrawn!=0 OR i.lost!=0 OR i.not_for_loan!=0 OR i.holding_branch!=?4
           OR EXISTS(SELECT 1 FROM transfers WHERE item_id=i.id AND arrived_at IS NULL)
           OR EXISTS(SELECT 1 FROM holds WHERE instance_id=i.instance_id AND item_id=i.id AND found IS NOT NULL),
           EXISTS(SELECT 1 FROM loans WHERE item_id=i.id)
         FROM item_origins k JOIN items i ON k.item_id=i.id
         WHERE k.origin=?1 AND k.system=?2 AND k.external_id=?3",
            params![cmd.origin, cmd.document.plan().item_system, r.item, cmd.document.plan().branch],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    let Some((item_id, item_version, unavailable, on_loan)) = item else {
        if !defer {
            return Err(format!("row {}: unresolved item identity", r.number));
        }
        return Ok(Resolution::Deferred(match patron {
            Some((patron, version, _, _)) => Missing::Item { patron, version },
            None => Missing::Both,
        }));
    };
    if on_loan || (unavailable && r.returned.is_none()) {
        return Err(format!("row {}: item circulation conflict", r.number));
    }
    let Some((patron_id, patron_version, category, consent)) = patron else {
        return Ok(Resolution::Deferred(Missing::Patron {
            item: item_id,
            version: item_version,
        }));
    };
    let keep_reader = r.returned.as_ref().is_none_or(|end| {
        consent
            && cutoff.is_none_or(|date| {
                end.with_time_zone(cmd.zone.clone())
                    .date()
                    .to_string()
                    .as_str()
                    >= date
            })
    });
    Ok(Resolution::Ready(Target {
        patron: patron_id,
        patron_version,
        category,
        keep_reader,
        item: item_id,
        item_version,
    }))
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Timeline<'a> {
    Native(i64),
    // All rows in a command share one origin and item system.
    External(&'a str),
}
type Intervals<'a> = BTreeMap<Timeline<'a>, Vec<(Timestamp, Timestamp)>>;

fn validate_intervals(c: &Connection, proposals: &mut Intervals<'_>) -> Result<(), String> {
    let mut history = c
        .prepare_cached("SELECT issued_at,returned_at FROM returned_loans WHERE item_id=?1")
        .map_err(|_| UNAVAILABLE)?;
    let mut scanned = 0usize;
    for (item, intervals) in proposals {
        intervals.sort_unstable();
        if intervals
            .iter()
            .zip(intervals.iter().skip(1))
            .any(|(previous, next)| previous.1 >= next.0)
        {
            return Err("overlapping source loan intervals".into());
        }
        let Timeline::Native(item) = item else {
            continue;
        };
        let mut rows = history.query([item]).map_err(|_| UNAVAILABLE)?;
        while let Some(r) = rows.next().map_err(|_| UNAVAILABLE)? {
            scanned += 1;
            if scanned > 100_000 {
                return Err("native loan history review limit exceeded".into());
            }
            let moment = |i| {
                r.get::<_, String>(i)
                    .ok()
                    .and_then(|s| s.parse::<Zoned>().ok())
                    .map(|v| v.timestamp())
                    .ok_or(UNAVAILABLE)
            };
            let (start, end) = (moment(0)?, moment(1)?);
            if end < start {
                return Err("invalid native loan interval".into());
            }
            let n = intervals.partition_point(|(s, _)| *s <= end);
            if n.checked_sub(1)
                .and_then(|i| intervals.get(i))
                .is_some_and(|(_, until)| *until >= start)
            {
                return Err("movement overlaps native loan history".into());
            }
        }
    }
    Ok(())
}

fn observe(c: &Connection, actor: i64, cmd: &Command) -> Result<(Review, Vec<Decision>), String> {
    if cmd.origin.trim().is_empty()
        || cmd.document.rows().is_empty()
        || cmd.document.rows().len() > MAX_ROWS
        || !crate::elzevir::mixed_permissions(c, actor).map_err(|_| UNAVAILABLE)?
    {
        return Err("inaccessible movement selection".into());
    }
    let plan = cmd.document.plan();
    let branches: (i64,i64) = c.query_row(
        "SELECT b.row_version, r.row_version FROM branches b, branches r WHERE b.id=?1 AND r.id=?2",
        params![plan.branch,plan.return_branch], |row| Ok((row.get(0)?,row.get(1)?))
    ).optional().map_err(|_| UNAVAILABLE)?.ok_or("unresolved movement branch")?;
    let now = Timestamp::now();
    let cutoff = cmd.history_days.and_then(|days| {
        crate::patron_retention::before(now.to_zoned(cmd.zone.clone()).date(), days)
    });
    let selection = fingerprint(&("movements-v1", plan)).map_err(|_| UNAVAILABLE)?;
    let mut proposals = Intervals::new();
    let mut decisions = Vec::new();
    let mut keys = BTreeSet::new();
    for r in cmd.document.rows() {
        let key = fingerprint(&("loan-v1", &cmd.origin, &plan.loan_agency, &r.loan))
            .map_err(|_| UNAVAILABLE)?;
        if !keys.insert(key.clone()) {
            return Err("duplicate movement source identity".into());
        }
        let prior: Option<String> = c
            .query_row(
                "SELECT selection FROM movement_receipts WHERE source_key=?1",
                [&key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| UNAVAILABLE)?;
        if let Some(prior) = prior {
            if prior != selection {
                return Err(format!(
                    "row {}: changed movement requires reconciliation",
                    r.number
                ));
            }
            decisions.push(Decision {
                key,
                target: Resolution::Recorded,
            });
            continue;
        }
        if std::iter::once(&r.issued)
            .chain(&r.renewed)
            .chain(&r.returned)
            .any(|v| v.timestamp() > now)
        {
            return Err(format!("row {}: future circulation event", r.number));
        }
        let target = resolve(c, cmd, r, cutoff.as_deref())?;
        let timeline = match target {
            Resolution::Ready(t) => Timeline::Native(t.item),
            Resolution::Deferred(Missing::Patron { item, .. }) => Timeline::Native(item),
            _ => Timeline::External(&r.item),
        };
        proposals.entry(timeline).or_default().push((
            r.issued.timestamp(),
            r.returned.as_ref().map_or(Timestamp::MAX, Zoned::timestamp),
        ));
        decisions.push(Decision { key, target });
    }
    validate_intervals(c, &mut proposals)?;
    let mut report = classify(cmd.document.rows(), &mut decisions);
    report.stamp = fingerprint(&(
        "movement-review-v1",
        actor,
        &cmd.origin,
        selection,
        &decisions,
        branches,
        cmd.history_days,
        Timestamp::UNIX_EPOCH.to_zoned(cmd.zone.clone()),
    ))
    .map_err(|_| UNAVAILABLE)?;
    Ok((report, decisions))
}

// A pending earlier return must not be stranded by importing an open
// loan for the same item. Group by native identity, including aliases.
fn classify(rows: &[Row], decisions: &mut [Decision]) -> Review {
    let waiting: BTreeSet<_> = decisions
        .iter()
        .filter_map(|d| match d.target {
            Resolution::Deferred(Missing::Patron { item, .. }) => Some(item),
            _ => None,
        })
        .collect();
    let mut report = Review::default();
    for (row, decision) in rows.iter().zip(decisions) {
        if let Resolution::Ready(t) = decision.target
            && waiting.contains(&t.item)
        {
            decision.target = Resolution::Deferred(Missing::SameItem(t));
        }
        match decision.target {
            Resolution::Recorded => report.already_imported += 1,
            Resolution::Ready(_) if row.returned.is_none() => report.open += 1,
            Resolution::Ready(t) if t.keep_reader => report.identified += 1,
            Resolution::Ready(_) => report.anonymous += 1,
            Resolution::Deferred(Missing::Patron { .. }) => report.pending.patron += 1,
            Resolution::Deferred(Missing::Item { .. }) => report.pending.item += 1,
            Resolution::Deferred(Missing::Both) => report.pending.both += 1,
            Resolution::Deferred(Missing::SameItem(_)) => report.pending.same_item += 1,
        }
    }
    report
}

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    cmd: &Command,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refuse = || CommandFailed::Rejected(WriteRefusal::MovementImport);
    let c = tx.connection();
    let actor = c
        .query_row(
            "SELECT actor FROM audit_log WHERE seq=?1",
            [tx.audit_seq()],
            |r| r.get(0),
        )
        .map_err(StoreError::from)?;
    let (review, decisions) = observe(c, actor, cmd).map_err(|_| refuse())?;
    if !review.can_confirm() || review.stamp != cmd.stamp {
        return Err(refuse());
    }
    let plan = cmd.document.plan();
    let selection = fingerprint(&("movements-v1", plan)).map_err(|_| refuse())?;
    for (r, d) in cmd.document.rows().iter().zip(decisions) {
        let Resolution::Ready(t) = d.target else {
            continue;
        };
        let native = |time: &Zoned| time.with_time_zone(cmd.zone.clone()).to_string();
        let issued = native(&r.issued);
        let due = native(&r.due);
        let renewed = |loan: i64| {
            r.renewed.as_ref().map_or(Ok(()), |at| {
                let counted = crate::loan_renewals::Counted::at(elzevir_domain::catalog::BranchId(
                    plan.branch,
                ));
                let made = (loan, t.item, counted);
                crate::loan_renewals::note(c, made, &native(at), RenewalChannel::Imported)
                    .map_err(StoreError::from)
            })
        };
        if let Some(end) = &r.returned {
            c.execute(
                "INSERT INTO returned_loans(item_id, patron_id, branch_id, issued_at, due,
                    on_site, returned_at, return_branch_id, renewals, category_id, renewed_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    t.item,
                    t.keep_reader.then_some(t.patron),
                    plan.branch,
                    issued,
                    due,
                    r.on_site,
                    native(end),
                    plan.return_branch,
                    r.renewals,
                    t.category,
                    r.renewed.as_ref().map(native),
                ],
            )
            .map_err(StoreError::from)?;
            // A loan that came back already has no number of its own, and is told by its place
            // in the history.
            renewed(-c.last_insert_rowid())?;
        } else {
            c.execute(
                "INSERT INTO loans(item_id, patron_id, branch_id, issued_at, due, on_site,
                    renewals, renewed_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    t.item,
                    t.patron,
                    plan.branch,
                    issued,
                    due,
                    r.on_site,
                    r.renewals,
                    r.renewed.as_ref().map(native),
                ],
            )
            .map_err(StoreError::from)?;
            renewed(c.last_insert_rowid())?;
            c.execute(
                "UPDATE items SET row_version=row_version+1 WHERE id=?1",
                [t.item],
            )
            .map_err(StoreError::from)?;
        }
        if t.keep_reader {
            crate::returns::note_checkout(c, t.patron, &issued).map_err(StoreError::from)?;
        }
        c.execute(
            "INSERT INTO movement_receipts(source_key,selection) VALUES(?1,?2)",
            params![d.key, selection],
        )
        .map_err(StoreError::from)?;
    }
    Ok(WriteOutput::MovementsImported)
}
