// SPDX-License-Identifier: GPL-3.0-or-later
//! Only named catalog columns reach the assembled dump.

use std::collections::BTreeMap;
use std::io::BufRead;

use super::{DumpError, DumpProblem, MAX_SQL_COLUMNS, MAX_SQL_VALUE_BYTES, Target};
use crate::import::sql_lexer::Lexer;

type Cells<C> = Vec<(C, Option<Vec<u8>>)>;

pub(super) fn parse<R: BufRead, T: Target>(input: R, target: T) -> Result<T, DumpError> {
    let mut parser = Parser {
        lexer: Lexer::new(input, T::MAX_BYTES),
        schema: None,
        columns: BTreeMap::new(),
        target,
    };
    parser.lexer.bom()?;
    let mut any = false;
    while parser.lexer.head()?.is_some() {
        if parser.lexer.accept(b';')? {
            continue;
        }
        any = true;
        parser.lexer.statement = Some(parser.lexer.offset);
        parser.statement()?;
        parser
            .lexer
            .expect(b';', "expected the statement terminator")?;
        parser.lexer.statement = None;
    }
    parser
        .target
        .finish(any)
        .map_err(|problem| parser.lexer.error(problem))?;
    Ok(parser.target)
}

struct Parser<R, T: Target> {
    lexer: Lexer<R>,
    schema: Option<String>,
    columns: BTreeMap<T::Table, Vec<String>>,
    target: T,
}

impl<R: BufRead, T: Target> Parser<R, T> {
    fn statement(&mut self) -> Result<(), DumpError> {
        match self.lexer.keyword()?.as_str() {
            "create" => match self.lexer.keyword()?.as_str() {
                "table" => self.create(),
                // `mysqldump --databases` names the database before its tables.
                "database" if T::WHOLE_DATABASE => self.lexer.rest(),
                _ => Err(self.lexer.error(DumpProblem::Unsupported)),
            },
            // MariaDB 11 wraps each table's rows in a transaction with autocommit off, set
            // through session variables (`SET @OLD_AUTOCOMMIT=…`); Koha's tables are UTF-8.
            "use" | "commit" | "set" if T::WHOLE_DATABASE => self.lexer.rest(),
            "insert" => self.insert(),
            "drop" => {
                self.lexer.word("table")?;
                self.lexer.word("if")?;
                self.lexer.word("exists")?;
                let name = self.lexer.name(true)?;
                self.table(name, false)?;
                Ok(())
            }
            "lock" => {
                self.lexer.word("tables")?;
                loop {
                    let name = self.lexer.name(true)?;
                    self.table(name, false)?;
                    self.lexer.word("write")?;
                    if !self.lexer.accept(b',')? {
                        return Ok(());
                    }
                }
            }
            "unlock" => self.lexer.word("tables"),
            "set" => {
                self.lexer.word("names")?;
                let charset = self.lexer.keyword()?;
                if matches!(charset.as_str(), "utf8mb4" | "utf8mb3" | "utf8") {
                    Ok(())
                } else {
                    Err(self.lexer.syntax("only UTF-8 dump data is supported"))
                }
            }
            _ => Err(self.lexer.error(DumpProblem::Unsupported)),
        }
    }

    fn table(
        &mut self,
        name: String,
        declared: bool,
    ) -> Result<(String, Option<T::Table>), DumpError> {
        let name = if self.lexer.accept(b'.')? {
            if self.schema.as_ref().is_some_and(|schema| *schema != name) {
                return Err(self.lexer.syntax("tables from multiple schemas"));
            }
            self.schema = Some(name);
            self.lexer.name(true)?
        } else {
            name
        };
        let name = name.to_ascii_lowercase();
        let table = self
            .target
            .table(&name, declared)
            .map_err(|problem| self.lexer.error(problem))?;
        Ok((name, table))
    }

    fn create(&mut self) -> Result<(), DumpError> {
        let quoted = self.lexer.head()? == Some(b'`');
        let mut name = self.lexer.name(true)?;
        if !quoted && name.eq_ignore_ascii_case("if") {
            self.lexer.word("not")?;
            self.lexer.word("exists")?;
            name = self.lexer.name(true)?;
        }
        let (_, table) = self.table(name, true)?;
        self.lexer.expect(b'(', "expected table columns")?;
        let columns = self.lexer.column_names(true)?;
        self.lexer.options(false)?;
        if let Some(table) = table
            && self.columns.insert(table, columns).is_some()
        {
            return Err(self
                .lexer
                .error(DumpProblem::Duplicate("table declaration")));
        }
        Ok(())
    }

    fn insert(&mut self) -> Result<(), DumpError> {
        self.lexer.word("into")?;
        let name = self.lexer.name(true)?;
        let (name, table) = self.table(name, true)?;
        let explicit = if self.lexer.accept(b'(')? {
            Some(self.lexer.column_names(false)?)
        } else {
            None
        };
        let schema = table.and_then(|table| self.columns.get(&table));
        if let (Some(explicit), Some(schema)) = (&explicit, schema)
            && explicit.iter().any(|column| !schema.contains(column))
        {
            return Err(self
                .lexer
                .syntax("INSERT column absent from the table declaration"));
        }
        let columns = explicit.as_ref().or(schema);
        let layout = match (table, columns) {
            (Some(table), Some(names)) => Some(
                names
                    .iter()
                    .map(|name| self.target.column(table, name))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        if let Some(table) = table
            && layout
                .as_ref()
                .is_none_or(|layout| !self.target.has_keys(table, layout))
        {
            return Err(self.lexer.error(DumpProblem::MissingColumns));
        }
        self.lexer.word("values")?;
        let mut width = layout.as_ref().map(Vec::len);
        let mut skipped = 0;
        loop {
            self.lexer.head()?;
            let offset = self.lexer.offset;
            let (count, values) = self.tuple(layout.as_deref(), width)?;
            width = Some(count);
            if let Some(table) = table {
                self.target.push(table, offset, values)?;
            } else {
                skipped += 1;
            }
            if !self.lexer.accept(b',')? {
                if skipped > 0 {
                    self.target.skipped_insert(&name, skipped);
                }
                return Ok(());
            }
        }
    }

    fn tuple(
        &mut self,
        layout: Option<&[Option<T::Column>]>,
        width: Option<usize>,
    ) -> Result<(usize, Cells<T::Column>), DumpError> {
        self.lexer.expect(b'(', "expected an INSERT row")?;
        let mut values = Vec::new();
        let mut count = 0;
        loop {
            if count == MAX_SQL_COLUMNS {
                return Err(self.lexer.error(DumpProblem::Limit("columns")));
            }
            if width == Some(count) {
                return Err(self
                    .lexer
                    .syntax("too many values for the declared columns"));
            }
            let column = layout
                .and_then(|layout| layout.get(count))
                .copied()
                .flatten();
            let limit = column.map_or(MAX_SQL_VALUE_BYTES, |column| {
                self.target.max_value_bytes(column)
            });
            let value = self.lexer.literal_within(column.is_some(), limit)?;
            if let Some(column) = column {
                values.push((column, value));
            }
            count += 1;
            if !self.lexer.accept(b',')? {
                break;
            }
        }
        self.lexer
            .expect(b')', "expected the end of the INSERT row")?;
        if width.is_some_and(|width| width != count) {
            return Err(self.lexer.syntax("too few values for the declared columns"));
        }
        Ok((count, values))
    }
}
