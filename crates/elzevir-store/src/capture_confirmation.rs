// SPDX-License-Identifier: GPL-3.0-or-later
//! Confirm an institution's reviewed capture inside its single writer savepoint.

use elzevir_app::capture_confirmation::{Confirmation, CreatedFamily};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{InstanceId, WorkId};
use rusqlite::{OptionalExtension, params};

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

impl ElzevirStore {
    /// Institution binding used when the server issues a capture approval ticket.
    ///
    /// # Errors
    /// Returns a storage error when the institution binding cannot be read.
    pub fn capture_institution(&self) -> Result<[u8; 16], StoreError> {
        self.readers().read(|db| {
            db.query_row(
                "SELECT scope FROM capture_institution WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .map_err(StoreError::from)
        })
    }

    /// Confirm from the current staff session. Identical retries return the original IDs.
    ///
    /// # Errors
    /// Propagates revoked grants, stale reviews, conflicting retries and storage failures.
    pub fn confirm_capture(
        &self,
        actor: StaffId,
        confirmation: Confirmation,
    ) -> Result<CreatedFamily, Failed> {
        let pending = self
            .submit_as(
                actor.0,
                WriteCommand::ConfirmCapture(Box::new(confirmation)),
            )
            .map_err(|e| StoreError::Thread(e.to_string()))?;
        match pending.wait() {
            Ok(WriteOutput::Capture(result))
            | Err(CommandFailed::Rejected(WriteRefusal::CaptureReplay(result))) => Ok(result),
            Ok(_) => Err(StoreError::Thread("unexpected capture response".into()).into()),
            Err(err) => Err(err),
        }
    }
}

pub(crate) fn check_scope(tx: &WriteTx<'_>, institution: [u8; 16]) -> Result<i64, Failed> {
    let db = tx.connection();
    let denied = || CommandFailed::Rejected(WriteRefusal::NotPermitted(Permission::Cataloguing));
    let actor = tx.actor().ok_or_else(denied)?;
    // System and import commands can lack an account. Capture always needs one.
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_accounts WHERE id=?1)",
            [actor],
            |row| row.get::<_, bool>(0),
        )
        .map_err(StoreError::from)?
    {
        return Err(denied());
    }
    let scope: [u8; 16] = db
        .query_row(
            "SELECT scope FROM capture_institution WHERE singleton=1",
            [],
            |r| r.get(0),
        )
        .map_err(StoreError::from)?;
    if institution != scope {
        return Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict));
    }
    Ok(actor)
}

pub(crate) fn apply(tx: &WriteTx<'_>, c: &Confirmation) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let ticket = c.ticket();
    let conflict = || CommandFailed::Rejected(WriteRefusal::CaptureConflict);
    if tx.actor() != Some(ticket.actor.0) {
        return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::Cataloguing,
        )));
    }
    check_scope(tx, ticket.institution)?;
    let prior = db
        .query_row(
            "SELECT fingerprint, work_id, instance_id FROM capture_confirmations WHERE id=?1",
            [ticket.id.as_slice()],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    CreatedFamily {
                        work: WorkId(row.get(1)?),
                        instance: InstanceId(row.get(2)?),
                    },
                ))
            },
        )
        .optional()
        .map_err(StoreError::from)?;
    if let Some((hash, result)) = prior {
        return Err(if hash == c.fingerprint() {
            CommandFailed::Rejected(WriteRefusal::CaptureReplay(result))
        } else {
            conflict()
        });
    }
    crate::capture_usage::verify_assistance(tx, ticket.actor, c.assistance())?;
    let active: bool = db
        .query_row("SELECT unixepoch() < ?1", [ticket.expires], |r| r.get(0))
        .map_err(StoreError::from)?;
    if !active {
        return Err(conflict());
    }
    if let Some((id, rev, work, work_rev)) = c.local() {
        let current: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM instances i JOIN works w ON w.id=i.work_id
            WHERE i.id=?1 AND i.row_version=?2 AND w.id=?3 AND w.row_version=?4)",
                params![id.0, rev, work.0, work_rev],
                |r| r.get(0),
            )
            .map_err(StoreError::from)?;
        if !current {
            return Err(conflict());
        }
    }
    let current = crate::capture_lookup::final_matches(db, &c.matches().isbns)
        .map_err(|e| StoreError::Sqlite(e.to_string()))?;
    if !c.matches().still_current(&current) {
        return Err(conflict());
    }
    let command = CatalogCommand::AddRecord(Box::new(c.record().clone()));
    let WriteOutput::Catalog(CatalogOutput::Record { work, instance, .. }) =
        crate::catalog::apply(tx, &command)?
    else {
        return Err(StoreError::Thread("unexpected catalog creation result".into()).into());
    };
    db.execute("INSERT INTO capture_confirmations (id, fingerprint, work_id, instance_id, audit_seq) VALUES (?1,?2,?3,?4,?5)",
        params![ticket.id.as_slice(),c.fingerprint().as_slice(),work.0,instance.0,tx.audit_seq()]).map_err(StoreError::from)?;
    Ok(WriteOutput::Capture(CreatedFamily { work, instance }))
}

impl elzevir_app::capture_confirmation::CaptureWriter for ElzevirStore {
    fn dispatch(
        &self,
        actor: StaffId,
        command: &Confirmation,
    ) -> Result<CreatedFamily, elzevir_app::capture_confirmation::DispatchError> {
        use elzevir_app::capture_confirmation::DispatchError;
        self.confirm_capture(actor, command.clone())
            .map_err(|error| match error {
                CommandFailed::Rejected(WriteRefusal::NotPermitted(_)) => DispatchError::Denied,
                CommandFailed::Rejected(_) => DispatchError::Stale,
                CommandFailed::Storage(_) | CommandFailed::WriterGone => DispatchError::Unavailable,
            })
    }
}
