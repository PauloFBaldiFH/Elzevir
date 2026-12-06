// SPDX-License-Identifier: GPL-3.0-or-later
//! The local subjects (`690`) and uncontrolled index terms (`653`) of the records stored
//! before the model read them (docs/specs/catalog/local-subjects.md, item 14).

use elzevir_app::catalog::NewSubject;
use elzevir_app::marc_mapping::{source_all_subjects, source_subjects};
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::catalog::link_subjects_at;

/// Gives every stored Work the local and uncontrolled subjects of its source record (the
/// first of its Instances with one). A Work whose subjects are still those its source
/// record gave without them gets the whole list in field order; an edited Work keeps its
/// subjects and gets the missing ones it does not hold yet after them. Each Work changed
/// gets a new version and its Instances are indexed again.
pub(crate) fn backfill(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(
        "SELECT i.work_id, s.record FROM instances i
         JOIN source_records s ON s.instance_id = i.id
         WHERE i.id = (SELECT min(id) FROM instances WHERE work_id = i.work_id
                       AND id IN (SELECT instance_id FROM source_records))",
    )?;
    let found: Vec<(i64, Vec<u8>)> = sources
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (work, source) in found {
        let (Some(all), Some(before)) = (source_all_subjects(&source), source_subjects(&source))
        else {
            continue;
        };
        if all.len() == before.len() {
            continue;
        }
        let stored = crate::export::subjects(connection, work)
            .map_err(|error| StoreError::Sqlite(error.to_string()))?;
        if unchanged(&stored, &before) {
            connection.execute(
                "DELETE FROM subject_identifiers WHERE work_id = ?1",
                params![work],
            )?;
            connection.execute(
                "DELETE FROM work_subjects WHERE work_id = ?1",
                params![work],
            )?;
            link(connection, work, 0, &all)?;
        } else {
            let start = i64::try_from(stored.len()).unwrap_or(i64::MAX);
            let new = missing(&all, &before, &stored);
            if new.is_empty() {
                continue;
            }
            link(connection, work, start, &new)?;
        }
        changed(connection, work)?;
    }
    Ok(())
}

/// Whether the stored subjects are those the source record gave, the chosen links aside.
fn unchanged(stored: &[NewSubject], before: &[NewSubject]) -> bool {
    stored.len() == before.len()
        && stored.iter().zip(before).all(|(stored, before)| {
            same(stored, before) && stored.identifiers == before.identifiers
        })
}

/// The same heading, the chosen link and identifiers aside.
fn same(one: &NewSubject, other: &NewSubject) -> bool {
    one.kind == other.kind
        && one.heading == other.heading
        && one.thesaurus == other.thesaurus
        && one.uncontrolled == other.uncontrolled
        && one.subdivisions == other.subdivisions
}

/// The subjects of `all` that `before` lacks (the local and uncontrolled ones, in order)
/// and that the Work does not hold yet, so a second run adds nothing.
fn missing(all: &[NewSubject], before: &[NewSubject], stored: &[NewSubject]) -> Vec<NewSubject> {
    let mut left: Vec<&NewSubject> = before.iter().collect();
    all.iter()
        .filter(
            |subject| match left.iter().position(|old| *old == *subject) {
                Some(found) => {
                    left.remove(found);
                    false
                }
                None => !stored.iter().any(|held| same(held, subject)),
            },
        )
        .cloned()
        .collect()
}

fn link(
    connection: &Connection,
    work: i64,
    start: i64,
    subjects: &[NewSubject],
) -> Result<(), StoreError> {
    link_subjects_at(connection, work, start, subjects).map_err(|failed| match failed {
        crate::CommandFailed::Storage(error) => error,
        other => StoreError::Sqlite(other.to_string()),
    })
}

/// A new version of the Work and its Instances, so the OPAC's cache shows the change, and
/// the Instances queued for the index, as a command would queue them.
fn changed(connection: &Connection, work: i64) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE works SET row_version = row_version + 1 WHERE id = ?1",
        params![work],
    )?;
    connection.execute(
        "UPDATE instances SET row_version = row_version + 1 WHERE work_id = ?1",
        params![work],
    )?;
    connection.execute(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT (SELECT max(seq) FROM audit_log), 'catalog.reindex_instance',
                json_object('instance', id)
         FROM instances WHERE work_id = ?1 AND EXISTS (SELECT 1 FROM audit_log)",
        params![work],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::SubjectKind;

    use super::*;

    fn topic(heading: &str, thesaurus: Option<&str>, uncontrolled: bool) -> NewSubject {
        NewSubject {
            kind: SubjectKind::Topic,
            heading: heading.to_owned(),
            thesaurus: thesaurus.map(str::to_owned),
            uncontrolled,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }
    }

    #[test]
    fn the_missing_subjects_are_those_the_old_reading_left_out() {
        let before = vec![topic("Ciúme", Some("lcsh"), false)];
        let all = vec![
            topic("Ciúme", Some("lcsh"), false),
            topic("Vila Exemplo", None, true),
            topic("Coleção da casa", Some("local"), false),
        ];
        assert_eq!(missing(&all, &before, &before), all[1..].to_vec());
        assert_eq!(missing(&all, &before, &all), Vec::new());
        assert!(unchanged(&before, &before));
        assert!(!unchanged(&[topic("Ciúmes", Some("lcsh"), false)], &before));
    }
}
