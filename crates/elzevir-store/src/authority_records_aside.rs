// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority record that a merge sets aside when both authorities have one, and bringing
//! it back (docs/specs/catalog/authority-merge.md, items 70 to 76).

use elzevir_app::authority_impact::ImpactScope;
use elzevir_app::authority_merge::{MergedPair, TwoRecords};
use elzevir_app::authority_page::{AuthorityNote, MAX_NOTE_CHARS};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{authority_notes, authority_own_identifiers};

/// A table of what a record says, by its statements: constants, never built from input.
struct Part {
    table: &'static str,
    /// `?1` the record: its rows, as a list of lists.
    read: &'static str,
    /// `?1` the record, `?2` what `read` gave.
    write: &'static str,
    /// `?1` the record.
    clear: &'static str,
}

/// The statements of a table with the column `node_id`.
macro_rules! part {
    ($table:literal, $first:literal: $at:literal $(, $column:literal: $place:literal)*) => {
        Part {
            table: $table,
            read: concat!(
                "SELECT json_group_array(json_array(", $first, $(", ", $column,)* ")) FROM ",
                $table, " WHERE node_id = ?1"
            ),
            write: concat!(
                "INSERT INTO ", $table, " (node_id, ", $first, $(", ", $column,)*
                ") SELECT ?1, value ->> '$[", $at, "]'",
                $(", value ->> '$[", $place, "]'",)* " FROM json_each(?2)"
            ),
            clear: concat!("DELETE FROM ", $table, " WHERE node_id = ?1"),
        }
    };
}

/// Everything a record says, but for its relations.
const PARTS: [Part; 7] = [
    part!("authority_evidence", "document": 0, "mapping": 1, "offset": 2,
          "original_length": 3, "encoding": 4, "unprojected": 5),
    part!("authority_identifiers", "position": 0, "kind": 1, "value": 2),
    part!("authority_withdrawn_identifiers", "kind": 0, "value": 1),
    part!("authority_variants", "position": 0, "kind": 1, "heading": 2, "form": 3),
    part!("authority_sources", "position": 0, "citation": 1),
    part!("authority_notes", "position": 0, "kind": 1, "text": 2),
    part!("authority_facts", "position": 0, "kind": 1, "text": 2, "since": 3, "until": 4,
          "address": 5),
];

/// The key of a record, which goes on naming it whatever its number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Key {
    origin: String,
    agency: String,
    number: String,
}

/// A relation between two records: its place in the one that says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Relation {
    /// The record at the other side.
    other: Key,
    position: i64,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    form: Option<String>,
}

/// A record as it was, whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Content {
    /// Its number, which it gets back unless another has it since.
    node: i64,
    heading_use: Option<i64>,
    /// The version of its subject and of its agent it describes, when the library changed
    /// them since; none when they are as it says.
    changed: (Option<i64>, Option<i64>),
    /// What each table of [`PARTS`] had of it.
    parts: Vec<(String, String)>,
    /// What it led to.
    led_to: Vec<Relation>,
    /// The records that led to it.
    led_here: Vec<Relation>,
    /// The places, in the kept record, of the relations it gave to it.
    given: Vec<i64>,
    /// The records set aside for it before, by their rows.
    aside: Vec<i64>,
}

/// An authority record: its number and the two authorities it describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) node: i64,
    pub(crate) subject: SubjectId,
    pub(crate) agent: Option<AgentId>,
}

impl Record {
    /// The record of `authority`, if it has one.
    pub(crate) fn of(
        connection: &Connection,
        authority: LinkedAuthority,
    ) -> rusqlite::Result<Option<Self>> {
        let (sql, id) = match authority {
            LinkedAuthority::Agent(id) => (
                "SELECT id, subject_id, agent_id FROM authority_nodes WHERE agent_id = ?1",
                id.0,
            ),
            LinkedAuthority::Subject(id) => (
                "SELECT id, subject_id, agent_id FROM authority_nodes WHERE subject_id = ?1",
                id.0,
            ),
        };
        connection
            .prepare_cached(sql)?
            .query_row([id], |row| {
                Ok(Self {
                    node: row.get(0)?,
                    subject: SubjectId(row.get(1)?),
                    agent: row.get::<_, Option<i64>>(2)?.map(AgentId),
                })
            })
            .optional()
    }

    /// The authorities it describes.
    pub(crate) fn halves(self) -> impl Iterator<Item = LinkedAuthority> {
        std::iter::once(LinkedAuthority::Subject(self.subject))
            .chain(self.agent.map(LinkedAuthority::Agent))
    }

    /// The half that is not `authority`.
    pub(crate) fn other_half(self, authority: LinkedAuthority) -> Option<LinkedAuthority> {
        self.halves().find(|half| *half != authority)
    }
}

/// Whether `authority` is as its record says: no one changed it since. `None` without one.
pub(crate) fn in_step(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<bool>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "SELECT n.agent_version = a.row_version FROM authority_nodes n
             JOIN agents a ON a.id = n.agent_id WHERE n.agent_id = ?1",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT n.subject_version = s.row_version FROM authority_nodes n
             JOIN subjects s ON s.id = n.subject_id WHERE n.subject_id = ?1",
            id.0,
        ),
    };
    connection
        .prepare_cached(sql)?
        .query_row([id], |row| row.get(0))
        .optional()
}

/// Its record goes on saying what `authority` is, at the version it has now: a merge, or
/// undoing one, changes nothing the record says (item 73).
pub(crate) fn keep_in_step(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<()> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "UPDATE authority_nodes SET agent_version =
                 (SELECT row_version FROM agents WHERE id = ?1) WHERE agent_id = ?1",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "UPDATE authority_nodes SET subject_version =
                 (SELECT row_version FROM subjects WHERE id = ?1) WHERE subject_id = ?1",
            id.0,
        ),
    };
    connection.prepare_cached(sql)?.execute([id])?;
    Ok(())
}

const KEY: &str = "SELECT origin, agency, external_id FROM authority_nodes WHERE id = ?1";

fn key_of(connection: &Connection, node: i64) -> rusqlite::Result<Key> {
    connection.prepare_cached(KEY)?.query_row([node], |row| {
        Ok(Key {
            origin: row.get(0)?,
            agency: row.get(1)?,
            number: row.get(2)?,
        })
    })
}

/// The record a key names now, the one it went into when it was set aside.
fn named(connection: &Connection, key: &Key) -> rusqlite::Result<Option<i64>> {
    connection
        .prepare_cached(
            "SELECT node FROM authority_record_keys
             WHERE origin = ?1 AND agency = ?2 AND external_id = ?3",
        )?
        .query_row(params![key.origin, key.agency, key.number], |row| {
            row.get(0)
        })
        .optional()
}

fn relations(
    connection: &Connection,
    sql: &'static str,
    node: i64,
) -> rusqlite::Result<Vec<Relation>> {
    connection
        .prepare_cached(sql)?
        .query_map([node], |row| {
            Ok(Relation {
                other: Key {
                    origin: row.get(0)?,
                    agency: row.get(1)?,
                    number: row.get(2)?,
                },
                position: row.get(3)?,
                kind: row.get(4)?,
                form: row.get(5)?,
            })
        })?
        .collect()
}

const LED_TO: &str = "SELECT n.origin, n.agency, n.external_id, r.position, r.kind, r.form
    FROM authority_relations r JOIN authority_nodes n ON n.id = r.target
    WHERE r.source = ?1 ORDER BY r.position";

const LED_HERE: &str = "SELECT n.origin, n.agency, n.external_id, r.position, r.kind, r.form
    FROM authority_relations r JOIN authority_nodes n ON n.id = r.source
    WHERE r.target = ?1 AND r.source <> ?1 ORDER BY r.source, r.position";

/// What a record gives to the one kept, for the authorities it described (item 72).
struct Said {
    identifiers: Vec<elzevir_app::catalog::AuthorityLink>,
    variants: Vec<String>,
    notes: Vec<AuthorityNote>,
}

fn headings(connection: &Connection, node: i64) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT heading FROM authority_variants WHERE node_id = ?1 ORDER BY position",
        )?
        .query_map([node], |row| row.get(0))?
        .collect()
}

/// `note` as the library may write it: one too long goes as several, cut between words.
fn written(note: &AuthorityNote) -> Vec<AuthorityNote> {
    let mut parts = Vec::new();
    let mut rest = note.text.trim();
    while let Some((limit, _)) = rest.char_indices().nth(MAX_NOTE_CHARS) {
        let (head, _) = rest.split_at(limit);
        let at = head
            .rfind(char::is_whitespace)
            .filter(|at| *at > 0)
            .unwrap_or(limit);
        let (part, after) = rest.split_at(at);
        parts.push(part.trim_end().to_owned());
        rest = after.trim_start();
    }
    if !rest.is_empty() {
        parts.push(rest.to_owned());
    }
    parts
        .into_iter()
        .map(|text| AuthorityNote {
            kind: note.kind,
            text,
        })
        .collect()
}

fn said(connection: &Connection, gone: Record, kept: Record) -> rusqlite::Result<Said> {
    let held = headings(connection, kept.node)?;
    let held_notes = authority_notes::of_record(connection, kept.node)?;
    Ok(Said {
        identifiers: authority_own_identifiers::of(
            connection,
            LinkedAuthority::Subject(gone.subject),
        )?,
        variants: headings(connection, gone.node)?
            .into_iter()
            .filter(|heading| !held.contains(heading))
            .collect(),
        notes: authority_notes::of_record(connection, gone.node)?
            .into_iter()
            .filter(|note| !held_notes.contains(note))
            .flat_map(|note| written(&note))
            .collect(),
    })
}

/// Sets `gone` aside for `kept`, and makes what it says what the library says of the
/// authorities it described, which the merge then moves. The row that keeps it is returned.
pub(crate) fn set_aside(
    connection: &Connection,
    gone: Record,
    kept: Record,
) -> Result<i64, crate::StoreError> {
    let said = said(connection, gone, kept)?;
    // What the library itself wrote of it, read while the record still joins its two halves.
    let notes = authority_notes::of(connection, LinkedAuthority::Subject(gone.subject))?;
    let key = key_of(connection, gone.node)?;
    let (heading_use, projection, changed) = connection.query_row(
        "SELECT n.heading_use, n.projection, nullif(n.subject_version, s.row_version),
                nullif(n.agent_version, a.row_version)
         FROM authority_nodes n JOIN subjects s ON s.id = n.subject_id
         LEFT JOIN agents a ON a.id = n.agent_id WHERE n.id = ?1",
        [gone.node],
        |row| {
            let changed = (row.get(2)?, row.get(3)?);
            Ok((row.get(0)?, row.get::<_, String>(1)?, changed))
        },
    )?;
    let mut parts = Vec::with_capacity(PARTS.len());
    for part in &PARTS {
        let rows: String = connection.query_row(part.read, [gone.node], |row| row.get(0))?;
        parts.push((part.table.to_owned(), rows));
    }
    let content = Content {
        node: gone.node,
        heading_use,
        changed,
        parts,
        led_to: relations(connection, LED_TO, gone.node)?,
        led_here: relations(connection, LED_HERE, gone.node)?,
        given: lead_to_kept(connection, gone.node, kept.node)?,
        aside: connection
            .prepare_cached("SELECT id FROM authority_records_aside WHERE kept = ?1 ORDER BY id")?
            .query_map([gone.node], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
    };
    connection.execute(
        "UPDATE authority_records_aside SET kept = ?2 WHERE kept = ?1",
        params![gone.node, kept.node],
    )?;
    remove(connection, gone.node)?;
    connection.execute(
        "INSERT INTO authority_records_aside
             (origin, agency, external_id, projection, kept, content)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            key.origin,
            key.agency,
            key.number,
            projection,
            kept.node,
            serde_json::to_string(&content)?
        ],
    )?;
    let row = connection.last_insert_rowid();
    for half in gone.halves() {
        give(connection, half, &said, &notes)?;
    }
    Ok(row)
}

/// Writes what the record said as the library's own of `half`, which has no record now.
fn give(
    connection: &Connection,
    half: LinkedAuthority,
    said: &Said,
    notes: &[AuthorityNote],
) -> rusqlite::Result<()> {
    authority_own_identifiers::write(connection, half, &said.identifiers)?;
    let mut all = notes.to_vec();
    all.extend(
        said.notes
            .iter()
            .filter(|note| !notes.contains(note))
            .cloned(),
    );
    authority_notes::write(connection, half, &all)?;
    let (next, add, id) = match half {
        LinkedAuthority::Agent(id) => (
            "SELECT coalesce(max(position) + 1, 0) FROM agent_variants WHERE agent_id = ?1",
            "INSERT INTO agent_variants (agent_id, position, heading)
             SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                 SELECT 1 FROM agent_variants WHERE agent_id = ?1 AND heading = ?3)",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT coalesce(max(position) + 1, 0) FROM subject_variants WHERE subject_id = ?1",
            "INSERT INTO subject_variants (subject_id, position, heading)
             SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                 SELECT 1 FROM subject_variants WHERE subject_id = ?1 AND heading = ?3)",
            id.0,
        ),
    };
    for heading in &said.variants {
        let position: i64 = connection
            .prepare_cached(next)?
            .query_row([id], |row| row.get(0))?;
        connection
            .prepare_cached(add)?
            .execute(params![id, position, heading])?;
    }
    Ok(())
}

/// The relations of `gone` are those of `kept`, and who led to the first leads to the
/// second, without one to itself and without repeating one. The places, in `kept`, of the
/// ones it got.
fn lead_to_kept(connection: &Connection, gone: i64, kept: i64) -> rusqlite::Result<Vec<i64>> {
    // From the other records.
    connection.execute(
        "DELETE FROM authority_relations AS r WHERE r.target = ?1 AND (r.source = ?2
             OR EXISTS (SELECT 1 FROM authority_relations held
                        WHERE held.source = r.source AND held.target = ?2
                          AND held.kind = r.kind))",
        params![gone, kept],
    )?;
    connection.execute(
        "UPDATE authority_relations SET target = ?2 WHERE target = ?1",
        params![gone, kept],
    )?;
    // To them.
    connection.execute(
        "DELETE FROM authority_relations AS r WHERE r.source = ?1 AND (r.target = ?2
             OR EXISTS (SELECT 1 FROM authority_relations held
                        WHERE held.source = ?2 AND held.target = r.target
                          AND held.kind = r.kind))",
        params![gone, kept],
    )?;
    let first: i64 = connection.query_row(
        "SELECT coalesce(max(position) + 1, 0) FROM authority_relations WHERE source = ?1",
        [kept],
        |row| row.get(0),
    )?;
    let moved: Vec<i64> = connection
        .prepare_cached(
            "SELECT position FROM authority_relations WHERE source = ?1 ORDER BY position",
        )?
        .query_map([gone], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut given = Vec::with_capacity(moved.len());
    for (position, place) in moved.into_iter().zip(first..) {
        connection
            .prepare_cached(
                "UPDATE authority_relations SET source = ?3, position = ?4
                 WHERE source = ?1 AND position = ?2",
            )?
            .execute(params![gone, position, kept, place])?;
        given.push(place);
    }
    Ok(given)
}

/// Deletes the record `node` with what it says; its original stays.
pub(crate) fn remove(connection: &Connection, node: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM authority_relations WHERE source = ?1 OR target = ?1",
        [node],
    )?;
    connection.execute(
        "DELETE FROM authority_records_aside WHERE kept = ?1",
        [node],
    )?;
    for part in &PARTS {
        connection.execute(part.clear, [node])?;
    }
    connection.execute("DELETE FROM authority_nodes WHERE id = ?1", [node])?;
    Ok(())
}

/// The record the row `aside` keeps describes `subject` and `agent` again, each with its
/// version (item 74).
pub(crate) fn bring_back(
    connection: &Connection,
    aside: i64,
    subject: (SubjectId, i64),
    agent: Option<(AgentId, i64)>,
) -> Result<(), crate::StoreError> {
    let (key, projection, kept, text) = connection.query_row(
        "SELECT origin, agency, external_id, projection, kept, content
         FROM authority_records_aside WHERE id = ?1",
        [aside],
        |row| {
            let key = Key {
                origin: row.get(0)?,
                agency: row.get(1)?,
                number: row.get(2)?,
            };
            let projection: String = row.get(3)?;
            Ok((
                key,
                projection,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
            ))
        },
    )?;
    let content: Content = serde_json::from_str(&text)?;
    connection.execute("DELETE FROM authority_records_aside WHERE id = ?1", [aside])?;
    connection.execute(
        "INSERT INTO authority_nodes
             (id, origin, agency, external_id, subject_id, agent_id, projection,
              subject_version, agent_version, heading_use)
         SELECT iif(EXISTS (SELECT 1 FROM authority_nodes WHERE id = ?1), NULL, ?1),
                ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10",
        params![
            content.node,
            key.origin,
            key.agency,
            key.number,
            subject.0.0,
            agent.map(|(id, _)| id.0),
            projection,
            content.changed.0.unwrap_or(subject.1),
            agent.map(|(_, version)| content.changed.1.unwrap_or(version)),
            content.heading_use
        ],
    )?;
    let node = connection.last_insert_rowid();
    for part in &PARTS {
        if let Some((_, rows)) = content.parts.iter().find(|(table, _)| table == part.table) {
            connection.execute(part.write, params![node, rows])?;
        }
    }
    for earlier in &content.aside {
        connection.execute(
            "UPDATE authority_records_aside SET kept = ?2 WHERE id = ?1",
            params![earlier, node],
        )?;
    }
    relations_back(connection, &content, node, kept).map_err(crate::StoreError::from)
}

/// The relations the record and the others had of each other, again.
fn relations_back(
    connection: &Connection,
    content: &Content,
    node: i64,
    kept: i64,
) -> rusqlite::Result<()> {
    for place in &content.given {
        connection.execute(
            "DELETE FROM authority_relations WHERE source = ?1 AND position = ?2",
            params![kept, place],
        )?;
    }
    let mut add = connection.prepare_cached(
        "INSERT OR REPLACE INTO authority_relations (source, position, target, kind, form)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for relation in &content.led_to {
        if let Some(other) = named(connection, &relation.other)?.filter(|other| *other != node) {
            add.execute(params![
                node,
                relation.position,
                other,
                relation.kind,
                relation.form
            ])?;
        }
    }
    for relation in &content.led_here {
        // One set aside since keeps its own relations, which its key leads here.
        let source: Option<i64> = connection
            .prepare_cached(
                "SELECT id FROM authority_nodes
                 WHERE origin = ?1 AND agency = ?2 AND external_id = ?3",
            )?
            .query_row(
                params![
                    relation.other.origin,
                    relation.other.agency,
                    relation.other.number
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(source) = source {
            add.execute(params![
                source,
                relation.position,
                node,
                relation.kind,
                relation.form
            ])?;
        }
    }
    Ok(())
}

/// What the merge of `pair` does to their records, when both have one (item 75).
pub(crate) fn two_records(
    connection: &Connection,
    pair: MergedPair,
) -> rusqlite::Result<Option<TwoRecords>> {
    let (from, into) = (pair.from(), pair.into());
    let (Some(gone), Some(stays)) = (Record::of(connection, from)?, Record::of(connection, into)?)
    else {
        return Ok(None);
    };
    let kinds = |record: Record| -> rusqlite::Result<(i64, Option<i64>)> {
        connection
            .prepare_cached(
                "SELECT s.kind, a.kind FROM authority_nodes n JOIN subjects s ON s.id = n.subject_id
                 LEFT JOIN agents a ON a.id = n.agent_id WHERE n.id = ?1",
            )?
            .query_row([record.node], |row| Ok((row.get(0)?, row.get(1)?)))
    };
    let works = match gone.other_half(from) {
        Some(other) => crate::authority_impact::works(connection, other, ImpactScope::Merge)?,
        None => 0,
    };
    Ok(Some(TwoRecords {
        other_works: works,
        same_class: kinds(gone)? == kinds(stays)?,
    }))
}

/// Whether another record leads to `node`.
pub(crate) fn led_here(connection: &Connection, node: i64) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM authority_relations WHERE target = ?1 AND source <> ?1)",
        )?
        .query_row([node], |row| row.get(0))
}

#[cfg(test)]
mod tests {
    use elzevir_app::authority_page::{AuthorityNote, MAX_NOTE_CHARS};
    use elzevir_domain::authority_note::AuthorityNoteKind;
    use rusqlite::Connection;

    use super::{PARTS, written};

    #[test]
    fn a_long_note_goes_as_several_and_loses_no_word() {
        let text = "palavra ".repeat(600);
        let parts = written(&AuthorityNote {
            kind: AuthorityNoteKind::Biography,
            text: text.clone(),
        });
        assert!(parts.len() > 1);
        assert!(
            parts
                .iter()
                .all(|part| part.text.chars().count() <= MAX_NOTE_CHARS)
        );
        let again: Vec<&str> = parts
            .iter()
            .flat_map(|part| part.text.split_whitespace())
            .collect();
        assert_eq!(again, text.split_whitespace().collect::<Vec<_>>());
    }

    /// A table that describes a record and is not here would stop the merge or be lost.
    #[test]
    fn every_table_that_describes_a_record_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let config = crate::StoreConfig::default();
        drop(crate::ElzevirStore::open(&path, &config, crate::ElzevirHandler).unwrap());
        let connection = Connection::open(&path).unwrap();
        let mut found: Vec<(String, String)> = connection
            .prepare(
                "SELECT m.name, f.\"from\" FROM sqlite_schema m, pragma_foreign_key_list(m.name) f
                 WHERE m.type = 'table' AND f.\"table\" = 'authority_nodes' ORDER BY 1, 2",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        found.retain(|(table, _)| {
            !matches!(
                table.as_str(),
                "authority_relations" | "authority_records_aside"
            )
        });
        let mut kept: Vec<(String, String)> = PARTS
            .iter()
            .map(|part| (part.table.to_owned(), "node_id".to_owned()))
            .collect();
        kept.sort();
        assert_eq!(found, kept);
        for part in &PARTS {
            let columns: i64 = connection
                .query_row(
                    "SELECT count(*) FROM pragma_table_info(?1)",
                    [part.table],
                    |row| row.get(0),
                )
                .unwrap();
            let written = part.write.matches("value ->>").count();
            assert_eq!(
                usize::try_from(columns).unwrap(),
                written + 1,
                "{}",
                part.table
            );
        }
    }
}
