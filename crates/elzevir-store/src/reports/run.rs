// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs a compiled report (docs/specs/operations/reports.md, "Report run").

use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use elzevir_app::reports::behind::Key;
use elzevir_app::reports::compiler::{
    Access, Bound, FUNCTIONS, Filled, MAIN_CLASS, Query, RESOURCE, Statement, YEAR, compile,
    compile_across, compile_traced, names,
};
use elzevir_app::reports::institution::may_run;
use elzevir_app::reports::model::{CodeList, EntityId};
use elzevir_app::reports::run::{
    Asked, Heads, Keys, Listed, MAX_PAGE, Narrow, Piece, ReportPage, RunError, Totals, Visited,
    drawn as chart_lines,
};
use elzevir_app::reports::search_text;
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::catalog::BranchId;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::{ToSqlOutput, Value, ValueRef};
use rusqlite::{Connection, ErrorCode, ToSql, params_from_iter};

use crate::funds::may_name;
use crate::staff_profiles::{Standing, standing};

/// What a report is read for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum For {
    Page,
    File,
    /// To be kept: each line also says which patrons are behind its personal fields.
    Keeping,
}

/// What an account may read now.
pub(super) struct Granted {
    pub(super) permissions: BTreeSet<Permission>,
    pub(super) branches: Vec<BranchId>,
    /// Their names, in the same order.
    pub(super) names: Vec<String>,
    pub(super) funds: Vec<FundId>,
}

impl Granted {
    pub(super) fn access(&self) -> Access<'_> {
        Access {
            branches: &self.branches,
            permissions: &self.permissions,
            funds: &self.funds,
        }
    }
}

/// The caller owns this dedicated reader, so its deadline cannot affect pooled reads.
pub(super) fn page(
    db: &mut Connection,
    operator: StaffId,
    asked: Asked<'_>,
    limit: Duration,
) -> Result<ReportPage, RunError> {
    page_with(db, operator, asked, limit, || ())
}

/// `between` runs after the page is read and before its total: a test writes there.
pub(super) fn page_with(
    db: &mut Connection,
    operator: StaffId,
    asked: Asked<'_>,
    limit: Duration,
    between: impl FnOnce(),
) -> Result<ReportPage, RunError> {
    reading(
        db,
        operator,
        For::Page,
        asked.filled,
        limit,
        |tx, query, (heads, stored), granted| {
            let most = asked.most.min(MAX_PAGE);
            let (page, keys) = keyed(tx, query, &query.lines(asked.skip, most))?;
            // The first page often has every line of the chart.
            let points = chart_lines(asked.filled.report);
            let drawn = if points == 0 {
                Vec::new()
            } else if asked.skip == 0 && points <= most {
                page.iter()
                    .take(usize::try_from(points).unwrap_or(usize::MAX))
                    .cloned()
                    .collect()
            } else {
                keyed(tx, query, &query.lines(0, points))?.0
            };
            between();
            let (total, totals) = totals(tx, query)?;
            Ok(ReportPage {
                heads,
                lines: page,
                total,
                totals,
                drawn,
                keys: Keys {
                    lines: keys,
                    heads: stored,
                },
                branches: query.of_branches().then_some(granted.names),
                personal: query.personal().to_vec(),
            })
        },
    )
}

/// How many lines there are, and what their columns come to when the report has totals.
pub(super) fn totals(db: &Connection, query: &Query) -> rusqlite::Result<(u64, Option<Totals>)> {
    let statement = query.total();
    let mut prepared = db.prepare(&statement.sql)?;
    let width = prepared.column_count();
    prepared.query_row(params_from_iter(bound(statement)), |row| {
        let totals = (query.totals())
            .then(|| (1..width).map(|at| cell(row.get(at)?)).collect())
            .transpose()?;
        Ok((super::count(row.get(0)?), totals))
    })
}

type Lines = Vec<Vec<Option<Cell>>>;

/// Lines of a report, and the stored values of the groups of each when it is a summary.
fn keyed(db: &Connection, query: &Query, lines: &Statement) -> rusqlite::Result<(Lines, Vec<Key>)> {
    let mut gathered = Vec::new();
    let mut keys = Vec::new();
    read(db, lines, |mut line| {
        if !query.keys().is_empty() {
            let key = query.keys().iter().map(|&at| stored(line.get(at)));
            keys.push(key.collect());
        }
        line.truncate(query.width());
        gathered.push(line);
        ControlFlow::Continue(())
    })?;
    Ok((gathered, keys))
}

fn stored(cell: Option<&Option<Cell>>) -> Option<Bound> {
    match cell?.as_ref()? {
        Cell::Integer(number) => Some(Bound::Integer(*number)),
        Cell::Text(text) => Some(Bound::Text(text.clone())),
        // No field of the report model holds one.
        Cell::Real(_) | Cell::Amount(_) => None,
    }
}

/// The numbers in the last column of the first `most` lines, and how many lines there are.
pub(super) fn listed(
    db: &mut Connection,
    operator: StaffId,
    numbered: Filled<'_>,
    most: u64,
    limit: Duration,
) -> Result<Listed, RunError> {
    reading(
        db,
        operator,
        For::Page,
        numbered,
        limit,
        |tx, query, _, _| {
            let mut numbers = Vec::new();
            read(tx, &query.lines(0, most), |line| {
                if let Some(Some(Cell::Integer(number))) = line.last() {
                    numbers.push(*number);
                }
                ControlFlow::Continue(())
            })?;
            Ok(Listed {
                numbers,
                total: totals(tx, query)?.0,
                personal: query.personal().to_vec(),
            })
        },
    )
}

/// Gives every line to `visit` until it breaks, and returns the totals when it does not, with
/// the personal fields read.
pub(super) fn visit(
    db: &mut Connection,
    operator: StaffId,
    filled: Filled<'_>,
    limit: Duration,
    visit: &mut dyn FnMut(Piece) -> ControlFlow<()>,
) -> Result<Visited, RunError> {
    reading(
        db,
        operator,
        For::File,
        filled,
        limit,
        |tx, query, (heads, _), _| {
            let mut whole = visit(Piece::Heads(heads)).is_continue();
            if whole {
                read(tx, &query.lines(0, u64::MAX), |mut line| {
                    line.truncate(query.width());
                    let next = visit(Piece::Line(line));
                    whole = next.is_continue();
                    next
                })?;
            }
            let totals = if whole && query.totals() {
                totals(tx, query)?.1
            } else {
                None
            };
            Ok(Visited {
                totals,
                personal: query.personal().to_vec(),
            })
        },
    )
}

/// Gives this connection the rules a compiled report applies to a text.
pub(super) fn lend(db: &Connection) -> rusqlite::Result<()> {
    let pure = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    for (name, rule) in FUNCTIONS {
        db.create_scalar_function(name, 1, pure, move |given| {
            Ok(match given.get_raw(0) {
                ValueRef::Text(text) => Value::Text(rule(&String::from_utf8_lossy(text))),
                other => other.try_into()?,
            })
        })?;
    }
    for (name, lists, rule) in RESOURCE {
        db.create_scalar_function(
            name,
            i32::try_from(lists).unwrap_or(-1),
            pure,
            move |given| {
                let mut words = Vec::new();
                for at in 0..given.len() {
                    words.push(given.get::<Option<String>>(at)?.unwrap_or_default());
                }
                let words: Vec<_> = words.iter().map(String::as_str).collect();
                Ok(rule(&words))
            },
        )?;
    }
    for (name, rule) in [YEAR, MAIN_CLASS] {
        db.create_scalar_function(name, 1, pure, move |given| {
            Ok(match given.get_raw(0) {
                ValueRef::Text(text) => rule(&String::from_utf8_lossy(text)),
                _ => None,
            })
        })?;
    }
    Ok(())
}

/// Why an account runs nothing.
pub(super) enum Closed {
    NotAllowed,
    Unavailable(String),
    Database(rusqlite::Error),
}

/// The account, enabled and with what `may` asks of its permissions.
pub(super) fn account(
    db: &Connection,
    operator: StaffId,
    may: impl Fn(&BTreeSet<Permission>) -> bool,
) -> Result<Granted, Closed> {
    let standing =
        standing(db, operator.0).map_err(|error| Closed::Unavailable(error.to_string()))?;
    let Standing::Active(permissions) = standing else {
        return Err(Closed::NotAllowed);
    };
    if !may(&permissions) {
        return Err(Closed::NotAllowed);
    }
    let (branches, names) = super::circulation::assigned_to(db, operator)
        .map_err(Closed::Database)?
        .into_iter()
        .unzip();
    let funds = usable_funds(db, operator, &permissions).map_err(Closed::Database)?;
    Ok(Granted {
        permissions,
        branches,
        names,
        funds,
    })
}

/// What this account may read now, if it runs reports.
pub(super) fn granted(
    db: &Connection,
    operator: StaffId,
    export: bool,
) -> Result<Granted, RunError> {
    account(db, operator, |held| {
        held.contains(&Permission::StaffInterface)
            && may_run(held)
            && (!export || held.contains(&Permission::ReportExport))
    })
    .map_err(|error| match error {
        Closed::NotAllowed => RunError::NotAllowed,
        Closed::Unavailable(error) => RunError::Unavailable(error),
        Closed::Database(error) => RunError::Unavailable(error.to_string()),
    })
}

/// Reads a report as this account may, all of it at one instant, until the deadline.
pub(super) fn reading<T>(
    db: &mut Connection,
    operator: StaffId,
    what: For,
    filled: Filled<'_>,
    limit: Duration,
    read: impl FnOnce(&Connection, &Query, (Heads, Key), Granted) -> rusqlite::Result<T>,
) -> Result<T, RunError> {
    let failed = |error: rusqlite::Error| {
        if error.sqlite_error_code() == Some(ErrorCode::OperationInterrupted) {
            RunError::TooSlow {
                limit,
                advice: Narrow::of(filled.report),
            }
        } else {
            RunError::Unavailable(error.to_string())
        }
    };
    lend(db).map_err(failed)?;
    // A sort of many lines goes to a temporary file, not to memory as in the pooled readers.
    db.pragma_update(None, "temp_store", "FILE")
        .map_err(failed)?;
    // The first statement of a connection reads the whole schema, which grows with each
    // table: it is read here, before the deadline, which is for the report.
    drop(db.prepare("SELECT 1 FROM staff_accounts").map_err(failed)?);
    let deadline = Instant::now() + limit;
    db.progress_handler(4096, Some(move || Instant::now() >= deadline))
        .map_err(failed)?;
    // What the account may read and what it reads are of one instant.
    let tx = db.transaction().map_err(failed)?;
    let granted = granted(&tx, operator, what == For::File)?;
    let access = granted.access();
    let mut query = compile(filled, access)?;
    let mut shown = Heads::new();
    let mut across = Vec::new();
    if let Some(columns) = query.across() {
        (across, shown) = heads(&tx, &columns.heads)
            .map_err(failed)?
            .into_iter()
            .unzip();
        if across.len() > columns.most {
            return Err(RunError::TooWide { most: columns.most });
        }
        query = compile_across(filled, access, &across)?;
    }
    if what == For::Keeping {
        query = compile_traced(filled, access, &across)?;
    }
    read(&tx, &query, (shown, across), granted).map_err(failed)
}

/// Each value of the field across, as it is stored and as it is shown.
pub(super) fn heads(
    db: &Connection,
    statement: &Statement,
) -> rusqlite::Result<Vec<(Option<Bound>, Option<Cell>)>> {
    db.prepare(&statement.sql)?
        .query_map(params_from_iter(bound(statement)), |row| {
            let value = match row.get(0)? {
                Value::Null => None,
                Value::Integer(number) => Some(Bound::Integer(number)),
                Value::Text(text) => Some(Bound::Text(text)),
                // No field of the report model holds one.
                Value::Real(_) | Value::Blob(_) => return Err(rusqlite::Error::InvalidQuery),
            };
            Ok((value, cell(row.get(1)?)?))
        })?
        .collect()
}

/// The funds of any budget the account may use (docs/specs/acquisitions/budgets.md, item 12), by
/// the rule of the budget pages.
fn usable_funds(
    db: &Connection,
    operator: StaffId,
    permissions: &BTreeSet<Permission>,
) -> rusqlite::Result<Vec<FundId>> {
    if !(EntityId::Fund.entity().needs.iter()).any(|needed| permissions.contains(needed)) {
        return Ok(Vec::new());
    }
    let mut funds = db
        .prepare("SELECT id FROM funds")?
        .query_map([], |row| row.get(0).map(FundId))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut refused = None;
    funds.retain(|fund| match may_name(db, *fund, operator) {
        Ok(usable) => usable == Some(true),
        Err(error) => {
            refused.get_or_insert(error);
            false
        }
    });
    refused.map_or(Ok(funds), Err)
}

/// A list of the library in the order a person looks for a name in it.
pub(super) fn choices(db: &Connection, list: CodeList) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut choices: Vec<(i64, String)> = db
        .prepare(&names(list).sql)?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    choices.sort_by_cached_key(|(number, name)| (search_text(name), *number));
    Ok(choices)
}

pub(super) fn read(
    db: &Connection,
    statement: &Statement,
    mut visit: impl FnMut(Vec<Option<Cell>>) -> ControlFlow<()>,
) -> rusqlite::Result<()> {
    let mut prepared = db.prepare(&statement.sql)?;
    let width = prepared.column_count();
    let mut rows = prepared.query(params_from_iter(bound(statement)))?;
    while let Some(row) = rows.next()? {
        let line = (0..width)
            .map(|at| cell(row.get(at)?))
            .collect::<rusqlite::Result<_>>()?;
        if visit(line).is_break() {
            break;
        }
    }
    Ok(())
}

fn cell(value: Value) -> rusqlite::Result<Option<Cell>> {
    Ok(Some(match value {
        Value::Null => return Ok(None),
        Value::Integer(number) => Cell::Integer(number),
        Value::Real(number) => Cell::Real(number),
        Value::Text(text) => Cell::Text(text),
        // No column of the report model holds one.
        Value::Blob(_) => return Err(rusqlite::Error::InvalidQuery),
    }))
}

pub(super) struct Parameter<'a>(&'a Bound);

impl ToSql for Parameter<'_> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::Borrowed(match self.0 {
            Bound::Integer(number) => ValueRef::Integer(*number),
            Bound::Text(text) => ValueRef::Text(text.as_bytes()),
        }))
    }
}

pub(super) fn bound(statement: &Statement) -> impl Iterator<Item = Parameter<'_>> {
    statement.values.iter().map(Parameter)
}
