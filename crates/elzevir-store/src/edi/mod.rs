// SPDX-License-Identifier: GPL-3.0-or-later
//! EDIFACT with vendors on SQLite: the connections, the codes of the library, and the
//! messages that were received (docs/specs/acquisitions/edifact.md, items 25 to 56).

mod codes;
pub(crate) mod exchange;
mod invoices;
pub(crate) mod koha;
pub(crate) mod orders;
pub(crate) mod quotes;
mod read;
pub(crate) mod response;
mod rules;
mod server;

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::edi::{
    BasketOrders, ConnectionDetails, CopyPlace, Edi, EdiCommand, EdiConnection, EdiConnectionId,
    EdiError, EdiKind, EdiMessage, EdiMessageId, EdiMessagePage, EdiOrderId, EdiOutput, EdiRefusal,
    EdiServer, Exchange, FoundMessage, InvoiceSeen, LeftOut, LibraryTerms, LineFate,
    MAX_CONNECTIONS, MessageSeen, OrdersGo, OwnCode, Picked, QuoteSeen, ReceivedFile, Standing,
    StoredRule, ToApply, WhyLeftOut, own_codes_mark,
};
use elzevir_app::modules::Module;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::StaffId;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) use read::{connections_of_vendor, waiting};

type Failed = CommandFailed<WriteRefusal>;

const fn refused(refusal: EdiRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Edi(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &EdiCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    if let EdiCommand::Receive(file) = command {
        return receive(db, file, &tx.at()?).map(WriteOutput::Edi);
    }
    // In whose name it is done is who the command comes from (item 88).
    if let EdiCommand::Alone(command) = command {
        return apply(tx, command);
    }
    let output = match command.checked().map_err(refused)? {
        EdiCommand::Connect(details) => {
            let connection = connect(db, &details)?;
            exchange::save(tx, connection, &details.alone)?;
            EdiOutput::Connection(connection)
        }
        EdiCommand::Change {
            connection,
            row_version,
            details,
        } => {
            connection_version(db, connection, row_version)?;
            change(db, connection, &details)?;
            exchange::save(tx, connection, &details.alone)?;
            EdiOutput::Connection(connection)
        }
        EdiCommand::Remove {
            connection,
            row_version,
        } => {
            connection_version(db, connection, row_version)?;
            remove(db, connection)?;
            EdiOutput::Connection(connection)
        }
        EdiCommand::SetServer {
            connection,
            row_version,
            details,
            secret,
        } => server::set(db, (connection, row_version), &details, secret)?,
        EdiCommand::ConfirmKey {
            connection,
            row_version,
            key,
        } => server::confirm(db, (connection, row_version), &key)?,
        EdiCommand::RemoveServer {
            connection,
            row_version,
        } => server::remove(db, (connection, row_version))?,
        EdiCommand::SetRule {
            connection,
            row_version,
            rule,
            says,
        } => rules::set(db, (connection, row_version), rule, &says)?,
        EdiCommand::RemoveRule {
            connection,
            row_version,
            rule,
        } => rules::remove(db, (connection, row_version), rule)?,
        EdiCommand::OrderGroup { group, another } => {
            orders::order_group(tx, group, another, &tx.at()?)?
        }
        EdiCommand::SetOwnCodes { codes, read } => {
            set_own_codes(db, &codes, &read)?;
            EdiOutput::OwnCodes
        }
        EdiCommand::Receive(file) => receive(db, &file, &tx.at()?)?,
        EdiCommand::Stand {
            message,
            row_version,
            standing,
        } => stand(db, (message, row_version), &standing)?,
        EdiCommand::Respond {
            message,
            row_version,
            said,
        } => response::respond(tx, (message, row_version), &said, &tx.at()?)?,
        EdiCommand::MakeBasket {
            message,
            row_version,
            picked,
            terms,
        } => quotes::make_basket(tx, (message, row_version), &picked, &terms)?,
        EdiCommand::ReceiveInvoice {
            message,
            row_version,
            picked,
            received_on,
            terms,
        } => invoices::receive(tx, (message, row_version), (&picked, received_on), &terms)?,
        EdiCommand::Order { basket, another } => orders::order(tx, basket, another, &tx.at()?)?,
        EdiCommand::Alone(command) => return apply(tx, &command),
        EdiCommand::Exchanged {
            connection,
            sent,
            faults,
        } => {
            exchange::exchanged(db, connection, (&sent, &faults), &tx.at()?)?;
            EdiOutput::Connection(connection)
        }
    };
    Ok(WriteOutput::Edi(output))
}

/// The connection is there and nobody changed it since the person read it.
fn connection_version(db: &Connection, id: EdiConnectionId, read: i64) -> Result<(), Failed> {
    let kept: Option<i64> = db
        .prepare_cached("SELECT row_version FROM edi_connections WHERE id = ?1")
        .and_then(|mut query| query.query_row([id.0], |row| row.get(0)).optional())
        .map_err(storage)?;
    match kept {
        None => Err(refused(EdiRefusal::UnknownConnection)),
        Some(kept) if kept != read => Err(refused(EdiRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// The vendor is there, and no other connection has the code (item 26).
fn fits(
    db: &Connection,
    details: &ConnectionDetails,
    but: Option<EdiConnectionId>,
) -> Result<(), Failed> {
    let known = db
        .prepare_cached("SELECT 1 FROM vendors WHERE id = ?1")
        .and_then(|mut query| query.exists([details.vendor.0]))
        .map_err(storage)?;
    if !known {
        return Err(refused(EdiRefusal::UnknownVendor));
    }
    let taken: Option<String> = db
        .prepare_cached("SELECT description FROM edi_connections WHERE code = ?1 AND id IS NOT ?2")
        .and_then(|mut query| {
            let others = params![details.code, but.map(|one| one.0)];
            query.query_row(others, |row| row.get(0)).optional()
        })
        .map_err(storage)?;
    if let Some(other) = taken {
        return Err(refused(EdiRefusal::CodeTaken(other)));
    }
    exchange::fits(db, &details.alone, but)?;
    if let Some(fund) = details.delivery_fund
        && codes::code_of_fund(db, fund).map_err(storage)?.is_none()
    {
        return Err(refused(EdiRefusal::UnknownFund));
    }
    if details.orders.go == OrdersGo::No {
        return Ok(());
    }
    // One connection takes the orders of a vendor (item 37).
    let taken: Option<String> = db
        .prepare_cached(
            "SELECT description FROM edi_connections
             WHERE vendor_id = ?1 AND orders <> 'no' AND id IS NOT ?2",
        )
        .and_then(|mut query| {
            let others = params![details.vendor.0, but.map(|one| one.0)];
            query.query_row(others, |row| row.get(0)).optional()
        })
        .map_err(storage)?;
    match taken {
        Some(other) => Err(refused(EdiRefusal::OrdersTaken(other))),
        None => Ok(()),
    }
}

fn connect(db: &Connection, details: &ConnectionDetails) -> Result<EdiConnectionId, Failed> {
    let kept: i64 = db
        .query_row("SELECT count(*) FROM edi_connections", [], |row| row.get(0))
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_CONNECTIONS) {
        return Err(refused(EdiRefusal::TooManyConnections));
    }
    fits(db, details, None)?;
    let comes = |kind| details.kinds.contains(&kind);
    db.execute_cached(
        "INSERT INTO edi_connections
             (description, vendor_id, code, given_by, quotes, responses, invoices, is_on,
              orders, order_number, copy_sequence, copy_sublocation, marks_answers,
              delivery_fund_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            details.description,
            details.vendor.0,
            details.code,
            details.given_by.code(),
            comes(EdiKind::Quote),
            comes(EdiKind::Response),
            comes(EdiKind::Invoice),
            details.on,
            details.orders.go.stored(),
            details.orders.number.stored(),
            details.orders.sequence.map(CopyPlace::stored),
            details.orders.sublocation.map(CopyPlace::stored),
            details.orders.marks_answers,
            details.delivery_fund.map(|fund| fund.0),
        ],
    )
    .map_err(storage)?;
    Ok(EdiConnectionId(db.last_insert_rowid()))
}

fn change(db: &Connection, id: EdiConnectionId, details: &ConnectionDetails) -> Result<(), Failed> {
    fits(db, details, Some(id))?;
    let comes = |kind| details.kinds.contains(&kind);
    db.execute_cached(
        "UPDATE edi_connections
         SET description = ?2, vendor_id = ?3, code = ?4, given_by = ?5, quotes = ?6,
             responses = ?7, invoices = ?8, is_on = ?9, orders = ?10, order_number = ?11,
             copy_sequence = ?12, copy_sublocation = ?13, marks_answers = ?14,
             delivery_fund_id = ?15, row_version = row_version + 1
         WHERE id = ?1",
        params![
            id.0,
            details.description,
            details.vendor.0,
            details.code,
            details.given_by.code(),
            comes(EdiKind::Quote),
            comes(EdiKind::Response),
            comes(EdiKind::Invoice),
            details.on,
            details.orders.go.stored(),
            details.orders.number.stored(),
            details.orders.sequence.map(CopyPlace::stored),
            details.orders.sublocation.map(CopyPlace::stored),
            details.orders.marks_answers,
            details.delivery_fund.map(|fund| fund.0),
        ],
    )
    .map_err(storage)?;
    Ok(())
}

/// Items 27 and 48.
fn remove(db: &Connection, id: EdiConnectionId) -> Result<(), Failed> {
    let messages: i64 = db
        .prepare_cached(
            "SELECT (SELECT count(*) FROM edi_messages WHERE connection_id = ?1)
                  + (SELECT count(*) FROM edi_orders WHERE connection_id = ?1)",
        )
        .and_then(|mut query| query.query_row([id.0], |row| row.get(0)))
        .map_err(storage)?;
    if messages > 0 {
        let messages = u64::try_from(messages).unwrap_or_default();
        return Err(refused(EdiRefusal::HasMessages(messages)));
    }
    db.execute_cached("DELETE FROM edi_connections WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(())
}

/// Item 28.
fn set_own_codes(db: &Connection, codes: &[OwnCode], read: &ReadMark) -> Result<(), Failed> {
    if own_codes_mark(&read::own_codes(db).map_err(storage)?) != *read {
        return Err(refused(EdiRefusal::Stale));
    }
    db.execute_cached("DELETE FROM edi_own_codes", [])
        .map_err(storage)?;
    for own in codes {
        if let Some(branch) = own.branch {
            let known = db
                .prepare_cached("SELECT 1 FROM branches WHERE id = ?1")
                .and_then(|mut query| query.exists([branch.0]))
                .map_err(storage)?;
            if !known {
                return Err(refused(EdiRefusal::UnknownBranch));
            }
        }
        db.execute_cached(
            "INSERT INTO edi_own_codes (code, given_by, branch_id) VALUES (?1, ?2, ?3)",
            params![own.code, own.given_by, own.branch.map(|branch| branch.0)],
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// Keeps the file with the messages of it that are to be kept (items 29 to 31).
fn receive(db: &Connection, file: &ReceivedFile, at: &Zoned) -> Result<EdiOutput, Failed> {
    let (mut kept, mut left) = (Vec::new(), Vec::new());
    let mut stored_file = None;
    let sender = match file.of {
        Some(connection) => Some(code_of(db, connection)?),
        None => None,
    };
    for message in &file.messages {
        // A file of MARC does not say whose it is: who sent it does.
        let message = &match &sender {
            Some(sender) => FoundMessage {
                sender: sender.clone(),
                ..message.clone()
            },
            None => message.clone(),
        };
        match place(db, message).map_err(storage)? {
            Ok((connection, kind)) => {
                let file_id = match stored_file {
                    Some(id) => id,
                    None => *stored_file.insert(keep_file(db, file, at).map_err(storage)?),
                };
                let of = (connection, file_id, kind);
                kept.push(keep(db, message, of).map_err(storage)?);
            }
            Err(why) => left.push(LeftOut {
                number: if message.number.is_empty() {
                    message.reference.clone()
                } else {
                    message.number.clone()
                },
                why,
            }),
        }
    }
    if kept.is_empty() {
        return Err(refused(EdiRefusal::NothingToKeep(left)));
    }
    Ok(EdiOutput::Received { kept, left })
}

/// The code of a connection.
fn code_of(db: &Connection, connection: EdiConnectionId) -> Result<String, Failed> {
    db.prepare_cached("SELECT code FROM edi_connections WHERE id = ?1")
        .and_then(|mut query| query.query_row([connection.0], |row| row.get(0)).optional())
        .map_err(storage)?
        .ok_or_else(|| refused(EdiRefusal::UnknownConnection))
}

/// The connection a message comes from, or why it is left out (item 30).
fn place(
    db: &Connection,
    message: &FoundMessage,
) -> rusqlite::Result<Result<(i64, EdiKind), WhyLeftOut>> {
    let kind = match &message.kind {
        Ok(kind) => *kind,
        Err(code) => return Ok(Err(WhyLeftOut::OtherKind(code.clone()))),
    };
    let found = db
        .prepare_cached(
            "SELECT id, description, is_on, quotes, responses, invoices
             FROM edi_connections WHERE code = ?1",
        )?
        .query_row([&message.sender], |row| {
            let comes: bool = row.get(match kind {
                EdiKind::Quote => 3,
                EdiKind::Response => 4,
                EdiKind::Invoice => 5,
            })?;
            Ok((
                row.get(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
                comes,
            ))
        })
        .optional()?;
    let Some((connection, description, on, comes)) = found else {
        return Ok(Err(WhyLeftOut::UnknownSender(message.sender.clone())));
    };
    if !on {
        return Ok(Err(WhyLeftOut::ConnectionOff(description)));
    }
    if !comes {
        return Ok(Err(WhyLeftOut::NotFromIt(kind)));
    }
    Ok(match came_before(db, message, kind)? {
        Some(day) => Err(WhyLeftOut::CameBefore(day)),
        None => Ok((connection, kind)),
    })
}

/// The day the message came before, if it did (item 31).
fn came_before(
    db: &Connection,
    message: &FoundMessage,
    kind: EdiKind,
) -> rusqlite::Result<Option<Date>> {
    db.prepare_cached(
        "SELECT f.received_at FROM edi_messages m JOIN edi_files f ON f.id = m.file_id
         WHERE m.sender = ?1 AND m.interchange = ?2 AND m.reference = ?3 AND m.kind = ?4",
    )?
    .query_row(
        params![
            message.sender,
            message.interchange,
            message.reference,
            kind.stored()
        ],
        |row| read::day(row, 0),
    )
    .optional()
}

fn keep_file(db: &Connection, file: &ReceivedFile, at: &Zoned) -> rusqlite::Result<i64> {
    db.execute_cached(
        "INSERT INTO edi_files (name, bytes, received_at) VALUES (?1, ?2, ?3)",
        params![file.name, file.bytes, at.to_string()],
    )?;
    Ok(db.last_insert_rowid())
}

fn keep(
    db: &Connection,
    message: &FoundMessage,
    (connection, file, kind): (i64, i64, EdiKind),
) -> rusqlite::Result<EdiMessageId> {
    db.execute_cached(
        "INSERT INTO edi_messages
             (connection_id, file_id, interchange_at, message_at, sender, interchange,
              reference, kind, number, order_number, lines, warnings, is_test)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            connection,
            file,
            message.interchange_at,
            message.message_at,
            message.sender,
            message.interchange,
            message.reference,
            kind.stored(),
            message.number,
            message.order_number,
            message.lines,
            message.warnings,
            message.test,
        ],
    )?;
    Ok(EdiMessageId(db.last_insert_rowid()))
}

/// Says how a message stands (item 34).
fn stand(
    db: &Connection,
    (id, read): (EdiMessageId, i64),
    standing: &Standing,
) -> Result<EdiOutput, Failed> {
    let kept: Option<(i64, String, bool)> = db
        .prepare_cached("SELECT row_version, standing, applied FROM edi_messages WHERE id = ?1")
        .and_then(|mut query| {
            query
                .query_row([id.0], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .optional()
        })
        .map_err(storage)?;
    match kept {
        None => return Err(refused(EdiRefusal::UnknownMessage)),
        Some((version, ..)) if version != read => return Err(refused(EdiRefusal::Stale)),
        // What was applied is not applied again (item 52).
        Some((.., true)) => return Err(refused(EdiRefusal::Applied)),
        Some((_, kept, _)) if kept == standing.stored() => {
            return Err(refused(EdiRefusal::StandsSo));
        }
        Some(_) => {}
    }
    db.execute_cached(
        "UPDATE edi_messages
         SET standing = ?2, reason = ?3, row_version = row_version + 1 WHERE id = ?1",
        params![id.0, standing.stored(), standing.reason()],
    )
    .map_err(storage)?;
    Ok(EdiOutput::Message(id))
}

fn unavailable(error: impl std::fmt::Display) -> EdiError {
    EdiError::Unavailable(error.to_string())
}

/// What came of a command of this module.
fn answer(
    submitted: Result<crate::Pending<crate::ElzevirHandler>, SubmitError>,
) -> Result<EdiOutput, EdiError> {
    let pending = submitted.map_err(|error| match error {
        SubmitError::Busy => EdiError::Busy,
        SubmitError::Closed => unavailable(error),
    })?;
    match pending.wait() {
        Ok(WriteOutput::Edi(output)) => Ok(output),
        Ok(_) => Err(unavailable("another command's answer")),
        Err(CommandFailed::Rejected(WriteRefusal::Edi(refusal))) => Err(refusal.into()),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(EdiError::Denied),
        Err(failure) => Err(unavailable(failure)),
    }
}

impl ElzevirStore {
    /// The server of an EDIFACT connection, without the secret, which is in a private file.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    pub fn edi_server(&self, connection: EdiConnectionId) -> Result<Option<EdiServer>, EdiError> {
        self.readers()
            .read(|db| server::of(db, connection))
            .map_err(unavailable)
    }

    /// The private files that the servers of EDIFACT connections name.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    pub fn edi_secret_files(&self) -> Result<Vec<String>, EdiError> {
        self.readers()
            .read(server::secret_files)
            .map_err(unavailable)
    }
}

impl Edi for ElzevirStore {
    fn connections(&self) -> Result<Vec<EdiConnection>, EdiError> {
        self.readers().read(read::connections).map_err(unavailable)
    }

    fn own_codes(&self) -> Result<Vec<OwnCode>, EdiError> {
        self.readers().read(read::own_codes).map_err(unavailable)
    }

    fn order_rules(&self, connection: EdiConnectionId) -> Result<Vec<StoredRule>, EdiError> {
        self.readers()
            .read(|db| rules::of(db, connection))
            .map_err(unavailable)
    }

    fn messages(&self, standing: &'static str, offset: usize) -> Result<EdiMessagePage, EdiError> {
        self.readers()
            .read(|connection| read::messages(connection, standing, offset))
            .map_err(unavailable)
    }

    fn message(&self, id: EdiMessageId) -> Result<Option<(EdiMessage, MessageSeen)>, EdiError> {
        let read = self
            .readers()
            .read(|connection| {
                let Some(message) = read::message(connection, id)? else {
                    return Ok(None);
                };
                let own = read::own_codes(connection)?;
                Ok::<_, rusqlite::Error>(
                    read::file(connection, id)?.map(|file| (message, file, own)),
                )
            })
            .map_err(unavailable)?;
        let Some((message, file, own)) = read else {
            return Ok(None);
        };
        let seen = elzevir_app::edi::seen(&file.bytes, file.at, &own)
            .ok_or_else(|| unavailable("the kept file no longer reads"))?;
        Ok(Some((message, seen)))
    }

    fn fates(&self, id: EdiMessageId) -> Result<Vec<LineFate>, EdiError> {
        self.readers()
            .read(|connection| response::fates(connection, id))
            .map_err(unavailable)
    }

    fn quote(
        &self,
        id: EdiMessageId,
        actor: StaffId,
        picked: &Picked,
        terms: &LibraryTerms,
    ) -> Result<Option<QuoteSeen>, EdiError> {
        self.readers()
            .read(|connection| quotes::seen(connection, id, actor, (picked, terms)))
            .map_err(unavailable)
    }

    fn invoice(
        &self,
        id: EdiMessageId,
        picked: &Picked,
        terms: &LibraryTerms,
    ) -> Result<Option<InvoiceSeen>, EdiError> {
        self.readers()
            .read(|connection| invoices::seen(connection, id, (picked, terms)))
            .map_err(unavailable)
    }

    fn file_of(&self, id: EdiMessageId) -> Result<Option<(String, Vec<u8>)>, EdiError> {
        let file = self.readers().read(|connection| read::file(connection, id));
        let file = file.map_err(unavailable)?;
        Ok(file.map(|file| (file.name, file.bytes)))
    }

    fn basket_orders(&self, basket: BasketId) -> Result<BasketOrders, EdiError> {
        self.readers()
            .read(|connection| orders::of_basket(connection, basket))
            .map_err(unavailable)
    }

    fn order_file(
        &self,
        basket: BasketId,
        order: EdiOrderId,
    ) -> Result<Option<(String, Vec<u8>)>, EdiError> {
        self.readers()
            .read(|connection| orders::file(connection, basket, order))
            .map_err(unavailable)
    }

    fn exchanges(&self) -> Result<Vec<Exchange>, EdiError> {
        if !self.module_switches().is_on(Module::Edi) {
            return Ok(Vec::new());
        }
        self.readers()
            .read(exchange::exchanges)
            .map_err(unavailable)
    }

    fn to_apply(&self) -> Result<Vec<ToApply>, EdiError> {
        if !self.module_switches().is_on(Module::Edi) {
            return Ok(Vec::new());
        }
        self.readers().read(exchange::to_apply).map_err(unavailable)
    }

    fn change_edi_by_itself(&self, command: EdiCommand) -> Result<EdiOutput, EdiError> {
        answer(self.submit(WriteCommand::Edi(command)))
    }

    fn change_edi(&self, actor: StaffId, command: EdiCommand) -> Result<EdiOutput, EdiError> {
        answer(self.submit_as(actor.0, WriteCommand::Edi(command)))
    }
}
