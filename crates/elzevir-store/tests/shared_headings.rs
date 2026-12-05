// SPDX-License-Identifier: GPL-3.0-or-later
//! The migration that joins the Agents and Subjects earlier imports made once per
//! occurrence of a heading (docs/specs/catalog/bibliographic-model.md, items 5 and 6).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::{Connection, params};

const MIGRATION: &str = include_str!("../src/shared_headings.sql");

fn data(tag: [u8; 3], pairs: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: pairs
            .iter()
            .map(|&(code, value)| Subfield {
                code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn record(title: &str) -> Vec<u8> {
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            data(*b"100", &[(b'a', "Kinney, Jeff, 1971-")]),
            data(*b"245", &[(b'a', title)]),
            data(*b"650", &[(b'a', "Literatura infantojuvenil americana")]),
            data(*b"700", &[(b'a', "Linked"), (b'0', "(X)1")]),
        ],
    };
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    bytes
}

fn distinct(connection: &Connection) -> (i64, i64, i64) {
    connection
        .query_row(
            "SELECT (SELECT count(DISTINCT agent_id) FROM contributions),
                    (SELECT count(DISTINCT subject_id) FROM work_subjects),
                    (SELECT count(*) FROM agents) + (SELECT count(*) FROM subjects)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

/// Gives each heading of every Work but the first its own Agent or Subject, with the key
/// earlier imports wrote: origin, Work, position and links.
fn split_as_before(connection: &Connection) {
    let rows: Vec<(i64, i64, i64)> = connection
        .prepare("SELECT work_id, position, agent_id FROM contributions WHERE work_id > (SELECT min(id) FROM works)")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for (work, position, agent) in rows {
        let links: String = connection
            .query_row(
                "SELECT identity FROM agents WHERE id = ?1",
                [agent],
                |row| row.get(0),
            )
            .unwrap();
        let links = if links.is_empty() {
            "[]".to_owned()
        } else {
            links
                .trim_start_matches("[null,")
                .trim_end_matches(']')
                .to_owned()
                + "]"
        };
        connection
            .execute(
                "INSERT INTO agents (kind, heading, identity)
                 SELECT kind, heading, json_array(NULL, ?2, ?3, json(?4)) FROM agents WHERE id = ?1",
                params![agent, work, position, links],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE contributions SET agent_id = last_insert_rowid() WHERE work_id = ?1 AND position = ?2",
                params![work, position],
            )
            .unwrap();
    }
    connection
        .execute_batch(
            "INSERT INTO subjects (kind, heading, thesaurus, subdivisions, identity)
               SELECT s.kind, s.heading, s.thesaurus, s.subdivisions, json_array(NULL, w.work_id, w.position, json('[]'))
               FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
               WHERE w.work_id > (SELECT min(id) FROM works);
             UPDATE work_subjects SET subject_id = (SELECT id FROM subjects
               WHERE json_valid(identity) AND json_extract(identity, '$[1]') = work_subjects.work_id
                 AND json_extract(identity, '$[2]') = work_subjects.position)
               WHERE work_id > (SELECT min(id) FROM works);",
        )
        .unwrap();
}

#[test]
fn headings_imported_once_per_occurrence_become_one_authority_each() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut bytes = Vec::new();
    for title in ["Dias de cão", "Rodrick é o cara", "A verdade nua e crua"] {
        bytes.extend(record(title));
    }
    let report = import_marc21(bytes.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 3);
    drop(store);

    let connection = Connection::open(&path).unwrap();
    // Imported now: one Agent per heading, the linked one apart, one Subject.
    assert_eq!(distinct(&connection), (2, 1, 3));
    split_as_before(&connection);
    assert_eq!(distinct(&connection), (6, 3, 9));
    connection.execute_batch(MIGRATION).unwrap();
    assert_eq!(distinct(&connection), (2, 1, 3));
    // Every contribution still names an Agent that exists, with its heading.
    let headings: Vec<String> = connection
        .prepare("SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id ORDER BY c.work_id, c.position")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(headings.len(), 6);
    assert!(
        headings
            .iter()
            .all(|h| h == "Kinney, Jeff, 1971-" || h == "Linked")
    );
}
