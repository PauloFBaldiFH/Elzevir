// SPDX-License-Identifier: GPL-3.0-or-later
//! Custom archives against `pg_restore`'s own reading (`docs/evidence/`
//! `import-v4/pgdmp/`), and what is refused by name. The synthetic archives
//! hold fictional rows only.
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::super::{Inventory, InventoryError, MAX_IMPORT_FILE_BYTES, scan};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> Vec<u8> {
    let path = root().join("crates/elzevir-app/tests/data/pgdmp");
    std::fs::read(path.join(name)).unwrap()
}

fn read(bytes: &[u8]) -> Result<Inventory, InventoryError> {
    scan(bytes, MAX_IMPORT_FILE_BYTES, |_, _, _| Ok(()))
}

/// Rows and digest of every table, as `oracle.py` writes them.
fn reading(bytes: &[u8]) -> String {
    let mut digests: BTreeMap<String, Sha256> = BTreeMap::new();
    let report = scan(bytes, MAX_IMPORT_FILE_BYTES, |table, _, line| {
        let digest = digests.entry(table.to_owned()).or_default();
        digest.update(line);
        digest.update(b"\n");
        Ok(())
    })
    .unwrap();
    let mut reading = String::new();
    for (name, table) in &report.tables {
        let digest = digests.remove(name).unwrap_or_default().finalize();
        writeln!(reading, "{name}\t{}\t{digest:x}", table.rows).unwrap();
    }
    reading
}

fn oracle(name: &str) -> String {
    let path = root().join("docs/evidence/import-v4/pgdmp");
    std::fs::read_to_string(path.join(name)).unwrap()
}

#[test]
fn every_table_of_the_biblivre_archive_is_read_as_pg_restore_reads_it() {
    let path = root().join("samples-import-tool/biblivre-lab/biblivre_teste.dump");
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(reading(&bytes), oracle("biblivre_teste.tsv"));
    let report = read(&bytes).unwrap();
    assert_eq!(report.tables.len(), 61);
    assert_eq!(report.tables["single.biblio_records"].rows, 10);
    assert_eq!(report.large_objects, 0);
}

#[test]
fn stored_compressed_and_piped_archives_read_the_same() {
    // A piped archive does not say where its blocks start.
    for name in ["stored.dump", "zlib.dump", "piped.dump"] {
        let bytes = fixture(name);
        assert_eq!(reading(&bytes), oracle("synthetic.tsv"), "{name}");
        let report = read(&bytes).unwrap();
        assert_eq!(report.large_objects, 3, "{name}");
        let titles = &report.tables["lab.titles"];
        assert_eq!(titles.columns, ["id", "title", "note"]);
        assert_eq!((titles.nulls, titles.empty), (1, 58), "{name}");
        assert_eq!(
            report.tables["lab.Copies"].columns,
            ["id", "title_id", "Barcode"]
        );
    }
}

#[test]
fn a_table_dumped_without_its_data_has_no_rows() {
    let report = read(&fixture("excluded.dump")).unwrap();
    assert_eq!(report.tables["lab.titles"].rows, 0);
    assert!(report.tables["lab.titles"].columns.is_empty());
    assert_eq!(report.tables["lab.Copies"].rows, 5);
}

#[test]
fn what_is_not_supported_is_refused_by_name() {
    for (name, reason) in [
        ("version-1.15.dump", "archive version 1.15.0"),
        ("lz4.dump", "lz4 compression"),
        ("zstd.dump", "zstd compression"),
        ("inserts.dump", "--inserts"),
        ("latin1.dump", "UTF-8"),
        ("tar-head.dump", "tar format"),
        ("directory-toc.dat", "directory format"),
    ] {
        let error = read(&fixture(name)).unwrap_err().to_string();
        assert!(error.contains(reason), "{name}: {error}");
        assert!(!error.contains("Casmurro"), "{name}: {error}");
    }
}

#[test]
fn an_archive_cut_anywhere_is_refused() {
    for name in ["stored.dump", "zlib.dump"] {
        let bytes = fixture(name);
        for end in (0..bytes.len()).rev().step_by(61).skip(1) {
            assert!(read(&bytes[..end]).is_err(), "{name} cut at {end}");
        }
    }
}

#[test]
fn a_damaged_archive_never_stops_the_reader_and_a_longer_one_is_refused() {
    let bytes = fixture("excluded.dump");
    for at in (0..bytes.len()).step_by(7) {
        let mut damaged = bytes.clone();
        damaged[at] ^= 0x41;
        // Any answer will do but a panic or a run without end.
        let _outcome = read(&damaged);
    }
    let mut longer = bytes;
    longer.push(1);
    assert!(read(&longer).is_err());
}

#[test]
fn both_the_archive_and_its_rows_are_limited() {
    let bytes = fixture("zlib.dump");
    let expanded = fixture("stored.dump").len();
    assert!(bytes.len() < expanded / 3);
    let limited = |limit| scan(&bytes[..], limit, |_, _, _| Ok(()));
    assert!(limited(expanded).is_ok());
    let error = limited(bytes.len() + 100).unwrap_err().to_string();
    assert!(error.contains("expanded data"), "{error}");
    // Stored without compression, the archive is larger than its rows.
    let stored = fixture("stored.dump");
    let error = scan(&stored[..], stored.len() - 100, |_, _, _| Ok(()))
        .unwrap_err()
        .to_string();
    assert!(error.contains("archive size limit"), "{error}");
}

#[test]
fn a_refused_row_stops_the_reading_with_its_reason() {
    let error = scan(
        &fixture("zlib.dump")[..],
        MAX_IMPORT_FILE_BYTES,
        |table, _, _| {
            if table == "lab.titles" {
                Err("refused here")
            } else {
                Ok(())
            }
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("refused here"), "{error}");
}

/// The text that `pg_restore` writes from an archive: its `statements`, with
/// the rows of `archive` back in their empty COPY blocks.
fn restored(statements: &str, archive: &[u8]) -> Vec<u8> {
    let mut blocks: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    scan(archive, MAX_IMPORT_FILE_BYTES, |table, _, line| {
        let block = blocks.entry(table.to_owned()).or_default();
        block.extend_from_slice(line);
        block.push(b'\n');
        Ok(())
    })
    .unwrap();
    let mut text = Vec::new();
    for line in statements.split_inclusive('\n') {
        text.extend_from_slice(line.as_bytes());
        if let Some(header) = line.strip_prefix("COPY ") {
            let table = header.split(" (").next().unwrap().replace('"', "");
            text.extend(blocks.remove(&table).unwrap_or_default());
        }
    }
    assert!(blocks.is_empty());
    text
}

#[test]
fn the_text_of_an_archive_reads_as_the_archive() {
    let text = fixture("restored.sql");
    assert_eq!(reading(&text), oracle("synthetic.tsv"));
    assert_eq!(read(&text).unwrap().large_objects, 3);

    let archive = root().join("samples-import-tool/biblivre-lab/biblivre_teste.dump");
    let statements = String::from_utf8(fixture("biblivre-statements.sql")).unwrap();
    let text = restored(&statements, &std::fs::read(archive).unwrap());
    assert_eq!(reading(&text), oracle("biblivre_teste.tsv"));
    assert_eq!(read(&text).unwrap().tables.len(), 61);
}
