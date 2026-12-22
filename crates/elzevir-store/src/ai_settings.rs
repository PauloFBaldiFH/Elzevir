// SPDX-License-Identifier: GPL-3.0-or-later
//! A single selection per institution, committed with its content-free audit event.

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};
use elzevir_app::ai_settings::{CaptureSettings, DailyUsage, Selection, SettingsError};
use elzevir_app::capture_usage::Day;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};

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
    staff_account(tx, Permission::OpacAppearance)?;
    let db = tx.connection();
    if db.execute(
        "UPDATE capture_settings SET profile=?1, revision=revision+1 WHERE id=1 AND revision=?2",
        (&choice.profile, choice.revision),
    ).map_err(StoreError::from)? != 1 {
        return Err(CommandFailed::Rejected(WriteRefusal::CaptureSettingsConflict));
    }
    Ok(WriteOutput::CaptureSettings)
}

// Use the existing (kind, at) index twice and look up each authorization by
// primary key. Stream one day in a single snapshot without grouping by actor.
fn on(db: &rusqlite::Connection, day: Day) -> Result<DailyUsage, StoreError> {
    let mut query = db.prepare_cached(
        "WITH bounds AS MATERIALIZED (SELECT ?1 AS start, ?2 AS end)
         SELECT json_type(command,'$.operation.photos') IS NOT NULL, NULL, NULL
         FROM bounds CROSS JOIN audit_log
         WHERE kind='catalog.capture_authorized' AND at>=start AND at<end
         UNION ALL
         SELECT NULL, json_extract(f.command,'$.outcome'), json_extract(f.command,'$.usage')
         FROM bounds CROSS JOIN audit_log f
         JOIN audit_log a ON a.seq=json_extract(f.command,'$.authorization')
         WHERE f.kind='catalog.capture_finished' AND f.at>=start
           AND a.kind='catalog.capture_authorized' AND a.at>=start AND a.at<end
           AND a.actor=f.actor AND a.seq<f.seq",
    )?;
    let mut rows = query.query([day.from.to_string(), day.until.to_string()])?;
    let mut total = DailyUsage::default();
    while let Some(row) = rows.next()? {
        match row.get::<_, Option<bool>>(0)? {
            Some(true) => total.photos += 1,
            Some(false) => total.suggestions += 1,
            None => {
                total.finished += 1;
                match row.get::<_, String>(1)?.as_str() {
                    "failed" => total.failed += 1,
                    "not_sent" => total.not_sent += 1,
                    _ => {}
                }
                if let Some(raw) = row.get::<_, Option<String>>(2)? {
                    // Decode directly into u64 to keep large provider values exact.
                    let usage: elzevir_app::capture_usage::ReportedUsage =
                        serde_json::from_str(&raw)?;
                    total.reported += 1;
                    total.input_tokens += u128::from(usage.input_tokens);
                    total.output_tokens += u128::from(usage.output_tokens);
                }
            }
        }
    }
    Ok(total)
}

impl CaptureSettings for ElzevirStore {
    fn daily_usage(&self, day: Day) -> Result<Option<DailyUsage>, SettingsError> {
        self.readers()
            .read(|db| on(db, day))
            .map(Some)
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
