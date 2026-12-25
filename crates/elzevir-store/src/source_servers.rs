// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers records are copied from (docs/specs/catalog/copy-cataloging.md,
//! section 1).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::drafts::DraftField;
use elzevir_app::source_health::{
    DaySums, Health, Heard, KEPT_DAYS, Misconfigured, PauseReason, Standing,
};
use elzevir_app::source_servers::{
    Brought, PasswordState, QuerySettings, RecordCharset, RecordSyntax, ServerAccess,
    ServerCommand, ServerEntry, ServerError, ServerId, ServerLogin, ServerOutput, ServerRecords,
    ServerRefusal, ServerState, SourceServer, SourceServers, SruAccess, SruVersion, Step,
    Z3950Access,
};
use elzevir_app::staff::{Permission, StaffId};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, named_params, params, types::Type};

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// The stored name of the attributes a Z39.50 server gets in every term, among those of
/// the search fields.
const EVERY_TERM: &str = "every";

/// The rows of one server in `source_server_fields`, by their stored name.
type StoredFields = BTreeMap<String, String>;

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn refused(refusal: ServerRefusal) -> Failed {
    CommandFailed::Rejected(refusal.into())
}

/// Applies `command`. Only the installation enters the servers of the file and those of
/// Koha, and only a staff account does the rest.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ServerCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    match command {
        ServerCommand::Discovery(command) if command.is_step() == tx.actor().is_some() => {
            return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
                Permission::CatalogServers,
            )));
        }
        ServerCommand::Discovery(command) if command.is_step() => {}
        ServerCommand::EnterFromFile(_)
        | ServerCommand::MigrateKoha(_)
        | ServerCommand::Heard(_)
            if tx.actor().is_some() =>
        {
            return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
                Permission::CatalogServers,
            )));
        }
        ServerCommand::EnterFromFile(_)
        | ServerCommand::MigrateKoha(_)
        | ServerCommand::Heard(_) => {}
        ServerCommand::Mark { .. } => {
            crate::ai_settings::staff_account(tx, Permission::Cataloguing)?;
        }
        _ => crate::ai_settings::staff_account(tx, Permission::CatalogServers)?,
    }
    let output = match command {
        ServerCommand::Add(entry) => {
            let id = add(db, &checked(entry)?)?;
            ServerOutput::Saved { id, row_version: 1 }
        }
        ServerCommand::Edit {
            id,
            row_version,
            entry,
        } => {
            at_version(db, *id, *row_version)?;
            edit(db, *id, &checked(entry)?)?
        }
        ServerCommand::SetState {
            id,
            row_version,
            state,
        } => {
            at_version(db, *id, *row_version)?;
            set_state(db, *id, *state).map_err(storage)?
        }
        ServerCommand::Move { id, step } => step_over(db, *id, *step)?,
        ServerCommand::Remove { id, row_version } => {
            at_version(db, *id, *row_version)?;
            db.execute("DELETE FROM source_servers WHERE id = ?1", [id.0])
                .map_err(storage)?;
            ServerOutput::Removed
        }
        ServerCommand::Mark { id, asked } => {
            version_of(db, *id)?;
            mark(db, tx.actor(), *id, *asked).map_err(storage)?
        }
        ServerCommand::EnterFromFile(entries) => enter(db, entries)?,
        ServerCommand::MigrateKoha(entries) => ServerOutput::Brought(bring(db, entries)?),
        ServerCommand::Import(entries) => {
            let listed: Vec<ServerEntry> = entries
                .iter()
                .map(|entry| ServerEntry {
                    state: ServerState::Listed,
                    ..entry.clone()
                })
                .collect();
            ServerOutput::Brought(bring(db, &listed)?)
        }
        ServerCommand::Heard(servers) => {
            for heard in servers {
                hear(db, heard).map_err(storage)?;
            }
            ServerOutput::Heard
        }
        ServerCommand::Discovery(command) => {
            crate::server_discovery::apply(db, command).map_err(storage)?;
            ServerOutput::Discovery
        }
    };
    Ok(WriteOutput::SourceServers(output))
}

fn checked(entry: &ServerEntry) -> Result<ServerEntry, Failed> {
    entry
        .clone()
        .checked()
        .map_err(|problem| refused(problem.into()))
}

fn version_of(db: &Connection, id: ServerId) -> Result<i64, Failed> {
    db.query_row(
        "SELECT row_version FROM source_servers WHERE id = ?1",
        [id.0],
        |row| row.get(0),
    )
    .optional()
    .map_err(storage)?
    .ok_or_else(|| refused(ServerRefusal::Gone))
}

fn at_version(db: &Connection, id: ServerId, expected: i64) -> Result<(), Failed> {
    let current = version_of(db, id)?;
    if current == expected {
        Ok(())
    } else {
        Err(refused(ServerRefusal::Stale { current }))
    }
}

/// Whether a server other than `id` has the protocol and name of `entry` (item 2).
fn taken(db: &Connection, entry: &ServerEntry, id: Option<ServerId>) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_servers
                       WHERE kind = ?1 AND name = ?2 AND id IS NOT ?3)",
        params![entry.access.kind(), entry.name, id.map(|id| id.0)],
        |row| row.get(0),
    )
}

fn free(db: &Connection, entry: &ServerEntry, id: Option<ServerId>) -> Result<(), Failed> {
    if taken(db, entry, id).map_err(storage)? {
        return Err(refused(ServerRefusal::Taken {
            kind: entry.access.kind(),
            name: entry.name.clone(),
        }));
    }
    Ok(())
}

/// Adds `entry`, already checked, at the end of the list.
fn add(db: &Connection, entry: &ServerEntry) -> Result<ServerId, Failed> {
    free(db, entry, None)?;
    write(
        db,
        "INSERT INTO source_servers (position, name, records, state, timeout_seconds, country,
             kind, url, version, record_schema, host, port, databases, syntax, encoding)
         VALUES ((SELECT coalesce(max(position), 0) + 1 FROM source_servers),
             :name, :records, :state, :timeout, :country,
             :kind, :url, :version, :schema, :host, :port, :databases, :syntax, :encoding)
         RETURNING id, row_version",
        entry,
        None,
    )
    .map(|(id, _)| id)
    .map_err(storage)
}

fn edit(db: &Connection, id: ServerId, entry: &ServerEntry) -> Result<ServerOutput, Failed> {
    free(db, entry, Some(id))?;
    db.execute(
        "DELETE FROM source_server_fields WHERE server_id = ?1",
        [id.0],
    )
    .map_err(storage)?;
    // Changed, it is asked again (item 17b).
    db.execute(
        "DELETE FROM source_server_health WHERE server_id = ?1",
        [id.0],
    )
    .map_err(storage)?;
    let (id, row_version) = write(
        db,
        "UPDATE source_servers SET row_version = row_version + 1, name = :name,
             records = :records, state = :state, timeout_seconds = :timeout,
             country = :country, kind = :kind, url = :url, version = :version,
             record_schema = :schema, host = :host, port = :port, databases = :databases,
             syntax = :syntax, encoding = :encoding
         WHERE id = :id
         RETURNING id, row_version",
        entry,
        Some(id),
    )
    .map_err(storage)?;
    Ok(ServerOutput::Saved { id, row_version })
}

/// Runs `sql` with the columns of `entry`, and writes its search fields, its login and its
/// exception.
fn write(
    db: &Connection,
    sql: &str,
    entry: &ServerEntry,
    id: Option<ServerId>,
) -> rusqlite::Result<(ServerId, i64)> {
    let (sru, z3950) = match &entry.access {
        ServerAccess::Sru(sru) => (Some(sru), None),
        ServerAccess::Z3950(z3950) => (None, Some(z3950)),
    };
    let mut statement = db.prepare_cached(sql)?;
    if let Some(id) = id {
        statement.raw_bind_parameter(":id", id.0)?;
    }
    for (name, value) in named_params! {
        ":name": entry.name,
        ":records": entry.records.as_str(),
        ":state": entry.state.as_str(),
        ":timeout": entry.timeout_seconds,
        ":country": entry.country,
        ":kind": entry.access.kind(),
        ":url": sru.map(|sru| &sru.url),
        ":version": sru.map(|sru| sru.version.as_str()),
        ":schema": sru.map(|sru| &sru.record_schema),
        ":host": z3950.map(|z3950| &z3950.host),
        ":port": z3950.map(|z3950| z3950.port),
        ":databases": z3950.map(|z3950| z3950.databases.join(",")),
        ":syntax": z3950.map(|z3950| z3950.syntax.as_str()),
        ":encoding": z3950.map(|z3950| z3950.charset.as_str()),
    } {
        statement.raw_bind_parameter(*name, *value)?;
    }
    let (id, row_version): (i64, i64) = {
        let mut rows = statement.raw_query();
        let row = rows.next()?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        (row.get(0)?, row.get(1)?)
    };
    for (field, index) in stored_fields(&entry.access) {
        db.execute(
            "INSERT INTO source_server_fields (server_id, field, index_name) VALUES (?1, ?2, ?3)",
            params![id, field, index],
        )?;
    }
    db.execute(
        "DELETE FROM source_server_logins WHERE server_id = ?1",
        [id],
    )?;
    if entry.login != ServerLogin::default() {
        let (password, file) = match &entry.login.password {
            PasswordState::None => ("none", None),
            PasswordState::Needed => ("needed", None),
            PasswordState::Kept(file) => ("kept", Some(file)),
        };
        db.execute(
            "INSERT INTO source_server_logins (server_id, group_name, login, password, file)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, entry.login.group, entry.login.name, password, file],
        )?;
    }
    db.execute(
        "DELETE FROM source_server_own_network WHERE server_id = ?1",
        [id],
    )?;
    if entry.own_network {
        db.execute(
            "INSERT INTO source_server_own_network (server_id) VALUES (?1)",
            [id],
        )?;
    }
    Ok((ServerId(id), row_version))
}

/// The rows of `source_server_fields`: the index of each search field in SRU and its
/// attributes in Z39.50, where [`EVERY_TERM`] holds those of every term.
fn stored_fields(access: &ServerAccess) -> Vec<(&'static str, String)> {
    match access {
        ServerAccess::Sru(sru) => sru
            .fields
            .iter()
            .map(|(field, index)| (field.name(), index.clone()))
            .collect(),
        ServerAccess::Z3950(z3950) => {
            let fields = z3950.query.fields.iter();
            let every = &z3950.query.every;
            fields
                .map(|(field, attributes)| (field.name(), attributes.to_string()))
                .chain((!every.is_empty()).then(|| (EVERY_TERM, every.to_string())))
                .collect()
        }
    }
}

fn set_state(db: &Connection, id: ServerId, state: ServerState) -> rusqlite::Result<ServerOutput> {
    let row_version = db.query_row(
        "UPDATE source_servers SET state = ?2, row_version = row_version + 1 WHERE id = ?1
         RETURNING row_version",
        params![id.0, state.as_str()],
        |row| row.get(0),
    )?;
    Ok(ServerOutput::Saved { id, row_version })
}

/// Changes places with the server above or below, among those with the same kind of
/// records that are as hidden or shown as this one.
fn step_over(db: &Connection, id: ServerId, step: Step) -> Result<ServerOutput, Failed> {
    version_of(db, id)?;
    let neighbour = match step {
        Step::Up => {
            "SELECT o.id FROM source_servers o JOIN source_servers s ON s.id = ?1
             WHERE o.records = s.records AND (o.state = 'hidden') = (s.state = 'hidden')
               AND o.position < s.position ORDER BY o.position DESC LIMIT 1"
        }
        Step::Down => {
            "SELECT o.id FROM source_servers o JOIN source_servers s ON s.id = ?1
             WHERE o.records = s.records AND (o.state = 'hidden') = (s.state = 'hidden')
               AND o.position > s.position ORDER BY o.position LIMIT 1"
        }
    };
    let other: Option<i64> = db
        .query_row(neighbour, [id.0], |row| row.get(0))
        .optional()
        .map_err(storage)?;
    if let Some(other) = other {
        db.execute(
            "UPDATE source_servers SET position =
                 (SELECT sum(position) FROM source_servers WHERE id IN (?1, ?2)) - position
             WHERE id IN (?1, ?2)",
            [id.0, other],
        )
        .map_err(storage)?;
    }
    Ok(ServerOutput::Moved)
}

/// Keeps how one server is after a search, unless the list lost it meanwhile.
fn hear(db: &Connection, heard: &Heard) -> rusqlite::Result<()> {
    let Heard {
        server,
        health,
        day,
        sums,
    } = heard;
    let listed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_servers WHERE id = ?1)",
        [server.0],
        |row| row.get(0),
    )?;
    if !listed {
        return Ok(());
    }
    if *health == Health::default() {
        db.execute(
            "DELETE FROM source_server_health WHERE server_id = ?1",
            [server.0],
        )?;
    } else {
        let (standing, until) = stored_standing(health.standing);
        db.execute(
            "INSERT OR REPLACE INTO source_server_health
                 (server_id, standing, until, failures, pauses, slower_until)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                server.0,
                standing,
                until.map(|at| at.to_string()),
                health.failures,
                health.pauses,
                health.slower_until.map(|at| at.to_string()),
            ],
        )?;
    }
    if sums.asked() == 0 {
        return Ok(());
    }
    db.execute(
        "INSERT INTO source_server_days (server_id, day, answered, no_name, no_connection,
             no_answer, blocked, asked_for_less, answered_in)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (server_id, day) DO UPDATE SET
             answered = answered + excluded.answered,
             no_name = no_name + excluded.no_name,
             no_connection = no_connection + excluded.no_connection,
             no_answer = no_answer + excluded.no_answer,
             blocked = blocked + excluded.blocked,
             asked_for_less = asked_for_less + excluded.asked_for_less,
             answered_in = answered_in + excluded.answered_in",
        params![
            server.0,
            day.to_string(),
            sums.answered,
            sums.no_name,
            sums.no_connection,
            sums.no_answer,
            sums.blocked,
            sums.asked_for_less,
            i64::try_from(sums.answered_in).unwrap_or(i64::MAX),
        ],
    )?;
    db.execute(
        "DELETE FROM source_server_days WHERE server_id = ?1 AND day <= date(?2, ?3)",
        params![server.0, day.to_string(), format!("-{KEPT_DAYS} days")],
    )?;
    Ok(())
}

/// The stored name of `standing`, with the end of a pause.
const fn stored_standing(standing: Standing) -> (&'static str, Option<Timestamp>) {
    match standing {
        Standing::Asked => ("asked", None),
        Standing::Paused { why, until } => (
            match why {
                PauseReason::Failures => "failures",
                PauseReason::Blocked => "blocked",
                PauseReason::AskedForLess => "asked_for_less",
            },
            Some(until),
        ),
        Standing::Misconfigured(what) => (
            match what {
                Misconfigured::NoAddress => "no_address",
                Misconfigured::NotListening => "not_listening",
                Misconfigured::Insecure => "insecure",
            },
            None,
        ),
    }
}

fn read_health(row: &Row<'_>) -> rusqlite::Result<(ServerId, Health)> {
    let at = |column| -> rusqlite::Result<Option<Timestamp>> {
        row.get::<_, Option<String>>(column)?
            .map(|text| text.parse().map_err(|_| unknown(column)))
            .transpose()
    };
    let paused = |why| -> rusqlite::Result<Standing> {
        let until = at("until")?.ok_or_else(|| unknown("until"))?;
        Ok(Standing::Paused { why, until })
    };
    let standing = match row.get::<_, String>("standing")?.as_str() {
        "asked" => Standing::Asked,
        "failures" => paused(PauseReason::Failures)?,
        "blocked" => paused(PauseReason::Blocked)?,
        "asked_for_less" => paused(PauseReason::AskedForLess)?,
        "no_address" => Standing::Misconfigured(Misconfigured::NoAddress),
        "not_listening" => Standing::Misconfigured(Misconfigured::NotListening),
        "insecure" => Standing::Misconfigured(Misconfigured::Insecure),
        _ => return Err(unknown("standing")),
    };
    let health = Health::kept(
        standing,
        row.get("failures")?,
        row.get("pauses")?,
        at("slower_until")?,
    );
    Ok((ServerId(row.get("server_id")?), health))
}

fn read_day(row: &Row<'_>) -> rusqlite::Result<(Date, DaySums)> {
    let day: String = row.get("day")?;
    let sums = DaySums {
        answered: row.get("answered")?,
        no_name: row.get("no_name")?,
        no_connection: row.get("no_connection")?,
        no_answer: row.get("no_answer")?,
        blocked: row.get("blocked")?,
        asked_for_less: row.get("asked_for_less")?,
        answered_in: u64::try_from(row.get::<_, i64>("answered_in")?).unwrap_or_default(),
    };
    Ok((day.parse().map_err(|_| unknown("day"))?, sums))
}

fn mark(
    db: &Connection,
    staff: Option<i64>,
    id: ServerId,
    asked: Option<bool>,
) -> rusqlite::Result<ServerOutput> {
    match asked {
        Some(asked) => db.execute(
            "INSERT INTO source_server_marks (staff_id, server_id, asked) VALUES (?1, ?2, ?3)
             ON CONFLICT (staff_id, server_id) DO UPDATE SET asked = excluded.asked",
            params![staff, id.0, asked],
        )?,
        None => db.execute(
            "DELETE FROM source_server_marks WHERE staff_id = ?1 AND server_id = ?2",
            params![staff, id.0],
        )?,
    };
    Ok(ServerOutput::Marked)
}

/// The servers of `elzevir.toml` enter once, in their order, each unless the list already
/// has its protocol and name (item 3).
fn enter(db: &Connection, entries: &[ServerEntry]) -> Result<ServerOutput, Failed> {
    if entries.is_empty() || entered(db).map_err(storage)? {
        return Ok(ServerOutput::Entered(Vec::new()));
    }
    let mut ids = Vec::new();
    for entry in entries {
        let entry = checked(entry)?;
        if !taken(db, &entry, None).map_err(storage)? {
            ids.push(add(db, &entry)?);
        }
    }
    db.execute("INSERT INTO source_server_entry (id) VALUES (1)", [])
        .map_err(storage)?;
    Ok(ServerOutput::Entered(ids))
}

/// The servers of another list enter after those listed, in their order. The same server
/// does not enter twice, and one whose name is taken gets a number (items 9b and 9c).
fn bring(db: &Connection, entries: &[ServerEntry]) -> Result<Brought, Failed> {
    let mut brought = Brought::default();
    let mut listed: Vec<ServerEntry> = read(db)
        .map_err(storage)?
        .into_iter()
        .map(|server| server.entry)
        .collect();
    for entry in entries {
        let mut entry = checked(entry)?;
        if listed.iter().any(|server| server.is_same_server(&entry)) {
            brought.listed.push(entry.name);
            continue;
        }
        let kind = entry.access.kind();
        let name = entry.free_name(|name| {
            listed
                .iter()
                .any(|server| server.access.kind() == kind && server.name == name)
        });
        if name != entry.name {
            brought.renamed.push((entry.name, name.clone()));
            entry.name = name;
        }
        brought.entered.push(add(db, &entry)?);
        brought.in_use += usize::from(entry.state == ServerState::InUse);
        listed.push(entry);
    }
    Ok(brought)
}

fn entered(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_server_entry)",
        [],
        |row| row.get(0),
    )
}

fn read(db: &Connection) -> rusqlite::Result<Vec<SourceServer>> {
    let mut fields: BTreeMap<i64, StoredFields> = BTreeMap::new();
    let mut statement =
        db.prepare_cached("SELECT server_id, field, index_name FROM source_server_fields")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        fields
            .entry(row.get(0)?)
            .or_default()
            .insert(row.get(1)?, row.get(2)?);
    }
    let mut logins = logins(db)?;
    let own_network = on_own_network(db)?;
    db.prepare_cached("SELECT * FROM source_servers ORDER BY position, id")?
        .query_map([], |row| {
            let id = row.get("id")?;
            let login = logins.remove(&id).unwrap_or_default();
            let mut server = server(row, id, fields.remove(&id).unwrap_or_default(), login)?;
            server.entry.own_network = own_network.contains(&id);
            Ok(server)
        })?
        .collect()
}

/// The logins of the servers that have one. A database of the version before this one, which
/// the command line may read, has no table of them.
fn logins(db: &Connection) -> rusqlite::Result<BTreeMap<i64, ServerLogin>> {
    if !has_table(db, "source_server_logins")? {
        return Ok(BTreeMap::new());
    }
    db.prepare_cached(
        "SELECT server_id, group_name, login, password, file FROM source_server_logins",
    )?
    .query_map([], |row| {
        let state: String = row.get(3)?;
        let password = match (&*state, row.get(4)?) {
            ("kept", Some(file)) => PasswordState::Kept(file),
            ("needed", _) => PasswordState::Needed,
            _ => PasswordState::None,
        };
        let login = ServerLogin {
            group: row.get(1)?,
            name: row.get(2)?,
            password,
        };
        Ok((row.get(0)?, login))
    })?
    .collect()
}

/// The servers that may be on the library's own network (item 22), in a database that may be
/// of the version before the table.
fn on_own_network(db: &Connection) -> rusqlite::Result<BTreeSet<i64>> {
    if !has_table(db, "source_server_own_network")? {
        return Ok(BTreeSet::new());
    }
    db.prepare_cached("SELECT server_id FROM source_server_own_network")?
        .query_map([], |row| row.get(0))?
        .collect()
}

fn has_table(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
}

fn server(
    row: &Row<'_>,
    id: i64,
    fields: StoredFields,
    login: ServerLogin,
) -> rusqlite::Result<SourceServer> {
    let kind: String = row.get("kind")?;
    let access = if kind == "sru" {
        ServerAccess::Sru(SruAccess {
            url: row.get("url")?,
            version: named(row, "version", SruVersion::from_name)?,
            record_schema: row.get("record_schema")?,
            fields: search_fields(fields)?,
        })
    } else {
        ServerAccess::Z3950(Z3950Access {
            host: row.get("host")?,
            port: row.get("port")?,
            databases: row
                .get::<_, String>("databases")?
                .split(',')
                .map(str::to_owned)
                .collect(),
            syntax: named(row, "syntax", RecordSyntax::from_name)?,
            charset: named(row, "encoding", RecordCharset::from_name)?,
            query: query(fields)?,
        })
    };
    Ok(SourceServer {
        id: ServerId(id),
        row_version: row.get("row_version")?,
        entry: ServerEntry {
            name: row.get("name")?,
            records: named(row, "records", ServerRecords::from_name)?,
            access,
            timeout_seconds: row.get("timeout_seconds")?,
            country: row.get("country")?,
            state: named(row, "state", ServerState::from_name)?,
            login,
            own_network: false,
        },
    })
}

/// The search field of each stored name.
fn search_fields(fields: StoredFields) -> rusqlite::Result<BTreeMap<DraftField, String>> {
    let known = |(name, index): (String, String)| {
        let field = DraftField::from_name(&name).ok_or_else(|| unknown("field"))?;
        Ok((field, index))
    };
    fields.into_iter().map(known).collect()
}

/// The attributes of a Z39.50 server.
fn query(mut fields: StoredFields) -> rusqlite::Result<QuerySettings> {
    let every = fields.remove(EVERY_TERM).unwrap_or_default();
    let fields = search_fields(fields)?;
    QuerySettings::read(&every, fields.iter().map(|(field, own)| (*field, &**own)))
        .map_err(|_| unknown("attributes"))
}

fn named<T>(row: &Row<'_>, column: &str, parse: impl Fn(&str) -> Option<T>) -> rusqlite::Result<T> {
    let name: String = row.get(column)?;
    parse(&name).ok_or_else(|| unknown(column))
}

fn unknown(column: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        Type::Text,
        format!("unknown {column} in the list of servers").into(),
    )
}

/// The list in the database at `path`, read without opening the store, so that a command
/// line can ask the servers while Elzevir runs. `None` while the servers of the file did
/// not enter and nobody wrote another: the file is still the list.
///
/// # Errors
///
/// When the database cannot be read.
pub fn source_servers_at(path: &std::path::Path) -> Result<Option<Vec<SourceServer>>, StoreError> {
    if !path.is_file() {
        return Ok(None);
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // A database of an earlier version has no list yet.
    if !has_table(&db, "source_server_entry")? {
        return Ok(None);
    }
    let servers = read(&db)?;
    Ok((!servers.is_empty() || entered(&db)?).then_some(servers))
}

impl SourceServers for ElzevirStore {
    fn health(&self) -> Result<BTreeMap<ServerId, Health>, ServerError> {
        self.readers()
            .read(|db| {
                db.prepare_cached("SELECT * FROM source_server_health")?
                    .query_map([], read_health)?
                    .collect()
            })
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }

    fn days(&self, server: ServerId) -> Result<Vec<(Date, DaySums)>, ServerError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(
                    "SELECT * FROM source_server_days WHERE server_id = ?1 ORDER BY day DESC",
                )?
                .query_map([server.0], read_day)?
                .collect()
            })
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }

    fn servers(&self) -> Result<Vec<SourceServer>, ServerError> {
        self.readers()
            .read(read)
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }

    fn marks(&self, staff: StaffId) -> Result<BTreeMap<ServerId, bool>, ServerError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(
                    "SELECT server_id, asked FROM source_server_marks WHERE staff_id = ?1",
                )?
                .query_map([staff.0], |row| Ok((ServerId(row.get(0)?), row.get(1)?)))?
                .collect()
            })
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }

    fn change_server(
        &self,
        staff: Option<StaffId>,
        command: ServerCommand,
    ) -> Result<ServerOutput, ServerError> {
        let command = WriteCommand::SourceServers(command);
        let pending = match staff {
            Some(staff) => self.submit_as(staff.0, command),
            None => self.submit(command),
        }
        .map_err(|_| ServerError::Unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::SourceServers(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::SourceServers(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(ServerError::Denied),
            _ => Err(ServerError::Unavailable),
        }
    }
}
