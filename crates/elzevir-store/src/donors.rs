// SPDX-License-Identifier: GPL-3.0-or-later
//! The donors on SQLite (docs/specs/acquisitions/gifts.md, items 1 to 14).
//!
//! The donor of a patron keeps only the link, and the name, address and contact are read
//! from the patron's record each time (item 4).

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::donors::{
    DonorChangeRefusal, DonorCommand, DonorEdit, DonorId, DonorLine, DonorName, DonorOutput,
    DonorPage, DonorQuery, Donors, DonorsError, StoredDonor, StoredIdentity, found,
};
use elzevir_app::listing::sort_key;
use elzevir_app::staff::StaffId;
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::acquisitions::donor::{Donor, DonorDetails, DonorIdentity, DonorKind};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// What merging two patron records does to their donors: the one of the record kept stays,
/// with the entries of the
/// other, whose link moves when the record kept is not a donor (item 12).
pub(crate) const MERGED: [&str; 3] = [
    "UPDATE gift_entries SET donor_id = (SELECT id FROM donors WHERE patron_id = ?1)
     WHERE donor_id IN (SELECT id FROM donors WHERE patron_id = ?2)
       AND EXISTS (SELECT 1 FROM donors WHERE patron_id = ?1)",
    "DELETE FROM donors WHERE patron_id = ?2
         AND EXISTS (SELECT 1 FROM donors WHERE patron_id = ?1)",
    "UPDATE donors SET patron_id = ?1 WHERE patron_id = ?2",
];

fn refused(refusal: DonorChangeRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Donors(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// An empty text is kept as none.
fn kept(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// Applies a donor command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &DonorCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        DonorCommand::Add {
            donor,
            same_name,
            today,
        } => add((connection, tx.actor()), donor, *same_name, *today)?,
        DonorCommand::Edit {
            id,
            row_version,
            donor,
            same_name,
        } => {
            current(connection, *id, *row_version, false)?;
            match donor {
                DonorEdit::Whole(donor) => write((connection, tx.actor()), *id, donor, *same_name)?,
                DonorEdit::Notes(notes) => write_notes(connection, *id, notes)?,
            }
            DonorOutput::Saved(*id)
        }
        DonorCommand::Erase { id, row_version } => {
            current(connection, *id, *row_version, false)?;
            erase(connection, "id = ?1", [id.0]).map_err(storage)?;
            DonorOutput::Erased(*id)
        }
        DonorCommand::Delete { id, row_version } => {
            current(connection, *id, *row_version, true)?;
            let entries = connection
                .query_row(
                    "SELECT count(*) FROM gift_entries WHERE donor_id = ?1",
                    [id.0],
                    |row| row.get(0),
                )
                .map_err(storage)?;
            if entries > 0 {
                return Err(refused(DonorChangeRefusal::HasEntries { entries }));
            }
            connection
                .execute("DELETE FROM donors WHERE id = ?1", [id.0])
                .map_err(storage)?;
            DonorOutput::Deleted(*id)
        }
    };
    Ok(WriteOutput::Donors(output))
}

/// Item 11: erases the data of each person who is a donor and not a patron, registered
/// before `cutoff` and with nothing received from them since; how many were.
pub(crate) fn retain(connection: &Connection, cutoff: &str) -> rusqlite::Result<usize> {
    erase(
        connection,
        "kind = 'person' AND name IS NOT NULL AND created_on < ?1
             AND NOT EXISTS (SELECT 1 FROM gift_entries e
                             WHERE e.donor_id = donors.id AND e.received_on >= ?1)",
        [cutoff],
    )
}

/// Empties every column that says who the donors `chosen` are (item 10). `chosen` is one of
/// the two conditions above, never text from outside.
fn erase(
    connection: &Connection,
    chosen: &'static str,
    values: impl rusqlite::Params,
) -> rusqlite::Result<usize> {
    connection.execute(
        &format!(
            "UPDATE donors SET patron_id = NULL, name = NULL, address = NULL, email = NULL,
                 phone = NULL, notes = NULL, row_version = row_version + 1
             WHERE {chosen}"
        ),
        values,
    )
}

fn add(
    (connection, actor): (&Connection, Option<i64>),
    donor: &Donor,
    same_name: bool,
    today: Date,
) -> Result<DonorOutput, Failed> {
    let (kind, columns) = columns((connection, actor), None, donor, same_name)?;
    connection
        .execute(
            "INSERT INTO donors (kind, patron_id, name, address, email, phone, notes, created_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                kind.as_str(),
                columns.patron.map(|patron| patron.0),
                kept(&columns.details.name),
                kept(&columns.details.address),
                kept(&columns.details.email),
                kept(&columns.details.phone),
                kept(&donor.notes),
                today.to_string(),
            ],
        )
        .map_err(storage)?;
    Ok(DonorOutput::Saved(DonorId(connection.last_insert_rowid())))
}

fn write(
    (connection, actor): (&Connection, Option<i64>),
    id: DonorId,
    donor: &Donor,
    same_name: bool,
) -> Result<(), Failed> {
    let (kind, columns) = columns((connection, actor), Some(id), donor, same_name)?;
    connection
        .execute(
            "UPDATE donors SET kind = ?2, patron_id = ?3, name = ?4, address = ?5, email = ?6,
                 phone = ?7, notes = ?8, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                kind.as_str(),
                columns.patron.map(|patron| patron.0),
                kept(&columns.details.name),
                kept(&columns.details.address),
                kept(&columns.details.email),
                kept(&columns.details.phone),
                kept(&donor.notes),
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Changes the notes of a donor who is a patron, whom the operator may not see (item 9).
fn write_notes(connection: &Connection, id: DonorId, notes: &str) -> Result<(), Failed> {
    let changed = connection
        .execute(
            "UPDATE donors SET notes = ?2, row_version = row_version + 1
             WHERE id = ?1 AND patron_id IS NOT NULL",
            params![id.0, kept(notes)],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(refused(DonorChangeRefusal::NotAPatron));
    }
    Ok(())
}

/// What the row of a donor holds about who they are.
#[derive(Default)]
struct Columns {
    patron: Option<PatronId>,
    details: DonorDetails,
}

/// The columns of `donor`, once the patron is found and the name compared (items 4 and 5).
fn columns(
    (connection, actor): (&Connection, Option<i64>),
    own: Option<DonorId>,
    donor: &Donor,
    same_name: bool,
) -> Result<(DonorKind, Columns), Failed> {
    match &donor.identity {
        DonorIdentity::Own(details) => {
            if !same_name
                && let Some(other) = namesake(connection, own, details).map_err(storage)?
            {
                return Err(refused(DonorChangeRefusal::SameName(other)));
            }
            Ok((
                details.kind,
                Columns {
                    patron: None,
                    details: details.clone(),
                },
            ))
        }
        DonorIdentity::Cardholder(cardnumber) => {
            let patron = connection
                .query_row(
                    "SELECT id FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL",
                    [cardnumber],
                    |row| row.get(0).map(PatronId),
                )
                .optional()
                .map_err(storage)?;
            // One the account does not see is answered as nobody, as in a search.
            let patron = match patron {
                Some(patron) if !crate::patron_sight::hides(connection, actor, patron)? => patron,
                _ => return Err(refused(DonorChangeRefusal::NoCardholder)),
            };
            let already = connection
                .query_row(
                    "SELECT id FROM donors WHERE patron_id = ?1",
                    [patron.0],
                    |row| row.get(0).map(DonorId),
                )
                .optional()
                .map_err(storage)?;
            if let Some(already) = already.filter(|already| Some(*already) != own) {
                return Err(refused(DonorChangeRefusal::AlreadyDonor(already)));
            }
            Ok((
                DonorKind::Person,
                Columns {
                    patron: Some(patron),
                    details: DonorDetails::default(),
                },
            ))
        }
    }
}

/// Another donor of the same kind with the name, ignoring case and accents (item 5).
fn namesake(
    connection: &Connection,
    own: Option<DonorId>,
    details: &DonorDetails,
) -> rusqlite::Result<Option<DonorId>> {
    let wanted = sort_key(&details.name);
    let mut statement = connection.prepare_cached(
        "SELECT id, name FROM donors WHERE name IS NOT NULL AND kind = ?1 ORDER BY id",
    )?;
    let mut rows = statement.query([details.kind.as_str()])?;
    while let Some(row) = rows.next()? {
        let id = DonorId(row.get(0)?);
        if Some(id) != own && sort_key(&row.get::<_, String>(1)?) == wanted {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Refuses an unknown donor, one changed since `row_version` was read (item 6), and, unless
/// `erased` may be, one whose data is gone (item 10).
fn current(
    connection: &Connection,
    id: DonorId,
    row_version: i64,
    erased: bool,
) -> Result<(), Failed> {
    let stored = connection
        .query_row(
            "SELECT row_version, name IS NULL AND patron_id IS NULL FROM donors WHERE id = ?1",
            [id.0],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, bool>(1)?)),
        )
        .optional()
        .map_err(storage)?;
    match stored {
        None => Err(refused(DonorChangeRefusal::Unknown(id))),
        Some((_, true)) if !erased => Err(refused(DonorChangeRefusal::Erased)),
        Some((stored, _)) if stored != row_version => Err(refused(DonorChangeRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// The stored kind of the column `at`.
fn kind(row: &Row<'_>, at: usize) -> rusqlite::Result<DonorKind> {
    let name: String = row.get(at)?;
    DonorKind::from_name(&name).ok_or_else(|| crate::late_orders::conversion(at, &name))
}

/// A patron's name as a person reads it: the preferred name, or the first name, and the
/// surname (docs/specs/circulation/patrons.md, item 69).
fn full_name(first: Option<String>, surname: &str) -> String {
    first.map_or_else(
        || surname.to_owned(),
        |first| format!("{first} {surname}").trim().to_owned(),
    )
}

/// Whose names a page may show of the donors who are patrons (item 9; staff-profiles.md,
/// item 42c): nobody's for an account that may not see patrons.
pub(crate) fn sight_of(
    connection: &Connection,
    names_for: Option<StaffId>,
) -> Result<Reach, StoreError> {
    names_for.map_or_else(
        || Ok(Reach::Only(BTreeSet::new())),
        |actor| crate::patron_sight::sight(connection, actor.0),
    )
}

/// What the pages call a donor (item 9), of the columns `d.name, p.branch_id,
/// p.first_name, p.surname` from `at` on.
fn called(row: &Row<'_>, at: usize, sight: &Reach) -> rusqlite::Result<DonorName> {
    let Some(home) = row.get::<_, Option<i64>>(at + 1)? else {
        return Ok(row
            .get::<_, Option<String>>(at)?
            .map_or(DonorName::Erased, DonorName::Known));
    };
    if !sight.covers(BranchId(home)) {
        return Ok(DonorName::Patron);
    }
    let surname: String = row.get(at + 3)?;
    Ok(DonorName::Known(full_name(row.get(at + 2)?, &surname)))
}

/// What the pages call donor `id`, whose entry names it (item 9).
pub(crate) fn name(
    connection: &Connection,
    id: DonorId,
    sight: &Reach,
) -> rusqlite::Result<DonorName> {
    connection
        .prepare_cached(
            "SELECT d.name, p.branch_id, p.first_name, p.surname
             FROM donors d LEFT JOIN patrons p ON p.id = d.patron_id WHERE d.id = ?1",
        )?
        .query_row([id.0], |row| called(row, 0, sight))
}

fn read_all(connection: &Connection, sight: &Reach) -> rusqlite::Result<Vec<DonorLine>> {
    connection
        .prepare_cached(
            "SELECT d.id, d.kind, d.name, p.branch_id, coalesce(p.preferred_name, p.first_name), p.surname
             FROM donors d LEFT JOIN patrons p ON p.id = d.patron_id",
        )?
        .query_map([], |row| {
            Ok(DonorLine {
                id: DonorId(row.get(0)?),
                kind: kind(row, 1)?,
                name: called(row, 2, sight)?,
            })
        })?
        .collect()
}

fn read(connection: &Connection, id: DonorId) -> rusqlite::Result<Option<StoredDonor>> {
    connection
        .prepare_cached(
            "SELECT d.row_version, d.kind, d.name, d.address, d.email, d.phone, d.notes,
                    d.created_on, p.id, p.cardnumber, coalesce(p.preferred_name, p.first_name),
                    p.surname, p.address, coalesce(nullif(trim(p.email), ''), p.second_email),
                    coalesce(p.phone, p.mobile_number)
             FROM donors d LEFT JOIN patrons p ON p.id = d.patron_id
             WHERE d.id = ?1",
        )?
        .query_row([id.0], |row| {
            let text = |at: usize| -> rusqlite::Result<String> {
                Ok(row.get::<_, Option<String>>(at)?.unwrap_or_default())
            };
            let kind = kind(row, 1)?;
            let details = |name: String, at: usize| -> rusqlite::Result<DonorDetails> {
                Ok(DonorDetails {
                    kind,
                    name,
                    address: text(at)?,
                    email: text(at + 1)?,
                    phone: text(at + 2)?,
                })
            };
            let identity = if let Some(patron) = row.get::<_, Option<i64>>(8)? {
                let name = full_name(row.get(10)?, &row.get::<_, String>(11)?);
                StoredIdentity::Patron {
                    patron: PatronId(patron),
                    cardnumber: row.get(9)?,
                    details: details(name, 12)?,
                }
            } else if let Some(name) = row.get(2)? {
                StoredIdentity::Own(details(name, 3)?)
            } else {
                StoredIdentity::Erased(kind)
            };
            Ok(StoredDonor {
                id,
                row_version: row.get(0)?,
                identity,
                notes: text(6)?,
                created_on: crate::baskets::day(row, 7)?,
            })
        })
        .optional()
}

fn unavailable(error: &impl std::fmt::Display) -> DonorsError {
    DonorsError::Unavailable(error.to_string())
}

impl Donors for ElzevirStore {
    fn donors(&self, query: &DonorQuery) -> Result<DonorPage, DonorsError> {
        self.readers()
            .read(|connection| {
                let sight = sight_of(connection, query.names_for)?;
                Ok(read_all(connection, &sight)?)
            })
            .map(|lines| found(lines, query))
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn donor(&self, id: DonorId) -> Result<Option<StoredDonor>, DonorsError> {
        self.readers()
            .read(|connection| read(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_donor(
        &self,
        actor: StaffId,
        command: DonorCommand,
    ) -> Result<DonorOutput, DonorsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Donors(command))
            .map_err(|error| match error {
                SubmitError::Busy => DonorsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Donors(output)) => Ok(output),
            Ok(_) => Err(DonorsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Donors(refusal))) => {
                Err(DonorsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
