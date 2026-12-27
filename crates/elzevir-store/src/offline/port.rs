// SPDX-License-Identifier: GPL-3.0-or-later
//! The port of the offline desks: one command a line, in order of time.

use elzevir_app::offline::{
    AppliedLines, ApplyLine, LineDecision, LineNow, LineResult, LineState, LinesAsked,
    OfflineCommand, OfflineDesk, OfflineError, OfflineFileId, OfflineFileView, OfflineLineId,
    OfflineLineView, OfflineOutput, OfflineRefusal, ReceivedFile, SentFile,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::Connection;

use super::{WriteCommand, WriteOutput, WriteRefusal, pages};
use crate::{CommandFailed, ElzevirStore, SubmitError};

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

    /// What the library knows now of who and what `line` names.
    fn known_now(
        &self,
        connection: &Connection,
        line: &OfflineLineView,
        now: &Zoned,
    ) -> rusqlite::Result<LineNow> {
        let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
        pages::known_now(connection, line, (now.date(), &policy))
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
        branch: BranchId,
        now: &Zoned,
        most: usize,
    ) -> Result<AppliedLines, OfflineError> {
        let (lines, total) = self.offline_lines(LinesAsked {
            branch: Some(branch),
            file: None,
            states: &[LineState::Received],
            offset: 0,
            most,
        })?;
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
        let kept = self
            .readers()
            .read(|connection| pages::one(connection, line))
            .map_err(unavailable)?
            .ok_or(OfflineRefusal::UnknownLine)?;
        match decision {
            LineDecision::Discard { reason } => {
                let discard = OfflineCommand::Discard {
                    line,
                    desk: kept.branch,
                    reason,
                    at: now.clone(),
                };
                self.send_offline(actor, discard)?;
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
        asked: LinesAsked<'_>,
    ) -> Result<(Vec<OfflineLineView>, usize), OfflineError> {
        self.readers()
            .read(|connection| pages::lines(connection, asked))
            .map_err(unavailable)
    }

    fn offline_line(
        &self,
        line: OfflineLineId,
        now: &Zoned,
    ) -> Result<Option<(OfflineLineView, LineNow)>, OfflineError> {
        self.readers()
            .read(|connection| {
                pages::one(connection, line)?
                    .map(|line| -> Result<_, rusqlite::Error> {
                        let known = self.known_now(connection, &line, now)?;
                        Ok((line, known))
                    })
                    .transpose()
            })
            .map_err(unavailable)
    }

    fn next_waiting(&self, line: OfflineLineId) -> Result<Option<OfflineLineId>, OfflineError> {
        self.readers()
            .read(|connection| pages::next_waiting(connection, line))
            .map_err(unavailable)
    }

    fn offline_files(
        &self,
        branch: Option<BranchId>,
        offset: usize,
        most: usize,
    ) -> Result<(Vec<OfflineFileView>, usize), OfflineError> {
        self.readers()
            .read(|connection| pages::files(connection, branch, offset, most))
            .map_err(unavailable)
    }

    fn offline_file(&self, file: OfflineFileId) -> Result<Option<OfflineFileView>, OfflineError> {
        self.readers()
            .read(|connection| pages::file(connection, file))
            .map_err(unavailable)
    }

    fn was_received(&self, digest: &str) -> Result<bool, OfflineError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached("SELECT 1 FROM offline_files WHERE digest = ?1")?
                    .exists([digest])
            })
            .map_err(unavailable)
    }

    fn made_offline(&self, patron: PatronId) -> Result<Vec<(ItemId, String)>, OfflineError> {
        self.readers()
            .read(|connection| pages::made_offline(connection, patron))
            .map_err(unavailable)
    }
}
