// SPDX-License-Identifier: GPL-3.0-or-later
//! What each person uses with an AI key of their own (docs/specs/interface/assistant.md,
//! item 2.11), one row per person.

use elzevir_app::ai_center::{
    AiCenterError, AiChange, AiConnection, AiDialect, AiProtocol, AiSettings, AiUse,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::own_ai_key::{OwnAi, OwnAiChange, OwnAiCommand, OwnAiStore};
use elzevir_app::staff::{Permission, StaffId};
use rusqlite::{Connection, OptionalExtension as _, Row, named_params};

use crate::ai_center::{self, named};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// Migration 257: adds the choice of accepting people's own keys, when the row lacks it, so
/// that a step run again on a schema that already has it changes nothing.
pub(crate) fn add_choice_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('ai_center') WHERE name = 'own_keys')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE ai_center ADD COLUMN own_keys INTEGER NOT NULL DEFAULT 0
             CHECK (own_keys IN (0, 1))",
    )
}

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &OwnAiCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let denied = |needed| CommandFailed::Rejected(WriteRefusal::NotPermitted(needed));
    let needed = command.change.permission();
    crate::ai_settings::staff_account(tx, needed)?;
    let actor = tx.actor().ok_or_else(|| denied(needed))?;
    let db = tx.connection();
    let refused = |refusal: elzevir_app::ai_center::AiRefusal| {
        CommandFailed::Rejected(WriteRefusal::from(refusal))
    };
    let library = ai_center::read(db)?;
    match command.change {
        OwnAiChange::KeySaved { opens: true, .. } if !library.own_keys => {
            let mut held = db
                .prepare_cached(
                    "SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2",
                )
                .map_err(StoreError::from)?;
            if !held
                .exists((actor, Permission::System.as_str()))
                .map_err(StoreError::from)?
            {
                return Err(denied(Permission::System));
            }
            let opened = elzevir_app::ai_center::AiCenterCommand {
                revision: library.revision,
                change: AiChange::OwnKeys(true),
            };
            ai_center::write(db, &library.after(&opened).map_err(refused)?)?;
        }
        // What is one's own can always be taken away.
        OwnAiChange::KeyRemoved => {}
        _ if !library.own_keys => {
            return Err(refused(
                elzevir_app::ai_center::AiRefusal::OwnKeysNotOffered,
            ));
        }
        _ => {}
    }
    let now = db
        .prepare_cached("SELECT * FROM ai_own_keys WHERE staff_id = ?1")
        .and_then(|mut one| one.query_row([actor], own).optional())
        .map_err(StoreError::from)?
        .unwrap_or_default();
    let next = now.after(command).map_err(refused)?;
    match &next {
        Some(next) => write(db, actor, next)?,
        None => {
            db.execute("DELETE FROM ai_own_keys WHERE staff_id = ?1", [actor])
                .map_err(StoreError::from)?;
        }
    }
    Ok(WriteOutput::OwnAi(Box::new(next.unwrap_or_default())))
}

fn own(row: &Row<'_>) -> Result<OwnAi, rusqlite::Error> {
    Ok(OwnAi {
        settings: AiSettings {
            revision: row.get("revision")?,
            connection: Some(AiConnection {
                provider: row.get("provider")?,
                protocol: named(row, "protocol", AiProtocol::from_name)?,
                endpoint: row.get("endpoint")?,
            }),
            dialect: named(row, "dialect", AiDialect::from_name)?,
            conversation: AiUse {
                model: row.get("model")?,
                proven: row.get("proven")?,
                on: false,
            },
            ..AiSettings::default()
        },
        key_file: Some(row.get("key_file")?),
    })
}

fn write(db: &Connection, actor: i64, own: &OwnAi) -> Result<(), StoreError> {
    let connection = own.settings.connection.as_ref();
    db.prepare_cached(
        "INSERT INTO ai_own_keys
             (staff_id, revision, key_file, provider, protocol, endpoint, dialect, model, proven)
         VALUES (:staff, :revision, :key_file, :provider, :protocol, :endpoint, :dialect,
             :model, :proven)
         ON CONFLICT (staff_id) DO UPDATE SET revision = excluded.revision,
             key_file = excluded.key_file, provider = excluded.provider,
             protocol = excluded.protocol, endpoint = excluded.endpoint,
             dialect = excluded.dialect, model = excluded.model, proven = excluded.proven",
    )?
    .execute(named_params! {
        ":staff": actor,
        ":revision": own.settings.revision,
        ":key_file": own.key_file,
        ":provider": connection.map(|c| &c.provider),
        ":protocol": connection.map(|c| c.protocol.as_str()),
        ":endpoint": connection.map(|c| &c.endpoint),
        ":dialect": own.settings.dialect.as_str(),
        ":model": own.settings.conversation.model,
        ":proven": own.settings.conversation.proven,
    })?;
    Ok(())
}

impl OwnAiStore for ElzevirStore {
    fn own_ai(&self) -> Result<Vec<(StaffId, OwnAi)>, AiCenterError> {
        self.readers()
            .read(|db| {
                let mut all = db.prepare_cached(
                    "SELECT * FROM ai_own_keys
                     WHERE staff_id NOT IN (SELECT staff_id FROM disabled_staff)
                     ORDER BY staff_id",
                )?;
                let all =
                    all.query_map([], |row| Ok((StaffId(row.get("staff_id")?), own(row)?)))?;
                Ok::<_, StoreError>(all.collect::<Result<_, _>>()?)
            })
            .map_err(|_| AiCenterError::Unavailable)
    }

    fn change_own_ai(&self, actor: StaffId, command: OwnAiCommand) -> Result<OwnAi, AiCenterError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::OwnAi(Box::new(command)))
            .map_err(|_| AiCenterError::Unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::OwnAi(own)) => Ok(*own),
            Err(CommandFailed::Rejected(WriteRefusal::AiCenter(refusal))) => {
                Err(AiCenterError::Refused(refusal))
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(AiCenterError::Denied)
            }
            _ => Err(AiCenterError::Unavailable),
        }
    }
}
