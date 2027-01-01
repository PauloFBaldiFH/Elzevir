// SPDX-License-Identifier: GPL-3.0-or-later
//! The tables of whole dumps against independent readings of the same files
//! (`docs/evidence/import-v4/dump-tables/`; ADR 0047, delivery 6a.1). The
//! dumps are fictional.
#![expect(clippy::unwrap_used, reason = "fixtures and readings must be there")]

use std::path::Path;

use elzevir_app::import::dump_tables::{DumpReader, DumpTables, TableChoice, extract, list};
use elzevir_app::import::isis::IsisFiles;
use elzevir_app::import::isis_text::TextCode;
use elzevir_app::import::table::{Delimiter, Encoding, TableReader};
use sha2::{Digest, Sha256};

/// Extracts every table and describes it as `oracle.py` does.
fn extracted(dump: &[u8]) -> String {
    let listed = list(dump, DumpReader::of(dump), None).unwrap();
    written(dump, &listed, None)
}

fn written(dump: &[u8], listed: &DumpTables, files: Option<&IsisFiles<'_>>) -> String {
    let mut lines: Vec<_> = listed
        .tables
        .chunks(64)
        .flat_map(|tables| {
            let choices: Vec<_> = tables
                .iter()
                .map(|table| TableChoice {
                    table: table.name.clone(),
                    leave_out: Vec::new(),
                })
                .collect();
            let mut outputs = vec![Vec::new(); choices.len()];
            extract(
                dump,
                (listed, files),
                &choices,
                outputs.iter_mut().collect(),
                1 << 29,
            )
            .unwrap();
            std::iter::zip(choices, outputs).collect::<Vec<_>>()
        })
        .map(|(choice, csv)| {
            let mut digest = Sha256::new();
            let (mut rows, mut columns) = (0, 0);
            for row in TableReader::new(csv.as_slice(), Delimiter::Comma, Encoding::Utf8).unwrap() {
                let cells = row.unwrap().cells;
                columns = cells.len();
                for cell in cells {
                    digest.update(cell.as_bytes());
                    digest.update([0x1F]);
                }
                digest.update([0x1E]);
                rows += 1;
            }
            let digest = digest.finalize();
            format!("{}\t{columns}\t{}\t{digest:x}\n", choice.table, rows - 1)
        })
        .collect();
    lines.sort_unstable();
    lines.concat()
}

fn agrees(dump: &str, reading: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dump = std::fs::read(root.join(dump)).unwrap();
    let evidence = root.join("docs/evidence/import-v4/dump-tables");
    let mut lines: Vec<_> = std::fs::read_to_string(evidence.join(reading))
        .unwrap()
        .lines()
        .map(|line| format!("{line}\n"))
        .collect();
    lines.sort_unstable();
    assert_eq!(extracted(&dump), lines.concat());
}

#[test]
fn a_mysqldump_gives_the_tables_the_conversion_script_gave() {
    agrees(
        "tools/schema-discovery/tramavelho-q7/input/dump.sql",
        "tramavelho-q7.tsv",
    );
}

#[test]
fn an_archive_gives_the_tables_its_text_has() {
    for archive in ["stored.dump", "zlib.dump", "piped.dump", "restored.sql"] {
        let archive = format!("crates/elzevir-app/tests/data/pgdmp/{archive}");
        agrees(&archive, "synthetic.tsv");
    }
}

#[test]
fn the_biblivre_archive_gives_all_its_tables() {
    agrees(
        "samples-import-tool/biblivre-lab/biblivre_teste.dump",
        "biblivre_teste.tsv",
    );
}

#[test]
fn the_biblioteca_facil_backup_gives_the_rows_an_independent_reading_gives() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let reading = root.join("docs/evidence/import-v4/biblioteca-facil/sample.tsv");
    let reading = std::fs::read_to_string(reading).unwrap();
    let dump = std::fs::read(root.join("samples-import-tool/biblioteca fácil backup.bkp")).unwrap();
    let listed = list(dump.as_slice(), DumpReader::of(&dump), None).unwrap();
    assert_eq!(listed.reader, DumpReader::BibliotecaFacil);
    let extracted = extracted(&dump);
    assert_eq!(listed.tables.len(), reading.lines().count());
    for ((line, table), written) in reading.lines().zip(&listed.tables).zip(extracted.lines()) {
        // The last two columns: what the table states, and its deleted rows.
        let counts = format!("\t{}\t{}", table.rows, table.deleted);
        assert_eq!(line, format!("{written}{counts}"));
    }
}

/// The bases are of a library in Croatia, which wrote with code page 852.
#[test]
fn the_bases_of_isis_give_the_rows_an_independent_reading_gives() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: String| std::fs::read(root.join(path)).unwrap();
    for (base, fdt) in [("winisis", true), ("isismarc", false)] {
        let file = |kind: &str| read(format!("tests/data/isis/{base}/BIBL.{kind}"));
        let (mst, xrf, fdt) = (file("mst"), file("XRF"), fdt.then(|| file("FDT")));
        let files = IsisFiles {
            name: "BIBL",
            xrf: &xrf,
            fdt: fdt.as_deref(),
        };
        let mut listed = list(mst.as_slice(), DumpReader::of(&mst), Some(&files)).unwrap();
        listed.text.as_mut().unwrap().code = TextCode::Cp852;
        let ours = written(&mst, &listed, Some(&files));
        let ours: Vec<_> = std::iter::zip(ours.lines(), &listed.tables)
            .map(|(line, table)| format!("{line}\t{}", table.deleted))
            .collect();
        let reading = read(format!("../../docs/evidence/import-v4/isis/{base}.tsv"));
        let reading = String::from_utf8(reading).unwrap();
        assert_eq!(ours, reading.lines().collect::<Vec<_>>(), "{base}");
    }
}

#[test]
fn declared_keys_are_the_ones_pg_restore_writes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence = "docs/evidence/import-v4/dump-tables/biblivre-keys.tsv";
    let evidence = std::fs::read_to_string(root.join(evidence)).unwrap();
    for dump in [
        "samples-import-tool/biblivre-lab/biblivre_teste.dump",
        "crates/elzevir-app/tests/data/pgdmp/biblivre-statements.sql",
    ] {
        let dump = std::fs::read(root.join(dump)).unwrap();
        let listed = list(dump.as_slice(), DumpReader::of(&dump), None).unwrap();
        let mut lines = Vec::new();
        for table in &listed.tables {
            if let Some(key) = &table.keys.primary {
                lines.push(format!("{}\tprimary\t{}\n", table.name, key.join("+")));
            }
            for reference in &table.keys.foreign {
                lines.push(format!(
                    "{}\tforeign\t{}\t{}\t{}\n",
                    table.name,
                    reference.columns.join("+"),
                    reference.table,
                    reference.key.join("+")
                ));
            }
        }
        lines.sort_unstable();
        assert_eq!(lines.concat(), evidence);
    }
}
