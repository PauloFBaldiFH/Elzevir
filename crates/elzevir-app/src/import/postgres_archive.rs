// SPDX-License-Identifier: GPL-3.0-or-later
//! The custom archive of `pg_dump`, version 1.16 (ADR 0036, step 5c; spec
//! `universal-import-v4.md`, "`PostgreSQL` custom archive").
//!
//! The archive is read once, front to back: header, table of contents, then
//! one block of data per entry. The data of a `TABLE DATA` entry is COPY text,
//! so its rows go through the text reader's own checks. Everything else is
//! skipped by length and never parsed as SQL.
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read};

use flate2::read::ZlibDecoder;

use crate::import::declared_keys;

use super::{
    Inventory, InventoryError, MAX_HEADER, MAX_LINE, MAX_TABLES, Place, TableInventory, count_row,
    identifier, parse_copy, text,
};

/// The first bytes of an archive.
pub(super) const MAGIC: &[u8; 5] = b"PGDMP";
/// The first bytes of the tar format, the name of its first member.
pub(super) const TAR: &[u8; 5] = b"toc.d";

/// Most entries in the table of contents.
const MAX_ENTRIES: i32 = 65_536;
/// Most text in the table of contents, in bytes.
const MAX_CONTENTS: usize = 16 * 1024 * 1024;
/// Longest single text in the table of contents, in bytes.
const MAX_TEXT: usize = 1024 * 1024;

/// How the data blocks are stored.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Compression {
    Stored,
    Zlib,
}

type Reason = Cow<'static, str>;

/// The archive's bytes, counted from its start and limited.
struct Source<R> {
    input: R,
    at: u64,
    limit: u64,
    /// Why a read inside a data block failed, which an I/O error cannot say.
    failure: Option<Reason>,
}

impl<R: Read> Source<R> {
    /// Fills `buffer` whole.
    fn exact(&mut self, buffer: &mut [u8]) -> Result<(), Reason> {
        let wanted = buffer.len() as u64;
        if wanted > self.limit.saturating_sub(self.at) {
            return Err("archive size limit exceeded".into());
        }
        self.input
            .read_exact(buffer)
            .map_err(|error| match error.kind() {
                ErrorKind::UnexpectedEof => "unexpected end of archive".into(),
                _ => Reason::from("input interrupted"),
            })?;
        self.at += wanted;
        Ok(())
    }

    fn byte(&mut self) -> Result<u8, Reason> {
        let mut byte = [0];
        self.exact(&mut byte)?;
        Ok(byte[0])
    }

    /// An integer: a sign byte, then four bytes, the lowest first.
    fn int(&mut self) -> Result<i32, Reason> {
        let mut bytes = [0; 5];
        self.exact(&mut bytes)?;
        let [sign, a, b, c, d] = bytes;
        let value = i32::try_from(u32::from_le_bytes([a, b, c, d]))
            .map_err(|_| "integer out of range in the archive")?;
        match sign {
            0 => Ok(value),
            1 => Ok(-value),
            _ => Err("invalid integer in the archive".into()),
        }
    }

    /// A text with its length, `None` when the archive has none there.
    fn text(&mut self, budget: &mut usize) -> Result<Option<String>, Reason> {
        let length = self.int()?;
        if length == -1 {
            return Ok(None);
        }
        let length = usize::try_from(length).map_err(|_| "negative length in the archive")?;
        *budget = budget
            .checked_sub(length)
            .filter(|_| length <= MAX_TEXT)
            .ok_or("table of contents limit exceeded")?;
        let mut bytes = vec![0; length];
        self.exact(&mut bytes)?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "invalid text encoding in the table of contents".into())
    }

    fn skip(&mut self, length: u64) -> Result<(), Reason> {
        if length > self.limit.saturating_sub(self.at) {
            return Err("archive size limit exceeded".into());
        }
        let skipped = io::copy(&mut self.input.by_ref().take(length), &mut io::sink())
            .map_err(|_| "input interrupted")?;
        self.at += skipped;
        if skipped < length {
            return Err("unexpected end of archive".into());
        }
        Ok(())
    }

    /// The length of the next chunk of a data block; zero ends the block.
    fn chunk(&mut self) -> Result<u64, Reason> {
        u64::try_from(self.int()?).map_err(|_| "negative length in the archive".into())
    }

    fn skip_chunks(&mut self) -> Result<(), Reason> {
        loop {
            match self.chunk()? {
                0 => return Ok(()),
                length => self.skip(length)?,
            }
        }
    }
}

impl<R: BufRead> Source<R> {
    /// The next byte, or `None` at the end of the archive.
    fn next(&mut self) -> Result<Option<u8>, Reason> {
        loop {
            match self.input.fill_buf() {
                Ok([]) => return Ok(None),
                Ok(_) => return self.byte().map(Some),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err("input interrupted".into()),
            }
        }
    }
}

/// The bytes of one data block, its chunks joined.
struct Block<'s, R> {
    source: &'s mut Source<R>,
    left: u64,
    ended: bool,
    given: u64,
}

impl<R: Read> Read for Block<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let failed = |source: &mut Source<R>, reason| {
            source.failure.get_or_insert(reason);
            io::Error::from(ErrorKind::InvalidData)
        };
        if self.left == 0 && !self.ended {
            self.left = self
                .source
                .chunk()
                .map_err(|reason| failed(self.source, reason))?;
            self.ended = self.left == 0;
        }
        let wanted = buffer
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let Some(part) = buffer.get_mut(..wanted).filter(|part| !part.is_empty()) else {
            return Ok(0);
        };
        self.source
            .exact(part)
            .map_err(|reason| failed(self.source, reason))?;
        self.left -= wanted as u64;
        self.given += wanted as u64;
        Ok(wanted)
    }
}

/// A `TABLE DATA` entry.
struct Rows {
    table: String,
    columns: Vec<String>,
    /// Where its block starts, when the archive says so.
    offset: Option<u64>,
    /// Whether its block was read, or the archive says that it has none.
    read: bool,
}

/// What the table of contents lists.
struct Contents {
    compression: Compression,
    tables: BTreeMap<String, TableInventory>,
    rows: BTreeMap<i32, Rows>,
}

/// Reads an archive whose [`MAGIC`] was already taken from `input`.
pub(super) fn scan(
    input: impl BufRead,
    byte_limit: usize,
    mut row: impl FnMut(&str, &[String], &[u8]) -> Result<(), &'static str>,
) -> Result<Inventory, InventoryError> {
    let mut source = Source {
        input,
        at: MAGIC.len() as u64,
        limit: byte_limit as u64,
        failure: None,
    };
    read(&mut source, byte_limit, &mut row).map_err(|reason| InventoryError {
        place: Place::Byte(source.at),
        reason,
    })
}

fn read(
    source: &mut Source<impl BufRead>,
    byte_limit: usize,
    row: &mut impl FnMut(&str, &[String], &[u8]) -> Result<(), &'static str>,
) -> Result<Inventory, Reason> {
    let compression = header(source)?;
    let mut contents = contents(source, compression)?;
    let mut expanded = byte_limit;
    let mut large_objects = 0;
    loop {
        let start = source.at;
        let Some(kind) = source.next()? else { break };
        let id = source.int()?;
        match kind {
            1 => {
                let rows = contents
                    .rows
                    .get_mut(&id)
                    .ok_or("data for an entry the contents do not list")?;
                if std::mem::replace(&mut rows.read, true) {
                    return Err("repeated data for one entry".into());
                }
                if rows.offset.is_some_and(|offset| offset != start) {
                    return Err("data away from where the contents say it starts".into());
                }
                let mut table = contents.tables.remove(&rows.table).unwrap_or_default();
                if !table.columns.is_empty() && table.columns != rows.columns {
                    return Err("COPY column order changed".into());
                }
                table.columns.clone_from(&rows.columns);
                block(source, contents.compression, &mut expanded, |line| {
                    count_row(&mut table, line)?;
                    row(&rows.table, &rows.columns, line)
                })?;
                contents.tables.insert(rows.table.clone(), table);
            }
            // Large objects: an object number before each one, zero at the end.
            3 => {
                while source.int()? != 0 {
                    source.skip_chunks()?;
                    large_objects += 1;
                }
            }
            _ => return Err("unknown data block in the archive".into()),
        }
    }
    if contents.rows.values().any(|rows| !rows.read) {
        return Err("the archive ends before the data of every table".into());
    }
    if contents.tables.is_empty() {
        return Err("no table in the archive".into());
    }
    Ok(Inventory {
        tables: contents.tables,
        large_objects,
    })
}

fn header(source: &mut Source<impl Read>) -> Result<Compression, Reason> {
    let (major, minor, revision) = (source.byte()?, source.byte()?, source.byte()?);
    if (major, minor, revision) != (1, 16, 0) {
        return Err(format!(
            "archive version {major}.{minor}.{revision} is not supported; version 1.16 is, \
             which pg_dump 17 and 18 write"
        )
        .into());
    }
    let (integer, offset) = (source.byte()?, source.byte()?);
    if (integer, offset) != (4, 8) {
        return Err("unsupported integer or offset size in the archive".into());
    }
    match source.byte()? {
        1 => {}
        // A directory dump writes its contents file as the tar format does.
        3 | 5 => {
            return Err(
                "the contents file of a tar or directory format dump holds no rows; \
                 use pg_dump --format=custom"
                    .into(),
            );
        }
        _ => return Err("unknown archive format".into()),
    }
    let compression = match source.byte()? {
        0 => Compression::Stored,
        1 => Compression::Zlib,
        2 => return Err(compressed("lz4").into()),
        3 => return Err(compressed("zstd").into()),
        _ => return Err("unknown compression in the archive".into()),
    };
    // When the archive was made: seconds to daylight saving time.
    for _ in 0..7 {
        source.int()?;
    }
    // The database's name, its server's version and the version of pg_dump.
    let mut budget = MAX_CONTENTS;
    for _ in 0..3 {
        source.text(&mut budget)?;
    }
    Ok(compression)
}

pub(super) const fn tar() -> &'static str {
    "the tar format is not supported; use pg_dump --format=custom"
}

fn compressed(method: &str) -> String {
    format!("{method} compression is not supported; use pg_dump --format=custom --compress=gzip")
}

fn contents(source: &mut Source<impl Read>, compression: Compression) -> Result<Contents, Reason> {
    let count = source.int()?;
    if !(0..=MAX_ENTRIES).contains(&count) {
        return Err("table of contents limit exceeded".into());
    }
    let mut contents = Contents {
        compression,
        tables: BTreeMap::new(),
        rows: BTreeMap::new(),
    };
    let mut budget = MAX_CONTENTS;
    let mut utf8 = false;
    for _ in 0..count {
        let id = source.int()?;
        // Whether a dumper wrote data, then the catalog's own numbers.
        source.int()?;
        source.text(&mut budget)?;
        source.text(&mut budget)?;
        let tag = source.text(&mut budget)?.unwrap_or_default();
        let kind = source.text(&mut budget)?.unwrap_or_default();
        source.int()?;
        let definition = source.text(&mut budget)?.unwrap_or_default();
        // How to drop the entry.
        source.text(&mut budget)?;
        let copy = source.text(&mut budget)?;
        let schema = source.text(&mut budget)?.unwrap_or_default();
        // Table space, access method and kind of relation.
        source.text(&mut budget)?;
        source.text(&mut budget)?;
        source.int()?;
        // Owner, and a mark no supported version sets.
        source.text(&mut budget)?;
        source.text(&mut budget)?;
        // Dependencies.
        while source.text(&mut budget)?.is_some() {}
        let state = source.byte()?;
        let mut offset = [0; 8];
        source.exact(&mut offset)?;
        match kind.as_str() {
            "ENCODING" => {
                let setting = definition.trim().trim_end_matches(';');
                if text::setting(setting).is_err() {
                    return Err("only UTF-8 archives are supported".into());
                }
                utf8 = true;
            }
            "TABLE" => {
                let name = name(&schema, &tag)?;
                if contents
                    .tables
                    .insert(name, TableInventory::default())
                    .is_some()
                {
                    return Err("repeated table declaration".into());
                }
            }
            "TABLE DATA" => {
                let (table, columns) = statement(copy.as_deref())?;
                contents.tables.entry(table.clone()).or_default();
                let rows = Rows {
                    table,
                    columns,
                    offset: (state == 2).then(|| u64::from_le_bytes(offset)),
                    read: state == 3,
                };
                if contents.rows.insert(id, rows).is_some() {
                    return Err("repeated entry in the table of contents".into());
                }
            }
            "CONSTRAINT" | "FK CONSTRAINT" => {
                if let Some((table, key)) = declared_keys::altered(&definition)
                    && let Some(table) = contents.tables.get_mut(&table)
                {
                    table.keys.add(key);
                }
            }
            _ => {}
        }
        if contents.tables.len() > MAX_TABLES {
            return Err("table limit exceeded".into());
        }
    }
    if !utf8 {
        return Err("only UTF-8 archives are supported".into());
    }
    Ok(contents)
}

/// The name a table has in the text reader's inventory.
fn name(schema: &str, table: &str) -> Result<String, Reason> {
    let exact = |name: &str| identifier(&format!("\"{name}\""));
    Ok(if schema.is_empty() {
        exact(table)?
    } else {
        format!("{}.{}", exact(schema)?, exact(table)?)
    })
}

/// The table and columns of an entry's COPY statement.
fn statement(copy: Option<&str>) -> Result<(String, Vec<String>), Reason> {
    let copy = copy
        .map(str::trim)
        .filter(|copy| !copy.is_empty())
        .ok_or("table data written as INSERT is not supported; use pg_dump without --inserts")?;
    if copy.len() > MAX_HEADER {
        return Err("COPY statement limit exceeded".into());
    }
    Ok(parse_copy(copy.strip_suffix(';').unwrap_or(copy))?)
}

/// Reads one block of COPY text to its end, giving each row to `visit`.
fn block(
    source: &mut Source<impl Read>,
    compression: Compression,
    expanded: &mut usize,
    visit: impl FnMut(&[u8]) -> Result<(), &'static str>,
) -> Result<(), Reason> {
    let mut block = Block {
        source,
        left: 0,
        ended: false,
        given: 0,
    };
    let (rows, taken) = match compression {
        Compression::Stored => (lines(BufReader::new(&mut block), expanded, visit), None),
        Compression::Zlib => {
            let mut data = BufReader::new(ZlibDecoder::new(&mut block));
            let rows = lines(&mut data, expanded, visit);
            (rows, Some(data.get_ref().total_in()))
        }
    };
    let (given, ended) = (block.given, block.ended);
    if let Err(reason) = rows {
        return Err(source.failure.take().unwrap_or(reason));
    }
    // The decoder stops at the end of its stream, before the block's own end.
    if taken.is_some_and(|taken| taken != given) || (!ended && source.chunk()? != 0) {
        return Err("data after the end of a compressed table".into());
    }
    Ok(())
}

/// The lines of one table's COPY text, up to its terminator.
fn lines(
    mut data: impl BufRead,
    expanded: &mut usize,
    mut visit: impl FnMut(&[u8]) -> Result<(), &'static str>,
) -> Result<(), Reason> {
    let mut line = Vec::new();
    let mut ended = false;
    loop {
        line.clear();
        let limit = MAX_LINE.min(*expanded) + 1;
        let read = (&mut data)
            .take(limit as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| "damaged table data")?;
        if read >= limit {
            return Err("expanded data or line limit exceeded".into());
        }
        *expanded -= read;
        match line.strip_suffix(b"\n") {
            None if read == 0 && ended => return Ok(()),
            // Rows end with a line break, the terminator included.
            None => return Err("incomplete table data".into()),
            Some(content) if ended => {
                if !content.is_empty() {
                    return Err("data after the end of a table".into());
                }
            }
            Some(br"\.") => ended = true,
            Some(content) => visit(content)?,
        }
    }
}

#[cfg(test)]
#[path = "postgres_archive_tests.rs"]
mod tests;
