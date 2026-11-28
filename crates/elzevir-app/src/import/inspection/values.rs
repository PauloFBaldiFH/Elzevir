// SPDX-License-Identifier: GPL-3.0-or-later
//! Incremental inventory: only identifiers, tuple coordinates and counts survive a row.
use crate::import::koha_sql::{DumpError, DumpProblem, MAX_SQL_COLUMNS};
use crate::import::preview::MAX_IMPORT_FILE_BYTES;
use crate::import::sql_lexer::Lexer;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::BufRead;

#[derive(Default, Serialize)]
/// Rows and distinct layouts observed in one source table.
pub struct Table {
    declared_columns: Option<Vec<String>>,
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
    let mut lex = Lexer::new(input, MAX_IMPORT_FILE_BYTES as u64);
    lex.reject_conditional_comments();
    lex.bom()?;
    let mut tables = BTreeMap::new();
    let mut columns_left = 65_536_usize;
    let mut layouts_left = 4096_usize;
    while lex.head()?.is_some() {
        if lex.accept(b';')? {
            continue;
        }
        lex.statement = Some(lex.offset);
        let command = lex.keyword()?;
        match command.as_str() {
            "insert" => {
                insert(&mut lex, &mut tables, &mut columns_left, &mut layouts_left)?;
            }
            "create" => {
                lex.word("table")?;
                let name = conditional_name(&mut lex, true)?;
                lex.expect(b'(', "expected table columns")?;
                let columns = lex.column_names(true)?;
                columns_left = columns_left
                    .checked_sub(columns.len())
                    .ok_or_else(|| lex.error(DumpProblem::Limit("column metadata")))?;
                let table = open_table(&lex, &mut tables, name)?;
                if table.declared_columns.is_some() || table.rows > 0 {
                    return Err(lex.syntax("conflicting table declaration"));
                }
                table.declared_columns = Some(columns);
                lex.options(true)?;
            }
            "drop" => {
                lex.word("table")?;
                let name = conditional_name(&mut lex, false)?;
                if tables.contains_key(&name) {
                    return Err(lex.syntax("DROP after observed table data"));
                }
            }
            "alter" => {
                lex.word("table")?;
                let name = table_name(&mut lex)?;
                let columns = tables
                    .get(&name)
                    .and_then(|t| t.declared_columns.as_ref())
                    .ok_or_else(|| lex.syntax("undeclared table"))?;
                for word in ["add", "primary", "key"] {
                    lex.word(word)?;
                }
                lex.expect(b'(', "expected primary key columns")?;
                if lex
                    .column_names(false)?
                    .iter()
                    .any(|c| !columns.contains(c))
                {
                    return Err(lex.syntax("unknown primary key column"));
                }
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
) -> Result<(), DumpError> {
    let word = lex.keyword()?;
    if word == "ignore" {
        lex.word("into")?;
    } else if word != "into" {
        return Err(lex.syntax("expected INTO"));
    }
    let table = table_name(lex)?;
    let table = open_table(lex, tables, table)?;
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
        tuple(lex, layout)?;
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
fn tuple<R: BufRead>(lex: &mut Lexer<R>, layout: &mut Layout) -> Result<(), DumpError> {
    lex.expect(b'(', "expected VALUES tuple")?;
    let mut width = 0;
    loop {
        width += 1;
        if width > MAX_SQL_COLUMNS {
            return Err(lex.error(DumpProblem::Limit("tuple width")));
        }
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
                let value = lex.literal(true)?;
                if quoted && value.as_ref().is_some_and(Vec::is_empty) {
                    layout.empty_text += 1;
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
