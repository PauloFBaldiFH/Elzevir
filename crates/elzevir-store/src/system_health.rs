// SPDX-License-Identifier: GPL-3.0-or-later
//! What the database says of the health of the system
//! (docs/specs/operations/system-health.md): it counts, and reads no record.

use elzevir_app::notice_center::FailedBecause;
use elzevir_app::notices::NoticeId;
use elzevir_app::system_health::{
    ChannelNotices, FAILURES_IN_A_ROW, HealthUnread, IndexName, StoredHealth, WaitingChanges,
    WriteQueue,
};
use elzevir_domain::notice::Transport;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::ElzevirStore;

/// The channels, in the order the page shows them.
const CHANNELS: [Transport; 3] = [Transport::Email, Transport::Mobile, Transport::Print];

/// What an index should hold: the same rows its documents are built from.
const fn rows_of(index: IndexName) -> &'static str {
    match index {
        IndexName::Records => "SELECT count(*) FROM instances",
        IndexName::LoneWorks => {
            "SELECT count(*) FROM works
             WHERE NOT EXISTS (SELECT 1 FROM instances WHERE work_id = works.id)"
        }
        IndexName::Authorities => {
            // An uncontrolled term is no heading to choose, so the search leaves it out
            // (local-subjects.md, item 13).
            "SELECT (SELECT count(*) FROM agents)
                  + (SELECT count(*) FROM subjects WHERE uncontrolled = 0)"
        }
        IndexName::Subscriptions => "SELECT count(*) FROM subscriptions",
        IndexName::Acquisitions => {
            "SELECT (SELECT count(*) FROM suggestions) + (SELECT count(*) FROM vendors)
                  + (SELECT count(*) FROM order_lines) + (SELECT count(*) FROM invoices)"
        }
        IndexName::Pages => {
            "SELECT count(*) FROM contents
             WHERE kind = 'page' AND state = 'published' AND audience IN ('opac', 'both')"
        }
        IndexName::LooseTitles => {
            "SELECT count(*) FROM online_titles t
             JOIN online_shown_packages s ON s.package_id = t.package_id
             JOIN online_packages k ON k.id = t.package_id AND k.in_use = 1
             WHERE t.instance_id IS NULL"
        }
    }
}

fn count(connection: &Connection, sql: &str) -> rusqlite::Result<u64> {
    let counted: i64 = connection
        .prepare_cached(sql)?
        .query_row([], |row| row.get(0))?;
    Ok(u64::try_from(counted).unwrap_or(0))
}

/// The changes after `cursor`, with the moment of the oldest. A change made before the
/// audit log kept the time has none.
fn waiting(connection: &Connection, cursor: i64) -> rusqlite::Result<WaitingChanges> {
    let waiting: u32 = connection
        .prepare_cached("SELECT count(*) FROM effect_outbox WHERE id > ?1")?
        .query_row([cursor], |row| row.get(0))?;
    let oldest: Option<String> = connection
        .prepare_cached(
            "SELECT l.at FROM effect_outbox e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.id > ?1 ORDER BY e.id LIMIT 1",
        )?
        .query_row([cursor], |row| row.get(0))
        .optional()?
        .flatten();
    Ok(WaitingChanges {
        waiting: waiting.into(),
        oldest: oldest.and_then(|at| at.parse().ok()),
    })
}

/// The notices of `channel`, without those of an anonymized patron, as the notice center
/// counts them.
fn of_channel(
    connection: &Connection,
    channel: Transport,
    since: Date,
) -> rusqlite::Result<ChannelNotices> {
    let known = "AND patron_id NOT IN (SELECT id FROM patrons WHERE anonymized_at IS NOT NULL)";
    let ended: (u32, u32) = connection
        .prepare_cached(&format!(
            "SELECT coalesce(sum(status = 'sent'), 0), coalesce(sum(status = 'failed'), 0)
             FROM notices
             WHERE transport = ?1 AND status <> 'pending' AND substr(sent_at, 1, 10) >= ?2 {known}"
        ))?
        .query_row(params![channel.as_str(), since.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    // A notice whose loan or hold ended waits for nothing (notices.md, item 21a).
    let still_true = &*crate::notices::STILL_TRUE;
    // One refused for now, while others went out after it, is not a channel that is stopped:
    // it waits for a mailbox (notices.md, item 21b).
    let last_sent: Option<String> = connection
        .prepare_cached(crate::notices::LAST_SENT)?
        .query_row([channel.as_str()], |row| row.get(0))?;
    let waiting: (u32, Option<String>) = connection
        .prepare_cached(&format!(
            "SELECT count(*), min(CASE WHEN sent_at < ?2 THEN NULL ELSE created_at END)
             FROM notices n
             WHERE status = 'pending' AND transport = ?1 {known} AND {still_true}"
        ))?
        .query_row(params![channel.as_str(), last_sent], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    let last: Vec<(NoticeId, PatronId, bool, bool)> = connection
        .prepare_cached(&format!(
            "SELECT id, patron_id, status = 'failed', to_address IS NOT NULL
             FROM notices
             WHERE transport = ?1 AND status <> 'pending' AND substr(sent_at, 1, 10) >= ?2 {known}
             ORDER BY sent_at DESC, id DESC LIMIT ?3"
        ))?
        .query_map(
            params![
                channel.as_str(),
                since.to_string(),
                i64::try_from(FAILURES_IN_A_ROW).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok((
                    NoticeId(row.get(0)?),
                    PatronId(row.get(1)?),
                    row.get(2)?,
                    row.get(3)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut keeps_failing = last.len() == FAILURES_IN_A_ROW;
    for (notice, patron, failed, addressed) in last {
        keeps_failing = keeps_failing
            && failed
            && addressed
            && matches!(
                crate::notice_center::said(connection, patron, notice)?,
                FailedBecause::Said(why) if why.is_about_the_library()
            );
    }
    Ok(ChannelNotices {
        channel,
        sent: ended.0.into(),
        failed: ended.1.into(),
        waiting: waiting.0.into(),
        oldest: waiting
            .1
            .and_then(|at| elzevir_domain::moment::stored(&at).ok())
            .map(|at| at.timestamp()),
        keeps_failing,
    })
}

impl StoredHealth for ElzevirStore {
    fn waiting_changes(&self, cursor: i64) -> Result<WaitingChanges, HealthUnread> {
        self.readers()
            .read(|connection| waiting(connection, cursor))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn rows_of(&self, index: IndexName) -> Result<u64, HealthUnread> {
        self.readers()
            .read(|connection| count(connection, rows_of(index)))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn channel_notices(&self, since: Date) -> Result<Vec<ChannelNotices>, HealthUnread> {
        self.readers()
            .read(|connection| {
                CHANNELS
                    .into_iter()
                    .map(|channel| of_channel(connection, channel, since))
                    .collect::<rusqlite::Result<_>>()
            })
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn lines_lost(&self) -> Result<u64, HealthUnread> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached("SELECT coalesce(max(seq), 0) - count(*) FROM audit_log")?
                    .query_row([], |row| row.get::<_, i64>(0))
            })
            .map(|lost| u64::try_from(lost).unwrap_or(0))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn last_change(&self) -> Result<Option<Timestamp>, HealthUnread> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached("SELECT at FROM audit_log ORDER BY seq DESC LIMIT 1")?
                    .query_row([], |row| row.get::<_, Option<String>>(0))
                    .optional()
            })
            .map(|at| at.flatten().and_then(|at| at.parse().ok()))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn write_queue(&self, since: Date) -> Result<WriteQueue, HealthUnread> {
        let watch = self.queue();
        // Before the table: what is written down in between is counted twice for a moment,
        // and never left out.
        let unwritten = watch.unwritten();
        let mut refusals = self
            .readers()
            .read(|connection| crate::write_refusals::since(connection, since))
            .map_err(|_: rusqlite::Error| HealthUnread)?;
        refusals.refused = refusals.refused.saturating_add(unwritten);
        if unwritten > 0 {
            refusals.last = None;
        }
        Ok(WriteQueue {
            capacity: watch.capacity(),
            peak: watch.peak(),
            refusals,
        })
    }

    fn database_size(&self) -> Result<u64, HealthUnread> {
        self.readers()
            .read(|connection| {
                let pages = count(connection, "PRAGMA page_count")?;
                Ok(pages.saturating_mul(count(connection, "PRAGMA page_size")?))
            })
            .map_err(|_: rusqlite::Error| HealthUnread)
    }
}
