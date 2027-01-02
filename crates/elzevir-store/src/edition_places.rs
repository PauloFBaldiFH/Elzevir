// SPDX-License-Identifier: GPL-3.0-or-later
//! The places of publication of one edition: `bf:place` of its `bf:Publication`, beside the
//! text of the book (docs/specs/catalog/authorities.md, items 99 to 101).

use elzevir_app::catalog::{AuthorityLink, CatalogRefusal, NewSubject};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::SubjectImage;
use elzevir_domain::catalog::{InstanceId, SubjectId, SubjectKind, WorkId};
use rusqlite::{Connection, params};

use crate::cached::CachedStatements;
use crate::catalog::{
    HeadingSource, ReadFailure, insert_links, name_parts_of_column, refused, subdivisions_of_column,
};
use crate::edition_contributions::{belongs, identifiers, new_version};
use crate::{CommandFailed, StoreError, WriteTx};

/// Links `place` to `edition`, an Instance of `work`, after its others; the new version of
/// the record. What the Instance says of its publication stays as typed (item 99).
pub(crate) fn link(
    tx: &WriteTx<'_>,
    work: WorkId,
    edition: InstanceId,
    place: &NewSubject,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    belongs(connection, edition, work)?;
    crate::cataloging_rules::check(tx, Some(work.0), &[], std::slice::from_ref(place))?;
    let subject = crate::catalog::subject_of(connection, place, HeadingSource::Catalog)?;
    let (linked, position): (bool, i64) = connection
        .query_row_cached(
            "SELECT coalesce(max(subject_id = ?2), 0), coalesce(max(position) + 1, 0)
             FROM instance_places WHERE instance_id = ?1",
            params![edition.0, subject],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(StoreError::from)?;
    if linked {
        return Err(refused(CatalogRefusal::AlreadyLinked(
            place.heading.clone(),
        )));
    }
    insert(connection, (edition, position), subject, &place.identifiers)?;
    Ok(new_version(tx, edition)?)
}

/// Writes one link, with its identifiers.
pub(crate) fn insert(
    connection: &Connection,
    (edition, position): (InstanceId, i64),
    subject: i64,
    identifiers: &[AuthorityLink],
) -> Result<(), StoreError> {
    connection.execute_cached(
        "INSERT INTO instance_places (instance_id, position, subject_id) VALUES (?1, ?2, ?3)",
        params![edition.0, position, subject],
    )?;
    insert_links(
        connection,
        "INSERT INTO instance_place_identifiers (instance_id, place, position, kind, value)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        edition.0,
        position,
        identifiers,
    )?;
    Ok(())
}

/// Takes every place of `edition` away.
pub(crate) fn clear(connection: &Connection, edition: InstanceId) -> Result<(), StoreError> {
    connection.execute_cached(
        "DELETE FROM instance_places WHERE instance_id = ?1",
        params![edition.0],
    )?;
    Ok(())
}

/// The places of `edition`, as its image keeps them.
pub(crate) fn images(
    connection: &Connection,
    edition: InstanceId,
) -> Result<Vec<SubjectImage>, ReadFailure> {
    let found = connection
        .prepare_cached(
            "SELECT p.position, s.id, s.kind, s.heading, t.code, s.subdivisions, s.name_parts,
                    s.identity, s.uncontrolled
             FROM instance_places p JOIN subjects s ON s.id = p.subject_id
             LEFT JOIN terms t ON t.id = s.thesaurus
             WHERE p.instance_id = ?1 ORDER BY p.position",
        )?
        .query_map(params![edition.0], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, u8>(2)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                SubjectImage {
                    id: SubjectId(row.get(1)?),
                    kind: SubjectKind::Place,
                    heading: row.get(3)?,
                    thesaurus: row.get(4)?,
                    subdivisions: Vec::new(),
                    name_parts: Vec::new(),
                    identity: row.get(7)?,
                    uncontrolled: row.get(8)?,
                    identifiers: Vec::new(),
                },
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    found
        .into_iter()
        .map(|(position, code, subdivisions, parts, mut place)| {
            place.kind = SubjectKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                what: "subject kind",
                code,
            })?;
            place.subdivisions = subdivisions_of_column(&subdivisions)?;
            place.name_parts = name_parts_of_column(&parts)?;
            place.identifiers = identifiers(
                connection,
                "SELECT kind, value FROM instance_place_identifiers
                 WHERE instance_id = ?1 AND place = ?2 ORDER BY position",
                edition,
                position,
            )?;
            Ok(place)
        })
        .collect()
}

/// The places of `edition`, as the exports read them.
pub(crate) fn exported(
    connection: &Connection,
    edition: InstanceId,
) -> Result<Vec<NewSubject>, ReadFailure> {
    Ok(images(connection, edition)?
        .into_iter()
        .map(|place| NewSubject {
            kind: place.kind,
            heading: place.heading,
            thesaurus: place.thesaurus,
            uncontrolled: place.uncontrolled,
            subdivisions: place.subdivisions,
            name_parts: place.name_parts,
            identifiers: place.identifiers,
            authority: None,
        })
        .collect())
}
