// SPDX-License-Identifier: GPL-3.0-or-later
//! Time and memory of key, composite and role inference on synthetic table
//! sets (roadmap step 4j). The tables are generated row by row while the
//! inspector reads them, so the peak memory is the inspector's own. Results
//! go in `docs/evidence/import-v4/key-scale.md`.
//!
//! ```sh
//! cargo run --release -p elzevir-app --example key_scale -- keys 100000 5 2
//! ```
//!
//! Arguments: reader (`keys`, `composite` or `roles`), rows per table,
//! columns per table (3 or more) and tables (2 or more). Peak memory is read
//! from `/proc/self/status`, so it is reported on Linux only. The `keys`
//! reader spills its buckets to files in a temporary directory, with the
//! binary's 1 GiB spill budget, and reports the most bytes they held.
#![expect(clippy::print_stdout, reason = "example binary: prints its table row")]

use elzevir_app::import::inspection::{self, Reader, Spill};
use elzevir_app::import::scratch::Scratch;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::Instant;

/// The spill budget of one analysis in the binary (ADR 0014).
const SPILL_BYTES: u64 = 1024 * 1024 * 1024;

/// Bucket files in a private temporary directory, removed when dropped, that
/// remember the most bytes they held at once.
struct DiskScratch {
    directory: PathBuf,
    held: u64,
    peak: u64,
}

impl DiskScratch {
    fn create() -> io::Result<Self> {
        let directory = std::env::temp_dir().join(format!("key-scale-{}", std::process::id()));
        fs::create_dir(&directory)?;
        Ok(Self {
            directory,
            held: 0,
            peak: 0,
        })
    }

    fn path(&self, bucket: usize) -> PathBuf {
        self.directory.join(format!("bucket-{bucket:03}"))
    }

    fn size(&self, bucket: usize) -> io::Result<u64> {
        match fs::metadata(self.path(bucket)) {
            Ok(meta) => Ok(meta.len()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
            Err(error) => Err(error),
        }
    }

    fn open(&self, bucket: usize) -> io::Result<Option<File>> {
        match File::open(self.path(bucket)) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl Scratch for DiskScratch {
    fn append(&mut self, bucket: usize, bytes: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.path(bucket))?;
        file.write_all(bytes)?;
        self.held += u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        self.peak = self.peak.max(self.held);
        Ok(())
    }

    fn take(&mut self, bucket: usize) -> io::Result<Vec<u8>> {
        let Some(mut file) = self.open(bucket)? else {
            return Ok(Vec::new());
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        self.remove(bucket)?;
        Ok(bytes)
    }

    fn read(&mut self, bucket: usize, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let Some(mut file) = self.open(bucket)? else {
            return Ok(Vec::new());
        };
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(u64::try_from(length).unwrap_or(u64::MAX))
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn remove(&mut self, bucket: usize) -> io::Result<()> {
        let size = self.size(bucket)?;
        match fs::remove_file(self.path(bucket)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        self.held = self.held.saturating_sub(size);
        Ok(())
    }
}

impl Drop for DiskScratch {
    fn drop(&mut self) {
        // Best effort: the directory is in the system's temporary area.
        fs::remove_dir_all(&self.directory).ok();
    }
}

/// `SplitMix64`: small, deterministic and good enough for test data.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// One generated table. Member 1 is the parent: id, title, a 13-digit code
/// and extra unique text. Every other member is a child: its own id, a
/// reference to a random parent id, a barcode and extra unique text.
struct Table {
    member: usize,
    rows: u64,
    columns: usize,
    parents: u64,
    next: u64,
    rng: Rng,
    line: Vec<u8>,
    offset: usize,
}

impl Table {
    fn new(member: usize, rows: u64, columns: usize, parents: u64) -> Self {
        let header: Vec<String> = (1..=columns).map(|c| format!("c{c}")).collect();
        Self {
            member,
            rows,
            columns,
            parents,
            next: 0,
            rng: Rng(0x4A00 + u64::try_from(member).unwrap_or(0)),
            line: format!("{}\n", header.join(",")).into_bytes(),
            offset: 0,
        }
    }

    fn fill(&mut self) {
        let n = self.next;
        self.next += 1;
        let m = self.member;
        let mut cells = if m == 1 {
            vec![
                n.to_string(),
                format!("Title {n}"),
                format!("{:013}", 9_780_000_000_000 + n),
            ]
        } else {
            vec![
                format!("{m}-{n}"),
                (self.rng.next() % self.parents).to_string(),
                format!("B{m:03}{n:08}"),
            ]
        };
        for extra in cells.len()..self.columns {
            cells.push(format!("x{m}.{extra}.{n}"));
        }
        self.line = format!("{}\n", cells.join(",")).into_bytes();
        self.offset = 0;
    }
}

impl Read for Table {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.offset == self.line.len() {
            if self.next == self.rows {
                return Ok(0);
            }
            self.fill();
        }
        let rest = self.line.get(self.offset..).unwrap_or_default();
        let count = rest.len().min(buf.len());
        buf.get_mut(..count)
            .unwrap_or_default()
            .copy_from_slice(rest.get(..count).unwrap_or_default());
        self.offset += count;
        Ok(count)
    }
}

/// Peak resident memory in KiB since the last reset, on Linux.
fn peak_kib() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn current_kib() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [reader, rows, columns, tables] = args.as_slice() else {
        return Err("usage: key_scale <keys|composite|roles> <rows> <columns> <tables>".into());
    };
    let parse = |s: &String| s.parse::<u64>().map_err(|e| e.to_string());
    let (rows, columns, tables) = (parse(rows)?, parse(columns)?, parse(tables)?);
    let columns = usize::try_from(columns.max(3)).map_err(|e| e.to_string())?;
    let tables = usize::try_from(tables.max(2)).map_err(|e| e.to_string())?;
    let selected = Reader::parse(&format!("{reader}-csv"))?;
    // Reset the peak so it measures the inspection only (Linux 4.0 and
    // later); without it the growth is still an upper bound.
    let reset = fs::write("/proc/self/clear_refs", "5").is_ok();
    let before = current_kib();
    let started = Instant::now();
    let mut scratch = DiskScratch::create().map_err(|e| e.to_string())?;
    let spill = Spill {
        scratch: &mut scratch,
        limit: SPILL_BYTES,
    };
    let report = inspection::read_set_with(2, tables, selected, spill, |member| {
        Ok(BufReader::new(Table::new(member, rows, columns, rows)))
    });
    let elapsed = started.elapsed().as_millis();
    let growth = peak_kib().zip(before).map_or_else(
        || "n/a".to_owned(),
        |(peak, start)| format!("{} MiB", peak.saturating_sub(start) / 1024),
    );
    let outcome = match report {
        Ok(report) => summary(&serde_json::to_value(report).map_err(|e| e.to_string())?),
        Err(error) => format!("refused: {error}"),
    };
    let peak_note = if reset { "" } else { " (peak not reset)" };
    let disk = scratch.peak / (1024 * 1024);
    println!(
        "| {reader} | {tables} | {rows} | {columns} | {elapsed} ms | {growth}{peak_note} | {disk} MiB | {outcome} |"
    );
    Ok(())
}

fn summary(report: &serde_json::Value) -> String {
    let count = |key: &str| {
        report
            .get(key)
            .and_then(|v| v.as_array())
            .map_or(0, Vec::len)
    };
    let mut parts = vec![format!("{} pairs", count("pairs"))];
    if report.get("paths").is_some() {
        parts.push(format!("{} paths", count("paths")));
    }
    if report.get("junctions").is_some() {
        parts.push(format!("{} junctions", count("junctions")));
    }
    // Version 3 flattens its coverage into the report.
    if report.get("complete").is_some() {
        parts.push(coverage_note(report));
    }
    parts.join(", ")
}

/// "complete", or how many members a budget left out and which budgets.
fn coverage_note(coverage: &serde_json::Value) -> String {
    if coverage
        .get("complete")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        return "complete".to_owned();
    }
    let dropped = coverage
        .get("dropped")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut budgets: Vec<&str> = dropped
        .iter()
        .filter_map(|d| d.get("budget").and_then(serde_json::Value::as_str))
        .collect();
    budgets.sort_unstable();
    budgets.dedup();
    format!(
        "incomplete: {} members dropped ({})",
        dropped.len(),
        budgets.join(", ")
    )
}
