// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs a statement an operator wrote over a copy of the relations it reads
//! (docs/specs/operations/reports.md, "Relations for SQL"; ADR 0035).
//!
//! The statement never meets the library's database. It is prepared over empty relations,
//! which says what it reads; those columns are copied, with what the account may see; and
//! then it runs over the copy, on a connection that holds nothing else.

use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::reports::compiler::{
    Access, Given, Published, Storage, columns, key, published, rows, storage,
};
use elzevir_app::reports::definition::MAX_QUESTIONS;
use elzevir_app::reports::model::{EntityId, Exposure, Scope};
use elzevir_app::reports::projections::STUDIO;
use elzevir_app::reports::run::{MAX_PAGE, Piece, Visited};
use elzevir_app::reports::sql::{
    Asked, Filled, Flaw, MAX_COLUMNS, MAX_COPY, MAX_PAGE_BYTES, MAX_STATEMENT, MAX_VALUE, Query,
    SqlError, SqlPage, TODAY, VALUE, Wrong, is_function, place_of, reads_clock, reads_sample,
};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::totals::FundValues;
use jiff::civil::Date;
use rusqlite::config::DbConfig;
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::{ToSqlOutput, Value, ValueRef};
use rusqlite::{Connection, Error, ErrorCode, PrepFlags, Statement, params_from_iter};

use super::run::{self, Account, Closed};

/// The columns a statement reads of each relation.
type Reads = Vec<(EntityId, Vec<&'static str>)>;

/// What the message of an error says when a statement asked for the present moment.
const CLOCK: &str = "the clock is not read";

/// One page of the answer, and how many lines it has.
pub(super) fn page(
    library: Connection,
    operator: StaffId,
    asked: Asked<'_>,
    limit: Duration,
) -> Result<SqlPage, SqlError> {
    let needed = [STUDIO, &[Permission::ReportSql]].concat();
    let mut copy = Copied::new(library, operator, &needed, asked.filled, limit)?;
    let most = asked.most.min(MAX_PAGE);
    let (mut lines, mut total, mut bytes) = (Vec::new(), 0_u64, 0);
    let mut headings = Vec::new();
    copy.answer(asked.filled, &mut |found| {
        let line = match found {
            Found::Headings(names) => {
                headings = names.to_vec();
                return Ok(ControlFlow::Continue(()));
            }
            Found::Line(line) => line,
        };
        if total >= asked.skip && total - asked.skip < most {
            let line = line()?;
            let texts = line.iter().map(|cell| match cell {
                Some(Cell::Text(text)) => text.len(),
                _ => 0,
            });
            bytes += texts.sum::<usize>();
            if bytes > MAX_PAGE_BYTES {
                return Err(Wrong::Heavy.into());
            }
            lines.push(line);
        }
        total += 1;
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(SqlPage {
        headings,
        lines,
        total,
        branches: copy.branches,
        personal: copy.personal,
    })
}

/// Gives every line of the answer to `visit` until it breaks.
pub(super) fn visit(
    library: Connection,
    operator: StaffId,
    filled: Filled<'_>,
    limit: Duration,
    visit: &mut dyn FnMut(Piece) -> ControlFlow<()>,
) -> Result<Visited, SqlError> {
    let needed = [STUDIO, &[Permission::ReportSql, Permission::ReportExport]].concat();
    let mut copy = Copied::new(library, operator, &needed, filled, limit)?;
    copy.answer(filled, &mut |found| {
        Ok(visit(match found {
            Found::Headings(names) => Piece::Heads(
                (names.iter())
                    .map(|name| Some(Cell::Text(name.clone())))
                    .collect(),
            ),
            Found::Line(line) => Piece::Line(line()?),
        }))
    })?;
    Ok(Visited {
        totals: None,
        personal: copy.personal,
    })
}

/// Whether a statement the library keeps, with its questions, can run, whoever runs it.
pub(super) fn accepts(text: &str) -> bool {
    if reads_sample(text) {
        return super::studio::accepts_sql(text);
    }
    let Ok(query) = Query::read(text) else {
        return false;
    };
    let every: Vec<_> = (EntityId::ALL.into_iter())
        .map(|entity| Published {
            entity,
            columns: columns(entity).collect(),
        })
        .collect();
    let deadline = Instant::now() + Duration::from_millis(250);
    learn(&query, &every, deadline).is_ok()
}

/// The relations a statement reads, apart from the library.
struct Copied {
    db: Connection,
    relations: Vec<Published>,
    limit: Duration,
    branches: Option<Vec<String>>,
    personal: Vec<&'static str>,
}

impl Copied {
    /// Copies what this statement reads, as this account may, all of it at one instant.
    fn new(
        mut library: Connection,
        operator: StaffId,
        needed: &[Permission],
        Filled {
            query,
            answers,
            today,
            funds,
        }: Filled<'_>,
        limit: Duration,
    ) -> Result<Self, SqlError> {
        query.fits(answers)?;
        let database = |error: Error| failed(error, limit, &[]);
        run::lend(&library).map_err(database)?;
        // The first statement of a connection reads the whole schema, which is not of the
        // report: it is read before the deadline.
        drop((library.prepare("SELECT 1 FROM staff_accounts")).map_err(database)?);
        let deadline = Instant::now() + limit;
        until(&mut library, deadline).map_err(database)?;
        let tx = library.transaction().map_err(database)?;
        let Account {
            permissions,
            branches,
            names,
            funds: usable,
        } = run::account(&tx, operator, |held| {
            needed.iter().all(|one| held.contains(one))
        })
        .map_err(|error| match error {
            Closed::NotAllowed => SqlError::NotAllowed,
            Closed::Unavailable(error) => SqlError::Unavailable(error),
            Closed::Database(error) => database(error),
        })?;
        let access = Access {
            branches: &branches,
            permissions: &permissions,
            funds: &usable,
        };
        let open = published(access);
        let reads = learn(query, &open, deadline)
            .map_err(|error| explained(query, access, deadline, error))?;

        let mut db = Connection::open("").map_err(database)?;
        prepare(&mut db, deadline).map_err(database)?;
        list_answers(&mut db, query, answers).map_err(database)?;
        for (at, (entity, only)) in reads.iter().enumerate() {
            let left = || -> Vec<_> { reads.iter().skip(at).map(|(entity, _)| *entity).collect() };
            create(&db, *entity, only)
                .and_then(|kept| {
                    let rows = rows(*entity, &kept, &reads, today, funds, access)
                        .map_err(|_| Error::InvalidQuery)?;
                    fill(&tx, &mut db, *entity, kept.len(), &rows)
                })
                .map_err(|error| failed(error, limit, &left()))?;
        }
        let limited =
            |(entity, _): &(EntityId, _)| matches!(entity.entity().scope, Scope::GrantedBranch(_));
        Ok(Self {
            db,
            limit,
            branches: reads.iter().any(limited).then_some(names),
            personal: personal(&reads),
            relations: (reads.into_iter())
                .map(|(entity, columns)| Published { entity, columns })
                .collect(),
        })
    }

    /// Runs the statement over the copy and gives its headings and each line to `visit`, until
    /// it breaks.
    fn answer(
        &mut self,
        Filled {
            query,
            answers,
            today,
            ..
        }: Filled<'_>,
        visit: &mut dyn FnMut(Found<'_>) -> Result<ControlFlow<()>, SqlError>,
    ) -> Result<(), SqlError> {
        let limit = self.limit;
        let seen = guard(&mut self.db, &self.relations, query)
            .map_err(|error| failed(error, limit, &[]))?;
        let mut prepared = one_read(&self.db, &query.statement)
            .map_err(|error| wrong(&query.statement, error, &seen))?;
        let headings: Vec<_> = prepared.column_names().map(str::to_owned).collect();
        let running = |error| failed(error, limit, &[]);
        if let Some(place) = prepared.parameter_index(TODAY).map_err(running)? {
            (prepared.raw_bind_parameter(place, today.to_string())).map_err(running)?;
        }
        for (question, given) in query.questions.iter().zip(answers) {
            if let (false, [one]) = (question.several, given.as_slice())
                && let Some(place) =
                    (prepared.parameter_index(&format!(":{}", question.name))).map_err(running)?
            {
                (prepared.raw_bind_parameter(place, value(one))).map_err(running)?;
            }
        }
        if visit(Found::Headings(&headings))?.is_break() {
            return Ok(());
        }
        let mut lines = prepared.raw_query();
        while let Some(row) = lines.next().map_err(running)? {
            let line = || {
                (0..headings.len())
                    .map(|at| cell(row.get_ref(at).map_err(running)?))
                    .collect()
            };
            if visit(Found::Line(&line))?.is_break() {
                break;
            }
        }
        Ok(())
    }
}

type Line = Vec<Option<Cell>>;

/// What an answer gives as it is read.
enum Found<'a> {
    /// The names of its columns: once, before any line.
    Headings(&'a [String]),
    /// A line, which is read only when it is asked for.
    Line(&'a dyn Fn() -> Result<Line, SqlError>),
}

/// What the authorizer of SQLite was asked for while it prepared a statement.
#[derive(Default)]
struct Seen {
    read: BTreeSet<(EntityId, &'static str)>,
    /// The questions whose several answers are read, by their place.
    asked: BTreeSet<usize>,
    refused: Option<Wrong>,
}

/// The columns this statement reads, as SQLite says while it prepares it over relations with
/// no row.
fn learn(query: &Query, open: &[Published], deadline: Instant) -> Result<Reads, SqlError> {
    let statement = query.statement.as_str();
    if statement.len() > MAX_STATEMENT {
        return Err(Wrong::Long.into());
    }
    if reads_clock(statement) {
        return Err(Wrong::Clock.into());
    }
    let database = |error: Error| SqlError::Unavailable(error.to_string());
    let mut db = Connection::open_in_memory().map_err(database)?;
    prepare(&mut db, deadline).map_err(database)?;
    for Published { entity, columns } in open {
        create(&db, *entity, columns).map_err(database)?;
    }
    let none = vec![Vec::new(); query.questions.len()];
    list_answers(&mut db, query, &none).map_err(database)?;
    let seen = guard(&mut db, open, query).map_err(database)?;
    let prepared = one_read(&db, statement).map_err(|error| wrong(statement, error, &seen))?;
    let parameters: Vec<_> = (1..=prepared.parameter_count())
        .map(|place| prepared.parameter_name(place).unwrap_or("?").to_owned())
        .collect();
    drop(prepared);
    let named =
        |name: &str| (parameters.iter()).any(|parameter| parameter.strip_prefix(':') == Some(name));
    let one = |parameter: &str| {
        (query.questions.iter()).any(|question| {
            !question.several && parameter.strip_prefix(':') == Some(&question.name)
        })
    };
    if let Some(other) = (parameters.iter()).find(|name| *name != TODAY && !one(name)) {
        return Err(Wrong::Parameter(other.clone()).into());
    }
    let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    for (at, question) in query.questions.iter().enumerate() {
        let used = if question.several {
            seen.asked.contains(&at)
        } else {
            named(&question.name)
        };
        if !used {
            return Err(Wrong::Unused(question.name.clone()).into());
        }
    }
    Ok((open.iter())
        .filter_map(|Published { entity, columns }| {
            let of = |column| seen.read.contains(&(*entity, column));
            let read: Vec<_> = columns
                .iter()
                .copied()
                .filter(|column| of(column))
                .collect();
            // Rows that are only counted are reported with no column.
            (!read.is_empty() || of("")).then_some((*entity, read))
        })
        .collect())
}

/// Why a statement this account cannot run is refused: when it would run over all there is,
/// what is missing is a permission, and the answer says which.
fn explained(query: &Query, access: Access<'_>, deadline: Instant, error: SqlError) -> SqlError {
    let unknown = |what: &Wrong| matches!(what, Wrong::Relation(_) | Wrong::Column(_));
    if !matches!(&error, SqlError::Wrong(Flaw { what, .. }) if unknown(what)) {
        return error;
    }
    let every: Vec<_> = (EntityId::ALL.into_iter())
        .map(|entity| Published {
            entity,
            columns: columns(entity).collect(),
        })
        .collect();
    let Ok(reads) = learn(query, &every, deadline) else {
        return error;
    };
    (reads.iter())
        .find_map(|(entity, columns)| {
            let columns = if columns.is_empty() {
                &key(*entity)
            } else {
                columns
            };
            rows(
                *entity,
                columns,
                &[],
                Date::MIN,
                FundValues::default(),
                access,
            )
            .err()
        })
        .map_or(error, SqlError::Refused)
}

/// One statement that reads and answers with columns, and nothing else.
fn one_read<'db>(db: &'db Connection, statement: &str) -> Result<Statement<'db>, Error> {
    let prepared = db.prepare_with_flags(statement, PrepFlags::SQLITE_PREPARE_NO_VTAB)?;
    if !prepared.readonly() || prepared.is_explain() != 0 || prepared.column_count() == 0 {
        return Err(Error::InvalidQuery);
    }
    Ok(prepared)
}

/// Makes a connection of its own ready to be filled.
fn prepare(db: &mut Connection, deadline: Instant) -> rusqlite::Result<()> {
    db.execute_batch(
        "PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA temp_store = FILE;
         PRAGMA trusted_schema = OFF;",
    )?;
    let page: u64 = db.query_row("PRAGMA page_size", [], |row| {
        row.get::<_, i64>(0).map(super::count)
    })?;
    db.pragma_update(
        None,
        "max_page_count",
        i64::try_from(MAX_COPY / page.max(1)).unwrap_or(i64::MAX),
    )?;
    until(db, deadline)
}

/// Interrupts whatever this connection does from then on.
fn until(db: &mut Connection, deadline: Instant) -> rusqlite::Result<()> {
    db.progress_handler(4096, Some(move || Instant::now() >= deadline))
}

/// Creates the relation of an entity with these columns and those of its key, and returns
/// them in their order. One with no key has a column at least, because its rows can be counted.
fn create(
    db: &Connection,
    entity: EntityId,
    only: &[&'static str],
) -> rusqlite::Result<Vec<&'static str>> {
    let key = key(entity);
    let mut kept: Vec<_> = columns(entity)
        .filter(|column| only.contains(column) || key.contains(column))
        .collect();
    if kept.is_empty() {
        kept.extend(columns(entity).next());
    }
    let mut columns: Vec<_> = (kept.iter())
        .map(|column| {
            let kind = match storage(entity, column) {
                Storage::Integer => "INTEGER",
                Storage::Text => "TEXT",
            };
            format!("{column} {kind}")
        })
        .collect();
    if !key.is_empty() {
        columns.push(format!("PRIMARY KEY ({})", key.join(", ")));
    }
    let rowid = if key.len() > 1 { " WITHOUT ROWID" } else { "" };
    db.execute_batch(&format!(
        "CREATE TABLE {}({}){rowid}",
        entity.entity().name,
        columns.join(", ")
    ))?;
    Ok(kept)
}

/// Copies these rows of the library to the relation of an entity.
fn fill(
    library: &Connection,
    db: &mut Connection,
    entity: EntityId,
    width: usize,
    rows: &elzevir_app::reports::compiler::Statement,
) -> rusqlite::Result<()> {
    let mut read = library.prepare(&rows.sql)?;
    let mut lines = read.query(params_from_iter(run::bound(rows)))?;
    let tx = db.transaction()?;
    {
        let places = vec!["?"; width].join(", ");
        let mut insert = tx.prepare(&format!(
            "INSERT INTO {} VALUES ({places})",
            entity.entity().name
        ))?;
        while let Some(line) = lines.next()? {
            for at in 0..width {
                insert.raw_bind_parameter(at + 1, ToSqlOutput::Borrowed(line.get_ref(at)?))?;
            }
            insert.raw_execute()?;
        }
    }
    tx.commit()
}

/// Creates the relation of each question with several answers, and puts them there.
fn list_answers(
    db: &mut Connection,
    query: &Query,
    answers: &[Vec<Given>],
) -> rusqlite::Result<()> {
    for (question, given) in query.questions.iter().zip(answers) {
        if !question.several {
            continue;
        }
        // The name is a plain word that the query was checked for, and can still be one that
        // the language keeps for itself.
        let name = format!("\"{}\"", question.name);
        let tx = db.transaction()?;
        tx.execute_batch(&format!("CREATE TABLE {name}({VALUE})"))?;
        let mut insert = tx.prepare(&format!("INSERT INTO {name} VALUES (?1)"))?;
        for given in given {
            insert.execute([value(given)])?;
        }
        drop(insert);
        tx.commit()?;
    }
    Ok(())
}

/// An answer as the columns hold what it is compared with.
fn value(given: &Given) -> Value {
    match given {
        Given::Text(text) => Value::Text(text.clone()),
        Given::Number(number) => Value::Integer(*number),
        Given::Day(day) => Value::Text(day.to_string()),
        Given::Amount(amount) => Value::Integer(amount.0),
    }
}

/// From here on the connection prepares only a statement that reads these relations and the
/// answers to its questions, and notes what it was asked for.
fn guard(
    db: &mut Connection,
    open: &[Published],
    query: &Query,
) -> rusqlite::Result<Arc<Mutex<Seen>>> {
    run::lend(db)?;
    let pure = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    // Those of the database know no accent.
    for (name, rule) in [
        ("lower", str::to_lowercase as fn(&str) -> String),
        ("upper", str::to_uppercase),
    ] {
        db.create_scalar_function(name, 1, pure, move |given| {
            Ok(given.get::<Option<String>>(0)?.map(|text| rule(&text)))
        })?;
    }
    // With no day, a function of dates takes the present moment.
    for (name, none) in [("date", 0), ("julianday", 0), ("strftime", 1)] {
        db.create_scalar_function(name, none, pure, |_| -> rusqlite::Result<i64> {
            Err(Error::UserFunctionError(CLOCK.into()))
        })?;
    }
    db.execute_batch("PRAGMA query_only = ON")?;
    // Between double quotes is a name, so a wrong one is an error and not a text.
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DDL, false)?;
    for (limit, most) in [
        (
            Limit::SQLITE_LIMIT_LENGTH,
            i32::try_from(MAX_VALUE).unwrap_or(i32::MAX),
        ),
        (
            Limit::SQLITE_LIMIT_SQL_LENGTH,
            i32::try_from(MAX_STATEMENT).unwrap_or(i32::MAX),
        ),
        (Limit::SQLITE_LIMIT_COLUMN, MAX_COLUMNS.into()),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 24),
        (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 4),
        (Limit::SQLITE_LIMIT_VDBE_OP, 2000),
        (
            Limit::SQLITE_LIMIT_VARIABLE_NUMBER,
            i32::try_from(MAX_QUESTIONS + 1).unwrap_or(i32::MAX),
        ),
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_PARSER_DEPTH, 64),
    ] {
        db.set_limit(limit, most)?;
    }
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let (noted, open) = (Arc::clone(&seen), open.to_vec());
    let lists: Vec<_> = (query.questions.iter())
        .map(|question| question.several.then(|| question.name.clone()))
        .collect();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        let mut seen = noted.lock().unwrap_or_else(PoisonError::into_inner);
        let list = match ctx.action {
            AuthAction::Read {
                table_name,
                column_name: "" | VALUE,
            } => (lists.iter()).position(|list| list.as_deref() == Some(table_name)),
            _ => None,
        };
        if let Some(at) = list {
            seen.asked.insert(at);
            return Authorization::Allow;
        }
        match asked_for(&open, ctx.action) {
            Ok(read) => {
                seen.read.extend(read);
                Authorization::Allow
            }
            Err(wrong) => {
                seen.refused.get_or_insert(wrong);
                Authorization::Deny
            }
        }
    }))?;
    Ok(seen)
}

/// The column that is read, if it is one, unless a statement cannot do this.
fn asked_for(
    open: &[Published],
    action: AuthAction<'_>,
) -> Result<Option<(EntityId, &'static str)>, Wrong> {
    match action {
        AuthAction::Select => Ok(None),
        AuthAction::Read {
            table_name,
            column_name,
        } => {
            let unknown = || Wrong::Relation(table_name.to_owned());
            let relation = (open.iter())
                .find(|relation| relation.entity.entity().name == table_name)
                .ok_or_else(unknown)?;
            if column_name.is_empty() {
                return Ok(Some((relation.entity, "")));
            }
            (relation.columns.iter().copied())
                .chain(key(relation.entity))
                .find(|column| column.eq_ignore_ascii_case(column_name))
                .map(|column| Some((relation.entity, column)))
                .ok_or_else(|| Wrong::Column(column_name.to_owned()))
        }
        AuthAction::Function { function_name } if is_function(function_name) => Ok(None),
        // The words of the standard for the day and the time of now.
        AuthAction::Function { function_name } if function_name.starts_with("current_") => {
            Err(Wrong::Clock)
        }
        AuthAction::Function { function_name } => Err(Wrong::Function(function_name.to_owned())),
        _ => Err(Wrong::NotOneRead),
    }
}

/// The names of the personal fields among what a statement reads.
fn personal(reads: &Reads) -> Vec<&'static str> {
    let mut personal = Vec::new();
    for (entity, columns) in reads {
        for field in columns
            .iter()
            .filter_map(|column| entity.entity().field(column))
        {
            if matches!(field.exposure, Exposure::Personal(_)) && !personal.contains(&field.name) {
                personal.push(field.name);
            }
        }
    }
    personal
}

fn cell(value: ValueRef<'_>) -> Result<Option<Cell>, SqlError> {
    let unshowable = || SqlError::from(Wrong::Unshowable);
    Ok(Some(match value {
        ValueRef::Null => return Ok(None),
        ValueRef::Integer(number) => Cell::Integer(number),
        ValueRef::Real(number) if number.is_finite() => Cell::Real(number),
        ValueRef::Text(text) => Cell::Text(
            std::str::from_utf8(text)
                .map_err(|_| unshowable())?
                .to_owned(),
        ),
        ValueRef::Real(_) | ValueRef::Blob(_) => return Err(unshowable()),
    }))
}

/// Why a run stopped: over its time or its size with these relations still to copy, or, once
/// they were copied, for what the statement did.
fn failed(error: Error, limit: Duration, copying: &[EntityId]) -> SqlError {
    let copying = copying.to_vec();
    match error.sqlite_error_code() {
        Some(ErrorCode::OperationInterrupted) => SqlError::TooSlow { limit, copying },
        Some(ErrorCode::DiskFull) if !copying.is_empty() => SqlError::TooLarge(copying),
        Some(ErrorCode::TooBig) => Wrong::Heavy.into(),
        _ if copying.is_empty() => match error {
            Error::SqliteFailure(_, Some(message)) if message.contains(CLOCK) => {
                Wrong::Clock.into()
            }
            Error::SqliteFailure(
                rusqlite::ffi::Error {
                    code: ErrorCode::Unknown,
                    ..
                },
                Some(message),
            ) => Wrong::Other(message).into(),
            error => SqlError::Unavailable(error.to_string()),
        },
        _ => SqlError::Unavailable(error.to_string()),
    }
}

/// Why SQLite would not prepare a statement, from what it was refused and from its message.
fn wrong(statement: &str, error: Error, seen: &Mutex<Seen>) -> SqlError {
    let refused = (seen.lock().unwrap_or_else(PoisonError::into_inner))
        .refused
        .take();
    if let Some(what) = refused {
        return what.into();
    }
    let (message, at) = match error {
        Error::SqlInputError { msg, offset, .. } => (msg, usize::try_from(offset).ok()),
        Error::SqliteFailure(_, Some(message)) => (message, None),
        Error::MultipleStatement | Error::InvalidQuery => return Wrong::NotOneRead.into(),
        error => return SqlError::Unavailable(error.to_string()),
    };
    let after = |start: &str| message.strip_prefix(start).map(str::to_owned);
    let what = if let Some(name) = after("no such table: ") {
        Wrong::Relation(name)
    } else if let Some(name) = after("no such column: ") {
        // It adds a suggestion to a name in double quotes.
        let name = name.split(" - ").next().unwrap_or_default();
        Wrong::Column(name.trim_matches('"').to_owned())
    } else if let Some(name) = after("ambiguous column name: ") {
        Wrong::Ambiguous(name)
    } else if let Some(name) = after("no such function: ") {
        Wrong::Function(name)
    } else if let Some(near) = after("near \"") {
        Wrong::Syntax(near.rsplit_once("\": ").map(|(near, _)| near.to_owned()))
    } else if message.starts_with("incomplete input") || message.starts_with("unrecognized token") {
        Wrong::Syntax(None)
    } else if [
        "too many",
        "Expression tree",
        "parser stack",
        "Recursion limit",
        "out of memory",
    ]
    .iter()
    .any(|start| message.starts_with(start))
    {
        Wrong::Complex
    } else {
        Wrong::Other(message)
    };
    let named = || match &what {
        Wrong::Relation(name) => place_of(statement, name),
        _ => None,
    };
    let at = at.or_else(named);
    SqlError::Wrong(Flaw { what, at })
}
