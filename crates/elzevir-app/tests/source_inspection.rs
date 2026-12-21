// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent source-reader acceptance oracles.
#![expect(clippy::unwrap_used, reason = "fixed source fixtures")]
use elzevir_app::import::inspection::{self, Reader};
use serde_json::Value;
use std::io::{BufReader, Cursor};
use std::path::Path;

fn inspect(bytes: &[u8], reader: Reader) -> Result<Value, String> {
    inspection::read(Cursor::new(bytes), reader)
        .and_then(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
}
fn fixture(name: &str, reader: Reader) -> Value {
    let file = std::fs::File::open(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../elzevir-store/tests/data/import-samples")
            .join(name),
    )
    .unwrap();
    serde_json::to_value(inspection::read(BufReader::new(file), reader).unwrap()).unwrap()
}
#[test]
fn sql_counts_original_layouts_by_source() {
    for (table, count) in [
        ("biblio", 22),
        ("biblio_copy", 93),
        ("biblio_field", 604),
        ("biblio_subfield", 1299),
    ] {
        let r = fixture(&format!("04-openbiblio/{table}.sql"), Reader::SqlValues);
        assert_eq!(r["tables"][table]["rows"], count);
    }
    let r = fixture("03-slims/install/sampledata.sql", Reader::SqlValues);
    assert_eq!(r["tables"]["biblio"]["rows"], 15);
    assert_eq!(r["tables"]["item"]["rows"], 10);
    assert_eq!(r["tables"].as_object().unwrap().len(), 8);
    assert_eq!(
        r["tables"]["biblio"]["layouts"][0]["pending_expressions"],
        2
    );
    let schema = fixture("03-slims/install/senayan.sql", Reader::SqlValues);
    assert_eq!(schema["tables"]["biblio"]["rows"], 0);
    assert_eq!(schema["tables"].as_object().unwrap().len(), 61);
}
#[test]
fn sql_literals_layouts_offsets_and_incomplete_inputs() {
    let bytes=b"INSERT INTO q (a,b) VALUES (NULL,'NULL'),('','0001');\nINSERT INTO q (b,a) VALUES (';)',NOW());";
    let r = inspect(bytes, Reader::SqlValues).unwrap();
    let layouts = &r["tables"]["q"]["layouts"];
    assert_eq!(layouts[0]["nulls"], 1);
    assert_eq!(layouts[0]["empty_text"], 1);
    assert_eq!(layouts[0]["first_tuple"], 27);
    assert_eq!(layouts[1]["pending_expressions"], 1);
    for bad in [
        b"INSERT INTO q VALUES (1),(".as_slice(),
        b"INSERT INTO q VALUES (1); DELETE FROM q;",
        b"INSERT INTO q VALUES (load_file('secret'));",
        b"INSERT INTO q VALUES (1),(1,2);",
        b"/*! INSERT INTO q VALUES (1) */;",
    ] {
        assert!(inspect(bad, Reader::SqlValues).is_err());
    }
}
#[test]
fn hybrid_oracle_preserves_original_ranges_and_qualifies_proposals() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../elzevir-store/tests/data/import-samples/MARCXML-sample.sql");
    let bytes = std::fs::read(path).unwrap();
    let r = inspect(&bytes, Reader::MarcXmlReport).unwrap();
    assert_eq!(r["records"], 30);
    assert_eq!(r["proposals"], 30);
    assert_eq!(r["internal_952"], 0);
    for row in r["page"].as_array().unwrap() {
        let at = |col: &str| usize::try_from(row[col].as_u64().unwrap()).unwrap();
        assert!(bytes[at("xml_start")..].starts_with(b"<?xml"));
        assert!(bytes[..at("suffix_start")].ends_with(b"</record>"));
        assert!(at("start") < at("xml_start") && at("suffix_start") < at("end"));
    }
    let mut line = bytes
        .split_inclusive(|b| *b == b'\n')
        .next()
        .unwrap()
        .to_vec();
    line[0] = b'9';
    let conflict = inspect(&line, Reader::MarcXmlReport).unwrap();
    assert_eq!(conflict["proposals"], 0);
    assert_eq!(conflict["page"][0]["decision"], "identity_conflict");
    assert!(inspect(&line[..line.len() - 8], Reader::MarcXmlReport).is_err());
}

#[test]
fn interrupted_reads_discard_even_complete_preceding_rows() {
    use std::io::{self, Read};
    struct Interrupted;
    impl Read for Interrupted {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("cancelled"))
        }
    }
    let fixture = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../elzevir-store/tests/data/import-samples/MARCXML-sample.sql"),
    )
    .unwrap();
    for (reader, bytes) in [
        (
            Reader::SqlValues,
            b"INSERT INTO q VALUES ('01');\n".as_slice(),
        ),
        (
            Reader::MarcXmlReport,
            fixture.split_inclusive(|b| *b == b'\n').next().unwrap(),
        ),
    ] {
        assert!(
            inspection::read(
                BufReader::new(Cursor::new(bytes).chain(Interrupted)),
                reader
            )
            .is_err()
        );
    }
}

#[test]
fn repeated_external_barcode_withholds_first_and_later_claims() {
    let data = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../elzevir-store/tests/data/import-samples/MARCXML-sample.sql"),
    )
    .unwrap();
    let line = data.split_inclusive(|b| *b == b'\n').next().unwrap();
    let r = inspect(&line.repeat(60), Reader::MarcXmlReport).unwrap();
    assert_eq!(r["proposals"], 0);
    assert_eq!(r["decisions"]["duplicate_barcode"], 60);
    assert_eq!(r["page"].as_array().unwrap().len(), 50);
    assert_eq!(r["page"][0]["decision"], "duplicate_barcode");
}

#[test]
fn bounded_readers_refuse_oversize_values_lines_and_columns() {
    let value = format!("INSERT INTO q VALUES ('{}');", "x".repeat(1024 * 1024 + 1));
    assert!(inspect(value.as_bytes(), Reader::SqlValues).is_err());
    let width = format!("INSERT INTO q VALUES ({}0);", "0,".repeat(1024));
    assert!(inspect(width.as_bytes(), Reader::SqlValues).is_err());
    assert!(inspect(&vec![b' '; 4 * 1024 * 1024 + 1], Reader::MarcXmlReport).is_err());
}

#[test]
fn conflicting_embedded_or_unknown_external_fields_withhold_the_proposal() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../elzevir-store/tests/data/import-samples/MARCXML-sample.sql");
    let fixture = std::fs::read_to_string(samples).unwrap();
    let row = fixture.lines().next().unwrap();
    for (from, to, decision) in [
        ("barcode:", "localcode:", "review_block"),
        ("barcode:", "barcode: ", "review_block"),
        (
            "</record>",
            r#"<datafield tag="952" ind1=" " ind2=" "><subfield code="p">other</subfield></datafield></record>"#,
            "embedded_items",
        ),
    ] {
        let report = inspect(row.replacen(from, to, 1).as_bytes(), Reader::MarcXmlReport).unwrap();
        assert_eq!(report["proposals"], 0);
        assert_eq!(report["page"][0]["decision"], decision);
    }
    assert!(
        inspect(
            row.replacen("barcode:", "barcode:one | barcode:", 1)
                .as_bytes(),
            Reader::MarcXmlReport
        )
        .is_err()
    );
}

/// The Tramavelho Q7 family: a plain `mysqldump` file with fictional patrons.
fn q7(file: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/schema-discovery/tramavelho-q7")
            .join(file),
    )
    .unwrap()
}

/// Pass 1 probe `q7_raw_and_control`, inverted (W1-10): the original dump, with its
/// seven `/*!40101 SET … */` session lines, is inventoried as it is. The counts are
/// compared with the family's public answer key, so this is not a blind result.
#[test]
fn q7_mysqldump_is_inventoried_without_edits() {
    let dump = q7("input/dump.sql");
    let session_lines = dump
        .split(|byte| *byte == b'\n')
        .filter(|line| line.starts_with(b"/*!40101 SET "))
        .count();
    assert_eq!(session_lines, 7);
    let report = inspect(&dump, Reader::SqlValues).unwrap();
    let key: Value = serde_json::from_slice(&q7("evaluation/gabarito.json")).unwrap();
    let expected = key["tabelas"].as_object().unwrap();
    let tables = report["tables"].as_object().unwrap();
    assert_eq!(tables.len(), 9);
    assert_eq!(
        tables.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>()
    );
    for (name, table) in expected {
        assert_eq!(tables[name]["rows"], table["linhas"], "{name}");
    }
    let rows: u64 = tables.values().map(|t| t["rows"].as_u64().unwrap()).sum();
    assert_eq!(rows, key["total_linhas"].as_u64().unwrap());
    assert_eq!(rows, 7150);
}

#[test]
fn standard_session_bookkeeping_is_read_and_unknown_lines_are_refused_by_byte() {
    let mariadb = b"/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;\n\
/*M!999999\\- enable the sandbox mode */\n\
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;\n\
CREATE TABLE `q` (`a` int);\nLOCK TABLES `q` WRITE;\n/*!40000 ALTER TABLE `q` DISABLE KEYS */;\n\
SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;\nINSERT INTO `q` VALUES (1),(2);\n/*!40000 ALTER TABLE `q` ENABLE KEYS */;\n\
UNLOCK TABLES;\ncommit;\nSET AUTOCOMMIT=@OLD_AUTOCOMMIT;\n/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */;\n\
/*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;\n";
    let report = inspect(mariadb, Reader::SqlValues).unwrap();
    assert_eq!(report["tables"]["q"]["rows"], 2);

    let refused = |bytes: &[u8], byte: usize, reason: &str| {
        let error = inspect(bytes, Reader::SqlValues).unwrap_err();
        assert!(
            error.starts_with(&format!("SQL VALUES at byte {byte}: ")),
            "{error}"
        );
        assert!(error.contains(reason), "{error}");
        assert!(error.ends_with("nothing was counted, so review the source from that byte"));
    };
    let insert = b"INSERT INTO q VALUES (1);\n";
    let unknown_line = [
        insert,
        b"/*!40101 SET GLOBAL general_log=1 */;\n".as_slice(),
    ]
    .concat();
    refused(&unknown_line, 26, "unsupported mysqldump session line");
    let unknown_setting = [insert, b"SET sql_log_bin=0;\n".as_slice()].concat();
    refused(
        &unknown_setting,
        26,
        "unsupported mysqldump session setting",
    );
    let no_version = b"/*! INSERT INTO q VALUES (1) */;";
    refused(no_version, 0, "unsupported mysqldump session line");
    let inside = b"INSERT INTO q VALUES (1 /*!50000 ,2 */);";
    refused(inside, 26, "conditional SQL comment needs review");
    let after_trailer = [
        insert,
        b"/*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;\n".as_slice(),
        insert,
    ]
    .concat();
    refused(
        &after_trailer,
        90,
        "data after the dump restored its session settings",
    );
}

#[test]
fn a_truncated_q7_dump_counts_nothing() {
    let dump = q7("input/dump.sql");
    let middle = dump.len() / 2;
    // Cut inside the tuples, and right after a session line with no statement end.
    for end in [middle, 30, dump.len() - 2] {
        let error = inspect(&dump[..end], Reader::SqlValues).unwrap_err();
        assert!(error.starts_with("SQL VALUES at byte "), "{end}: {error}");
    }
}
