// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run that marks late issues (docs/specs/serials/late-issues.md, items 1 to 7).
//!
//! The run reads the issues to mark once, at its start, and marks each in a savepoint of
//! its own, so one subscription that cannot be marked leaves the others marked.

use elzevir_app::serial_issues::{Generate, IssueId, LateNumbering, LateRun};
use elzevir_app::subscriptions::{SubscriptionId, SubscriptionLanguage};
use elzevir_app::tasks::Task;
use elzevir_domain::serial::numbering::FactoryPattern;
use elzevir_domain::serial::receiving::{IssueState, is_late};
use jiff::civil::Date;
use rusqlite::Connection;

use super::runs::GenerateRun;
use super::{Failed, Receiving, storage};

/// The name of the run in `daily_runs`.
const RUN: &str = Task::LateIssues.as_str();

/// An expected issue the run may mark, as read at its start.
struct Candidate {
    subscription: SubscriptionId,
    issue: IssueId,
    row_version: i64,
    language: Option<SubscriptionLanguage>,
    /// The pattern's factory row, when its formula is the factory's.
    factory: Option<FactoryPattern>,
}

/// Expected issues of open subscriptions whose frequency predicts dates, with a published
/// date and a planned date, with each one's planned date and grace period (item 1).
///
/// Koha: `misc/cronjobs/serialsUpdate.pl`
const EXPECTED: &str = "SELECT i.id, i.row_version, s.id, s.language, p.factory,
            p.formula IS NULL, i.planned, s.grace_days
     FROM serial_issues i
     JOIN subscriptions s ON s.id = i.subscription_id
     JOIN serial_frequencies f ON f.id = s.frequency_id
     JOIN serial_patterns p ON p.id = s.pattern_id
     WHERE i.status = 'expected' AND s.closed = 0 AND f.unit IS NOT NULL
       AND i.published IS NOT NULL AND i.planned IS NOT NULL
     ORDER BY s.id";

/// The issues late `today` (item 1).
fn candidates(connection: &Connection, today: Date) -> Result<Vec<Candidate>, Failed> {
    let mut statement = connection.prepare(EXPECTED).map_err(storage)?;
    let rows = statement
        .query_map([], |row| {
            let language: Option<String> = row.get(3)?;
            let factory: Option<String> = row.get(4)?;
            let factory_formula: bool = row.get(5)?;
            let planned: String = row.get(6)?;
            let grace: u16 = row.get(7)?;
            Ok((
                Candidate {
                    issue: IssueId(row.get(0)?),
                    row_version: row.get(1)?,
                    subscription: SubscriptionId(row.get(2)?),
                    language: language.as_deref().and_then(SubscriptionLanguage::from_tag),
                    factory: factory
                        .as_deref()
                        .and_then(FactoryPattern::from_key)
                        .filter(|_| factory_formula),
                },
                planned.parse::<Date>().ok(),
                grace,
            ))
        })
        .map_err(storage)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage)?;
    Ok(rows
        .into_iter()
        .filter(|(_, planned, grace)| {
            planned.is_some_and(|planned| is_late(planned, *grace, today))
        })
        .map(|(candidate, _, _)| candidate)
        .collect())
}

/// Marks one issue late, unless it is no longer the expected issue the run read (item 4);
/// `true` when it marked it.
fn mark(
    connection: &Connection,
    candidate: &Candidate,
    (today, carry_notes): (Date, bool),
    numbering: &LateNumbering,
) -> Result<bool, Failed> {
    let receiving = Receiving::open(connection, candidate.subscription)?;
    let Some(expected) = receiving.expected()? else {
        return Ok(false);
    };
    if expected.id != candidate.issue || expected.row_version != candidate.row_version {
        return Ok(false);
    }
    let numbering = numbering.numbering(candidate.language, candidate.factory);
    let shown = numbering.pattern(&receiving.pattern);
    let number = receiving.number_of(&expected, &shown, &numbering);
    let lists = receiving
        .lists()?
        .after_change(&number, IssueState::Expected, IssueState::Late);
    let run = GenerateRun {
        generate: Generate::Late,
        skipped: 0,
        carry_notes,
        today,
        planned_today: false,
        numbering: &numbering,
        // A late issue sends no alert (history-and-alerts.md, item 26).
        at: None,
    };
    receiving.mark(&expected, IssueState::Late, &run)?;
    receiving.write_lists(&lists)?;
    Ok(true)
}

/// The late run, once a day: every issue late today is marked, each subscription on its
/// own (items 1 to 4).
///
/// Koha: `misc/cronjobs/serialsUpdate.pl -c`, `C4::Serials::ModSerialStatus`
pub(super) fn mark_late(
    connection: &Connection,
    (today, carry_notes): (Date, bool),
    numbering: &LateNumbering,
) -> Result<LateRun, Failed> {
    let mut run = LateRun::default();
    if !crate::notices::first_run_today(connection, RUN, today).map_err(storage)? {
        return Ok(run);
    }
    run.ran = true;
    for candidate in candidates(connection, today)? {
        connection
            .execute_batch("SAVEPOINT late_issue")
            .map_err(storage)?;
        if let Ok(marked) = mark(connection, &candidate, (today, carry_notes), numbering) {
            if marked {
                run.marked.push((candidate.subscription, candidate.issue));
            }
        } else {
            // Item 4: the error is not kept; what this subscription wrote is undone, it is
            // counted as failed and tried again the next day, and the others go on.
            connection
                .execute_batch("ROLLBACK TO late_issue")
                .map_err(storage)?;
            run.failed.push(candidate.subscription);
        }
        connection
            .execute_batch("RELEASE late_issue")
            .map_err(storage)?;
    }
    Ok(run)
}
