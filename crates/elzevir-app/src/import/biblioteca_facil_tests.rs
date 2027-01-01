// SPDX-License-Identifier: GPL-3.0-or-later
//! Backups made here, whole and damaged. Every row is fictional.
use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::*;
use crate::import::dump_tables::{DumpReader, TableChoice, extract, list};

/// Name, type, second type and bytes of a column.
type Column<'c> = (&'c str, u8, u8, u16);

const COUNTER: u8 = 29;

/// Text cells are `Some(bytes)` without the zero; the others are the bytes.
type Row<'r> = (bool, &'r [Option<&'r [u8]>]);

fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}

fn table(columns: &[Column<'_>], rows: &[Row<'_>]) -> Vec<u8> {
    let mut width = ROW_HEADER;
    let mut fields = Vec::new();
    let mut offsets = Vec::new();
    for (place, (name, kind, second, size)) in columns.iter().enumerate() {
        let mut field = vec![0; FIELD];
        put(
            &mut field,
            0,
            &(u16::try_from(place).unwrap() + 1).to_le_bytes(),
        );
        field[2] = u8::try_from(name.len()).unwrap();
        put(&mut field, 3, name.as_bytes());
        field[164] = *kind;
        field[165] = *second;
        let length = if *kind == 1 { size - 1 } else { 0 };
        put(&mut field, 166, &length.to_le_bytes());
        put(&mut field, 169, &size.to_le_bytes());
        put(
            &mut field,
            172,
            &u16::try_from(width).unwrap().to_le_bytes(),
        );
        offsets.push(width);
        width += 1 + usize::from(*size);
        fields.extend(field);
    }
    let mut data = vec![0; HEADER];
    put(&mut data, 9, &MAGIC);
    put(
        &mut data,
        29,
        &(u32::try_from(rows.len()).unwrap() + 1).to_le_bytes(),
    );
    let active = u32::try_from(rows.iter().filter(|(deleted, _)| !deleted).count()).unwrap();
    put(&mut data, 41, &active.to_le_bytes());
    put(&mut data, 45, &u16::try_from(width).unwrap().to_le_bytes());
    put(
        &mut data,
        47,
        &u16::try_from(columns.len()).unwrap().to_le_bytes(),
    );
    put(&mut data, 189, &BRAZIL.to_le_bytes());
    data.extend(fields);
    for (deleted, cells) in rows {
        let mut row = vec![0; width];
        row[0] = u8::from(*deleted);
        for (cell, offset) in cells.iter().zip(&offsets) {
            if let Some(value) = cell {
                row[*offset] = 1;
                put(&mut row, offset + 1, value);
            }
        }
        let digest = Md5::digest(&row[ROW_HEADER..]);
        put(&mut row, 9, &digest);
        data.extend(row);
    }
    data
}

fn member(backup: &mut Vec<u8>, name: &str, data: &[u8]) {
    backup.push(u8::try_from(name.len()).unwrap());
    backup.extend(name.as_bytes());
    if name.strip_suffix(".dat").is_some() {
        backup.extend([0; 4]);
    }
    backup.extend((data.len() as u64).to_le_bytes());
    backup.extend([7; 16]);
    backup.push(6);
    for chunk in data.chunks(usize::try_from(CHUNK).unwrap()) {
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::default());
        packed.write_all(chunk).unwrap();
        let packed = packed.finish().unwrap();
        backup.extend(u32::try_from(packed.len()).unwrap().to_le_bytes());
        backup.extend(packed);
    }
}

fn backup(listed: &[&str], files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend([9; 16]);
    bytes.push(6);
    bytes.extend(b"Backup");
    bytes.extend(u32::try_from(listed.len()).unwrap().to_le_bytes());
    for name in listed {
        bytes.push(u8::try_from(name.len()).unwrap());
        bytes.extend(name.as_bytes());
    }
    for (name, data) in files {
        member(&mut bytes, name, data);
    }
    bytes
}

const PUBLISHERS: &[Column<'_>] = &[
    ("T06_NUMEDITORA", 6, COUNTER, 4),
    ("T06_EDITORA", 1, 0, 11),
    ("T06_EXCLUSAO", 2, 0, 4),
];

fn publishers() -> Vec<u8> {
    let day = 740_253_i32.to_le_bytes();
    table(
        PUBLISHERS,
        &[
            (
                false,
                &[Some(&[1, 0, 0, 0]), Some(b"Fict\xedcia\x92s"), None],
            ),
            (true, &[Some(&[2, 0, 0, 0]), Some(b"Apagada"), None]),
            (false, &[Some(&[3, 0, 0, 0]), Some(b""), Some(&day)]),
        ],
    )
}

/// Without text, so it may state no language, as the junction of a real one.
fn works() -> Vec<u8> {
    let mut works = table(
        &[
            ("T09_NUMACERVO", 6, COUNTER, 4),
            ("T09_NUMEDITORA", 6, 0, 4),
            ("T09_NAOEMPRESTAR", 4, 0, 2),
            ("T09_DIAS", 5, 0, 2),
            ("T09_NOTA", 3, 0, 8),
        ],
        &[
            (
                false,
                &[
                    Some(&[1, 0, 0, 0]),
                    Some(&[3, 0, 0, 0]),
                    Some(&[1, 0]),
                    Some(&[0xff, 0xff]),
                    None,
                ],
            ),
            (
                false,
                &[
                    Some(&[2, 0, 0, 0]),
                    None,
                    Some(&[0, 0]),
                    Some(&[7, 0]),
                    Some(&[1; 8]),
                ],
            ),
        ],
    );
    put(&mut works, 189, &[0, 0]);
    works
}

fn whole() -> Vec<u8> {
    backup(
        &["T06_EDIT", "T09_ACER"],
        &[
            ("T06_EDIT.dat", &publishers()),
            ("T06_EDIT.idx", &vec![5; 70_000]),
            ("T09_ACER.dat", &works()),
        ],
    )
}

fn refusal(dump: &[u8]) -> String {
    scan(dump, 1 << 20, |_, _| Ok(())).unwrap_err()
}

fn written(dump: &[u8], table: &str, leave_out: &[&str]) -> Result<String, String> {
    let listed = list(dump, DumpReader::of(dump), None)?;
    let choices = [TableChoice {
        table: table.into(),
        leave_out: leave_out.iter().map(ToString::to_string).collect(),
    }];
    let mut output = Vec::new();
    extract(dump, (&listed, None), &choices, vec![&mut output], 1 << 20)?;
    Ok(String::from_utf8(output).unwrap())
}

#[test]
fn the_listing_counts_rows_and_deleted_rows_and_names_the_keys() {
    let dump = whole();
    assert_eq!(DumpReader::of(&dump), DumpReader::BibliotecaFacil);
    let listed = list(dump.as_slice(), DumpReader::BibliotecaFacil, None).unwrap();
    let counts: Vec<_> = listed
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table.rows, table.deleted))
        .collect();
    assert_eq!(counts, [("T06_EDIT", 2, 1), ("T09_ACER", 2, 0)]);
    let [publishers, works] = listed.tables.as_slice() else {
        panic!("two tables")
    };
    assert_eq!(publishers.keys.primary, Some(vec!["T06_NUMEDITORA".into()]));
    assert!(publishers.keys.foreign.is_empty());
    assert_eq!(
        works.keys.foreign,
        [DeclaredReference {
            columns: vec!["T09_NUMEDITORA".into()],
            table: "T06_EDIT".into(),
            key: vec!["T06_NUMEDITORA".into()],
        }]
    );
}

#[test]
fn every_known_type_is_written_as_text() {
    let dump = whole();
    assert_eq!(
        written(&dump, "T06_EDIT", &[]).unwrap(),
        "T06_NUMEDITORA,T06_EDITORA,T06_EXCLUSAO\n1,Fictícia’s,\n3,,2027-09-29\n"
    );
    assert_eq!(
        written(&dump, "T09_ACER", &["T09_NOTA"]).unwrap(),
        "T09_NUMACERVO,T09_NUMEDITORA,T09_NAOEMPRESTAR,T09_DIAS\n1,3,true,-1\n2,,false,7\n"
    );
}

#[test]
fn a_value_of_an_unknown_type_names_its_column_and_row() {
    assert_eq!(
        written(&whole(), "T09_ACER", &[]).unwrap_err(),
        "table T09_ACER, column T09_NOTA, row 2: the value is of a type no known backup has; \
         the column can be left out"
    );
}

#[test]
fn a_table_that_does_not_add_up_is_refused() {
    let with = |data: &[u8]| backup(&["T06_EDIT"], &[("T06_EDIT.dat", data)]);
    let first = HEADER + FIELD * PUBLISHERS.len();

    let mut changed = publishers();
    changed[first + 31] ^= 1;
    assert!(refusal(&with(&changed)).contains("table T06_EDIT: stored row 1 is damaged"));

    let mut fewer = publishers();
    fewer[41] = 1;
    assert!(refusal(&with(&fewer)).contains("it states 1 rows and has 2"));

    let mut longer = publishers();
    longer.push(0);
    assert!(refusal(&with(&longer)).contains("its size is not the one of the rows it states"));

    let mut foreign = publishers();
    put(&mut foreign, 189, &[0, 0]);
    assert!(refusal(&with(&foreign)).contains("a language no known backup has"));
    let mut newer = publishers();
    newer[9] ^= 1;
    assert!(refusal(&with(&newer)).contains("a version no known backup has"));

    let mut outside = publishers();
    put(&mut outside, HEADER + 172, &[0xff, 0xff]);
    assert!(refusal(&with(&outside)).contains("column 1 is not described as expected"));
}

#[test]
fn a_backup_with_something_missing_or_more_is_refused() {
    let publishers = publishers();
    let whole = whole();
    let missing = backup(
        &["T06_EDIT", "T09_ACER"],
        &[("T06_EDIT.dat", publishers.as_slice())],
    );
    assert!(refusal(&missing).contains("the backup ends without the rows of T09_ACER"));
    let twice = [("T06_EDIT.dat", publishers.as_slice()); 2];
    assert!(refusal(&backup(&["T06_EDIT"], &twice)).contains("comes twice"));
    assert!(refusal(&backup(&[], &twice)).contains("T06_EDIT.dat is not listed"));
    let blobs = backup(&["T06_EDIT"], &[("T06_EDIT.blb", publishers.as_slice())]);
    assert!(refusal(&blobs).contains("the file T06_EDIT.blb is of a kind no known backup has"));
    for cut in (0..whole.len()).step_by(7) {
        assert!(
            scan(&whole[..cut], 1 << 20, |_, _| Ok(())).is_err(),
            "{cut}"
        );
    }
}

#[test]
fn the_size_limit_counts_what_comes_out() {
    let dump = whole();
    let error = scan(dump.as_slice(), 60_000, |_, _| Ok(())).unwrap_err();
    assert!(
        error.contains("the backup is over the size limit"),
        "{error}"
    );
}
