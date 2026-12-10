// SPDX-License-Identifier: GPL-3.0-or-later
//! A bounded named projection, independent of the native class that consumes it.
use super::{DumpError, DumpProblem, Table, scan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, BufReader, Read},
};

/// A named column in a `MariaDB` VALUES dump.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MariaDbColumn {
    table: String,
    column: String,
}

impl MariaDbColumn {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let identifier = |name: &str| {
            !name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_$".contains(&b))
        };
        if self.table.split('.').count() > 2
            || !self.table.split('.').all(identifier)
            || !identifier(&self.column)
        {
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
    ) -> Result<Vec<Vec<u8>>, String> {
        self.validate()?;
        let mut projection = Selection {
            binding: self,
            cells: Vec::new(),
            remaining: max_bytes,
            max_rows,
        };
        let mut hash = Sha256::new();
        let input = BufReader::new(HashReader {
            input,
            hash: &mut hash,
        });
        let tables = scan(input, Some(&mut projection))
            .map_err(|e| format!("MariaDB VALUES at byte {}: {}", e.offset, e.problem))?;
        if format!("{:x}", hash.finalize()) != expected {
            return Err("MariaDB source digest changed".into());
        }
        self.check_table(&tables)?;
        Ok(projection.cells)
    }

    fn check_table(&self, tables: &BTreeMap<String, Table>) -> Result<(), String> {
        let table = tables
            .get(&self.table)
            .ok_or("missing mapped MariaDB table")?;
        if tables
            .keys()
            .any(|name| name != &self.table && same_table(name, &self.table))
        {
            return Err("ambiguous MariaDB table spelling".into());
        }
        if table
            .declared_columns
            .as_ref()
            .is_some_and(|cols| !cols.iter().any(|c| c.eq_ignore_ascii_case(&self.column)))
        {
            return Err("missing mapped MariaDB column".into());
        }
        Ok(())
    }
}

/// An unqualified name may refer to the same table as a qualified one.
pub(super) fn same_table(left: &str, right: &str) -> bool {
    match (left.rsplit_once('.'), right.rsplit_once('.')) {
        (Some((_, table)), None) => table.eq_ignore_ascii_case(right),
        (None, Some((_, table))) => left.eq_ignore_ascii_case(table),
        _ => left.eq_ignore_ascii_case(right),
    }
}

pub(super) struct Selection<'a> {
    binding: &'a MariaDbColumn,
    cells: Vec<Vec<u8>>,
    remaining: usize,
    max_rows: usize,
}

impl Selection<'_> {
    pub(super) fn position(
        &self,
        table: &str,
        columns: Option<&[String]>,
    ) -> Result<Option<usize>, DumpProblem> {
        if table != self.binding.table {
            return Ok(None);
        }
        columns
            .and_then(|cols| {
                cols.iter()
                    .position(|c| c.eq_ignore_ascii_case(&self.binding.column))
            })
            .map(Some)
            .ok_or(DumpProblem::Syntax("missing mapped MariaDB column"))
    }

    pub(super) fn push(&mut self, value: Option<Vec<u8>>, offset: u64) -> Result<(), DumpError> {
        let error = |problem| DumpError { offset, problem };
        let bytes = value
            .filter(|b| !b.is_empty())
            .ok_or_else(|| error(DumpProblem::Syntax("empty or NULL mapped MariaDB cell")))?;
        if self.cells.len() == self.max_rows {
            return Err(error(DumpProblem::Limit("selected rows")));
        }
        self.remaining = self
            .remaining
            .checked_sub(bytes.len() + 4)
            .ok_or_else(|| error(DumpProblem::Limit("framed selected bytes")))?;
        self.cells.push(bytes);
        Ok(())
    }
}

struct HashReader<'a, R> {
    input: R,
    hash: &'a mut Sha256,
}
impl<R: Read> Read for HashReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.hash.update(
            buf.get(..n)
                .ok_or_else(|| io::Error::other("invalid read count"))?,
        );
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let read = |rows, bytes| binding.read(sql.as_slice(), &sha, rows, bytes);
        assert_eq!(read(2, 11).unwrap(), [b"x".to_vec(), b"yz".to_vec()]);
        assert!(read(1, 11).is_err());
        assert!(read(2, 10).is_err());
    }
}
