// SPDX-License-Identifier: GPL-3.0-or-later
//! Authorization and accounting use separate short writer transactions.

use elzevir_app::ai_center::AiLimits;
use elzevir_app::assistant::audit::TurnEvent;
use elzevir_app::capture_usage::{Allowance, DailyLimit, Event, LimitOf};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};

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
        self.audit_use(
            actor,
            WriteCommand::CaptureUsage(institution, Box::new(event)),
        )
    }

    /// Commit one phase of a turn of the assistant from a blocking context.
    ///
    /// # Errors
    /// As [`Self::audit_capture`].
    pub fn audit_turn(
        &self,
        actor: StaffId,
        institution: [u8; 16],
        event: TurnEvent,
    ) -> Result<i64, Failed> {
        self.audit_use(
            actor,
            WriteCommand::AssistantTurn(institution, Box::new(event)),
        )
    }

    fn audit_use(&self, actor: StaffId, command: WriteCommand) -> Result<i64, Failed> {
        let pending = self
            .submit_as(actor.0, command)
            .map_err(|error| StoreError::Thread(error.to_string()))?;
        match pending.wait()? {
            WriteOutput::CaptureUsage(seq) => Ok(seq),
            _ => Err(StoreError::Thread("unexpected audit result of a use of AI".into()).into()),
        }
    }
}

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    institution: [u8; 16],
    event: &Event,
) -> Result<WriteOutput, Failed> {
    let actor = crate::capture_confirmation::check_scope(tx, institution)?;
    if let Event::Authorized { allowance, .. } = event {
        check_allowance(tx, actor, *allowance)?;
    }
    if let Event::Finished { authorization, .. } = event {
        check_open(tx, actor, *authorization, CAPTURE)?;
    }
    Ok(WriteOutput::CaptureUsage(tx.audit_seq()))
}

/// Commits one phase of a turn of the assistant (assistant.md, section 10.1).
pub(crate) fn apply_turn(
    tx: &WriteTx<'_>,
    institution: [u8; 16],
    event: &TurnEvent,
) -> Result<WriteOutput, Failed> {
    // The writer has already checked the permission of an existing account.
    crate::ai_settings::staff_account(tx, Permission::Assistant)?;
    let actor = crate::capture_confirmation::check_scope(tx, institution)?;
    match event {
        TurnEvent::Authorized { allowance, .. } => check_allowance(tx, actor, *allowance)?,
        TurnEvent::Finished { authorization, .. } => {
            check_open(tx, actor, *authorization, TURN)?;
        }
    }
    Ok(WriteOutput::CaptureUsage(tx.audit_seq()))
}

/// The kinds that open and close one use.
const CAPTURE: [&str; 2] = ["catalog.capture_authorized", "catalog.capture_finished"];
const TURN: [&str; 2] = ["assistant.turn_authorized", "assistant.turn_finished"];

/// Refuses an end without its beginning, by another operator, or repeated.
fn check_open(
    tx: &WriteTx<'_>,
    actor: i64,
    authorization: i64,
    [authorized, finished]: [&str; 2],
) -> Result<(), Failed> {
    // The writer already inserted the current event inside the savepoint.
    // Seek the authorization by primary key, then only this actor's intervening rows.
    let available: bool = tx
        .connection()
        .query_row(
            "SELECT EXISTS (
                SELECT 1 FROM audit_log
                WHERE seq=?1 AND actor=?2 AND kind=?4
                AND NOT EXISTS (
                    SELECT 1 FROM audit_log INDEXED BY audit_by_actor
                    WHERE actor=?2 AND seq>?1 AND seq<?3 AND kind=?5
                      AND json_extract(command,'$.authorization')=?1
                )
            )",
            (authorization, actor, tx.audit_seq(), authorized, finished),
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if available {
        Ok(())
    } else {
        Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict))
    }
}

/// Refuses a request beyond the day's limits. The savepoint already holds the row of this
/// authorization, which the refusal rolls back.
fn check_allowance(tx: &WriteTx<'_>, actor: i64, allowance: Allowance) -> Result<(), Failed> {
    let AiLimits {
        institution,
        operator,
    } = allowance.limits;
    if institution.is_none() && operator.is_none() {
        return Ok(());
    }
    // A queue can carry the row past midnight, so the day has no upper end here: the row
    // counts against the day the request belongs to. What sent nothing gives its slot back.
    let (all, own): (i64, i64) = tx
        .connection()
        .prepare_cached(
            "SELECT count(*), count(*) FILTER (WHERE actor=?2) FROM (
                 SELECT seq, actor FROM audit_log
                 WHERE kind IN ('catalog.capture_authorized','assistant.turn_authorized')
                   AND at>=?1 AND json_extract(command,'$.own_key') IS NOT 1
                 EXCEPT
                 SELECT a.seq, a.actor FROM audit_log f
                 JOIN audit_log a ON a.seq=json_extract(f.command,'$.authorization')
                 WHERE f.kind IN ('catalog.capture_finished','assistant.turn_finished')
                   AND f.at>=?1
                   AND json_extract(f.command,'$.outcome')='not_sent')",
        )
        .and_then(|mut count| {
            count.query_row((allowance.day.from.to_string(), actor), |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        })
        .map_err(StoreError::from)?;
    for (of, used, limit) in [
        (LimitOf::Operator, own, operator),
        (LimitOf::Institution, all, institution),
    ] {
        if let Some(limit) = limit
            && used > i64::from(limit)
        {
            return Err(CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit(
                DailyLimit { of, limit },
            )));
        }
    }
    Ok(())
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
