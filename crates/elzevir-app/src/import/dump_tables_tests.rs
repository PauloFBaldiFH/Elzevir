// SPDX-License-Identifier: GPL-3.0-or-later
//! The tables of a dump as CSV: what is written, what is refused and how the
//! table reader reads it back. Every row here is fictional.
use super::*;
use crate::import::table::{Delimiter, Encoding, TableReader};

fn choice(table: &str, leave_out: &[&str]) -> TableChoice {
    TableChoice {
        table: table.into(),
        leave_out: leave_out.iter().map(ToString::to_string).collect(),
    }
}

fn written(dump: &[u8], choices: &[TableChoice]) -> Result<(Vec<String>, Vec<Extraction>), String> {
    let listed = list(dump, DumpReader::of(dump), None)?;
    let mut outputs = vec![Vec::new(); choices.len()];
    let extracted = extract(
        dump,
        (&listed, None),
        choices,
        outputs.iter_mut().collect(),
        1 << 20,
    )?;
    let texts = outputs
        .into_iter()
        .map(|bytes| String::from_utf8(bytes).unwrap())
        .collect();
    Ok((texts, extracted))
}

fn rows(csv: &str) -> Vec<Vec<String>> {
    TableReader::new(csv.as_bytes(), Delimiter::Comma, Encoding::Utf8)
        .unwrap()
        .map(|row| row.unwrap().cells)
        .collect()
}

const VALUES: &str = "CREATE TABLE `obras` (`id` int NOT NULL, `titulo` text, `nota` text);
INSERT INTO `obras` VALUES (1,'Dom Casmurro, \\'romance\\'',NULL),(2,'Linha\\num \"dois\"','');
CREATE TABLE `leitores` (`id` int, `senha` text);
INSERT INTO `leitores` VALUES (7,'segredo');
INSERT INTO `obras` (`nota`,`id`,`titulo`) VALUES ('ok',3,'Iracema');
";
const COPY: &str = "--\n-- PostgreSQL database dump\n--\n\nCREATE TABLE lab.obras (\n    id integer,\n    titulo text,\n    nota text\n);\nCOPY lab.obras (id, titulo, nota) FROM stdin;\n1\tDom Casmurro, 'romance'\t\\N\n2\tLinha\\num \"dois\"\t\n3\tIracema\tok\n\\.\n";

#[test]
fn both_readers_write_the_same_rows_in_the_order_chosen() {
    let (values, counts) = written(
        VALUES.as_bytes(),
        &[choice("leitores", &["senha"]), choice("obras", &[])],
    )
    .unwrap();
    assert_eq!(values[0], "id\n7\n");
    assert_eq!(counts[0].left_out, ["senha"]);
    let (copy, counted) = written(COPY.as_bytes(), &[choice("lab.obras", &[])]).unwrap();
    assert_eq!(values[1], copy[0]);
    assert_eq!(
        rows(&copy[0]),
        [
            ["id", "titulo", "nota"],
            ["1", "Dom Casmurro, 'romance'", ""],
            ["2", "Linha\num \"dois\"", ""],
            ["3", "Iracema", "ok"],
        ]
    );
    for (count, reader) in [
        (&counts[1], DumpReader::SqlValues),
        (&counted[0], DumpReader::PostgresCopy),
    ] {
        assert_eq!((count.rows, count.nulls, count.empty), (3, 1, 1));
        assert_eq!(count.reader, reader);
    }
}

#[test]
fn a_row_of_one_blank_cell_is_still_a_row() {
    let dump = b"INSERT INTO t (a) VALUES (NULL),('x'),('');";
    let (texts, _) = written(dump, &[choice("t", &[])]).unwrap();
    assert_eq!(texts[0], "a\n\"\"\nx\n\"\"\n");
    assert_eq!(rows(&texts[0]).len(), 4);
}

#[test]
fn a_choice_that_cannot_be_written_is_refused_before_writing() {
    let refused = |dump: &str, choices: &[TableChoice]| {
        let listed = list(dump.as_bytes(), DumpReader::SqlValues, None).unwrap();
        check(&listed, choices).unwrap_err()
    };
    for (choices, reason) in [
        (vec![], "choose 1 to 64 tables"),
        (
            vec![choice("autores", &[])],
            "the dump has no table autores",
        ),
        (
            vec![choice("obras", &[]), choice("obras", &["id"])],
            "table obras is chosen twice",
        ),
        (
            vec![choice("obras", &["autor"])],
            "table obras has no column autor",
        ),
        (
            vec![choice("leitores", &["id", "senha"])],
            "table leitores has no column left to write",
        ),
    ] {
        assert_eq!(refused(VALUES, &choices), reason);
    }
    let many = vec![choice("obras", &[]); MAX_SOURCE_MEMBERS + 1];
    assert_eq!(refused(VALUES, &many), "choose 1 to 64 tables");
    let unnamed = refused("INSERT INTO t VALUES (1);", &[choice("t", &[])]);
    assert!(unnamed.starts_with("table t has rows without column names"));

    let partial = "INSERT INTO t (a,b) VALUES (1,2); INSERT INTO t (a) VALUES (3);";
    let reason = refused(partial, &[choice("t", &[])]);
    assert!(reason.starts_with("table t, column b: some rows do not state it"));
    let (texts, _) = written(partial.as_bytes(), &[choice("t", &["b"])]).unwrap();
    assert_eq!(texts[0], "a\n1\n3\n");
}

#[test]
fn a_value_that_cannot_be_written_names_its_table_column_and_row() {
    let long = "x".repeat(MAX_TABLE_CELL_BYTES + 1);
    let wide = vec![format!("'{}'", "y".repeat(MAX_TABLE_CELL_BYTES)); 17].join(",");
    let names = (0..17)
        .map(|n| format!("c{n}"))
        .collect::<Vec<_>>()
        .join(",");
    for (dump, named) in [
        (
            "INSERT INTO t (a,b) VALUES (1,'x'),(2,NOW());".to_owned(),
            "table t, column b, row 2: ",
        ),
        (
            "INSERT INTO t (a,b) VALUES (1,0xFFD8);".to_owned(),
            "table t, column b, row 1: the value is not UTF-8 text",
        ),
        (
            "INSERT INTO t (a,b) VALUES (1,'z\\0');".to_owned(),
            "table t, column b, row 1: the value is not UTF-8 text",
        ),
        (
            format!("INSERT INTO t (a,b) VALUES (1,'{long}');"),
            "table t, column b, row 1: the value is over 64 KiB",
        ),
        (
            format!("INSERT INTO t ({names}) VALUES ({wide});"),
            "table t, column c16, row 1: the row goes over 1 MiB",
        ),
    ] {
        let error = written(dump.as_bytes(), &[choice("t", &[])]).unwrap_err();
        assert!(error.starts_with(named), "{error}");
        assert!(error.ends_with("; the column can be left out"), "{error}");
        assert!(!error.contains("xxx") && !error.contains("yyy"));
    }
    let clean = written(
        b"INSERT INTO t (a,b) VALUES (1,'x'),(2,0xFFD8);",
        &[choice("t", &["b"])],
    );
    assert_eq!(clean.unwrap().0, ["a\n1\n2\n"]);

    let copy = COPY.replace("Iracema", "Ira\\101cema");
    let error = written(copy.as_bytes(), &[choice("lab.obras", &[])]).unwrap_err();
    assert_eq!(
        error,
        "table lab.obras, column titulo, row 3: unsupported escape in COPY record; \
         the column can be left out"
    );
    let ignore = b"INSERT IGNORE INTO t (a) VALUES (1);";
    let error = written(ignore, &[choice("t", &[])]).unwrap_err();
    assert!(error.contains("INSERT IGNORE can drop rows"), "{error}");
}

#[test]
fn the_limit_covers_every_table_and_a_changed_dump_is_noticed() {
    let dump = VALUES.as_bytes();
    let listed = list(dump, DumpReader::SqlValues, None).unwrap();
    let choices = [choice("obras", &[]), choice("leitores", &[])];
    let attempt = |input: &[u8], limit| {
        let outputs = vec![std::io::sink(), std::io::sink()];
        extract(input, (&listed, None), &choices, outputs, limit)
    };
    let (texts, _) = written(dump, &choices).unwrap();
    let size = texts.iter().map(String::len).sum::<usize>() as u64;
    assert!(attempt(dump, size).is_ok());
    assert!(
        attempt(dump, size - 1)
            .unwrap_err()
            .contains("space available")
    );
    let shorter = VALUES.replace("(7,'segredo')", "(7,'segredo'),(8,'x')");
    let error = attempt(shorter.as_bytes(), size + 100).unwrap_err();
    assert_eq!(error, "the dump changed since its tables were listed");
}

#[test]
fn the_reader_is_told_by_the_first_bytes() {
    for (prefix, reader) in [
        (&b"PGDMP\x01\x10"[..], DumpReader::PostgresCopy),
        (COPY.as_bytes(), DumpReader::PostgresCopy),
        (b"COPY t (a) FROM stdin;\n", DumpReader::PostgresCopy),
        (VALUES.as_bytes(), DumpReader::SqlValues),
        (b"", DumpReader::SqlValues),
    ] {
        assert_eq!(DumpReader::of(prefix), reader);
    }
}

#[test]
fn declared_keys_follow_the_chosen_tables_and_columns() {
    let dump = "CREATE TABLE `obras` (`capa` blob, `Id` int, `lang` text, PRIMARY KEY (`Id`,`lang`(5)));
CREATE TABLE `copias` (`id` int NOT NULL PRIMARY KEY, `obra` int, `lang` text, `de` int,
  KEY `k` (`obra`), CONSTRAINT `f` FOREIGN KEY (`obra`, `lang`) REFERENCES `obras` (`Id`, `lang`) ON DELETE CASCADE,
  FOREIGN KEY (`de`) REFERENCES `copias` (`id`));
CREATE TABLE `solta` (`x` int);
ALTER TABLE `solta` ADD PRIMARY KEY (`x`);
"
    .as_bytes();
    let listed = list(dump, DumpReader::of(dump), None).unwrap();
    let keys = serde_json::to_value(&listed.tables).unwrap();
    assert_eq!(
        keys[0],
        serde_json::json!({"name": "copias", "columns": ["id", "obra", "lang", "de"], "rows": 0,
            "primary_key": ["id"], "foreign_keys": [
                {"columns": ["obra", "lang"], "table": "obras", "key": ["id", "lang"]},
                {"columns": ["de"], "table": "copias", "key": ["id"]}]})
    );
    assert_eq!(keys[2]["primary_key"], serde_json::json!(["x"]));

    let kept = |choices: &[TableChoice]| written(dump, choices).unwrap().1;
    let reference = |columns: &[usize], member, key: &[usize]| MemberReference {
        columns: columns.to_vec(),
        member,
        key: key.to_vec(),
    };
    // Positions are those of the members written, without the cover.
    let all = kept(&[choice("copias", &[]), choice("obras", &["capa"])]);
    assert_eq!(all[1].primary_key, Some(vec![1, 2]));
    assert_eq!(
        all[0].foreign_keys,
        [reference(&[2, 3], 2, &[1, 2]), reference(&[4], 1, &[1])]
    );
    // Half a key is no key, and neither is one to a table left behind.
    let half = kept(&[choice("copias", &["id"]), choice("obras", &["lang"])]);
    assert!(half[0].primary_key.is_none() && half[0].foreign_keys.is_empty());
    assert!(half[1].primary_key.is_none());
    let alone = kept(&[choice("copias", &[])]);
    assert_eq!(alone[0].foreign_keys, [reference(&[4], 1, &[1])]);
}
