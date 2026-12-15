// SPDX-License-Identifier: GPL-3.0-or-later
//! Authorization and accounting use separate short writer transactions.

use elzevir_app::capture_usage::Event;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

impl ElzevirStore {
    /// Commit one phase from a blocking context. Dispatch or reveal only after success.
    ///
    /// # Errors
    /// Refuses missing grants, foreign scopes, stale or repeated completions and storage failures.
    pub fn audit_capture(
        &self,
        actor: StaffId,
        institution: [u8; 16],
        event: Event,
    ) -> Result<i64, Failed> {
        let command = WriteCommand::CaptureUsage(institution, Box::new(event));
        let pending = self
            .submit_as(actor.0, command)
            .map_err(|error| StoreError::Thread(error.to_string()))?;
        match pending.wait()? {
            WriteOutput::CaptureUsage(seq) => Ok(seq),
            _ => Err(StoreError::Thread("unexpected capture audit result".into()).into()),
        }
    }
}

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    institution: [u8; 16],
    event: &Event,
) -> Result<WriteOutput, Failed> {
    let actor = crate::capture_confirmation::check_scope(tx, institution)?;
    if let Event::Authorized { profile, .. } = event
        && let Some(limit) = profile.daily_limit()
    {
        // The current row already occupies a slot. Read its timestamp once so
        // crossing midnight cannot charge a different day. Rejection rolls it back.
        let exceeded: bool = tx
            .connection()
            .query_row(
                "SELECT EXISTS (
                SELECT 1 FROM audit_log
                WHERE kind='catalog.capture_authorized'
                  AND at >= date(current.at) AND at < date(current.at,'+1 day')
                LIMIT 1 OFFSET ?2
             ) FROM audit_log AS current WHERE current.seq=?1",
                (tx.audit_seq(), limit),
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        if exceeded {
            return Err(CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit));
        }
    }
    if let Event::Finished { authorization, .. } = event {
        // The writer already inserted the current event inside the savepoint.
        // Seek the authorization by primary key, then only this actor's intervening rows.
        let available: bool = tx
            .connection()
            .query_row(
                "SELECT EXISTS (
                SELECT 1 FROM audit_log
                WHERE seq=?1 AND actor=?2 AND kind='catalog.capture_authorized'
                AND NOT EXISTS (
                    SELECT 1 FROM audit_log INDEXED BY audit_by_actor
                    WHERE actor=?2 AND seq>?1 AND seq<?3
                      AND kind='catalog.capture_finished'
                      AND json_extract(command,'$.authorization')=?1
                )
            )",
                (*authorization, actor, tx.audit_seq()),
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        if !available {
            return Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict));
        }
    }
    Ok(WriteOutput::CaptureUsage(tx.audit_seq()))
}

impl elzevir_app::capture_usage::CaptureAudit for ElzevirStore {
    type Error = Failed;

    fn audit_capture(
        &self,
        actor: StaffId,
        institution: [u8; 16],
        event: Event,
    ) -> Result<i64, Failed> {
        self.audit_capture(actor, institution, event)
    }
}

/// Resolve at most two pairs of audit rows by primary key. The surrounding
/// confirmation has already checked this institution and the live operator.
pub(crate) fn verify_assistance(
    tx: &WriteTx<'_>,
    actor: StaffId,
    links: &elzevir_app::capture_confirmation::Assistance,
) -> Result<(), Failed> {
    for (completion, photo) in [(links.photograph, true), (links.suggestion, false)] {
        let Some(seq) = completion else { continue };
        let valid: bool = tx
            .connection()
            .query_row(
                "SELECT EXISTS (
                SELECT 1 FROM audit_log f
                JOIN audit_log a ON a.seq=json_extract(f.command,'$.authorization')
                WHERE f.seq=?1 AND f.kind='catalog.capture_finished'
                  AND f.actor=?2 AND a.actor=?2 AND a.seq<f.seq
                  AND a.kind='catalog.capture_authorized'
                  AND json_extract(f.command,'$.outcome')='proposed'
                  AND CASE WHEN ?3
                      THEN json_type(a.command,'$.operation.photos')='object'
                      ELSE json_extract(a.command,'$.operation')='suggest_gaps' END
            )",
                (seq, actor.0, photo),
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        if !valid {
            return Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict));
        }
    }
    Ok(())
}
