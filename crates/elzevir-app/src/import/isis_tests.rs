// SPDX-License-Identifier: GPL-3.0-or-later
//! Bases made here, whole and damaged. Every record is fictional.
use super::*;
use crate::import::dump_tables::{DumpReader, DumpTables, TableChoice, extract, list};
use crate::import::isis_text::TextCode;

/// A base as ISIS keeps it: the two files, and where each record is.
struct Base {
    mst: Vec<u8>,
    pointers: Vec<i32>,
}

type Fields<'f> = &'f [(i16, &'f [u8])];

fn record(mfn: i32, fields: Fields<'_>) -> Vec<u8> {
    let mut directory = Vec::new();
    let mut data: Vec<u8> = Vec::new();
    for (tag, field) in fields {
        for number in [*tag, i16::try_from(data.len()).unwrap()] {
            directory.extend(number.to_le_bytes());
        }
        directory.extend(i16::try_from(field.len()).unwrap().to_le_bytes());
        data.extend(*field);
    }
    let base = LEADER + directory.len();
    let length = (base + data.len()).next_multiple_of(2);
    let mut record = mfn.to_le_bytes().to_vec();
    record.extend(i16::try_from(length).unwrap().to_le_bytes());
    record.extend([0; 6]);
    for number in [base, fields.len(), 0] {
        record.extend(i16::try_from(number).unwrap().to_le_bytes());
    }
    record.extend(directory);
    record.extend(data);
    record.resize(length, 0);
    record
}

impl Base {
    fn new() -> Self {
        Self {
            mst: vec![0; CONTROL],
            pointers: Vec::new(),
        }
    }

    /// Writes a version of record `mfn` at the end, as ISIS does.
    fn save(&mut self, mfn: usize, fields: Fields<'_>) -> usize {
        // No record starts in the last bytes of a block.
        if self.mst.len() % BLOCK > 498 {
            self.mst.resize(self.mst.len().next_multiple_of(BLOCK), 0);
        }
        let start = self.mst.len();
        self.mst.extend(record(i32::try_from(mfn).unwrap(), fields));
        self.pointers.resize(self.pointers.len().max(mfn), 0);
        // As for a new record the search index does not have yet.
        self.pointers[mfn - 1] =
            i32::try_from((start / BLOCK + 1) * 2048 + start % BLOCK + 1024).unwrap();
        start
    }

    fn files(&self) -> (Vec<u8>, Vec<u8>) {
        let mut mst = self.mst.clone();
        let next = i32::try_from(self.pointers.len() + 1).unwrap();
        mst[4..8].copy_from_slice(&next.to_le_bytes());
        let blocks = i32::try_from(mst.len() / BLOCK + 1).unwrap();
        mst[8..12].copy_from_slice(&blocks.to_le_bytes());
        let used = i16::try_from(mst.len() % BLOCK + 1).unwrap();
        mst[12..14].copy_from_slice(&used.to_le_bytes());
        mst.resize(mst.len().next_multiple_of(BLOCK), 0);
        let mut xrf = Vec::new();
        for block in self.pointers.chunks(127) {
            let start = xrf.len();
            xrf.extend((-1_i32).to_le_bytes());
            xrf.extend(block.iter().flat_map(|pointer| pointer.to_le_bytes()));
            xrf.resize(start + BLOCK, 0);
        }
        (mst, xrf)
    }
}

fn library() -> Base {
    let mut base = Base::new();
    base.save(
        1,
        &[(200, b"##^aMem\xa2rias p\xa2stumas^fMachado de Assis")],
    );
    base.save(
        2,
        &[
            (990, b"^aT1^bEstante 2"),
            (200, b"^AIracema"),
            (990, b"^bEstante 3"),
            (990, b"^aT3^aT4"),
            (300, b"a ^ b ^"),
            (5, b""),
        ],
    );
    base.save(3, &[(200, b"^aApagado")]);
    base
}

fn listed(mst: &[u8], files: &IsisFiles<'_>) -> Result<DumpTables, String> {
    list(mst, DumpReader::of(mst), Some(files))
}

fn csv(mst: &[u8], files: &IsisFiles<'_>, table: &str, code: Option<TextCode>) -> String {
    let mut listed = listed(mst, files).unwrap();
    if let (Some(code), Some(text)) = (code, &mut listed.text) {
        text.code = code;
    }
    let choices = [TableChoice {
        table: table.into(),
        leave_out: Vec::new(),
    }];
    let mut output = Vec::new();
    match extract(
        mst,
        (&listed, Some(files)),
        &choices,
        vec![&mut output],
        1 << 20,
    ) {
        Ok(_) => String::from_utf8(output).unwrap(),
        Err(refusal) => refusal,
    }
}

const fn files<'f>(xrf: &'f [u8], fdt: Option<&'f [u8]>) -> IsisFiles<'f> {
    IsisFiles {
        name: "ACERVO",
        xrf,
        fdt,
    }
}

#[test]
fn a_base_gives_a_table_of_records_and_one_of_each_repeated_field() {
    let mut base = library();
    // The new version of record 1 is at the end, after record 3.
    base.save(1, &[(200, b"##^aMem\xa2rias^fMachado de Assis")]);
    base.pointers[2] = -base.pointers[2];
    let (mst, xrf) = base.files();
    let fdt = b"W:ACERVO\r\n***\r\nT\xa1tulo e autoria               abcf                200 50 0 0\r\nshort\r\n";
    let files = files(&xrf, Some(fdt));
    let listed = listed(&mst, &files).unwrap();
    assert_eq!(listed.reader, DumpReader::Isis);
    let text = listed.text.unwrap();
    assert_eq!((text.code, text.separator), (TextCode::Cp850, '|'));
    let [main, copies] = listed.tables.as_slice() else {
        panic!("{:?}", listed.tables)
    };
    assert_eq!((main.rows, main.deleted), (2, 1));
    assert_eq!(
        main.columns,
        [
            "mfn",
            "200 Título e autoria",
            "200^a Título e autoria",
            "200^f Título e autoria",
            "300",
            "990^a",
            "990^b"
        ]
    );
    assert_eq!(main.lists, ["990^a", "990^b"].map(String::from).into());
    assert_eq!(main.keys.primary, Some(vec!["mfn".into()]));
    assert_eq!((copies.name.as_str(), copies.rows), ("ACERVO.990", 3));
    assert_eq!(copies.columns, ["mfn", "occurrence", "990^a", "990^b"]);
    assert_eq!(copies.lists, ["990^a".to_owned()].into());
    assert_eq!(copies.keys.foreign[0].table, "ACERVO");

    let rows = csv(&mst, &files, "ACERVO", None);
    let rows: Vec<_> = rows.lines().skip(1).collect();
    // The parts of a repeated field stay side by side, blank where one lacks.
    assert_eq!(
        rows,
        [
            "2,,Iracema,,a ^ b ^,T1||T3|T4,Estante 2|Estante 3|",
            "1,##,Memórias,Machado de Assis,,,",
        ]
    );
    assert_eq!(
        csv(&mst, &files, "ACERVO.990", None),
        "mfn,occurrence,990^a,990^b\n2,1,T1,Estante 2\n2,2,,Estante 3\n2,3,T3|T4,\n"
    );
    // Another way to read the text, and one the text is not in.
    assert!(csv(&mst, &files, "ACERVO", Some(TextCode::Windows1252)).contains("Mem¢rias"));
    let refused = csv(&mst, &files, "ACERVO", Some(TextCode::Utf8));
    assert!(
        refused.contains("table ACERVO, column 200^a Título e autoria, row 2"),
        "{refused}"
    );
    assert!(!refused.contains("Mem"));
}

#[test]
fn what_an_older_and_longer_version_left_behind_is_not_read() {
    let mut base = Base::new();
    let start = base.save(1, &[(1, b"a long first version of the record")]);
    base.save(2, &[(1, b"two")]);
    let shorter = record(1, &[(1, b"one")]);
    base.mst[start..start + shorter.len()].copy_from_slice(&shorter);
    // ISIS writes some lengths negative.
    let length = -i16::try_from(shorter.len()).unwrap();
    base.mst[start + 4..start + 6].copy_from_slice(&length.to_le_bytes());
    let (mst, xrf) = base.files();
    assert_eq!(
        csv(&mst, &files(&xrf, None), "ACERVO", None),
        "mfn,1\n1,one\n2,two\n"
    );
}

#[test]
fn many_blocks_are_read_and_a_record_that_is_gone_is_counted() {
    let mut base = Base::new();
    for mfn in 1..=300 {
        let title = format!("^aTitle {mfn}");
        base.save(mfn, &[(200, title.as_bytes())]);
    }
    base.pointers[127] = -2048;
    base.pointers[128] = 0;
    let (mst, xrf) = base.files();
    let files = files(&xrf, None);
    let table = &listed(&mst, &files).unwrap().tables[0];
    assert_eq!((table.rows, table.deleted), (298, 2));
    let rows = csv(&mst, &files, "ACERVO", None);
    assert!(rows.contains("\n127,Title 127\n130,Title 130\n"));
    assert!(rows.ends_with("\n300,Title 300\n"));
}

#[test]
fn a_base_without_records_has_an_empty_table() {
    let (mst, _) = Base::new().files();
    let table = &listed(&mst, &files(&[], None)).unwrap().tables[0];
    assert_eq!((table.rows, table.columns.len()), (0, 1));
}

#[test]
fn a_separator_that_no_value_has_is_taken() {
    let mut base = Base::new();
    base.save(1, &[(1, b"a|b"), (1, b"c~")]);
    let (mst, xrf) = base.files();
    let files = files(&xrf, None);
    assert_eq!(listed(&mst, &files).unwrap().text.unwrap().separator, '\\');
    base.save(2, &[(1, b"\\`")]);
    let (mst, xrf) = base.files();
    let refusal = listed(&mst, &self::files(&xrf, None)).unwrap_err();
    assert!(refusal.contains("every character"), "{refusal}");
}

#[test]
fn a_damaged_base_is_refused_with_its_record() {
    let refusal = |change: &dyn Fn(&mut Base, &mut Vec<u8>)| {
        let mut base = library();
        let (_, mut xrf) = base.files();
        change(&mut base, &mut xrf);
        let (mst, _) = base.files();
        let input = mst.as_slice();
        list(input, DumpReader::Isis, Some(&files(&xrf, None))).unwrap_err()
    };
    let point = |xrf: &mut Vec<u8>, mfn: usize, to: i32| {
        xrf[mfn * 4..mfn * 4 + 4].copy_from_slice(&to.to_le_bytes());
    };
    for (reason, change) in [
        (
            "ends before record 1,",
            &|_: &mut Base, xrf: &mut Vec<u8>| xrf.clear() as _,
        ),
        ("more records than the .mst", &|_, xrf| point(xrf, 4, 2112)),
        ("record 1: the .xrf file gives it no place", &|_, xrf| {
            point(xrf, 1, 64);
        }),
        ("record 2: another record is where", &|base, xrf| {
            let first = base.pointers[0];
            point(xrf, 1, -first);
            point(xrf, 2, first);
        }),
        ("points into another record", &|base, xrf| {
            let first = base.pointers[0];
            point(xrf, 2, first);
        }),
        ("record 3: the .xrf file points past the end", &|_, xrf| {
            point(xrf, 3, 2048 * 900);
        }),
        ("record 1: its sizes do not add up", &|base, _| {
            base.mst[CONTROL + 12] += 6;
        }),
        ("record 1: a field is outside the record", &|base, _| {
            base.mst[CONTROL + LEADER + 5] = 9;
        }),
        ("not a base of ISIS in a layout", &|base, _| {
            base.mst[14] = 1;
        }),
    ] as [(&str, &dyn Fn(&mut Base, &mut Vec<u8>)); 9]
    {
        let refused = refusal(change);
        assert!(refused.starts_with("ISIS base ACERVO: "), "{refused}");
        assert!(refused.contains(reason), "{reason}: {refused}");
        assert!(!refused.contains("Iracema"));
    }
    // Cut anywhere, it is refused or gives what it had, and never panics.
    let (mst, xrf) = library().files();
    for end in 0..mst.len() {
        drop(list(
            &mst[..end],
            DumpReader::Isis,
            Some(&files(&xrf, None)),
        ));
    }
    assert!(list(mst.as_slice(), DumpReader::Isis, None).is_err());
}

#[test]
fn a_base_is_known_by_its_first_bytes_and_by_its_name() {
    let (mst, xrf) = library().files();
    assert!(is_base(&mst) && !is_base(&xrf) && !is_base(b"") && !is_base(&[0; 600]));
    assert_eq!(
        DumpReader::of_member("a/BIBL.MST", b"\x01"),
        DumpReader::Isis
    );
    let names = ["pasta/Bibl.mst", "outra.csv"];
    assert!(is_companion("pasta/BIBL.XRF", names.into_iter()));
    for other in [
        "pasta/Bibl.sql",
        "pasta/Bibl.mst",
        "outra.csv",
        "BIBL.XRF",
        "leiame",
    ] {
        assert!(!is_companion(other, names.into_iter()), "{other}");
    }
}
