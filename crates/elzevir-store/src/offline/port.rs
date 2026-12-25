// SPDX-License-Identifier: GPL-3.0-or-later
//! The port of the offline desks: one command a line, in order of time.

use elzevir_app::loans::LoanId;
use elzevir_app::offline::{
    ActKind, AppliedLines, ApplyLine, LineDecision, LineResult, LineState, OfflineCommand,
    OfflineDesk, OfflineError, OfflineFileId, OfflineLineId, OfflineLineView, OfflineOutput,
    OfflineRefusal, PassedRule, ReceivedFile, SentFile, WaitReason, joined, split,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{WriteCommand, WriteOutput, WriteRefusal};
use crate::{CommandFailed, ElzevirStore, SubmitError};

const COLUMNS: &str =
    "id, file_id, branch_id, made_at, act, coalesce(card, ''), barcode, amount, state, waits,
                       passed, patron_id, item_id, loan_id, reason";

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
    })
}

fn one(connection: &Connection, line: OfflineLineId) -> rusqlite::Result<Option<OfflineLineView>> {
    connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM offline_lines WHERE id = ?1"
        ))?
        .query_row([line.0], view)
        .optional()
}

fn page(
    connection: &Connection,
    states: &[LineState],
    offset: usize,
    most: usize,
) -> rusqlite::Result<(Vec<OfflineLineView>, usize)> {
    // The names are ours and hold no comma.
    let states = format!(",{},", joined(states, LineState::as_str));
    let lines = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM offline_lines WHERE instr(?1, ',' || state || ',') > 0
             ORDER BY made_at, id LIMIT ?2 OFFSET ?3"
        ))?
        .query_map(
            params![
                states,
                i64::try_from(most).unwrap_or(i64::MAX),
                i64::try_from(offset).unwrap_or(i64::MAX)
            ],
            view,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let total: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM offline_lines WHERE instr(?1, ',' || state || ',') > 0",
        )?
        .query_row([states], |row| row.get(0))?;
    Ok((lines, usize::try_from(total).unwrap_or(0)))
}

fn unavailable(error: impl std::fmt::Display) -> OfflineError {
    OfflineError::Unavailable(error.to_string())
}

impl ElzevirStore {
    fn send_offline(
        &self,
        actor: StaffId,
        command: OfflineCommand,
    ) -> Result<OfflineOutput, OfflineError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Offline(command))
            .map_err(|error| match error {
                SubmitError::Busy => OfflineError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Offline(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Offline(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(OfflineError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }

    fn apply_line(&self, actor: StaffId, asked: ApplyLine) -> Result<LineResult, OfflineError> {
        match self.send_offline(actor, OfflineCommand::Apply(Box::new(asked)))? {
            OfflineOutput::Line(result) => Ok(result),
            _ => Err(unavailable("another command's answer")),
        }
    }
}

/// The command that applies `line` as the file has it, at `now`.
fn asked(line: OfflineLineView, now: &Zoned) -> Result<ApplyLine, OfflineError> {
    Ok(ApplyLine {
        line: line.id,
        act: line.act,
        desk: line.branch,
        // The file does not say its time zone: it is the library's (item 12).
        moment: line
            .made_at
            .to_zoned(now.time_zone().clone())
            .map_err(unavailable)?,
        barcode: line.barcode,
        amount: line.amount,
        card: None,
        accepted: Vec::new(),
        at: now.clone(),
    })
}

impl OfflineDesk for ElzevirStore {
    fn receive(&self, actor: StaffId, file: SentFile) -> Result<ReceivedFile, OfflineError> {
        match self.send_offline(actor, OfflineCommand::Receive(Box::new(file)))? {
            OfflineOutput::Received(received) => Ok(received),
            _ => Err(unavailable("another command's answer")),
        }
    }

    fn apply_received(
        &self,
        actor: StaffId,
        now: &Zoned,
        most: usize,
    ) -> Result<AppliedLines, OfflineError> {
        let (lines, total) = self.offline_lines(&[LineState::Received], 0, most)?;
        let mut done = AppliedLines {
            left: total,
            ..AppliedLines::default()
        };
        for line in lines {
            let result = self.apply_line(actor, asked(line, now)?)?;
            done.left = done.left.saturating_sub(1);
            if result.state == Some(LineState::Waiting) {
                done.waiting += 1;
            } else {
                done.settled += 1;
            }
        }
        Ok(done)
    }

    fn decide(
        &self,
        actor: StaffId,
        line: OfflineLineId,
        decision: LineDecision,
        now: &Zoned,
    ) -> Result<LineResult, OfflineError> {
        match decision {
            LineDecision::Discard { reason } => {
                let at = now.clone();
                self.send_offline(actor, OfflineCommand::Discard { line, reason, at })?;
                Ok(LineResult {
                    state: Some(LineState::Discarded),
                    ..LineResult::default()
                })
            }
            LineDecision::Apply {
                card,
                barcode,
                accepted,
            } => {
                let kept = self
                    .readers()
                    .read(|connection| one(connection, line))
                    .map_err(unavailable)?
                    .ok_or(OfflineRefusal::UnknownLine)?;
                if kept.state != LineState::Waiting {
                    return Err(OfflineRefusal::Settled.into());
                }
                let mut asked = asked(kept, now)?;
                asked.card = card;
                asked.accepted = accepted;
                if let Some(barcode) = barcode {
                    asked.barcode = barcode;
                }
                self.apply_line(actor, asked)
            }
        }
    }

    fn offline_lines(
        &self,
        states: &[LineState],
        offset: usize,
        most: usize,
    ) -> Result<(Vec<OfflineLineView>, usize), OfflineError> {
        self.readers()
            .read(|connection| page(connection, states, offset, most))
            .map_err(unavailable)
    }
}
