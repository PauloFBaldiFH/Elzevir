// SPDX-License-Identifier: GPL-3.0-or-later
//! Incremental inventory: only identifiers, tuple coordinates and counts survive a row.
use crate::import::declared_keys::DeclaredKeys;
use crate::import::koha_sql::{DumpError, DumpProblem, MAX_SQL_COLUMNS};
use crate::import::preview::MAX_IMPORT_FILE_BYTES;
use crate::import::sql_lexer::Lexer;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::BufRead;

mod projection;
mod snapshot;
mod tables;
pub use projection::MariaDbColumn;
pub(crate) use projection::{MariaDbColumns, read_rows};
use projection::{RowLayout, Selection};
pub(crate) use tables::{SelectedTable, dump_tables, write_tables};

#[derive(Default, Serialize)]
/// Rows and distinct layouts observed in one source table.
pub struct Table {
    declared_columns: Option<Vec<String>>,
    /// Keys of its declaration.
    #[serde(skip)]
    keys: DeclaredKeys,
    /// Complete tuples across observed layouts.
    pub rows: u64,
    /// Observed tuple layouts in order of first appearance.
    pub layouts: Vec<Layout>,
}

#[derive(Default, Serialize)]
/// Coordinates and cell counts for one observed column order.
pub struct Layout {
    /// Declared or explicit column names, in source order.
    pub columns: Option<Vec<String>>,
    /// Number of positions in a complete tuple.
    pub width: usize,
    /// Zero-based byte offset of the first opening parenthesis.
    pub first_tuple: u64,
    /// Number of complete tuples.
    pub rows: u64,
    /// Number of SQL NULL cells.
    pub nulls: u64,
    /// Number of empty string literals.
    pub empty_text: u64,
    /// Number of accepted expressions kept unevaluated.
    pub pending_expressions: u64,
}

pub(super) fn read(input: impl BufRead) -> Result<BTreeMap<String, Table>, DumpError> {
    scan(input, None, MAX_IMPORT_FILE_BYTES as u64)
}

fn scan(
    input: impl BufRead,
    mut selection: Option<&mut Selection<'_>>,
    max_bytes: u64,
) -> Result<BTreeMap<String, Table>, DumpError> {
    let mut lex = Lexer::new(input, max_bytes);
    lex.reject_conditional_comments();
    lex.bom()?;
    let mut tables = BTreeMap::new();
    let mut columns_left = 65_536_usize;
    let mut layouts_left = 4096_usize;
    let projecting = selection.is_some();
    let mut trailer = false;
    // The inventory and the projection accept the same closed list of session
    // lines, so a standard `mysqldump` file needs no edit before either (F1-01).
    while let Some(next) = lex.snapshot_head()? {
        if next == b'/' {
            snapshot::directive(&mut lex, &mut trailer)?;
            continue;
        }
        if lex.accept(b';')? {
            continue;
        }
        lex.statement = Some(lex.offset);
        if trailer {
            return Err(lex.syntax("data after the dump restored its session settings"));
        }
        let command = lex.keyword()?;
        match command.as_str() {
            "set" => snapshot::session(&mut lex)?,
            "commit" => {}
            "lock" => snapshot::lock(&mut lex)?,
            "unlock" => lex.word("tables")?,
            "insert" => {
                insert(
                    &mut lex,
                    &mut tables,
                    &mut columns_left,
                    &mut layouts_left,
                    selection.as_deref_mut(),
                )?;
            }
            "create" => {
                lex.word("table")?;
                let name = conditional_name(&mut lex, true)?;
                lex.expect(b'(', "expected table columns")?;
                let (columns, keys) = lex.table_definition()?;
                columns_left = columns_left
                    .checked_sub(columns.len())
                    .ok_or_else(|| lex.error(DumpProblem::Limit("column metadata")))?;
                let table = open_table(&lex, &mut tables, name)?;
                if table.declared_columns.is_some() || table.rows > 0 {
                    return Err(lex.syntax("conflicting table declaration"));
                }
                table.declared_columns = Some(columns);
                table.keys = keys;
                lex.options(true)?;
            }
            "drop" => {
                lex.word("table")?;
                let name = conditional_name(&mut lex, false)?;
                if tables.contains_key(&name)
                    || projecting
                        && tables
                            .keys()
                            .any(|seen| projection::same_table(seen, &name))
                {
                    return Err(lex.syntax("DROP after observed table data"));
                }
            }
            "alter" => {
                lex.word("table")?;
                let name = table_name(&mut lex)?;
                let table = tables
                    .get_mut(&name)
                    .ok_or_else(|| lex.syntax("undeclared table"))?;
                let columns = table
                    .declared_columns
                    .as_ref()
                    .ok_or_else(|| lex.syntax("undeclared table"))?;
                for word in ["add", "primary", "key"] {
                    lex.word(word)?;
                }
                lex.expect(b'(', "expected primary key columns")?;
                let key = lex.column_names(false)?;
                if key.iter().any(|c| !columns.contains(c)) {
                    return Err(lex.syntax("unknown primary key column"));
                }
                table.keys.primary = Some(key);
            }
            _ => return Err(lex.error(DumpProblem::Unsupported)),
        }
        lex.expect(b';', "expected statement terminator")?;
        lex.statement = None;
    }
    if tables.is_empty() {
        return Err(lex.syntax("no tables or VALUES tuples"));
    }
    Ok(tables)
}

fn insert<R: BufRead>(
    lex: &mut Lexer<R>,
    tables: &mut BTreeMap<String, Table>,
    columns_left: &mut usize,
    layouts_left: &mut usize,
    mut selection: Option<&mut Selection<'_>>,
) -> Result<(), DumpError> {
    let word = lex.keyword()?;
    if word == "ignore" && selection.is_none() {
        lex.word("into")?;
    } else if word == "ignore" {
        return Err(lex.syntax("INSERT IGNORE can drop rows, so its rows are not read"));
    } else if word != "into" {
        return Err(lex.syntax("expected INTO"));
    }
    let name = table_name(lex)?;
    let table = open_table(lex, tables, name.clone())?;
    let explicit = if lex.accept(b'(')? {
        Some(lex.column_names(false)?)
    } else {
        None
    };
    if let (Some(names), Some(declared)) = (&explicit, &table.declared_columns)
        && names.iter().any(|n| !declared.contains(n))
    {
        return Err(lex.syntax("unknown INSERT column"));
    }
    let columns = explicit.or_else(|| table.declared_columns.clone());
    let mut selected = selection
        .as_ref()
        .map(|s| s.layout(&name, columns.as_deref()))
        .transpose()
        .map_err(|problem| lex.error(problem))?
        .flatten();
    lex.word("values")?;
    lex.head()?;
    let index = if let Some(i) = table.layouts.iter().position(|l| l.columns == columns) {
        i
    } else {
        *layouts_left = layouts_left
            .checked_sub(1)
            .ok_or_else(|| lex.error(DumpProblem::Limit("layouts")))?;
        let width = columns.as_ref().map_or(0, Vec::len);
        *columns_left = columns_left
            .checked_sub(width)
            .ok_or_else(|| lex.error(DumpProblem::Limit("column metadata")))?;
        table.layouts.push(Layout {
            columns,
            width,
            first_tuple: lex.offset,
            ..Layout::default()
        });
        table.layouts.len() - 1
    };
    let layout = table
        .layouts
        .get_mut(index)
        .ok_or_else(|| lex.syntax("missing layout"))?;
    loop {
        if let Err(error) = tuple(lex, layout, selection.is_some(), selected.as_mut()) {
            if let (Some(project), Some(row)) = (selection.as_mut(), selected.as_ref()) {
                project.unreadable = row.reading.map(|slot| (row.binding, slot));
            }
            return Err(error);
        }
        if let (Some(project), Some(row)) = (selection.as_mut(), selected.as_mut()) {
            (project.visit)(row.binding, &mut row.cells).map_err(|problem| lex.error(problem))?;
        }
        layout.rows += 1;
        table.rows += 1;
        if !lex.accept(b',')? {
            break;
        }
    }
    Ok(())
}

fn open_table<'a, R: BufRead>(
    lex: &Lexer<R>,
    tables: &'a mut BTreeMap<String, Table>,
    name: String,
) -> Result<&'a mut Table, DumpError> {
    if tables.len() >= 1024 && !tables.contains_key(&name) {
        return Err(lex.error(DumpProblem::Limit("tables")));
    }
    Ok(tables.entry(name).or_default())
}
fn table_name<R: BufRead>(lex: &mut Lexer<R>) -> Result<String, DumpError> {
    let first = lex.name(true)?;
    if lex.accept(b'.')? {
        Ok(format!("{first}.{}", lex.name(true)?))
    } else {
        Ok(first)
    }
}
fn conditional_name<R: BufRead>(lex: &mut Lexer<R>, create: bool) -> Result<String, DumpError> {
    let quoted = lex.head()? == Some(b'`');
    let name = table_name(lex)?;
    if !quoted && name.eq_ignore_ascii_case("if") {
        if create {
            lex.word("not")?;
        }
        lex.word("exists")?;
        table_name(lex)
    } else {
        Ok(name)
    }
}
fn tuple<R: BufRead>(
    lex: &mut Lexer<R>,
    layout: &mut Layout,
    projecting: bool,
    mut selected: Option<&mut RowLayout>,
) -> Result<(), DumpError> {
    lex.expect(b'(', "expected VALUES tuple")?;
    let mut width = 0;
    loop {
        width += 1;
        if width > MAX_SQL_COLUMNS {
            return Err(lex.error(DumpProblem::Limit("tuple width")));
        }
        if let Some(cell) = selected.as_deref_mut().and_then(|row| {
            row.reading = row.positions.iter().position(|p| *p == width - 1);
            row.cells.get_mut(row.reading?)
        }) {
            if lex.head()? == Some(b'_') {
                let charset = lex.keyword()?;
                if !matches!(
                    charset.as_str(),
                    "_binary" | "_utf8" | "_utf8mb3" | "_utf8mb4"
                ) || !matches!(lex.head()?, Some(b'\'' | b'"'))
                {
                    return Err(lex.syntax("unsupported mapped string introducer"));
                }
            }
            *cell = lex.literal(true)?;
        } else {
            match lex.head()? {
                Some(b'd' | b'D') => {
                    lex.word("date")?;
                    lex.expect(b'(', "expected DATE(NOW())")?;
                    lex.word("now")?;
                    lex.expect(b'(', "expected NOW()")?;
                    lex.expect(b')', "expected NOW()")?;
                    lex.expect(b')', "expected DATE(NOW())")?;
                    layout.pending_expressions += 1;
                }
                Some(b'n' | b'N') => match lex.keyword()?.as_str() {
                    "null" => layout.nulls += 1,
                    "now" => {
                        lex.expect(b'(', "expected NOW()")?;
                        lex.expect(b')', "expected NOW()")?;
                        layout.pending_expressions += 1;
                    }
                    _ => return Err(lex.syntax("unsupported VALUES expression")),
                },
                _ => {
                    let quoted = matches!(lex.head()?, Some(b'\'' | b'"'));
                    let value = lex.literal(!projecting)?;
                    if quoted && value.as_ref().is_some_and(Vec::is_empty) {
                        layout.empty_text += 1;
                    }
                }
            }
        }
        if !lex.accept(b',')? {
            break;
        }
    }
    lex.expect(b')', "unterminated VALUES tuple")?;
    if layout.width != 0 && layout.width != width {
        return Err(lex.syntax("inconsistent VALUES tuple width"));
    }
    layout.width = width;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::scan;
    use crate::import::koha_sql::DumpProblem;

    #[test]
    fn a_dump_past_the_byte_limit_is_refused_where_it_crosses_it() {
        let dump = b"/*!40101 SET NAMES utf8mb4 */;\nINSERT INTO q VALUES (1),(2);\n";
        let Err(error) = scan(&dump[..], None, 40) else {
            panic!("a dump past the limit was inventoried");
        };
        assert_eq!(error.offset, 40);
        assert!(matches!(error.problem, DumpProblem::Limit("input bytes")));
        assert!(scan(&dump[..], None, dump.len() as u64).is_ok());
    }
}
