// SPDX-License-Identifier: GPL-3.0-or-later
//! Queues the messages about a patron's account: welcome, password change and payment
//! receipt (docs/specs/circulation/account-messages.md).

use elzevir_app::account_messages::{AccountMessage, AccountMessages, PaymentAbout, PaymentLine};
use elzevir_app::accounts::PaymentRequest;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::notices::NoticeQueueError;
use elzevir_domain::account::{DebitType, PaymentKind};
use elzevir_domain::catalog::Money;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Queues an e-mail of `kind` from `branch`, unless the patron has no address (item 2); the
/// notice, if there is one.
fn queue(
    connection: &Connection,
    (patron, branch): (PatronId, i64),
    kind: NoticeTextKind,
    at: &Zoned,
) -> rusqlite::Result<Option<i64>> {
    let by = Transports {
        email: true,
        sms: false,
    };
    for (transport, to) in destinations(connection, patron, by)? {
        if to.is_some() {
            let notice = NewNotice {
                patron,
                kind: kind.as_str(),
                branch,
                transport,
                to: to.as_deref(),
            };
            return insert_notice(connection, &notice, at).map(Some);
        }
    }
    Ok(None)
}

/// Applies `circ.queue_account_message`: the welcome or the warning of a new password, from
/// the patron's home branch, when the library sends it (items 1 to 4).
///
/// Koha: `members/memberentry.pl`, `Koha::Patron::set_password`.
pub(crate) fn queue_message(
    connection: &Connection,
    (patron, message): (PatronId, AccountMessage),
    at: &Zoned,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let (wanted, kind) = match message {
        AccountMessage::Welcome => (policy.welcome_email().value, NoticeTextKind::Welcome),
        AccountMessage::PasswordChange => (
            policy.password_change_email().value,
            NoticeTextKind::PasswordChange,
        ),
    };
    let queued = (|| -> rusqlite::Result<bool> {
        // An anonymized or unknown patron has nobody to tell.
        let branch: Option<i64> = connection
            .query_row(
                "SELECT branch_id FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
                [patron.0],
                |row| row.get(0),
            )
            .optional()?;
        match branch.filter(|_| wanted) {
            Some(branch) => Ok(queue(connection, (patron, branch), kind, at)?.is_some()),
            None => Ok(false),
        }
    })()
    .map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::AccountMessageQueued { queued },
    ))
}

/// Queues the receipt of the payment just recorded, which went to `applied`, each debit with
/// how much of it was paid (item 5). Only a payment and a write-off have one, as in Koha,
/// which has no letter for the other kinds of credit.
///
/// Koha: `Koha::Account::pay`.
pub(crate) fn queue_receipt(
    connection: &Connection,
    request: &PaymentRequest,
    applied: &[(i64, Money)],
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    let kind = match request.kind {
        PaymentKind::Payment => NoticeTextKind::Payment,
        PaymentKind::Writeoff => NoticeTextKind::Writeoff,
        PaymentKind::Replacement | PaymentKind::Compensation => return Ok(()),
    };
    if !policy.payment_receipt_email().value {
        return Ok(());
    }
    let about = (request.patron, request.desk.0);
    let Some(notice) = queue(connection, about, kind, &request.at)? else {
        return Ok(());
    };
    connection.execute(
        "INSERT INTO notice_payments (notice_id, amount) VALUES (?1, ?2)",
        params![notice, request.amount.0],
    )?;
    for (position, (debit, paid)) in (1_i64..).zip(applied) {
        connection.execute(
            "INSERT INTO notice_payment_lines (notice_id, position, debit, title, paid, remaining)
             SELECT ?1, ?2, a.debit_type, coalesce(t.title, gone.title), ?4, a.outstanding
             FROM account_lines a
             LEFT JOIN items i ON i.id = a.item_id
             LEFT JOIN instances t ON t.id = i.instance_id
             LEFT JOIN deleted_items gone ON gone.id = a.item_id
             WHERE a.id = ?3",
            params![notice, position, debit, paid.0],
        )?;
    }
    Ok(())
}

/// What the receipt `notice` says of its payment; `None` for a notice without one.
pub(crate) fn payment(
    connection: &Connection,
    notice: i64,
    kind: PaymentKind,
) -> rusqlite::Result<Option<PaymentAbout>> {
    let amount: Option<i64> = connection
        .prepare_cached("SELECT amount FROM notice_payments WHERE notice_id = ?1")?
        .query_row([notice], |row| row.get(0))
        .optional()?;
    let Some(amount) = amount else {
        return Ok(None);
    };
    let mut statement = connection.prepare_cached(
        "SELECT debit, title, paid, remaining FROM notice_payment_lines
         WHERE notice_id = ?1 ORDER BY position",
    )?;
    let mut rows = statement.query([notice])?;
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let code: String = row.get(0)?;
        // A debit of a type this version does not know is left out, as on the printed receipt.
        let Some(debit) = DebitType::from_code(&code) else {
            continue;
        };
        lines.push(PaymentLine {
            debit,
            title: row.get(1)?,
            paid: Money(row.get(2)?),
            remaining: Money(row.get(3)?),
        });
    }
    Ok(Some(PaymentAbout {
        kind,
        amount: Money(amount),
        lines,
    }))
}

impl AccountMessages for ElzevirStore {
    fn queue(
        &self,
        patron: PatronId,
        message: AccountMessage,
        at: &Zoned,
    ) -> Result<bool, NoticeQueueError> {
        let unavailable = |error: &dyn std::fmt::Display| NoticeQueueError(error.to_string());
        // The library's own message, whoever caused it: the change itself is what the log
        // keeps with its author.
        let pending = self
            .submit(WriteCommand::Circulation(
                CirculationCommand::QueueAccountMessage {
                    patron,
                    message,
                    at: at.clone(),
                },
            ))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Circulation(CirculationOutput::AccountMessageQueued { queued })) => {
                Ok(queued)
            }
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
