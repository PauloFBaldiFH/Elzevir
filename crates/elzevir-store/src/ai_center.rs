// SPDX-License-Identifier: GPL-3.0-or-later
//! The one row of the AI Center (docs/specs/interface/assistant.md, item 2.10).

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};
use elzevir_app::ai_center::{
    AiCenterCommand, AiCenterError, AiCenterStore, AiConnection, AiDialect, AiLimits, AiProtocol,
    AiSettings, AiUse,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};
use rusqlite::{Connection, Row, named_params, types::Type};

/// Adds one choice of the library to the row, turned off, when the row lacks it. So a step
/// run again on a schema that already has it changes nothing. `choice` is a name of this
/// crate, never something typed.
pub(crate) fn add_choice(connection: &Connection, choice: &'static str) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('ai_center') WHERE name = ?1)",
        [choice],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(&format!(
        "ALTER TABLE ai_center ADD COLUMN {choice} INTEGER NOT NULL DEFAULT 0
             CHECK ({choice} IN (0, 1))"
    ))
}

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &AiCenterCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    crate::ai_settings::staff_account(tx, Permission::System)?;
    let next = read(tx.connection())?
        .after(command)
        .map_err(|refusal| CommandFailed::Rejected(refusal.into()))?;
    write(tx.connection(), &next)?;
    Ok(WriteOutput::AiCenter(Box::new(next)))
}

pub(crate) fn read(db: &Connection) -> Result<AiSettings, StoreError> {
    let mut query = db.prepare_cached("SELECT * FROM ai_center WHERE id = 1")?;
    Ok(query.query_row([], settings)?)
}

fn settings(row: &Row<'_>) -> Result<AiSettings, rusqlite::Error> {
    let connection = match row.get::<_, Option<String>>("provider")? {
        Some(provider) => Some(AiConnection {
            provider,
            protocol: named(row, "protocol", AiProtocol::from_name)?,
            endpoint: row.get("endpoint")?,
        }),
        None => None,
    };
    Ok(AiSettings {
        revision: row.get("revision")?,
        enabled: row.get("enabled")?,
        connection,
        dialect: named(row, "dialect", AiDialect::from_name)?,
        conversation: AiUse {
            model: row.get("conversation_model")?,
            proven: row.get("conversation_proven")?,
            on: row.get("conversation_on")?,
        },
        photos: AiUse {
            model: row.get("photos_model")?,
            proven: row.get("photos_proven")?,
            on: row.get("photos_on")?,
        },
        suggestions: AiUse {
            model: row.get("suggestions_model")?,
            proven: None,
            on: row.get("suggestions_on")?,
        },
        limits: AiLimits {
            institution: row.get("institution_limit")?,
            operator: row.get("operator_limit")?,
        },
        own_keys: row.get("own_keys")?,
        patrons: row.get("patrons")?,
    })
}

pub(crate) fn named<T>(
    row: &Row<'_>,
    column: &str,
    read: impl Fn(&str) -> Option<T>,
) -> Result<T, rusqlite::Error> {
    let name: String = row.get(column)?;
    read(&name).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(0, Type::Text, format!("unknown {column}").into())
    })
}

pub(crate) fn write(db: &Connection, s: &AiSettings) -> Result<(), StoreError> {
    let connection = s.connection.as_ref();
    db.prepare_cached(
        "UPDATE ai_center SET revision = :revision, enabled = :enabled,
             provider = :provider, protocol = :protocol, endpoint = :endpoint,
             dialect = :dialect,
             conversation_model = :conversation_model,
             conversation_proven = :conversation_proven, conversation_on = :conversation_on,
             photos_model = :photos_model, photos_proven = :photos_proven,
             photos_on = :photos_on,
             suggestions_model = :suggestions_model, suggestions_on = :suggestions_on,
             institution_limit = :institution_limit, operator_limit = :operator_limit,
             own_keys = :own_keys, patrons = :patrons
         WHERE id = 1",
    )?
    .execute(named_params! {
        ":revision": s.revision,
        ":enabled": s.enabled,
        ":provider": connection.map(|c| &c.provider),
        ":protocol": connection.map(|c| c.protocol.as_str()),
        ":endpoint": connection.map(|c| &c.endpoint),
        ":dialect": s.dialect.as_str(),
        ":conversation_model": s.conversation.model,
        ":conversation_proven": s.conversation.proven,
        ":conversation_on": s.conversation.on,
        ":photos_model": s.photos.model,
        ":photos_proven": s.photos.proven,
        ":photos_on": s.photos.on,
        ":suggestions_model": s.suggestions.model,
        ":suggestions_on": s.suggestions.on,
        ":institution_limit": s.limits.institution,
        ":operator_limit": s.limits.operator,
        ":own_keys": s.own_keys,
        ":patrons": s.patrons,
    })?;
    Ok(())
}

impl AiCenterStore for ElzevirStore {
    fn ai_settings(&self) -> Result<AiSettings, AiCenterError> {
        self.readers()
            .read(read)
            .map_err(|_| AiCenterError::Unavailable)
    }

    fn change_ai(
        &self,
        actor: StaffId,
        command: AiCenterCommand,
    ) -> Result<AiSettings, AiCenterError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::AiCenter(Box::new(command)))
            .map_err(|_| AiCenterError::Unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::AiCenter(settings)) => Ok(*settings),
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
