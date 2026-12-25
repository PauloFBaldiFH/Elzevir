// SPDX-License-Identifier: GPL-3.0-or-later
//! A bounded named projection, independent of the native class that consumes it.
use super::{DumpProblem, scan};
use crate::import::independent::HashReader;
use crate::import::preview::MAX_IMPORT_FILE_BYTES;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::{self, BufReader, Read},
};

/// A named column in a `MariaDB` VALUES dump.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MariaDbColumn {
    table: String,
    column: String,
}

/// Complete source layout in recipe order. Each column has an explicit keep or omit decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MariaDbColumns {
    table: String,
    columns: Vec<String>,
}

impl MariaDbColumns {
    pub(crate) fn validate(&self, width: usize) -> Result<(), String> {
        if !valid_table(&self.table)
            || self.columns.len() != width
            || self.columns.iter().any(|name| !identifier(name))
            || self.names().len() != width
        {
            return Err("invalid or repeated MariaDB column".into());
        }
        Ok(())
    }

    fn names(&self) -> BTreeSet<String> {
        self.columns
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect()
    }

    /// Omitted cells are parsed structurally without retaining their contents.
    pub(crate) fn read(
        &self,
        input: impl Read,
        expected: &str,
        keep: &[bool],
        mut visit: impl FnMut(&mut [Option<Vec<u8>>]) -> Result<(), DumpProblem>,
    ) -> Result<(), String> {
        self.validate(keep.len())?;
        let selected: Vec<_> = self
            .columns
            .iter()
            .zip(keep)
            .filter_map(|(name, &keep)| keep.then_some(name.as_str()))
            .collect();
        let mut source = HashReader::new(input);
        let input = BufReader::new(&mut source);
        project_rows(
            input,
            &[(self.table.as_str(), &selected)],
            Some(&self.names()),
            |_, row| visit(row),
        )?;
        source.verify(expected)
    }
}

#[derive(Default)]
pub(crate) struct SelectedColumns {
    pub(crate) values: Vec<Vec<u8>>,
    pub(crate) keys: Vec<String>,
}

impl MariaDbColumn {
    pub(crate) fn validate_key(&self, key: &str) -> Result<(), String> {
        if !identifier(key) || self.column.eq_ignore_ascii_case(key) {
            return Err("invalid MariaDB key binding".into());
        }
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if !valid_table(&self.table) || !identifier(&self.column) {
            return Err("invalid MariaDB column binding".into());
        }
        Ok(())
    }

    pub(crate) fn read(
        &self,
        input: impl Read,
        expected: &str,
        max_rows: usize,
        max_bytes: usize,
        key: Option<&str>,
    ) -> Result<SelectedColumns, String> {
        self.validate()?;
        let mut columns = vec![self.column.as_str()];
        if let Some(name) = key {
            self.validate_key(name)?;
            columns.push(name);
        }
        let mut cells = SelectedColumns::default();
        let mut remaining = max_bytes;
        let mut source = HashReader::new(input);
        let input = BufReader::new(&mut source);
        read_rows(input, &[(self.table.as_str(), &columns)], |_, row| {
            let bytes = row
                .first_mut()
                .and_then(Option::take)
                .filter(|b| !b.is_empty())
                .ok_or(DumpProblem::Syntax("empty or NULL mapped MariaDB cell"))?;
            if cells.values.len() == max_rows {
                return Err(DumpProblem::Limit("selected rows"));
            }
            remaining = remaining
                .checked_sub(bytes.len() + 4)
                .ok_or(DumpProblem::Limit("framed selected bytes"))?;
            if key.is_some() {
                let value = row
                    .get_mut(1)
                    .and_then(Option::take)
                    .filter(|b| !b.is_empty() && b.len() <= 256)
                    .and_then(|b| String::from_utf8(b).ok())
                    .filter(|s| s.trim() == s && !s.chars().any(char::is_control))
                    .ok_or(DumpProblem::Syntax("invalid mapped MariaDB key"))?;
                remaining = remaining
                    .checked_sub(value.len() + 4)
                    .ok_or(DumpProblem::Limit("framed selected bytes"))?;
                cells.keys.push(value);
            }
            cells.values.push(bytes);
            Ok(())
        })?;
        source.verify(expected)?;
        Ok(cells)
    }
}

fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_$".contains(&b))
}

fn valid_table(name: &str) -> bool {
    name.split('.').count() <= 2 && name.split('.').all(identifier)
}

/// An unqualified name may refer to the same table as a qualified one.
pub(super) fn same_table(left: &str, right: &str) -> bool {
    match (left.rsplit_once('.'), right.rsplit_once('.')) {
        (Some((_, table)), None) => table.eq_ignore_ascii_case(right),
        (None, Some((_, table))) => left.eq_ignore_ascii_case(table),
        _ => left.eq_ignore_ascii_case(right),
    }
}

pub(super) type Binding<'a> = (&'a str, &'a [&'a str]);
type Visit<'a> = dyn FnMut(usize, &mut [Option<Vec<u8>>]) -> Result<(), DumpProblem> + 'a;

pub(super) struct Selection<'a> {
    bindings: &'a [Binding<'a>],
    complete: Option<&'a BTreeSet<String>>,
    /// The binding and column of a selected cell that could not be read.
    pub(super) unreadable: Option<(usize, usize)>,
    pub(super) visit: &'a mut Visit<'a>,
}

pub(super) struct RowLayout {
    pub(super) binding: usize,
    pub(super) positions: Vec<usize>,
    pub(super) cells: Vec<Option<Vec<u8>>>,
    /// The selected column being read, none on one that is not selected.
    pub(super) reading: Option<usize>,
}

impl Selection<'_> {
    pub(super) fn layout(
        &self,
        table: &str,
        columns: Option<&[String]>,
    ) -> Result<Option<RowLayout>, DumpProblem> {
        let Some((binding, (_, keys))) = self
            .bindings
            .iter()
            .enumerate()
            .find(|(_, (name, _))| *name == table)
        else {
            return Ok(None);
        };
        // The lexer case-folds column names and rejects duplicates before resolving a layout.
        if let Some(expected) = self.complete
            && columns.is_none_or(|actual| {
                actual.len() != expected.len() || actual.iter().any(|name| !expected.contains(name))
            })
        {
            return Err(DumpProblem::Syntax("changed MariaDB column layout"));
        }
        let positions = keys
            .iter()
            .map(|key| {
                columns
                    .and_then(|cols| cols.iter().position(|c| c.eq_ignore_ascii_case(key)))
                    .ok_or(DumpProblem::Syntax("missing mapped MariaDB column"))
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(RowLayout {
            binding,
            positions,
            cells: vec![None; keys.len()],
            reading: None,
        }))
    }
}

/// Stream selected cells in binding order. Only a complete scan returns the count of unselected rows.
pub(crate) fn read_rows(
    input: impl io::BufRead,
    bindings: &[Binding<'_>],
    visit: impl FnMut(usize, &mut [Option<Vec<u8>>]) -> Result<(), DumpProblem>,
) -> Result<u64, String> {
    project_rows(input, bindings, None, visit)
}

fn project_rows(
    input: impl io::BufRead,
    bindings: &[Binding<'_>],
    complete: Option<&BTreeSet<String>>,
    visit: impl FnMut(usize, &mut [Option<Vec<u8>>]) -> Result<(), DumpProblem>,
) -> Result<u64, String> {
    project(input, bindings, complete, visit).map_err(|refused| refused.reason)
}

/// Why a projection stopped, and on which selected cell when it was one.
pub(super) struct Refused {
    /// The binding and column, both zero-based.
    pub(super) cell: Option<(usize, usize)>,
    /// Located reason, without values.
    pub(super) reason: String,
}

impl From<&str> for Refused {
    fn from(reason: &str) -> Self {
        Self {
            cell: None,
            reason: reason.to_owned(),
        }
    }
}

pub(super) fn project(
    input: impl io::BufRead,
    bindings: &[Binding<'_>],
    complete: Option<&BTreeSet<String>>,
    mut visit: impl FnMut(usize, &mut [Option<Vec<u8>>]) -> Result<(), DumpProblem>,
) -> Result<u64, Refused> {
    for (index, (name, keys)) in bindings.iter().enumerate() {
        if !valid_table(name)
            || bindings
                .iter()
                .take(index)
                .any(|(other, _)| same_table(other, name))
        {
            return Err("invalid or ambiguous MariaDB table binding".into());
        }
        for (slot, key) in keys.iter().enumerate() {
            if !identifier(key)
                || keys
                    .iter()
                    .take(slot)
                    .any(|other| other.eq_ignore_ascii_case(key))
            {
                return Err("invalid or repeated MariaDB column binding".into());
            }
        }
    }
    let mut selection = Selection {
        bindings,
        complete,
        unreadable: None,
        visit: &mut visit,
    };
    let scanned = scan(input, Some(&mut selection), MAX_IMPORT_FILE_BYTES as u64);
    let tables = scanned.map_err(|e| Refused {
        cell: selection.unreadable,
        reason: format!("MariaDB VALUES at byte {}: {}", e.offset, e.problem),
    })?;
    for (name, _) in bindings {
        let table = tables.get(*name).ok_or("missing mapped MariaDB table")?;
        if tables
            .keys()
            .any(|other| other != name && same_table(other, name))
        {
            return Err("ambiguous MariaDB table spelling".into());
        }
        if let Some(columns) = &table.declared_columns {
            selection
                .layout(name, Some(columns))
                .map_err(|e| Refused::from(e.to_string().as_str()))?;
        }
    }
    Ok(tables
        .iter()
        .filter(|(name, _)| !bindings.iter().any(|(bound, _)| bound == name))
        .map(|(_, t)| t.rows)
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_keeps_same_row_keys_in_the_framed_budget() {
        let binding = MariaDbColumn {
            table: "refs".into(),
            column: "payload".into(),
        };
        let read = |sql: &[u8], bytes| {
            binding.read(
                sql,
                &crate::import::independent::source_digest(sql),
                2,
                bytes,
                Some("key_id"),
            )
        };
        let sql = b"INSERT INTO refs (key_id,payload) VALUES ('007','x'); INSERT INTO refs (payload,key_id) VALUES ('y',7);";
        assert_eq!(read(sql, 22).unwrap().keys, ["007", "7"]);
        assert!(read(sql, 21).is_err());
        for value in ["NULL", "''", "' padded'", &format!("'{}'", "x".repeat(257))] {
            assert!(
                read(
                    format!("INSERT INTO refs (payload,key_id) VALUES ('x',{value});").as_bytes(),
                    1024
                )
                .is_err()
            );
        }
    }

    #[test]
    fn framed_bytes_and_rows_are_bounded_across_insert_statements() {
        let binding = MariaDbColumn {
            table: "a.refs".into(),
            column: "payload".into(),
        };
        let sql = b"INSERT INTO b.refs (x) VALUES ('unused');
                    INSERT INTO a.refs (payload) VALUES ('x');
                    INSERT INTO a.refs (payload) VALUES ('yz');";
        let sha = crate::import::independent::source_digest(sql);
        let read = |rows, bytes| binding.read(sql.as_slice(), &sha, rows, bytes, None);
        assert_eq!(read(2, 11).unwrap().values, [b"x".to_vec(), b"yz".to_vec()]);
        assert!(read(1, 11).is_err());
        assert!(read(2, 10).is_err());
    }
}
