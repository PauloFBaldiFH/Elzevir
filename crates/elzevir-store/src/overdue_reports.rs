// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library is told of the overdue notices of the day that wait on paper because
//! their patrons have no e-mail address (docs/specs/circulation/notices.md, items 33d to
//! 33f). It counts notices and names no patron: the notices themselves are on the screen
//! of printed notices.

use std::collections::BTreeMap;

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::notices::OverdueReport;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use rusqlite::Connection;

use crate::notices::{first_run_today, levels_for, read_rules};
use crate::{CommandFailed, StoreError};

/// What the name of a branch's report starts with in `daily_runs`; its id follows.
const REPORT: &str = "overdue_report_";

/// The notices of `today` still to be printed whose level asked for an e-mail and whose
/// patron has no address the library sends notices to (patrons.md, item 76), by branch in the order of the names, for the branches not told
/// today; none when the library chose not to be told.
///
/// Koha: `misc/cronjobs/overdue_notices.pl` (`EmailOverduesNoEmail`), which attaches the
/// letters themselves.
pub(crate) fn waiting(
    connection: &Connection,
    policy: &CirculationPolicy,
    today: Date,
) -> rusqlite::Result<Vec<OverdueReport>> {
    if !policy.email_overdues_no_email().value {
        return Ok(Vec::new());
    }
    let rules = read_rules(connection)?;
    let choice = crate::notice_destinations::notice_email(connection)?;
    let mut statement = connection.prepare_cached(
        "SELECT n.branch_id, b.name, b.email, p.category_id, n.level, p.email, p.second_email,
                n.patron_id
           FROM notices n
           JOIN patrons p ON p.id = n.patron_id
           JOIN branches b ON b.id = n.branch_id
          WHERE n.status = 'pending' AND n.transport = 'print' AND n.kind = 'OVERDUE'
            AND n.day = ?1
            AND NOT EXISTS (SELECT 1 FROM daily_runs r
                             WHERE r.name = ?2 || n.branch_id AND r.day = ?1)",
    )?;
    let mut rows = statement.query((today.to_string(), REPORT))?;
    let mut reports: BTreeMap<(String, i64), OverdueReport> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let (branch, library): (i64, String) = (row.get(0)?, row.get(1)?);
        let (category, level): (i64, u8) = (row.get(3)?, row.get(4)?);
        let (first, second): (Option<String>, Option<String>) = (row.get(5)?, row.get(6)?);
        if choice
            .of(
                connection,
                PatronId(row.get(7)?),
                (first.as_deref(), second.as_deref()),
            )?
            .is_some()
        {
            continue;
        }
        // A level that only prints is on paper by the library's own choice.
        let asked = levels_for(&rules, branch, category).is_some_and(|levels| {
            levels
                .iter()
                .any(|found| found.level.number() == level && found.transports.email)
        });
        if !asked {
            continue;
        }
        let email: Option<String> = row.get(2)?;
        reports
            .entry((library.clone(), branch))
            .or_insert_with(|| OverdueReport {
                branch: BranchId(branch),
                library,
                email: email.filter(|email| !email.trim().is_empty()),
                notices: 0,
            })
            .notices += 1;
    }
    Ok(reports.into_values().collect())
}

/// Applies `circ.mark_overdue_report`: the branch is not told again on `day`.
pub(crate) fn mark(
    connection: &Connection,
    branch: BranchId,
    day: Date,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    first_run_today(connection, &format!("{REPORT}{}", branch.0), day).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::OverdueReportMarked,
    ))
}
