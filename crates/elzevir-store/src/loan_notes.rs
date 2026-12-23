// SPDX-License-Identifier: GPL-3.0-or-later
//! The notes patrons write about their loans, on SQLite
//! (docs/specs/circulation/loan-notes.md).

use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loan_notes::{
    LoanNote, LoanNoteCommand, LoanNoteRefusal, LoanNotes, MOST_MARKED, NoteRead, NotedLoan,
    NotesAsk, NotesPage, PAGE, StaffNote, checked_note,
};
use elzevir_app::loans::LoanId;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::{Timestamp, Zoned};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::loan_desk::wait;
use crate::notice_destinations::{NewNotice, insert_notice};
use crate::{CommandFailed, ElzevirStore, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: LoanNoteRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::LoanNote(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// A loan of the patron, as writing its note needs it.
struct Loan {
    id: i64,
    /// The branch it was made at, with its e-mail address.
    branch: (i64, Option<String>),
    title: String,
    barcode: String,
    note: Option<LoanNote>,
}

/// The note in the two columns from `first` on.
fn note_at(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<LoanNote>> {
    let text: Option<String> = row.get(first)?;
    let at: Option<i64> = row.get(first + 1)?;
    Ok(text.zip(at).map(|(text, at)| LoanNote {
        text,
        at: moment(at),
    }))
}

/// The moment a note keeps, in milliseconds.
fn moment(at: i64) -> Timestamp {
    Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The patron's loan of `item`, unless it is used inside the library (item 3).
fn own_loan(
    connection: &Connection,
    patron: PatronId,
    item: ItemId,
) -> rusqlite::Result<Option<Loan>> {
    connection
        .prepare_cached(
            "SELECT l.id, l.branch_id, b.email, n.title, coalesce(i.barcode, ''), o.note,
                    o.noted_at
             FROM loans l
             JOIN items i ON i.id = l.item_id
             JOIN instances n ON n.id = i.instance_id
             JOIN branches b ON b.id = l.branch_id
             LEFT JOIN loan_notes o ON o.loan_id = l.id
             WHERE l.item_id = ?1 AND l.patron_id = ?2 AND l.on_site = 0",
        )?
        .query_row([item.0, patron.0], |row| {
            Ok(Loan {
                id: row.get(0)?,
                branch: (row.get(1)?, row.get(2)?),
                title: row.get(3)?,
                barcode: row.get(4)?,
                note: note_at(row, 5)?,
            })
        })
        .optional()
}

/// Applies a write on the notes inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    command: &LoanNoteCommand,
    policy: &CirculationPolicy,
) -> Applied {
    let output = match command {
        LoanNoteCommand::Write {
            patron,
            item,
            note,
            at,
        } => {
            if !policy.patron_loan_notes().value {
                return Err(refused(LoanNoteRefusal::Off));
            }
            let note = checked_note(note.as_deref().unwrap_or_default()).map_err(refused)?;
            let loan = own_loan(connection, *patron, *item)
                .map_err(storage)?
                .ok_or_else(|| refused(LoanNoteRefusal::NotTheirLoan))?;
            write(connection, (&loan, *patron, *item), note.as_deref(), at).map_err(storage)?;
            CirculationOutput::LoanNoteWritten {
                kept: note.is_some(),
            }
        }
        LoanNoteCommand::Mark { notes, seen } => {
            if notes.is_empty() {
                return Err(refused(LoanNoteRefusal::NoneChosen));
            }
            if notes.len() > MOST_MARKED {
                return Err(refused(LoanNoteRefusal::TooMany));
            }
            CirculationOutput::LoanNotesMarked {
                items: mark(connection, notes, *seen).map_err(storage)?,
            }
        }
    };
    Ok(WriteOutput::Circulation(output))
}

/// Saves the note and queues the message to the branch of the loan. The same text again
/// changes nothing (item 5).
///
/// Koha: `opac/opac-issue-note.pl` (`cud-issuenote`)
fn write(
    connection: &Connection,
    (loan, patron, item): (&Loan, PatronId, ItemId),
    note: Option<&str>,
    at: &Zoned,
) -> rusqlite::Result<()> {
    if loan.note.as_ref().map(|kept| kept.text.as_str()) == note {
        return Ok(());
    }
    let Some(note) = note else {
        connection.execute("DELETE FROM loan_notes WHERE loan_id = ?1", [loan.id])?;
        // The message that has not gone goes with it (item 9).
        connection.execute(
            "DELETE FROM notices WHERE status = 'pending' AND id IN (
                 SELECT notice_id FROM notice_loan_notes WHERE loan_id = ?1)",
            [loan.id],
        )?;
        return Ok(());
    };
    connection.execute(
        "INSERT INTO loan_notes (loan_id, item_id, branch_id, note, noted_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (loan_id) DO UPDATE
             SET note = excluded.note, noted_at = excluded.noted_at, seen = 0",
        params![
            loan.id,
            item.0,
            loan.branch.0,
            note,
            at.timestamp().as_millisecond()
        ],
    )?;
    let waits = connection.execute(
        "UPDATE notice_loan_notes SET note = ?2
         WHERE loan_id = ?1 AND notice_id IN (SELECT id FROM notices WHERE status = 'pending')",
        params![loan.id, note],
    )?;
    if waits > 0 {
        return Ok(());
    }
    let Some(to) = crate::hold_placed_notices::given(loan.branch.1.as_deref()) else {
        return Ok(());
    };
    let notice = NewNotice {
        patron,
        kind: NoticeTextKind::LoanNote.as_str(),
        branch: loan.branch.0,
        transport: Transport::Email,
        to: Some(to),
    };
    let queued = insert_notice(connection, &notice, at)?;
    connection
        .execute(
            "INSERT INTO notice_loan_notes (notice_id, loan_id, title, barcode, note)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![queued, loan.id, loan.title, loan.barcode, note],
        )
        .map(drop)
}

/// Marks each note whose text is still the one read; the Items of those marked. A note
/// seen after its loan ended goes (item 8).
///
/// Koha: `circ/checkout-notes.pl` (`cud-seen`, `cud-notseen`)
fn mark(connection: &Connection, notes: &[NoteRead], seen: bool) -> rusqlite::Result<Vec<ItemId>> {
    let mut marking = connection.prepare_cached(
        "UPDATE loan_notes SET seen = ?3 WHERE loan_id = ?1 AND noted_at = ?2 AND seen <> ?3
         RETURNING item_id",
    )?;
    let mut items = Vec::new();
    for note in notes {
        let marked = marking
            .query_row(
                params![note.loan.0, note.at.as_millisecond(), seen],
                |row| row.get(0),
            )
            .optional()?;
        items.extend(marked.map(ItemId));
    }
    connection.execute(
        "DELETE FROM loan_notes
         WHERE seen = 1 AND NOT EXISTS (SELECT 1 FROM loans WHERE id = loan_notes.loan_id)",
        [],
    )?;
    Ok(items)
}

/// The note of the loan, for the result of its check-in (item 7).
pub(crate) fn of_loan(connection: &Connection, loan: i64) -> rusqlite::Result<Option<LoanNote>> {
    let found = connection
        .prepare_cached("SELECT note, noted_at FROM loan_notes WHERE loan_id = ?1")?
        .query_row([loan], |row| note_at(row, 0))
        .optional()?;
    Ok(found.flatten())
}

/// The loan ends: a note the staff saw goes with it, and any other waits on the list
/// (item 8).
pub(crate) fn close(connection: &Connection, loan: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached("DELETE FROM loan_notes WHERE loan_id = ?1 AND seen = 1")?
        .execute([loan])
        .map(drop)
}

/// Deletes the notes nobody has seen of the ended loans that still name the patron, when the
/// patron is anonymized (item 14).
pub(crate) fn forget_patron(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    connection
        .execute(
            "DELETE FROM loan_notes
             WHERE loan_id IN (SELECT loan_id FROM returned_loans WHERE patron_id = ?1)",
            [patron.0],
        )
        .map(drop)
}

/// Which notes a list or a count takes: `?1` the seen ones as well, `?2` the branch.
const ASKED: &str = "(?1 OR o.seen = 0) AND (?2 IS NULL OR o.branch_id = ?2)";

/// How many notes nobody has seen, of the loans made at `branch` or anywhere (item 6).
pub(crate) fn unseen(connection: &Connection, branch: Option<BranchId>) -> rusqlite::Result<u64> {
    count(connection, false, branch)
}

fn count(connection: &Connection, all: bool, branch: Option<BranchId>) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached(&format!("SELECT count(*) FROM loan_notes o WHERE {ASKED}"))?
        .query_row(params![all, branch.map(|branch| branch.0)], |row| {
            row.get(0)
        })?;
    Ok(u64::try_from(found).unwrap_or(0))
}

fn page(connection: &Connection, ask: NotesAsk) -> rusqlite::Result<NotesPage> {
    let total = usize::try_from(count(connection, ask.all, ask.branch)?).unwrap_or(usize::MAX);
    let page = ask.page.clamp(1, total.div_ceil(PAGE).max(1));
    let mut statement = connection.prepare_cached(&format!(
        "SELECT o.loan_id, o.item_id, coalesce(i.barcode, ''), n.title, coalesce(b.name, ''),
                p.id, coalesce(p.preferred_name, p.first_name), p.surname, o.note, o.noted_at, o.seen
         FROM loan_notes o
         JOIN items i ON i.id = o.item_id
         JOIN instances n ON n.id = i.instance_id
         LEFT JOIN branches b ON b.id = o.branch_id
         LEFT JOIN loans l ON l.id = o.loan_id
         LEFT JOIN patrons p ON p.id = l.patron_id
         WHERE {ASKED}
         ORDER BY o.noted_at, o.loan_id LIMIT ?3 OFFSET ?4"
    ))?;
    let window = (
        i64::try_from(PAGE).unwrap_or(i64::MAX),
        i64::try_from((page - 1).saturating_mul(PAGE)).unwrap_or(i64::MAX),
    );
    let notes = statement
        .query_map(
            params![
                ask.all,
                ask.branch.map(|branch| branch.0),
                window.0,
                window.1
            ],
            |row| {
                let first: Option<String> = row.get(6)?;
                let surname: Option<String> = row.get(7)?;
                let name = surname.map(|surname| match first {
                    Some(first) => format!("{first} {surname}"),
                    None => surname,
                });
                Ok(StaffNote {
                    loan: LoanId(row.get(0)?),
                    item: ItemId(row.get(1)?),
                    barcode: row.get(2)?,
                    title: row.get(3)?,
                    branch: row.get(4)?,
                    patron: row.get::<_, Option<i64>>(5)?.map(PatronId).zip(name),
                    note: LoanNote {
                        text: row.get(8)?,
                        at: moment(row.get(9)?),
                    },
                    seen: row.get(10)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(NotesPage { notes, total, page })
}

fn unavailable(error: &dyn std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

impl ElzevirStore {
    fn takes_notes(&self, connection: &Connection) -> rusqlite::Result<bool> {
        let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
        Ok(policy.patron_loan_notes().value)
    }
}

impl LoanNotes for ElzevirStore {
    fn taken(&self) -> Result<bool, CirculationDeskError> {
        self.readers()
            .read(|c| self.takes_notes(c))
            .map_err(|error| unavailable(&error))
    }

    fn of_patron(&self, patron: PatronId) -> Result<Vec<(ItemId, LoanNote)>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT o.item_id, o.note, o.noted_at
                     FROM loan_notes o JOIN loans l ON l.id = o.loan_id
                     WHERE l.patron_id = ?1 ORDER BY o.loan_id",
                )?;
                statement
                    .query_map([patron.0], |row| {
                        let note = LoanNote {
                            text: row.get(1)?,
                            at: moment(row.get(2)?),
                        };
                        Ok((ItemId(row.get(0)?), note))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| unavailable(&error))
    }

    fn noted_loan(
        &self,
        patron: PatronId,
        item: ItemId,
    ) -> Result<Option<NotedLoan>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                if !self.takes_notes(c)? {
                    return Ok(None);
                }
                Ok(own_loan(c, patron, item)?.map(|loan| NotedLoan {
                    title: loan.title,
                    barcode: loan.barcode,
                    note: loan.note,
                }))
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn write_note(
        &self,
        patron: PatronId,
        item: ItemId,
        text: &str,
        at: Zoned,
    ) -> Result<bool, CirculationDeskError> {
        let note = checked_note(text).map_err(|refusal| {
            CirculationDeskError::Refused(CirculationRefusal::LoanNote(refusal))
        })?;
        let command = LoanNoteCommand::Write {
            patron,
            item,
            note,
            at,
        };
        let written = self.submit(WriteCommand::Circulation(CirculationCommand::LoanNote(
            command,
        )));
        match wait(written)? {
            CirculationOutput::LoanNoteWritten { kept } => Ok(kept),
            _ => Err(unavailable(&"the writer answered with another result")),
        }
    }

    fn staff_notes(&self, ask: NotesAsk) -> Result<NotesPage, CirculationDeskError> {
        self.readers()
            .read(|c| page(c, ask))
            .map_err(|error| unavailable(&error))
    }

    fn mark_notes(
        &self,
        actor: StaffId,
        notes: Vec<NoteRead>,
        seen: bool,
    ) -> Result<usize, CirculationDeskError> {
        let command = LoanNoteCommand::Mark { notes, seen };
        let marked = self.submit_as(
            actor.0,
            WriteCommand::Circulation(CirculationCommand::LoanNote(command)),
        );
        match wait(marked)? {
            CirculationOutput::LoanNotesMarked { items } => Ok(items.len()),
            _ => Err(unavailable(&"the writer answered with another result")),
        }
    }
}
