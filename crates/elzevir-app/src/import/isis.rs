// SPDX-License-Identifier: GPL-3.0-or-later
//! A base of ISIS, the `.mst` and `.xrf` files (ADR 0036, step 5e; spec
//! `universal-import-v4.md`, "ISIS databases").
//!
//! The `.xrf` says where the current version of each record starts. The
//! records are then read once, front to back, whatever their numbers. Nothing
//! in the files is trusted: every record has to be the one the `.xrf` names
//! and its sizes have to add up.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind, Read};

use super::biblioteca_facil::Cell;
use super::declared_keys::{DeclaredKeys, DeclaredReference};
use super::dump_tables::DumpTable;
use super::isis_text::{Evidence, IsisText};

/// Most bytes of a `.xrf`, whose format ends at 500 MB of records.
pub const MAX_XRF_BYTES: usize = 64 * 1024 * 1024;
/// Most bytes of a `.fdt`.
pub const MAX_FDT_BYTES: usize = 1024 * 1024;
/// Most columns of a table, with the number of the record.
const MAX_COLUMNS: usize = 1024;
/// Longest name of a field that a column shows.
const MAX_LABEL: usize = 60;
/// Bytes of a block, in both files.
const BLOCK: usize = 512;
/// Bytes of the control record, where the first record starts.
const CONTROL: usize = 64;
/// Bytes of a record before its directory.
const LEADER: usize = 18;
/// Bytes of a record's directory for each field.
const ENTRY: usize = 6;
/// The other files of a base: what is read with it, its search index and its forms.
const COMPANIONS: [&str; 11] = [
    "xrf", "fdt", "cnt", "ifp", "n01", "n02", "l01", "l02", "fst", "fmt", "pft",
];
/// The column with the number of the record.
const MFN: &str = "mfn";
/// The column that counts the times a field comes in its record.
const OCCURRENCE: &str = "occurrence";
/// What can stand between the values of one cell, best first.
const SEPARATORS: [char; 4] = ['|', '~', '\\', '`'];

/// The files of a base besides its `.mst`.
#[derive(Debug, Clone, Copy)]
pub struct IsisFiles<'f> {
    /// The name of the base, which names its tables.
    pub name: &'f str,
    /// The `.xrf`, whole.
    pub xrf: &'f [u8],
    /// The `.fdt`, when the set has it.
    pub fdt: Option<&'f [u8]>,
}

/// The name of the base whose records are in the file `name`, a `.mst`.
#[must_use]
pub fn base_name(name: &str) -> Option<&str> {
    let (base, kind) = name.rsplit_once('.')?;
    kind.eq_ignore_ascii_case("mst").then_some(base)
}

/// Whether `name` is another file of a base that `names` has the `.mst` of.
#[must_use]
pub fn is_companion<'n>(name: &str, mut names: impl Iterator<Item = &'n str>) -> bool {
    let Some((own, kind)) = name.rsplit_once('.') else {
        return false;
    };
    COMPANIONS.iter().any(|of| kind.eq_ignore_ascii_case(of))
        && names.any(|other| base_name(other).is_some_and(|base| base.eq_ignore_ascii_case(own)))
}

/// Whether a file that starts with `prefix` is the `.mst` of a base.
pub(crate) fn is_base(prefix: &[u8]) -> bool {
    let Ok(control) = Control::read(prefix) else {
        return false;
    };
    // Without a record there is only the place of the first one to go by.
    if control.next == 1 {
        return long(prefix, 8) == Some(1) && short(prefix, 12) == Some(65);
    }
    let first = prefix.get(CONTROL..).unwrap_or_default();
    long(first, 0).is_some_and(|mfn| mfn > 0 && mfn < control.next) && Leader::read(first).is_some()
}

/// What the control record says.
struct Control {
    /// The number the next record would take.
    next: i32,
}

impl Control {
    fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        let unknown = "the file is not a base of ISIS in a layout Elzevir knows";
        let (Some(0), Some(next), Some(0)) = (long(bytes, 0), long(bytes, 4), short(bytes, 14))
        else {
            return Err(unknown);
        };
        if next < 1 {
            return Err(unknown);
        }
        Ok(Self { next })
    }
}

/// The sizes at the start of a record.
struct Leader {
    mfn: i32,
    /// Bytes of the whole record. ISIS writes some lengths negative.
    length: usize,
    base: usize,
    fields: usize,
    deleted: bool,
}

impl Leader {
    /// The leader, when its sizes agree with each other.
    fn read(bytes: &[u8]) -> Option<Self> {
        let leader = Self {
            mfn: long(bytes, 0)?,
            length: usize::from(short(bytes, 4)?.unsigned_abs()),
            base: usize::try_from(short(bytes, 12)?).ok()?,
            fields: usize::try_from(short(bytes, 14)?).ok()?,
            deleted: short(bytes, 16)? != 0,
        };
        (leader.base == LEADER + ENTRY * leader.fields && leader.length >= leader.base)
            .then_some(leader)
    }
}

fn short(bytes: &[u8], at: usize) -> Option<i16> {
    let bytes = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(i16::from_le_bytes(bytes))
}

fn long(bytes: &[u8], at: usize) -> Option<i32> {
    let bytes = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(i32::from_le_bytes(bytes))
}

/// One time a field comes in a record.
struct Occurrence<'r> {
    tag: u16,
    /// Its subfields, the text before the first one without a letter.
    values: Vec<(Option<u8>, &'r [u8])>,
}

impl<'r> Occurrence<'r> {
    fn read(tag: u16, field: &'r [u8]) -> Self {
        let mut values = Vec::new();
        let (mut code, mut start, mut at) = (None, 0, 0);
        while let Some(&byte) = field.get(at) {
            let next = field
                .get(at + 1)
                .filter(|next| next.is_ascii_alphanumeric());
            if let (b'^', Some(next)) = (byte, next) {
                values.push((code, field.get(start..at).unwrap_or_default()));
                code = Some(next.to_ascii_lowercase());
                start = at + 2;
                at = start;
            } else {
                at += 1;
            }
        }
        values.push((code, field.get(start..).unwrap_or_default()));
        values.retain(|(_, value)| !value.is_empty());
        Self { tag, values }
    }
}

/// Reads the records that are not deleted, each once, and gives the number of
/// the others.
fn records(
    mut input: impl Read,
    files: &IsisFiles<'_>,
    mut each: impl FnMut(i32, &[Occurrence<'_>]) -> Result<(), String>,
) -> Result<u64, String> {
    let refused = |reason: &str| format!("ISIS base {}: {reason}", files.name);
    let cut = |error: io::Error| match error.kind() {
        ErrorKind::UnexpectedEof => refused("the .mst file ends before its last record"),
        _ => refused("the .mst file cannot be read"),
    };
    let mut control = [0; CONTROL];
    input.read_exact(&mut control).map_err(cut)?;
    let next = Control::read(&control).map_err(refused)?.next;
    let (places, mut deleted) = places(next, files.xrf).map_err(|reason| refused(&reason))?;
    let mut at = CONTROL as u64;
    let mut body = Vec::new();
    for (place, mfn) in places {
        let damaged = |reason: &str| refused(&format!("record {mfn}: {reason}"));
        let gap = place
            .checked_sub(at)
            .ok_or_else(|| damaged("the .xrf file points into another record"))?;
        let skipped = io::copy(&mut input.by_ref().take(gap), &mut io::sink()).map_err(cut)?;
        let mut leader = [0; LEADER];
        if skipped < gap || input.read_exact(&mut leader).is_err() {
            return Err(damaged(
                "the .xrf file points past the end of the .mst file",
            ));
        }
        let leader = Leader::read(&leader).ok_or_else(|| damaged("its sizes do not add up"))?;
        if leader.mfn != mfn {
            return Err(damaged(
                "another record is where the .xrf file points; the two files are not of the \
                 same moment",
            ));
        }
        body.resize(leader.length - LEADER, 0);
        input.read_exact(&mut body).map_err(cut)?;
        at = place + leader.length as u64;
        if leader.deleted {
            deleted += 1;
            continue;
        }
        let fields =
            fields(&leader, &body).ok_or_else(|| damaged("a field is outside the record"))?;
        each(mfn, &fields)?;
    }
    // The end of the file is part of the copy that was asked for.
    io::copy(&mut input, &mut io::sink()).map_err(cut)?;
    Ok(deleted)
}

/// Where each record that is not deleted starts, in the order of the file,
/// and how many were deleted.
fn places(next: i32, xrf: &[u8]) -> Result<(Vec<(u64, i32)>, u64), String> {
    let mut pointers = xrf
        .chunks(BLOCK)
        .flat_map(|block| block.get(4..).unwrap_or_default().chunks_exact(4))
        .filter_map(|pointer| long(pointer, 0));
    let mut places = Vec::new();
    let mut deleted = 0;
    for mfn in 1..next {
        let pointer = pointers.next().ok_or_else(|| {
            format!("the .xrf file ends before record {mfn}, and the .mst file has more")
        })?;
        // A negative block is a deleted record, and zero one that is gone.
        let Some(pointer) = u32::try_from(pointer).ok().filter(|pointer| *pointer > 0) else {
            deleted += 1;
            continue;
        };
        // Above the offset, two bits say what the search index still lacks.
        let (block, offset) = (u64::from(pointer / 2048), u64::from(pointer % 512));
        let start = block
            .checked_sub(1)
            .map(|before| before * BLOCK as u64 + offset)
            .ok_or_else(|| format!("record {mfn}: the .xrf file gives it no place"))?;
        places.push((start, mfn));
    }
    if pointers.any(|pointer| pointer != 0) {
        return Err("the .xrf file has more records than the .mst file".into());
    }
    places.sort_unstable();
    Ok((places, deleted))
}

fn fields<'r>(leader: &Leader, body: &'r [u8]) -> Option<Vec<Occurrence<'r>>> {
    let (directory, data) = body.split_at_checked(ENTRY * leader.fields)?;
    directory
        .chunks_exact(ENTRY)
        .map(|entry| {
            let tag = u16::try_from(short(entry, 0)?)
                .ok()
                .filter(|tag| *tag > 0)?;
            let start = usize::try_from(short(entry, 2)?).ok()?;
            let length = usize::try_from(short(entry, 4)?).ok()?;
            Some(Occurrence::read(tag, data.get(start..start + length)?))
        })
        .collect()
}

/// A column: a tag and, for a subfield, its letter.
type Key = (u16, Option<u8>);

/// What the records of a base have.
#[derive(Default)]
struct Shape {
    /// Every column, and whether a cell of the main table has a separator.
    columns: BTreeMap<Key, bool>,
    /// The same inside one occurrence.
    inner: BTreeSet<Key>,
    /// Occurrences of every tag, and whether a record has it more than once.
    tags: BTreeMap<u16, (u64, bool)>,
    rows: u64,
    text: Evidence,
}

impl Shape {
    fn add(&mut self, fields: &[Occurrence<'_>]) {
        self.rows += 1;
        for (tag, occurrences) in by_tag(fields) {
            let entry = self.tags.entry(tag).or_default();
            entry.0 += occurrences.len() as u64;
            entry.1 |= occurrences.len() > 1;
            for occurrence in &occurrences {
                let mut seen = BTreeSet::new();
                for (code, value) in &occurrence.values {
                    let key = (tag, *code);
                    let list = self.columns.entry(key).or_default();
                    *list |= occurrences.len() > 1;
                    if !seen.insert(*code) {
                        *list = true;
                        self.inner.insert(key);
                    }
                    self.text.add(value);
                }
            }
        }
    }
}

fn by_tag<'f, 'r>(fields: &'f [Occurrence<'r>]) -> BTreeMap<u16, Vec<&'f Occurrence<'r>>> {
    let mut tags: BTreeMap<u16, Vec<_>> = BTreeMap::new();
    for field in fields {
        tags.entry(field.tag).or_default().push(field);
    }
    tags
}

/// Lists the tables of a base, with how its text is taken to be written.
///
/// # Errors
/// Says which record stopped the reading and why, without any value.
pub(super) fn list(
    input: impl Read,
    files: &IsisFiles<'_>,
) -> Result<(Vec<DumpTable>, IsisText), String> {
    let mut shape = Shape::default();
    let deleted = records(input, files, |_, fields| {
        shape.add(fields);
        if shape.columns.len() < MAX_COLUMNS {
            return Ok(());
        }
        Err(format!(
            "ISIS base {}: it has more than {} different fields and subfields",
            files.name,
            MAX_COLUMNS - 1
        ))
    })?;
    let separator = SEPARATORS
        .into_iter()
        .find(|separator| !shape.text.has(*separator))
        .ok_or_else(|| {
            format!(
                "ISIS base {}: its values use every character that could stand between them",
                files.name
            )
        })?;
    let text = IsisText {
        code: shape.text.code(),
        separator,
    };
    Ok((tables(&shape, files, deleted), text))
}

fn tables(shape: &Shape, files: &IsisFiles<'_>, deleted: u64) -> Vec<DumpTable> {
    let labels = files.fdt.map(labels).unwrap_or_default();
    let header = |&(tag, code): &Key| {
        let code = code.map(|code| format!("^{}", char::from(code)));
        let label = labels.get(&tag).map(|label| format!(" {label}"));
        format!(
            "{tag}{}{}",
            code.unwrap_or_default(),
            label.unwrap_or_default()
        )
    };
    let table = |name: String, first: &[&str], keys: Vec<&Key>, lists: BTreeSet<String>| {
        let columns = first.iter().map(|name| (*name).to_owned());
        DumpTable {
            name,
            columns: columns.chain(keys.into_iter().map(header)).collect(),
            rows: shape.rows,
            deleted,
            partial: BTreeSet::new(),
            unnamed: false,
            lists,
            keys: DeclaredKeys {
                primary: Some(first.iter().map(|name| (*name).to_owned()).collect()),
                foreign: Vec::new(),
            },
        }
    };
    let lists = shape.columns.iter().filter(|(_, list)| **list);
    let mut tables = vec![table(
        files.name.to_owned(),
        &[MFN],
        shape.columns.keys().collect(),
        lists.map(|(key, _)| header(key)).collect(),
    )];
    let repeated = shape.tags.iter().filter(|(_, (_, repeated))| *repeated);
    tables.extend(repeated.map(|(tag, (rows, _))| {
        let of = |key: &&Key| key.0 == *tag;
        let mut table = table(
            format!("{}.{tag}", files.name),
            &[MFN, OCCURRENCE],
            shape.columns.keys().filter(of).collect(),
            shape.inner.iter().filter(of).map(header).collect(),
        );
        table.rows = *rows;
        table.deleted = 0;
        table.keys.foreign = vec![DeclaredReference {
            columns: vec![MFN.to_owned()],
            table: files.name.to_owned(),
            key: vec![MFN.to_owned()],
        }];
        table
    }));
    tables
}

/// The names the `.fdt` gives to fields. They only label columns, so a line
/// that says nothing is passed over.
fn labels(fdt: &[u8]) -> BTreeMap<u16, String> {
    let mut evidence = Evidence::default();
    evidence.add(fdt);
    let code = evidence.code();
    fdt.split(|byte| *byte == b'\n')
        .skip_while(|line| !line.starts_with(b"***"))
        .skip(1)
        .filter_map(|line| {
            let (name, rest) = line.split_at_checked(30)?;
            let numbers = std::str::from_utf8(rest.get(20..)?).ok()?;
            let tag = numbers.split_ascii_whitespace().next()?.parse().ok()?;
            let name = code.decode(name).ok()?;
            let words = name.split(|c: char| c.is_whitespace() || c.is_control());
            let name: Vec<_> = words.filter(|word| !word.is_empty()).collect();
            let name = name.join(" ").chars().take(MAX_LABEL).collect::<String>();
            (!name.is_empty()).then_some((tag, name))
        })
        .collect()
}

/// Reads a base and gives each row of its tables to `row`, with the name of
/// the table and its cells in the order of `listed`, the listing of the same
/// base.
///
/// # Errors
/// As [`list`], and what `row` refuses.
pub(super) fn rows(
    input: impl Read,
    files: &IsisFiles<'_>,
    listed: &[DumpTable],
    text: IsisText,
    mut row: impl FnMut(&str, Vec<Cell>) -> Result<(), String>,
) -> Result<(), String> {
    let mut shape: Vec<(&str, Option<u16>, Vec<Key>)> = Vec::with_capacity(listed.len());
    for table in listed {
        let suffix = table.name.strip_prefix(files.name);
        let tag = suffix.and_then(|suffix| suffix.strip_prefix('.')?.parse().ok());
        let keys = table.columns.iter().filter_map(|column| key(column));
        shape.push((&table.name, tag, keys.collect()));
    }
    records(input, files, |mfn, fields| {
        let tags = by_tag(fields);
        for (name, tag, keys) in &shape {
            let number = |number: String| Ok(Some(number.into_bytes()));
            let Some(tag) = tag else {
                let cells = keys.iter().map(|&(tag, code)| {
                    cell(
                        tags.get(&tag).map(Vec::as_slice).unwrap_or_default(),
                        code,
                        text,
                    )
                });
                let first = std::iter::once(number(mfn.to_string()));
                row(name, first.chain(cells).collect())?;
                continue;
            };
            for (place, occurrence) in tags.get(tag).into_iter().flatten().enumerate() {
                let first = [number(mfn.to_string()), number((place + 1).to_string())];
                let cells = keys
                    .iter()
                    .map(|&(_, code)| cell(&[*occurrence], code, text));
                row(name, first.into_iter().chain(cells).collect())?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// The tag and subfield a column of [`list`] is for.
fn key(column: &str) -> Option<Key> {
    let field = column.split(' ').next()?;
    let (tag, code) = field
        .split_once('^')
        .map_or((field, None), |(tag, code)| (tag, code.bytes().next()));
    Some((tag.parse().ok()?, code))
}

/// The values of one subfield, one part for each occurrence.
fn cell(occurrences: &[&Occurrence<'_>], code: Option<u8>, text: IsisText) -> Cell {
    let mut joined = Vec::new();
    let mut found = false;
    for (place, occurrence) in occurrences.iter().enumerate() {
        if place > 0 {
            joined.push(text.separator);
        }
        let values = occurrence.values.iter().filter(|(of, _)| *of == code);
        for (place, (_, value)) in values.enumerate() {
            found = true;
            if place > 0 {
                joined.push(text.separator);
            }
            joined.extend(text.code.decode(value)?.chars());
        }
    }
    Ok(found.then(|| joined.into_iter().collect::<String>().into_bytes()))
}

#[cfg(test)]
#[path = "isis_tests.rs"]
mod tests;
