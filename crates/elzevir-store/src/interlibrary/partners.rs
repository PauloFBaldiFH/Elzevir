// SPDX-License-Identifier: GPL-3.0-or-later
//! The registry of partner libraries (docs/specs/circulation/interlibrary-loan.md, section 2).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::partner_system::{
    CodeState, PartnerSystem, Symbol, SymbolList, SystemField, SystemProblem,
};
use elzevir_app::interlibrary::partners::{
    Partner, PartnerCommand, PartnerDetails, PartnerError, PartnerId, PartnerPage, PartnerRefusal,
    Partners, page_of, repeated,
};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput, InterlibraryRefusal};
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

type Failed = CommandFailed<WriteRefusal>;

const PARTNER: &str = "SELECT id, name, code, contact, email, phone, address, lends_books,
        sends_copies, loan_days, note, in_use, row_version, borrow_days
    FROM partner_libraries";

const fn refused(refusal: PartnerRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Interlibrary(InterlibraryRefusal::Partner(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn partner_row(row: &Row<'_>) -> rusqlite::Result<Partner> {
    Ok(Partner {
        id: PartnerId(row.get(0)?),
        details: PartnerDetails {
            name: row.get(1)?,
            code: row.get(2)?,
            contact: row.get(3)?,
            email: row.get(4)?,
            phone: row.get(5)?,
            address: row.get(6)?,
            lends_books: row.get(7)?,
            sends_copies: row.get(8)?,
            loan_days: row.get(9)?,
            borrow_days: row.get(13)?,
            note: row.get(10)?,
            in_use: row.get(11)?,
        },
        row_version: row.get(12)?,
    })
}

pub(super) fn all(connection: &Connection) -> rusqlite::Result<Vec<Partner>> {
    connection
        .prepare_cached(PARTNER)?
        .query_map([], partner_row)?
        .collect()
}

pub(super) fn one(
    connection: &Connection,
    partner: PartnerId,
) -> rusqlite::Result<Option<Partner>> {
    connection
        .prepare_cached(&format!("{PARTNER} WHERE id = ?1"))?
        .query_row([partner.0], partner_row)
        .optional()
}

/// Applies one command inside the writer's transaction.
pub(super) fn apply(
    connection: &Connection,
    command: &PartnerCommand,
) -> Result<PartnerId, Failed> {
    match command {
        PartnerCommand::Add(details) => add(connection, details),
        PartnerCommand::Change {
            partner,
            row_version,
            details,
        } => change(connection, (*partner, *row_version), details),
        PartnerCommand::Delete {
            partner,
            row_version,
        } => delete(connection, (*partner, *row_version)),
        PartnerCommand::SetSystem {
            partner,
            row_version,
            system,
            new_code: _,
        } => set_system(connection, (*partner, *row_version), system),
        PartnerCommand::RemoveSystem {
            partner,
            row_version,
        } => remove_system(connection, (*partner, *row_version)),
    }
}

/// The systems of the partners (item 114).
fn systems(connection: &Connection) -> rusqlite::Result<Vec<(PartnerId, PartnerSystem)>> {
    connection
        .prepare_cached(
            "SELECT partner_id, address, our_list, our_symbol, their_list, their_symbol, account,
                    own_network, code_file
             FROM partner_systems ORDER BY partner_id",
        )?
        .query_map([], |row| {
            Ok((
                PartnerId(row.get(0)?),
                PartnerSystem {
                    address: row.get(1)?,
                    ours: symbol_at(row, 2)?,
                    theirs: symbol_at(row, 4)?,
                    account: row.get(6)?,
                    own_network: row.get(7)?,
                    code: CodeState::Kept(row.get(8)?),
                },
            ))
        })?
        .collect()
}

/// The symbol whose list is in the column `at`, and its value in the one after.
fn symbol_at(row: &Row<'_>, at: usize) -> rusqlite::Result<Symbol> {
    let list: String = row.get(at)?;
    Ok(Symbol {
        list: SymbolList::named(&list).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                at,
                rusqlite::types::Type::Text,
                format!("no list of symbols is called {list:?}").into(),
            )
        })?,
        value: row.get(at + 1)?,
    })
}

fn set_system(
    connection: &Connection,
    read: (PartnerId, i64),
    system: &PartnerSystem,
) -> Result<PartnerId, Failed> {
    let partner = at(connection, read)?;
    let system = system
        .checked()
        .map_err(|problem| refused(problem.into()))?;
    let CodeState::Kept(file) = &system.code else {
        return Err(refused(SystemProblem::Missing(SystemField::Code).into()));
    };
    connection
        .execute_cached(
            "INSERT INTO partner_systems (partner_id, address, our_list, our_symbol, their_list,
                                          their_symbol, account, own_network, code_file)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (partner_id) DO UPDATE SET
                 address = excluded.address, our_list = excluded.our_list,
                 our_symbol = excluded.our_symbol, their_list = excluded.their_list,
                 their_symbol = excluded.their_symbol, account = excluded.account,
                 own_network = excluded.own_network, code_file = excluded.code_file",
            params![
                partner.0,
                system.address,
                system.ours.list.name(),
                system.ours.value,
                system.theirs.list.name(),
                system.theirs.value,
                system.account,
                system.own_network,
                file
            ],
        )
        .map_err(storage)?;
    changed(connection, partner)
}

fn remove_system(connection: &Connection, read: (PartnerId, i64)) -> Result<PartnerId, Failed> {
    let partner = at(connection, read)?;
    let gone = connection
        .execute_cached(
            "DELETE FROM partner_systems WHERE partner_id = ?1",
            [partner.0],
        )
        .map_err(storage)?;
    if gone == 0 {
        return Err(refused(PartnerRefusal::NoSystem));
    }
    changed(connection, partner)
}

/// Its version goes up, so a page of it read before is not saved over this.
fn changed(connection: &Connection, partner: PartnerId) -> Result<PartnerId, Failed> {
    connection
        .execute_cached(
            "UPDATE partner_libraries SET row_version = row_version + 1 WHERE id = ?1",
            [partner.0],
        )
        .map_err(storage)?;
    Ok(partner)
}

/// The partner, as the person read it.
fn at(connection: &Connection, (partner, version): (PartnerId, i64)) -> Result<PartnerId, Failed> {
    let kept = one(connection, partner)
        .map_err(storage)?
        .ok_or_else(|| refused(PartnerRefusal::Unknown))?;
    if kept.row_version == version {
        Ok(kept.id)
    } else {
        Err(refused(PartnerRefusal::Stale))
    }
}

/// The details as stored, when no other partner than `own` has the name or the code.
fn taken(
    connection: &Connection,
    own: Option<PartnerId>,
    details: &PartnerDetails,
) -> Result<PartnerDetails, Failed> {
    let details = details.checked().map_err(refused)?;
    let partners = all(connection).map_err(storage)?;
    match repeated(&partners, own, &details) {
        Some(other) => Err(refused(PartnerRefusal::Repeated(
            other.details.name.clone(),
        ))),
        None => Ok(details),
    }
}

pub(super) fn add(connection: &Connection, details: &PartnerDetails) -> Result<PartnerId, Failed> {
    let details = taken(connection, None, details)?;
    connection
        .execute_cached(
            "INSERT INTO partner_libraries
                 (name, code, contact, email, phone, address, lends_books, sends_copies,
                  loan_days, note, in_use, borrow_days)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                details.name,
                details.code,
                details.contact,
                details.email,
                details.phone,
                details.address,
                details.lends_books,
                details.sends_copies,
                details.loan_days,
                details.note,
                details.in_use,
                details.borrow_days
            ],
        )
        .map_err(storage)?;
    Ok(PartnerId(connection.last_insert_rowid()))
}

fn change(
    connection: &Connection,
    read: (PartnerId, i64),
    details: &PartnerDetails,
) -> Result<PartnerId, Failed> {
    let partner = at(connection, read)?;
    let details = taken(connection, Some(partner), details)?;
    connection
        .execute_cached(
            "UPDATE partner_libraries
             SET name = ?2, code = ?3, contact = ?4, email = ?5, phone = ?6, address = ?7,
                 lends_books = ?8, sends_copies = ?9, loan_days = ?10, note = ?11, in_use = ?12,
                 borrow_days = ?13,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                partner.0,
                details.name,
                details.code,
                details.contact,
                details.email,
                details.phone,
                details.address,
                details.lends_books,
                details.sends_copies,
                details.loan_days,
                details.note,
                details.in_use,
                details.borrow_days
            ],
        )
        .map_err(storage)?;
    Ok(partner)
}

fn delete(connection: &Connection, read: (PartnerId, i64)) -> Result<PartnerId, Failed> {
    let partner = at(connection, read)?;
    // Item 24: the requests it is in keep its name.
    let requests: u64 = connection
        .query_row_cached(
            "SELECT count(*) FROM (
                 SELECT id FROM interlibrary_requests WHERE partner_id = ?1
                 UNION SELECT request_id FROM interlibrary_asks WHERE partner_id = ?1)",
            [partner.0],
            |row| super::count_at(row, 0),
        )
        .map_err(storage)?;
    if requests > 0 {
        return Err(refused(PartnerRefusal::HasRequests(requests)));
    }
    connection
        .execute_cached("DELETE FROM partner_libraries WHERE id = ?1", [partner.0])
        .map_err(storage)?;
    Ok(partner)
}

fn unavailable(error: impl std::fmt::Display) -> PartnerError {
    PartnerError::Unavailable(error.to_string())
}

impl Partners for ElzevirStore {
    fn partners(&self, asked: &str, offset: usize) -> Result<PartnerPage, PartnerError> {
        self.readers()
            .read(all)
            .map(|partners| page_of(partners, asked, offset))
            .map_err(unavailable)
    }

    fn partner(&self, partner: PartnerId) -> Result<Option<Partner>, PartnerError> {
        self.readers()
            .read(|connection| one(connection, partner))
            .map_err(unavailable)
    }

    fn systems(&self) -> Result<Vec<(PartnerId, PartnerSystem)>, PartnerError> {
        self.readers().read(systems).map_err(unavailable)
    }

    fn change_partner(
        &self,
        actor: StaffId,
        command: PartnerCommand,
    ) -> Result<PartnerId, PartnerError> {
        let command = WriteCommand::Interlibrary(InterlibraryCommand::Partner(command));
        let pending = self
            .submit_as(actor.0, command)
            .map_err(|error| match error {
                SubmitError::Busy => PartnerError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Interlibrary(InterlibraryOutput::Partner(partner))) => Ok(partner),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Interlibrary(
                InterlibraryRefusal::Partner(refusal),
            ))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(PartnerError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
