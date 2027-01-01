// SPDX-License-Identifier: GPL-3.0-or-later
//! The backup of Biblioteca Fácil, a `.bkp` file (ADR 0036, step 5d; spec
//! `universal-import-v4.md`, "Biblioteca Fácil backup").
//!
//! The backup holds the files of a DBISAM database, one `.dat` with the rows
//! and one `.idx` per table, in compressed chunks. It is read once, front to
//! back. Nothing in it is trusted: each table states how many rows it has and
//! each row carries the MD5 of its own bytes, and both have to agree with
//! what was read.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Read};

use flate2::read::ZlibDecoder;
use jiff::Span;
use jiff::civil::Date;
use md5::{Digest, Md5};

use super::declared_keys::{DeclaredKeys, DeclaredReference};
use super::dump_tables::DumpTable;

/// The first bytes of a backup, repeated in the header of every table.
const MAGIC: [u8; 16] = [
    0x8a, 0xbe, 0x8e, 0x59, 0x23, 0x64, 0xcb, 0x40, 0x3d, 0x71, 0xd2, 0xe3, 0xbc, 0x64, 0xd0, 0x01,
];
/// Decompressed bytes of every chunk but the last of a file.
const CHUNK: u64 = 65_536;
/// Most bytes one compressed chunk takes: zlib adds little to what it cannot
/// compress.
const MAX_PACKED: u64 = CHUNK + 1024;
/// Most tables in a backup.
const MAX_TABLES: u32 = 256;
/// Most columns in a table.
const MAX_FIELDS: u16 = 1024;
/// Bytes of a table's header, before its columns.
const HEADER: usize = 512;
/// Bytes that describe one column.
const FIELD: usize = 768;
/// Bytes of a row before its first column.
const ROW_HEADER: usize = 25;
/// The language a table is stored in: Portuguese of Brazil, Windows-1252.
const BRAZIL: u16 = 1046;

/// Whether a dump that starts with `prefix` is a backup of Biblioteca Fácil.
pub(crate) fn is_backup(prefix: &[u8]) -> bool {
    prefix.starts_with(&MAGIC)
}

/// What a column holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Windows-1252 text ended by a zero byte.
    Text,
    /// Days since the start of year 1, which is day 1.
    Date,
    Boolean,
    Short,
    Integer,
    /// A type no sample has shown, so its value is refused.
    Unknown(u8),
}

struct Field {
    name: String,
    kind: Kind,
    /// Whether the system numbers the rows with it.
    counter: bool,
    /// Where its bytes start in a row: one that says whether it has a value,
    /// then `size` of value.
    offset: usize,
    size: usize,
}

/// Why a cell cannot be written, with the place of its column.
pub(super) type Cell = Result<Option<Vec<u8>>, &'static str>;

/// Reads a backup and gives each row to `row`, with its table's name and its
/// cells in column order. Rows the system had already deleted, whose space it
/// keeps, are counted and not given.
///
/// # Errors
/// Says where the reading stopped and why, without any value.
pub(super) fn scan(
    input: impl Read,
    limit: u64,
    mut row: impl FnMut(&str, Vec<Cell>) -> Result<(), String>,
) -> Result<Vec<DumpTable>, String> {
    let mut source = Source {
        input,
        at: 0,
        left: limit,
    };
    read(&mut source, &mut row).map_err(|error| match error {
        Stop::Refused(reason) => format!("Biblioteca Fácil backup, byte {}: {reason}", source.at),
        Stop::Row(reason) => reason,
    })
}

/// Why a reading ends.
enum Stop {
    /// The backup is not one this reader knows, or is damaged.
    Refused(String),
    /// The rows' reader refused one.
    Row(String),
}

impl From<&'static str> for Stop {
    fn from(reason: &'static str) -> Self {
        Self::Refused(reason.into())
    }
}

/// The backup's bytes, counted from its start.
struct Source<R> {
    input: R,
    at: u64,
    /// Decompressed bytes that still fit.
    left: u64,
}

impl<R: Read> Source<R> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        let mut bytes = [0; N];
        fill(&mut self.input, &mut bytes)?;
        self.at += N as u64;
        Ok(bytes)
    }

    /// A text after one byte with its length.
    fn text(&mut self) -> Result<String, &'static str> {
        let [length] = self.take()?;
        let mut bytes = vec![0; usize::from(length)];
        fill(&mut self.input, &mut bytes)?;
        self.at += u64::from(length);
        windows_1252(&bytes)
    }

    /// Whether nothing is left.
    fn ended(&mut self) -> Result<Option<u8>, &'static str> {
        let mut byte = [0];
        loop {
            match self.input.read(&mut byte) {
                Ok(0) => return Ok(None),
                Ok(_) => {
                    self.at += 1;
                    let [byte] = byte;
                    return Ok(Some(byte));
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err("input interrupted"),
            }
        }
    }
}

fn fill(input: &mut impl Read, bytes: &mut [u8]) -> Result<(), &'static str> {
    input.read_exact(bytes).map_err(|error| match error.kind() {
        ErrorKind::UnexpectedEof => "unexpected end of the backup",
        _ => "input interrupted",
    })
}

/// One file of the backup, decompressed chunk by chunk.
struct File<'s, R> {
    source: &'s mut Source<R>,
    /// Decompressed bytes not read from the backup yet.
    left: u64,
    chunk: Vec<u8>,
    /// Bytes of `chunk` already given.
    given: usize,
}

impl<R: Read> File<'_, R> {
    fn next_chunk(&mut self) -> Result<(), &'static str> {
        let packed = u64::from(u32::from_le_bytes(self.source.take()?));
        if packed > MAX_PACKED {
            return Err("a compressed chunk over the limit");
        }
        let wanted = self.left.min(CHUNK);
        self.source.left = self
            .source
            .left
            .checked_sub(wanted)
            .ok_or("the backup is over the size limit")?;
        self.chunk.clear();
        self.given = 0;
        let mut data = ZlibDecoder::new((&mut self.source.input).take(packed));
        (&mut data)
            .take(wanted + 1)
            .read_to_end(&mut self.chunk)
            .map_err(|_| "a damaged compressed chunk")?;
        if self.chunk.len() as u64 != wanted || data.total_in() != packed {
            return Err("a compressed chunk without the size it states");
        }
        self.source.at += packed;
        self.left -= wanted;
        Ok(())
    }

    fn exact(&mut self, bytes: &mut [u8]) -> Result<(), &'static str> {
        let mut filled = 0;
        while let Some(rest) = bytes.get_mut(filled..).filter(|rest| !rest.is_empty()) {
            if self.given == self.chunk.len() {
                if self.left == 0 {
                    return Err("a table shorter than its header states");
                }
                self.next_chunk()?;
            }
            let ready = self.chunk.get(self.given..).unwrap_or_default();
            let count = ready.len().min(rest.len());
            for (to, from) in rest.iter_mut().zip(ready) {
                *to = *from;
            }
            self.given += count;
            filled += count;
        }
        Ok(())
    }

    /// Bytes still to give.
    fn rest(&self) -> u64 {
        self.left + (self.chunk.len() - self.given) as u64
    }

    fn skip(mut self) -> Result<(), &'static str> {
        while self.left > 0 {
            self.next_chunk()?;
        }
        Ok(())
    }
}

fn read<R: Read>(
    source: &mut Source<R>,
    row: &mut impl FnMut(&str, Vec<Cell>) -> Result<(), String>,
) -> Result<Vec<DumpTable>, Stop> {
    if source.take::<16>()? != MAGIC {
        return Err("not a backup of Biblioteca Fácil".into());
    }
    // Eight bytes nothing explains yet, and when the backup was made.
    source.take::<16>()?;
    source.text()?;
    let count = u32::from_le_bytes(source.take()?);
    if count > MAX_TABLES {
        return Err("table limit exceeded".into());
    }
    let mut names = Vec::new();
    for _ in 0..count {
        let name = source.text()?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("a table with a name this reader does not take".into());
        }
        if names.contains(&name) {
            return Err("a table listed twice".into());
        }
        names.push(name);
    }
    let mut tables: BTreeMap<String, (DumpTable, Option<String>)> = BTreeMap::new();
    let mut indexes = BTreeSet::new();
    while let Some(length) = source.ended()? {
        let mut name = vec![0; usize::from(length)];
        fill(&mut source.input, &mut name)?;
        source.at += u64::from(length);
        let name = windows_1252(&name)?;
        let (table, rows) = match name.rsplit_once('.') {
            Some((table, "dat")) => (table, true),
            Some((table, "idx")) => (table, false),
            _ => {
                return Err(Stop::Refused(format!(
                    "the file {name} is of a kind no known backup has"
                )));
            }
        };
        if !names.iter().any(|listed| listed == table) {
            return Err(Stop::Refused(format!("the file {name} is not listed")));
        }
        if rows && source.take::<4>()? != [0; 4] {
            return Err("a file header this reader does not know".into());
        }
        let size = u64::from_le_bytes(source.take()?);
        // Sixteen bytes equal in every file, and the level of compression.
        source.take::<16>()?;
        if source.take::<1>()? == [0] {
            return Err("a file stored without compression is not supported".into());
        }
        let mut file = File {
            source,
            left: size,
            chunk: Vec::new(),
            given: 0,
        };
        if rows {
            if tables.contains_key(table) {
                return Err(Stop::Refused(format!("the file {name} comes twice")));
            }
            let read = read_table(table, &mut file, row)?;
            tables.insert(table.to_owned(), read);
        } else {
            if !indexes.insert(table.to_owned()) {
                return Err(Stop::Refused(format!("the file {name} comes twice")));
            }
            file.skip()?;
        }
    }
    if let Some(missing) = names.iter().find(|name| !tables.contains_key(*name)) {
        return Err(Stop::Refused(format!(
            "the backup ends without the rows of {missing}"
        )));
    }
    Ok(with_references(tables))
}

/// Reads a `.dat`: header, columns, rows. Also gives the name of the column
/// that numbers the rows.
fn read_table<R: Read>(
    name: &str,
    file: &mut File<'_, R>,
    row: &mut impl FnMut(&str, Vec<Cell>) -> Result<(), String>,
) -> Result<(DumpTable, Option<String>), Stop> {
    let refused = |reason: &str| Stop::Refused(format!("table {name}: {reason}"));
    let mut header = [0; HEADER];
    file.exact(&mut header).map_err(refused)?;
    if header.get(9..25) != Some(MAGIC.as_slice()) {
        return Err(refused("a version no known backup has"));
    }
    let (Some(stored), Some(stated), Some(width), Some(count)) = (
        // Where the next new row would go.
        long(&header, 29).and_then(|next| next.checked_sub(1)),
        long(&header, 41),
        number(&header, 45).map(usize::from),
        number(&header, 47).filter(|count| (1..=MAX_FIELDS).contains(count)),
    ) else {
        return Err(refused("an invalid header"));
    };
    let mut fields: Vec<Field> = Vec::new();
    for position in 1..=count {
        let mut description = [0; FIELD];
        file.exact(&mut description).map_err(refused)?;
        let field = field(&description, position)
            .filter(|field| {
                field.offset >= ROW_HEADER
                    && field.offset + 1 + field.size <= width
                    && !fields.iter().any(|earlier| earlier.name == field.name)
            })
            .ok_or_else(|| refused(&format!("column {position} is not described as expected")))?;
        fields.push(field);
    }
    // A table that states no language is known only without text.
    match number(&header, 189) {
        Some(BRAZIL) => {}
        Some(0) if fields.iter().all(|field| field.kind != Kind::Text) => {}
        _ => return Err(refused("a language no known backup has")),
    }
    if width < ROW_HEADER || file.rest() != u64::from(stored) * width as u64 {
        return Err(refused("its size is not the one of the rows it states"));
    }
    let (mut rows, mut deleted) = (0, 0);
    let mut bytes = vec![0; width];
    for place in 1..=stored {
        file.exact(&mut bytes).map_err(refused)?;
        let damaged = || refused(&format!("stored row {place} is damaged"));
        match bytes.first() {
            Some(0) => {}
            Some(1) => {
                deleted += 1;
                continue;
            }
            _ => return Err(damaged()),
        }
        let (Some(digest), Some(data)) = (bytes.get(9..ROW_HEADER), bytes.get(ROW_HEADER..)) else {
            return Err(damaged());
        };
        if Md5::digest(data).as_slice() != digest {
            return Err(damaged());
        }
        rows += 1;
        let cells = fields.iter().map(|field| cell(&bytes, field)).collect();
        row(name, cells).map_err(Stop::Row)?;
    }
    if rows != u64::from(stated) {
        return Err(refused(&format!("it states {stated} rows and has {rows}")));
    }
    let mut counters = fields.iter().filter(|field| field.counter);
    let counter = match (counters.next(), counters.next()) {
        (Some(field), None) => Some(field.name.clone()),
        _ => None,
    };
    let table = DumpTable {
        name: name.to_owned(),
        columns: fields.into_iter().map(|field| field.name).collect(),
        rows,
        deleted,
        partial: BTreeSet::new(),
        unnamed: false,
        lists: BTreeSet::new(),
        keys: DeclaredKeys {
            primary: counter.clone().map(|name| vec![name]),
            foreign: Vec::new(),
        },
    };
    Ok((table, counter))
}

fn field(description: &[u8; FIELD], position: u16) -> Option<Field> {
    if number(description, 0) != Some(position) {
        return None;
    }
    let length = usize::from(*description.get(2)?);
    let name = windows_1252(description.get(3..3 + length)?).ok()?;
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let size = usize::from(number(description, 169)?);
    let (kind, expected) = match *description.get(164)? {
        1 => (Kind::Text, usize::from(number(description, 166)?) + 1),
        2 => (Kind::Date, 4),
        4 => (Kind::Boolean, 2),
        5 => (Kind::Short, 2),
        6 => (Kind::Integer, 4),
        other => (Kind::Unknown(other), size),
    };
    (size == expected).then_some(Field {
        name,
        kind,
        counter: kind == Kind::Integer && description.get(165) == Some(&29),
        offset: usize::from(number(description, 172)?),
        size,
    })
}

fn number(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn cell(row: &[u8], field: &Field) -> Cell {
    let damaged = "the value is not stored as expected";
    match row.get(field.offset).ok_or(damaged)? {
        0 => return Ok(None),
        1 => {}
        _ => return Err(damaged),
    }
    let start = field.offset + 1;
    let value = row.get(start..start + field.size).ok_or(damaged)?;
    let text = match field.kind {
        Kind::Text => {
            let end = value.iter().position(|byte| *byte == 0).ok_or(damaged)?;
            windows_1252(value.get(..end).unwrap_or_default())?
        }
        Kind::Boolean => (number(value, 0).ok_or(damaged)? != 0).to_string(),
        Kind::Short => number(value, 0).ok_or(damaged)?.cast_signed().to_string(),
        Kind::Integer => long(value, 0).ok_or(damaged)?.cast_signed().to_string(),
        Kind::Date => {
            let days = i64::from(long(value, 0).ok_or(damaged)?.cast_signed());
            let start = Date::new(1, 1, 1).map_err(|_| damaged)?;
            days.checked_sub(1)
                .and_then(|days| Span::new().try_days(days).ok())
                .and_then(|days| start.checked_add(days).ok())
                .ok_or("the date is outside the calendar")?
                .to_string()
        }
        Kind::Unknown(_) => return Err("the value is of a type no known backup has"),
    };
    Ok(Some(text.into_bytes()))
}

/// Windows-1252, whose 32 codes from 0x80 are its own and the rest Latin-1.
pub(crate) fn windows_1252(bytes: &[u8]) -> Result<String, &'static str> {
    const OWN: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0',
        '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&byte| match byte {
            0x80..=0x9f => OWN
                .get(usize::from(byte - 0x80))
                .copied()
                .filter(|&letter| letter != '\0')
                .ok_or("the text has a byte that Windows-1252 leaves empty"),
            _ => Ok(char::from(byte)),
        })
        .collect()
}

/// Adds the references between tables. The database declares none; the system
/// names a reference after the key it holds: `T09_NUMEDITORA` holds the
/// `T06_NUMEDITORA` of a publisher.
fn with_references(tables: BTreeMap<String, (DumpTable, Option<String>)>) -> Vec<DumpTable> {
    let suffix = |column: &str| column.split_once('_').map(|(_, name)| name.to_owned());
    let mut keys: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (name, (_, counter)) in &tables {
        if let Some(counter) = counter
            && let Some(key) = suffix(counter)
        {
            let place = (name.clone(), counter.clone());
            keys.entry(key).or_default().push(place);
        }
    }
    tables
        .into_iter()
        .map(|(name, (mut table, counter))| {
            table.keys.foreign = table
                .columns
                .iter()
                .filter(|column| Some(*column) != counter.as_ref())
                .filter_map(|column| {
                    let [(parent, key)] = keys.get(&suffix(column)?)?.as_slice() else {
                        return None;
                    };
                    (*parent != name).then(|| DeclaredReference {
                        columns: vec![column.clone()],
                        table: parent.clone(),
                        key: vec![key.clone()],
                    })
                })
                .collect();
            table
        })
        .collect()
}

#[cfg(test)]
#[path = "biblioteca_facil_tests.rs"]
mod tests;
