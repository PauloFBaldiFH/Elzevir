// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library decides about the works that were sent
//! (docs/specs/repository/academic-output.md, section 6).

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::repository::{
    DepositId, Edit, Embargo, FileAccess, FileDescription, FileRole, RepositoryAction,
    RepositoryCommand, TermsMark, Upload, VersionRef,
};
use elzevir_app::submissions::review::{
    Approval, Decision, FILES_DAYS, PER_PAGE, Received, ReceivedRow, ReceivedWork, ReviewAction,
    ReviewCommand, ReviewError, ReviewRefusal, SubmissionReview, Verdict, answer, problems, record,
    waits,
};
use elzevir_app::submissions::{
    SentRole, SentWork, Submission, SubmissionError, SubmissionId, SubmissionState,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::work_notices::WorkNotice;
use jiff::civil::Date;
use jiff::{ToSpan as _, Zoned};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::notices::Says;
use super::{Checked, read, storage, text};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

fn refused(refusal: ReviewRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ReviewSubmission(refusal))
}

/// Applies what who decides does with a work.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ReviewCommand) -> Checked<WriteOutput> {
    let c = tx.connection();
    let (author, id) = (command.author, command.id);
    let work = read::one(c, author, id)
        .map_err(storage)?
        .filter(|work| work.state != SubmissionState::Draft)
        .ok_or_else(|| refused(ReviewRefusal::Unknown))?;
    if matches!(command.action, ReviewAction::Open) {
        // Nothing changes: the line of the log is what was asked for.
        return Ok(WriteOutput::Reviewed(None));
    }
    waits(work.state).map_err(refused)?;
    if work.version != command.version {
        return Err(refused(ReviewRefusal::Changed));
    }
    if own(c, command.actor.id().0, author).map_err(storage)? {
        return Err(refused(ReviewRefusal::Own));
    }
    let (verdict, words, approval) = match &command.action {
        ReviewAction::Open => return Ok(WriteOutput::Reviewed(None)),
        ReviewAction::Approve(approval) => (
            Verdict::Approved,
            answer(&approval.words, false),
            Some(approval),
        ),
        ReviewAction::Correct(words) => (Verdict::ToCorrect, answer(words, true), None),
        ReviewAction::Refuse(words) => (Verdict::Refused, answer(words, true), None),
    };
    let words = words.map_err(refused)?;
    let mut changed = None;
    let mut became = None;
    if let Some(approval) = approval {
        became = Some(approve(tx, command, &work, approval)?);
        if approval.work != work.work {
            changed = Some(text(&approval.work)?);
        }
    }
    c.execute(
        "INSERT INTO submission_decisions
                (submission_id, verdict, words, staff_id, decided_at, changed, deposit_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id.0,
            verdict.state().code(),
            words,
            command.actor.id().0,
            command.at.as_second(),
            changed,
            approval.map(|approval| approval.deposit.0.to_be_bytes()),
        ],
    )
    .map_err(storage)?;
    c.execute(
        "UPDATE submissions SET state = ?2 WHERE id = ?1",
        params![id.0, verdict.state().code()],
    )
    .map_err(storage)?;
    super::touch(c, id, command.at)?;
    tell(tx, command, verdict, &words)?;
    if approval.is_some() {
        // The deposit has them now.
        c.execute(
            "DELETE FROM submission_files WHERE submission_id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    }
    Ok(WriteOutput::Reviewed(became))
}

/// Tells the author what was decided, in the words written for them, and when an approved work
/// opens to the public.
fn tell(
    tx: &WriteTx<'_>,
    command: &ReviewCommand,
    verdict: Verdict,
    words: &str,
) -> Result<(), StoreError> {
    let notice = match verdict {
        Verdict::Approved => WorkNotice::Approved,
        Verdict::ToCorrect => WorkNotice::ToCorrect,
        Verdict::Refused => WorkNotice::Refused,
    };
    let opens = match &command.action {
        ReviewAction::Approve(approval) => {
            (approval.work.embargo.as_ref()).and_then(|embargo| embargo.last_day.tomorrow().ok())
        }
        ReviewAction::Open | ReviewAction::Correct(_) | ReviewAction::Refuse(_) => None,
    };
    super::notices::tell(tx, command.id, notice, Says { words, opens })
}

/// Whether the account `staff` is of who `patron` is: the same person signs in with both by
/// the institution's sign-in (item 29).
fn own(c: &Connection, staff: i64, patron: PatronId) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM staff_sign_in_links s
             JOIN patron_sign_in_links p ON p.provider_id = s.provider_id
                                        AND p.subject = s.subject
             WHERE s.staff_id = ?1 AND p.patron_id = ?2)",
        params![staff, patron.0],
        |row| row.get(0),
    )
}

/// Makes the record, unless it goes to one of the catalog, and the deposit with its files,
/// its licence and its embargo, all in this transaction (item 25).
fn approve(
    tx: &WriteTx<'_>,
    command: &ReviewCommand,
    sent: &Submission,
    approval: &Approval,
) -> Checked<InstanceId> {
    let missing = problems(&approval.work, command.today);
    if !missing.is_empty() {
        return Err(refused(ReviewRefusal::Work(missing)));
    }
    let instance = match approval.record {
        Some(instance) => instance,
        None => add_record(tx, approval)?,
    };
    let act = |action| deposit(tx, command, action);
    act(RepositoryAction::Draft(approval.deposit, instance))?;
    let edit = |edit| act(RepositoryAction::Edit(approval.deposit, edit));
    let mut main = None;
    for file in &sent.files {
        let keys = approval
            .files
            .iter()
            .find(|keys| keys.of == file.id)
            .ok_or_else(|| refused(ReviewRefusal::Changed))?;
        let role = match file.role {
            SentRole::Main => FileRole::Primary,
            SentRole::Supplement => FileRole::Supplement,
        };
        edit(Edit::AddFile(FileDescription {
            id: keys.file,
            label: file.name.clone(),
            role,
            access: FileAccess::Public,
        }))?;
        act(RepositoryAction::Version(
            Upload {
                operation: keys.operation,
                deposit: approval.deposit,
                file: keys.file,
                expected_current_seq: None,
                display_name: file.name.clone(),
                media_type: file.media_type.clone(),
            },
            file.object,
        ))?;
        if role == FileRole::Primary {
            main = Some(keys.file);
        }
    }
    edit(Edit::Licence(approval.work.licence(), TermsMark::default()))?;
    let embargo = approval.work.embargo.as_ref().and_then(|asked| {
        Some(Embargo {
            last_day: asked.last_day,
            reason: asked.reason()?,
            shows_record: approval.shows_record,
        })
    });
    match (embargo, main) {
        (Some(embargo), _) => edit(Edit::SetEmbargo(embargo, None))?,
        (None, Some(file)) => edit(Edit::Publish(VersionRef {
            deposit: approval.deposit,
            file,
            seq: 1,
        }))?,
        (None, None) => return Err(refused(ReviewRefusal::Changed)),
    }
    Ok(instance)
}

fn add_record(tx: &WriteTx<'_>, approval: &Approval) -> Checked<InstanceId> {
    let record = record(&approval.work, &approval.kind)
        .map_err(|errors| refused(ReviewRefusal::Catalog(errors)))?;
    let command = CatalogCommand::AddRecord(Box::new(record));
    match crate::catalog::apply(tx, &command)? {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => Ok(instance),
        _ => Err(StoreError::Thread("unexpected catalog creation result".into()).into()),
    }
}

/// One step of the deposit, as the desk of the repository takes it.
fn deposit(tx: &WriteTx<'_>, command: &ReviewCommand, action: RepositoryAction) -> Checked<()> {
    let step = RepositoryCommand {
        actor: command.actor,
        at: command.at.as_second(),
        action,
    };
    match crate::repository::dispatch(tx, &step) {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Repository(refusal))) => {
            Err(refused(ReviewRefusal::Repository(refusal)))
        }
        Err(other) => Err(other),
    }
}

/// The daily run: forgets the files of what was refused or taken back [`FILES_DAYS`] ago
/// (item 27). The storage gives the room back at its maintenance.
pub(crate) fn forget_files(c: &Connection, today: Date) -> rusqlite::Result<usize> {
    let Ok(before) = today
        .checked_sub(FILES_DAYS.days())
        .and_then(|day| day.to_zoned(jiff::tz::TimeZone::UTC))
    else {
        // Before the first day of the calendar nothing was sent.
        return Ok(0);
    };
    c.execute(
        "DELETE FROM submission_files WHERE submission_id IN (
             SELECT id FROM submissions
             WHERE state IN ('refused', 'withdrawn') AND changed_at < ?1)",
        [before.timestamp().as_second()],
    )
}

/// The decisions about the work `id`, the last first.
fn decided(c: &Connection, id: SubmissionId) -> rusqlite::Result<Vec<Decision>> {
    c.prepare_cached(
        "SELECT d.verdict, d.words, a.login, d.decided_at, d.changed, r.instance_id, r.id,
                r.instance_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM opac_hidden_instances h WHERE h.id = r.instance_id)
         FROM submission_decisions d
         LEFT JOIN staff_accounts a ON a.id = d.staff_id
         LEFT JOIN repo_deposits r ON r.id = d.deposit_id
         WHERE d.submission_id = ?1 ORDER BY d.id DESC",
    )?
    .query_map([id.0], |row| {
        let code: String = row.get(0)?;
        let changed: Option<String> = row.get(4)?;
        Ok(Decision {
            verdict: Verdict::ALL
                .into_iter()
                .find(|verdict| verdict.state().code() == code)
                .ok_or(rusqlite::Error::InvalidQuery)?,
            words: row.get(1)?,
            by: row.get(2)?,
            at: read::moment(row, 3)?,
            changed: changed
                .map(|work| {
                    serde_json::from_str::<SentWork>(&work)
                        .map_err(|error| read::unreadable(4, error))
                })
                .transpose()?,
            record: row.get::<_, Option<i64>>(5)?.map(InstanceId),
            deposit: row
                .get::<_, Option<[u8; 16]>>(6)?
                .map(|id| DepositId(u128::from_be_bytes(id))),
            shows: row.get(7)?,
        })
    })?
    .collect()
}

fn received(c: &Connection, all: bool, page: u32) -> rusqlite::Result<Received> {
    let which = if all {
        "s.state <> 'draft'"
    } else {
        "s.state = 'waiting'"
    };
    let total: i64 = c.query_row(
        &format!("SELECT count(*) FROM submissions s WHERE {which}"),
        [],
        |row| row.get(0),
    )?;
    let rows = c
        .prepare_cached(&format!(
            "SELECT s.id, s.state, s.work, s.sent_on,
                    EXISTS (SELECT 1 FROM submission_decisions d WHERE d.submission_id = s.id)
             FROM submissions s WHERE {which}
             ORDER BY s.sent_on, s.id LIMIT ?1 OFFSET ?2"
        ))?
        .query_map(
            params![PER_PAGE, i64::from(page) * i64::from(PER_PAGE)],
            |row| {
                let (state, work): (String, String) = (row.get(1)?, row.get(2)?);
                let day: String = row.get(3)?;
                Ok(ReceivedRow {
                    id: SubmissionId(row.get(0)?),
                    state: SubmissionState::from_code(&state)
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    work: serde_json::from_str(&work)
                        .map_err(|error| read::unreadable(2, error))?,
                    sent_on: day.parse().map_err(|error| read::unreadable(3, error))?,
                    again: row.get(4)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Received {
        rows,
        total: u64::try_from(total).unwrap_or(0),
    })
}

/// The work `id`, once sent, as the account `staff` sees it.
fn opened(c: &Connection, staff: i64, id: SubmissionId) -> rusqlite::Result<Option<ReceivedWork>> {
    let found = c
        .prepare_cached(
            "SELECT p.id, trim(coalesce(p.first_name, '') || ' ' || p.surname), p.cardnumber
             FROM submissions s JOIN patrons p ON p.id = s.patron_id
             WHERE s.id = ?1 AND s.state <> 'draft'",
        )?
        .query_row([id.0], |row| {
            Ok((PatronId(row.get(0)?), row.get(1)?, row.get(2)?))
        })
        .optional()?;
    let Some((author, author_name, author_card)) = found else {
        return Ok(None);
    };
    let Some(submission) = read::one(c, author, id)? else {
        return Ok(None);
    };
    Ok(Some(ReceivedWork {
        submission,
        author,
        author_name,
        author_card,
        decisions: decided(c, id)?,
        own: own(c, staff, author)?,
    }))
}

fn unavailable(error: &impl std::fmt::Display) -> ReviewError {
    ReviewError::Unavailable(error.to_string())
}

impl SubmissionReview for ElzevirStore {
    fn received(&self, all: bool, page: u32) -> Result<Received, ReviewError> {
        self.readers()
            .read(|c| received(c, all, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn open_received(
        &self,
        actor: elzevir_app::repository::Operator,
        id: SubmissionId,
        now: &Zoned,
    ) -> Result<Option<ReceivedWork>, ReviewError> {
        let found = self
            .readers()
            .read(|c| opened(c, actor.id().0, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))?;
        let Some(found) = found else {
            return Ok(None);
        };
        // On record before it is shown.
        self.decide(ReviewCommand {
            actor,
            id,
            author: found.author,
            version: found.submission.version,
            action: ReviewAction::Open,
            at: now.timestamp(),
            today: now.date(),
        })?;
        Ok(Some(found))
    }

    fn decide(&self, command: ReviewCommand) -> Result<Option<InstanceId>, ReviewError> {
        let pending = self
            .submit_as(
                command.actor.id().0,
                WriteCommand::ReviewSubmission(Box::new(command)),
            )
            .map_err(|error| match error {
                SubmitError::Busy | SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Reviewed(record)) => Ok(record),
            Err(CommandFailed::Rejected(WriteRefusal::ReviewSubmission(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(ReviewError::Denied),
            Ok(_) => Err(ReviewError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(failure) => Err(unavailable(&failure)),
        }
    }

    fn decisions(
        &self,
        patron: PatronId,
        id: SubmissionId,
    ) -> Result<Vec<Decision>, SubmissionError> {
        self.readers()
            .read(|c| match read::one(c, patron, id)? {
                Some(_) => decided(c, id),
                None => Ok(Vec::new()),
            })
            .map_err(|error: rusqlite::Error| super::unavailable(&error))
    }
}
