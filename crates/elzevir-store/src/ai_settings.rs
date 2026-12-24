// SPDX-License-Identifier: GPL-3.0-or-later
//! A single selection per institution, committed with its content-free audit event.

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};
use elzevir_app::ai_center::AiFunction;
use elzevir_app::ai_settings::{
    CaptureSettings, DailyUsage, PersonUsage, Selection, SettingsError,
};
use elzevir_app::capture_usage::{Day, ReportedUsage};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};
use rusqlite::OptionalExtension as _;
use std::collections::BTreeMap;

/// Refuses, for lack of `needed`, whoever is not a staff account of this institution.
pub(crate) fn staff_account(
    tx: &WriteTx<'_>,
    needed: Permission,
) -> Result<(), CommandFailed<WriteRefusal>> {
    // check_actor revalidates grants for existing accounts. System and import
    // actors may bypass that check and must never change provider selection.
    let denied = || CommandFailed::Rejected(WriteRefusal::NotPermitted(needed));
    let actor = tx.actor().ok_or_else(denied)?;
    let db = tx.connection();
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_accounts WHERE id=?1)",
            [actor],
            |r| r.get::<_, bool>(0),
        )
        .map_err(StoreError::from)?
    {
        return Err(denied());
    }
    Ok(())
}

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    choice: &Selection,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    staff_account(tx, Permission::System)?;
    let db = tx.connection();
    if db.execute(
        "UPDATE capture_settings SET profile=?1, revision=revision+1 WHERE id=1 AND revision=?2",
        (&choice.profile, choice.revision),
    ).map_err(StoreError::from)? != 1 {
        return Err(CommandFailed::Rejected(WriteRefusal::CaptureSettingsConflict));
    }
    Ok(WriteOutput::CaptureSettings)
}

/// What one row of the audit adds to the use of a period.
enum Counted {
    Authorized,
    Finished {
        outcome: String,
        usage: Option<ReportedUsage>,
    },
}

// Use the existing (kind, at) index twice and look up each authorization by primary key.
// Stream the period in a single snapshot. `add` receives the actor of the authorization
// and the function it was for.
fn each(
    db: &rusqlite::Connection,
    period: Day,
    mut add: impl FnMut(i64, AiFunction, Counted),
) -> Result<(), StoreError> {
    let mut query = db.prepare_cached(
        "WITH bounds AS MATERIALIZED (SELECT ?1 AS start, ?2 AS end)
         SELECT actor, kind='assistant.turn_authorized',
                coalesce(json_type(command,'$.operation.photos'),
                         json_type(command,'$.operation.subjects')) IS NOT NULL, NULL, NULL
         FROM bounds CROSS JOIN audit_log
         WHERE kind IN ('catalog.capture_authorized','assistant.turn_authorized')
           AND at>=start AND at<end AND json_extract(command,'$.own_key') IS NOT 1
         UNION ALL
         SELECT a.actor, a.kind='assistant.turn_authorized',
                coalesce(json_type(a.command,'$.operation.photos'),
                         json_type(a.command,'$.operation.subjects')) IS NOT NULL,
                json_extract(f.command,'$.outcome'), json_extract(f.command,'$.usage')
         FROM bounds CROSS JOIN audit_log f
         JOIN audit_log a ON a.seq=json_extract(f.command,'$.authorization')
         WHERE f.kind IN ('catalog.capture_finished','assistant.turn_finished')
           AND f.at>=start
           AND a.kind IN ('catalog.capture_authorized','assistant.turn_authorized')
           AND a.at>=start AND a.at<end
           AND a.actor=f.actor AND a.seq<f.seq
           AND json_extract(a.command,'$.own_key') IS NOT 1",
    )?;
    let mut rows = query.query([period.from.to_string(), period.until.to_string()])?;
    while let Some(row) = rows.next()? {
        let counted = match row.get::<_, Option<String>>(3)? {
            None => Counted::Authorized,
            Some(outcome) => Counted::Finished {
                outcome,
                // Decode directly into u64 to keep large provider values exact.
                usage: row
                    .get::<_, Option<String>>(4)?
                    .map(|raw| serde_json::from_str(&raw))
                    .transpose()?,
            },
        };
        let function = match (row.get(1)?, row.get(2)?) {
            (true, _) => AiFunction::Conversation,
            (false, true) => AiFunction::Photos,
            (false, false) => AiFunction::Suggestions,
        };
        add(row.get(0)?, function, counted);
    }
    Ok(())
}

fn on(db: &rusqlite::Connection, day: Day) -> Result<DailyUsage, StoreError> {
    let mut total = DailyUsage::default();
    each(db, day, |_, function, counted| match counted {
        Counted::Authorized => match function {
            AiFunction::Conversation => total.questions += 1,
            AiFunction::Photos => total.photos += 1,
            AiFunction::Suggestions => total.suggestions += 1,
        },
        Counted::Finished { outcome, usage } => {
            total.finished += 1;
            match outcome.as_str() {
                "failed" => total.failed += 1,
                "not_sent" => total.not_sent += 1,
                _ => {}
            }
            if let Some(usage) = usage {
                total.reported += 1;
                total.input_tokens += usage.input();
                total.cached_tokens += usage.cached();
                total.output_tokens += u128::from(usage.output_tokens);
            }
        }
    })?;
    Ok(total)
}

fn by_person(db: &rusqlite::Connection, period: Day) -> Result<Vec<PersonUsage>, StoreError> {
    // With each line, how many of its attempts sent nothing.
    let mut lines: BTreeMap<(i64, AiFunction), (PersonUsage, u64)> = BTreeMap::new();
    each(db, period, |actor, function, counted| {
        let (line, not_sent) = lines.entry((actor, function)).or_insert_with(|| {
            let line = PersonUsage {
                login: None,
                function,
                exchanges: 0,
                failed: 0,
                reported: 0,
                input_tokens: 0,
                cached_tokens: 0,
                output_tokens: 0,
            };
            (line, 0)
        });
        match counted {
            Counted::Authorized => line.exchanges += 1,
            Counted::Finished { outcome, usage } => {
                match outcome.as_str() {
                    "failed" => line.failed += 1,
                    "not_sent" => *not_sent += 1,
                    _ => {}
                }
                if let Some(usage) = usage {
                    line.reported += 1;
                    line.input_tokens += usage.input();
                    line.cached_tokens += usage.cached();
                    line.output_tokens += u128::from(usage.output_tokens);
                }
            }
        }
    })?;
    let mut login = db.prepare_cached("SELECT login FROM staff_accounts WHERE id=?1")?;
    let mut named = Vec::new();
    for ((actor, _), (mut line, not_sent)) in lines {
        line.exchanges = line.exchanges.saturating_sub(not_sent);
        if line.exchanges > 0 {
            line.login = login.query_row([actor], |row| row.get(0)).optional()?;
            named.push(line);
        }
    }
    // Accounts that no longer exist go last.
    named.sort_by(|a, b| {
        (a.login.is_none(), &a.login, a.function).cmp(&(b.login.is_none(), &b.login, b.function))
    });
    Ok(named)
}

impl CaptureSettings for ElzevirStore {
    fn daily_usage(&self, day: Day) -> Result<Option<DailyUsage>, SettingsError> {
        self.readers()
            .read(|db| on(db, day))
            .map(Some)
            .map_err(|_| SettingsError::Unavailable)
    }

    fn usage_by_person(&self, period: Day) -> Result<Vec<PersonUsage>, SettingsError> {
        self.readers()
            .read(|db| by_person(db, period))
            .map_err(|_| SettingsError::Unavailable)
    }

    fn selection(&self) -> Result<Selection, SettingsError> {
        self.readers()
            .read(|db| {
                db.query_row(
                    "SELECT revision,profile FROM capture_settings WHERE id=1",
                    [],
                    |r| {
                        Ok(Selection {
                            revision: r.get(0)?,
                            profile: r.get(1)?,
                        })
                    },
                )
                .map_err(StoreError::from)
            })
            .map_err(|_| SettingsError::Unavailable)
    }

    fn select(&self, actor: StaffId, choice: Selection) -> Result<(), SettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::SelectCapture(choice))
            .map_err(|_| SettingsError::Unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::CaptureSettings) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(SettingsError::Denied)
            }
            Err(CommandFailed::Rejected(WriteRefusal::CaptureSettingsConflict)) => {
                Err(SettingsError::Stale)
            }
            _ => Err(SettingsError::Unavailable),
        }
    }
}
