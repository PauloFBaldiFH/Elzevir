// SPDX-License-Identifier: GPL-3.0-or-later
//! The works authors send to the repository, on SQLite
//! (docs/specs/repository/academic-output.md, sections 4 and 5). Their bytes are in the
//! digital repository's storage, which asks here too before it forgets a file
//! (`repository::backup` and `MetadataStore::retains`).

mod columns;
pub(crate) mod notices;
mod read;
pub(crate) mod review;

pub(crate) use columns::add;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::modules::AcademicDepositsUse;
use elzevir_app::submissions::{
    AuthorStanding, DRAFT_DAYS, MAX_DRAFTS, MAX_SUPPLEMENTS, NewSentFile, SentRole, SentWork,
    Submission, SubmissionAction, SubmissionCommand, SubmissionError, SubmissionFileId,
    SubmissionId, SubmissionRefusal, SubmissionRegister, SubmissionState,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::work_notices::WorkNotice;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan as _};
use rusqlite::{Connection, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: SubmissionRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Submissions(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies what an author does with a work of theirs.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &SubmissionCommand) -> Checked<WriteOutput> {
    let c = tx.connection();
    let (patron, at) = (command.patron, command.at);
    let id = match &command.action {
        SubmissionAction::Begin(work) => begin(c, command, work)?,
        SubmissionAction::Write { id, version, work } => {
            changeable(c, patron, *id, Some(*version))?;
            c.execute(
                "UPDATE submissions SET work = ?2 WHERE id = ?1",
                params![id.0, text(work)?],
            )
            .map_err(storage)?;
            touch(c, *id, at)?;
            *id
        }
        SubmissionAction::Attach { id, file } => {
            let work = changeable(c, patron, *id, None)?;
            attach(c, &work, file, at)?;
            touch(c, *id, at)?;
            *id
        }
        SubmissionAction::Detach { id, file } => {
            changeable(c, patron, *id, None)?;
            detach(c, *id, *file)?;
            touch(c, *id, at)?;
            *id
        }
        SubmissionAction::Send {
            id,
            version,
            declaration,
            on,
        } => {
            may_send(c, patron, command.today)?;
            let work = changeable(c, patron, *id, Some(*version))?;
            if work.main_file().is_none() {
                return Err(refused(SubmissionRefusal::NoMainFile));
            }
            c.execute(
                "UPDATE submissions SET state = 'waiting', sent_on = coalesce(sent_on, ?2), declaration = ?3,
                        declared_at = ?4
                 WHERE id = ?1",
                params![id.0, on.to_string(), declaration, at.as_second()],
            )
            .map_err(storage)?;
            touch(c, *id, at)?;
            notices::tell(tx, *id, WorkNotice::Received, notices::Says::default())?;
            *id
        }
        SubmissionAction::Withdraw(id) => {
            let work = own(c, patron, *id)?;
            if !work.state.may_withdraw() {
                return Err(refused(SubmissionRefusal::NotNow(work.state)));
            }
            c.execute(
                "UPDATE submissions SET state = 'withdrawn' WHERE id = ?1",
                [id.0],
            )
            .map_err(storage)?;
            touch(c, *id, at)?;
            *id
        }
        SubmissionAction::Discard(id) => {
            let work = own(c, patron, *id)?;
            if !work.state.may_discard() {
                return Err(refused(SubmissionRefusal::NotNow(work.state)));
            }
            c.execute("DELETE FROM submissions WHERE id = ?1", [id.0])
                .map_err(storage)?;
            *id
        }
    };
    Ok(WriteOutput::Submission(id))
}

fn text(work: &SentWork) -> Checked<String> {
    serde_json::to_string(work).map_err(|error| StoreError::from(error).into())
}

fn begin(c: &Connection, command: &SubmissionCommand, work: &SentWork) -> Checked<SubmissionId> {
    may_send(c, command.patron, command.today)?;
    let drafts: i64 = c
        .query_row(
            "SELECT count(*) FROM submissions WHERE patron_id = ?1 AND state = 'draft'",
            [command.patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usize::try_from(drafts).is_ok_and(|drafts| drafts >= MAX_DRAFTS) {
        return Err(refused(SubmissionRefusal::TooManyDrafts));
    }
    c.execute(
        "INSERT INTO submissions (patron_id, state, work, changed_at)
         VALUES (?1, 'draft', ?2, ?3)",
        params![command.patron.0, text(work)?, command.at.as_second()],
    )
    .map_err(storage)?;
    Ok(SubmissionId(c.last_insert_rowid()))
}

/// Refuses who does not send works (item 14).
fn may_send(c: &Connection, patron: PatronId, today: Date) -> Checked<()> {
    match read::standing(c, patron, today).map_err(storage)? {
        None => Err(refused(SubmissionRefusal::Unknown)),
        Some(AuthorStanding { bar: Some(bar), .. }) => {
            Err(refused(SubmissionRefusal::MayNotSend(bar)))
        }
        Some(_) => Ok(()),
    }
}

/// The work `id`, which must be of `patron`.
fn own(c: &Connection, patron: PatronId, id: SubmissionId) -> Checked<Submission> {
    read::one(c, patron, id)
        .map_err(storage)?
        .ok_or_else(|| refused(SubmissionRefusal::Unknown))
}

/// The same, still being written, and as the page of its author had it.
fn changeable(
    c: &Connection,
    patron: PatronId,
    id: SubmissionId,
    version: Option<i64>,
) -> Checked<Submission> {
    let work = own(c, patron, id)?;
    if !work.state.may_change() {
        return Err(refused(SubmissionRefusal::NotNow(work.state)));
    }
    if version.is_some_and(|version| version != work.version) {
        return Err(refused(SubmissionRefusal::Changed));
    }
    Ok(work)
}

fn touch(c: &Connection, id: SubmissionId, at: Timestamp) -> Checked<()> {
    c.execute(
        "UPDATE submissions SET changed_at = ?2, row_version = row_version + 1 WHERE id = ?1",
        params![id.0, at.as_second()],
    )
    .map(drop)
    .map_err(storage)
}

fn attach(c: &Connection, work: &Submission, file: &NewSentFile, at: Timestamp) -> Checked<()> {
    match file.role {
        // Another main file takes the place of the one before.
        SentRole::Main => {
            c.execute(
                "DELETE FROM submission_files WHERE submission_id = ?1 AND role = 'main'",
                [work.id.0],
            )
            .map_err(storage)?;
        }
        SentRole::Supplement => {
            let kept = |one: &&_| {
                matches!(
                    one,
                    elzevir_app::submissions::SentFile {
                        role: SentRole::Supplement,
                        ..
                    }
                )
            };
            if work.files.iter().filter(kept).count() >= MAX_SUPPLEMENTS {
                return Err(refused(SubmissionRefusal::TooManySupplements));
            }
        }
    }
    let bytes = i64::try_from(file.object.bytes)
        .map_err(|_| storage(rusqlite::Error::IntegralValueOutOfRange(1, i64::MAX)))?;
    c.execute(
        "INSERT INTO repo_objects (sha256, bytes, created_at, last_verified_at, integrity)
         VALUES (?1, ?2, ?3, ?3, 'ok') ON CONFLICT (sha256) DO NOTHING",
        params![file.object.hash.0, bytes, at.as_second()],
    )
    .map_err(storage)?;
    c.execute(
        "INSERT INTO submission_files (submission_id, role, name, media_type, object_hash,
                                       added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            work.id.0,
            read::role_code(file.role),
            file.name,
            file.media_type,
            file.object.hash.0,
            at.as_second()
        ],
    )
    .map(drop)
    .map_err(storage)
}

fn detach(c: &Connection, id: SubmissionId, file: SubmissionFileId) -> Checked<()> {
    let gone = c
        .execute(
            "DELETE FROM submission_files WHERE id = ?1 AND submission_id = ?2",
            params![file.0, id.0],
        )
        .map_err(storage)?;
    if gone == 0 {
        return Err(refused(SubmissionRefusal::Unknown));
    }
    Ok(())
}

/// The daily run: throws away the drafts nobody touched for [`DRAFT_DAYS`] (item 18).
pub(crate) fn forget_drafts(c: &Connection, today: Date) -> rusqlite::Result<usize> {
    let Ok(before) = today
        .checked_sub(DRAFT_DAYS.days())
        .and_then(|day| day.to_zoned(jiff::tz::TimeZone::UTC))
    else {
        // Before the first day of the calendar there is no draft.
        return Ok(0);
    };
    c.execute(
        "DELETE FROM submissions WHERE state = 'draft' AND changed_at < ?1",
        [before.timestamp().as_second()],
    )
}

/// Applies [`elzevir_app::patrons::CategoryChange::SetSends`].
pub(crate) fn let_send(
    c: &Connection,
    category: elzevir_domain::patron::PatronCategoryId,
    allowed: bool,
) -> Checked<elzevir_app::patrons::PatronOutput> {
    let changed = c
        .execute(
            "UPDATE patron_categories SET sends_works = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, allowed],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(crate::patrons::refused(
            elzevir_app::patrons::PatronRefusal::UnknownCategory,
        ));
    }
    Ok(elzevir_app::patrons::PatronOutput::CategoryChanged(Some(
        category,
    )))
}

/// What the library keeps of the works sent, with whether the `repository` is on.
pub(crate) fn in_use(c: &Connection, repository: bool) -> rusqlite::Result<AcademicDepositsUse> {
    let count = |state: SubmissionState| {
        c.query_row(
            "SELECT count(*) FROM submissions WHERE state = ?1",
            [state.code()],
            |row| row.get::<_, i64>(0),
        )
        .map(|count| u64::try_from(count).unwrap_or(0))
    };
    Ok(AcademicDepositsUse {
        waiting: count(SubmissionState::Waiting)?,
        drafts: count(SubmissionState::Draft)?,
        repository,
    })
}

fn unavailable(error: &impl std::fmt::Display) -> SubmissionError {
    SubmissionError::Unavailable(error.to_string())
}

impl SubmissionRegister for ElzevirStore {
    fn standing(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<Option<AuthorStanding>, SubmissionError> {
        self.readers()
            .read(|c| read::standing(c, patron, today))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn own_works(&self, patron: PatronId) -> Result<Vec<Submission>, SubmissionError> {
        self.readers()
            .read(|c| read::all(c, patron))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn own_work(
        &self,
        patron: PatronId,
        id: SubmissionId,
    ) -> Result<Option<Submission>, SubmissionError> {
        self.readers()
            .read(|c| read::one(c, patron, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_works(&self, command: SubmissionCommand) -> Result<SubmissionId, SubmissionError> {
        let pending = self
            .submit(WriteCommand::Submissions(Box::new(command)))
            .map_err(|error| match error {
                SubmitError::Busy | SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Submission(id)) => Ok(id),
            Err(CommandFailed::Rejected(WriteRefusal::Submissions(refusal))) => Err(refusal.into()),
            Ok(_) => Err(SubmissionError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
