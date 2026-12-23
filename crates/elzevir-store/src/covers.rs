// SPDX-License-Identifier: GPL-3.0-or-later
//! The covers of Instances on SQLite (docs/specs/catalog/covers.md, items 1 to 8).

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::cover_lookup::CoverLink;
use elzevir_app::cover_lookup::search::choices::ChoiceRecord;
use elzevir_app::cover_sketch::CoverSketch;
use elzevir_app::covers::{
    ArchiveIdentifier, CoverCommand, CoverError, CoverFile, CoverFormat, CoverId, CoverLibrary,
    CoverOutput, CoverRefusal, CoverSize, CoverSource, CoverSummary, CoverTally, MAX_COVERS,
    PreparedCover, ShownCover,
};
use elzevir_app::opac_rules::Hiding;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// A refusal of a cover command.
const fn refused(refusal: CoverRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Cover(refusal))
}

/// Applies a cover command in the writer's transaction.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CoverCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let output = match command {
        CoverCommand::Add {
            instance,
            cover,
            source,
            first,
            author,
            at,
        } => {
            let mut order = order(connection, *instance).map_err(StoreError::from)?;
            if order.len() >= MAX_COVERS {
                return Err(refused(CoverRefusal::Full));
            }
            let id = add(connection, *instance, cover, source.clone(), *author, *at)?;
            if *first {
                order.insert(0, id);
            } else {
                order.push(id);
            }
            settle(connection, *instance, &order).map_err(StoreError::from)?;
            CoverOutput::Added(id)
        }
        CoverCommand::Remove { instance, cover } => {
            let mut order = order(connection, *instance).map_err(StoreError::from)?;
            order.remove(position_of(&order, *cover)?);
            // A cover from an outside source does not come back for the same ISBN, nor
            // for the same values searched without one (covers.md, items 20 and 30).
            for blocked in [
                "UPDATE cover_lookups SET blocked = 1 WHERE instance_id = ?1
                   AND EXISTS (SELECT 1 FROM covers WHERE id = ?2 AND source <> 'local')",
                "UPDATE cover_searches SET blocked = 1 WHERE instance_id = ?1
                   AND EXISTS (SELECT 1 FROM covers WHERE id = ?2 AND source <> 'local')",
            ] {
                connection
                    .execute(blocked, params![instance.0, cover.0])
                    .map_err(StoreError::from)?;
            }
            connection
                .execute("DELETE FROM covers WHERE id = ?1", params![cover.0])
                .map_err(StoreError::from)?;
            settle(connection, *instance, &order).map_err(StoreError::from)?;
            CoverOutput::Changed
        }
        CoverCommand::MakeMain { instance, cover } => {
            let mut order = order(connection, *instance).map_err(StoreError::from)?;
            order.remove(position_of(&order, *cover)?);
            order.insert(0, *cover);
            settle(connection, *instance, &order).map_err(StoreError::from)?;
            CoverOutput::Changed
        }
        CoverCommand::RemoveLink { instance } => {
            let removed = connection
                .execute(
                    "DELETE FROM cover_links WHERE instance_id = ?1",
                    params![instance.0],
                )
                .map_err(StoreError::from)?;
            if removed == 0 {
                return Err(refused(CoverRefusal::UnknownCover));
            }
            // The address does not come back for the same ISBN (covers.md, item 24).
            connection
                .execute(
                    "UPDATE cover_lookups SET blocked = 1 WHERE instance_id = ?1",
                    params![instance.0],
                )
                .map_err(StoreError::from)?;
            bump(connection, *instance).map_err(StoreError::from)?;
            CoverOutput::Changed
        }
        CoverCommand::Looked { results, at } => CoverOutput::Looked {
            kept: crate::cover_lookups::keep(connection, results, *at)?,
        },
        CoverCommand::Searched { results, at } => CoverOutput::Looked {
            kept: crate::cover_searches::keep(connection, results, *at)?,
        },
        CoverCommand::MigrateKoha { batch, at } => {
            CoverOutput::KohaMigrated(crate::koha_covers::migrate(connection, batch, *at)?)
        }
    };
    Ok(WriteOutput::Cover(output))
}

/// Gives the covers of `instance` the order `order` and a new version to the Instance,
/// since the OPAC's cache of the record is keyed by its version (covers.md, item 7).
pub(crate) fn settle(
    connection: &Connection,
    instance: InstanceId,
    order: &[CoverId],
) -> rusqlite::Result<()> {
    renumber(connection, instance, order)?;
    bump(connection, instance)
}

/// A new version for `instance`, so the OPAC's cache shows its new cover.
pub(crate) fn bump(connection: &Connection, instance: InstanceId) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE instances SET row_version = row_version + 1 WHERE id = ?1",
        params![instance.0],
    )?;
    Ok(())
}

/// Where `cover` stands in `order`, or the refusal for a cover not among them.
fn position_of(order: &[CoverId], cover: CoverId) -> Result<usize, CommandFailed<WriteRefusal>> {
    order
        .iter()
        .position(|kept| *kept == cover)
        .ok_or_else(|| refused(CoverRefusal::UnknownCover))
}

/// The covers of `instance` in their order; an Instance that does not exist is refused.
pub(crate) fn order(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Vec<CoverId>> {
    connection
        .prepare("SELECT id FROM covers WHERE instance_id = ?1 ORDER BY position")?
        .query_map(params![instance.0], |row| row.get(0).map(CoverId))?
        .collect()
}

/// Keeps `cover` after the others; [`renumber`] then puts it in its place.
pub(crate) fn add(
    connection: &Connection,
    instance: InstanceId,
    cover: &PreparedCover,
    source: CoverSource,
    author: Option<StaffId>,
    at: Timestamp,
) -> Result<CoverId, CommandFailed<WriteRefusal>> {
    let exists: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ?1)",
            params![instance.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if !exists {
        return Err(refused(CoverRefusal::UnknownInstance));
    }
    let (source, number, identifier) = match source {
        CoverSource::Local => ("local", None, None),
        CoverSource::OpenLibrary { cover_number } => ("open_library", Some(cover_number), None),
        CoverSource::InternetArchive { identifier } => {
            ("internet_archive", None, Some(String::from(identifier)))
        }
    };
    // A kept cover always comes before an outside address, which is then dropped
    // (covers.md, edge case 20).
    connection
        .execute(
            "DELETE FROM cover_links WHERE instance_id = ?1",
            params![instance.0],
        )
        .map_err(StoreError::from)?;
    let (image, thumbnail) = (cover.image(), cover.thumbnail());
    connection
        .execute(
            "INSERT INTO covers (instance_id, position, source, open_library_number, media_type,
                 image, image_width, image_height, thumbnail, thumbnail_width,
                 thumbnail_height, added_by, added_at, sketch, archive_identifier)
             VALUES (?1, (SELECT coalesce(max(position), 0) + 1 FROM covers
                          WHERE instance_id = ?1),
                     ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                instance.0,
                source,
                number,
                cover.format().media_type(),
                image.bytes,
                image.width,
                image.height,
                thumbnail.bytes,
                thumbnail.width,
                thumbnail.height,
                author.map(|author| author.0),
                at.as_second(),
                cover.sketch().as_str(),
                identifier
            ],
        )
        .map_err(StoreError::from)?;
    Ok(CoverId(connection.last_insert_rowid()))
}

/// Numbers the covers of `instance` again, in their order, after some left it.
pub(crate) fn close_gaps(connection: &Connection, instance: InstanceId) -> rusqlite::Result<()> {
    let order = connection
        .prepare_cached("SELECT id FROM covers WHERE instance_id = ?1 ORDER BY position")?
        .query_map(params![instance.0], |row| row.get(0).map(CoverId))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    renumber(connection, instance, &order)
}

/// Gives the covers of `instance` the positions 1, 2, … of `order`. The positions are
/// turned negative first, since `(instance_id, position)` is unique at every row.
fn renumber(
    connection: &Connection,
    instance: InstanceId,
    order: &[CoverId],
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE covers SET position = -position WHERE instance_id = ?1",
        params![instance.0],
    )?;
    let mut statement = connection.prepare("UPDATE covers SET position = ?1 WHERE id = ?2")?;
    for (position, cover) in (1_i64..).zip(order) {
        statement.execute(params![position, cover.0])?;
    }
    Ok(())
}

/// The cover's source from its columns.
fn source(
    name: &str,
    number: Option<i64>,
    identifier: Option<&str>,
) -> rusqlite::Result<CoverSource> {
    match (name, number, identifier.and_then(ArchiveIdentifier::parse)) {
        ("local", None, None) => Ok(CoverSource::Local),
        ("open_library", Some(cover_number), None) => Ok(CoverSource::OpenLibrary { cover_number }),
        ("internet_archive", None, Some(identifier)) => {
            Ok(CoverSource::InternetArchive { identifier })
        }
        _ => Err(rusqlite::Error::FromSqlConversionFailure(
            3,
            Type::Text,
            format!("unexpected cover source `{name}`").into(),
        )),
    }
}

/// The cover format from its media type.
fn format(media_type: &str) -> rusqlite::Result<CoverFormat> {
    CoverFormat::from_media_type(media_type).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            Type::Text,
            format!("unexpected media type `{media_type}`").into(),
        )
    })
}

fn unavailable(error: &rusqlite::Error) -> CoverError {
    CoverError::Unavailable(error.to_string())
}

impl CoverLibrary for ElzevirStore {
    fn covers(&self, instance: InstanceId) -> Result<Vec<CoverSummary>, CoverError> {
        self.readers()
            .read(|c| {
                c.prepare(
                    "SELECT id, source, open_library_number, image_width, image_height, sketch,
                            archive_identifier
                     FROM covers WHERE instance_id = ?1 ORDER BY position",
                )?
                .query_map(params![instance.0], |row| {
                    let name: String = row.get(1)?;
                    Ok(CoverSummary {
                        id: CoverId(row.get(0)?),
                        source: source(
                            &name,
                            row.get(2)?,
                            row.get::<_, Option<String>>(6)?.as_deref(),
                        )?,
                        width: row.get(3)?,
                        height: row.get(4)?,
                        sketch: stored_sketch(row.get(5)?),
                    })
                })?
                .collect()
            })
            .map_err(|error| unavailable(&error))
    }

    fn link(&self, instance: InstanceId) -> Result<Option<CoverLink>, CoverError> {
        self.readers()
            .read(|c| {
                let kept = c
                    .query_row(
                        "SELECT source, address, sketch FROM cover_links WHERE instance_id = ?1",
                        params![instance.0],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, Option<String>>(2)?,
                            ))
                        },
                    )
                    .optional()?;
                Ok(kept.and_then(|(source, address, sketch)| {
                    Some(CoverLink::stored(&source, &address)?.with_sketch(stored_sketch(sketch)))
                }))
            })
            .map_err(|error| unavailable(&error))
    }

    fn choice_record(&self, instance: InstanceId) -> Result<Option<ChoiceRecord>, CoverError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT instances.title,
                            (SELECT agents.heading FROM contributions
                             JOIN agents ON agents.id = contributions.agent_id
                             WHERE contributions.work_id = instances.work_id
                               AND contributions.is_primary = 1
                             ORDER BY contributions.position LIMIT 1),
                            instances.publisher, instances.date
                     FROM instances WHERE instances.id = ?1",
                    params![instance.0],
                    |row| {
                        Ok(ChoiceRecord {
                            instance,
                            title: row.get(0)?,
                            author: row.get(1)?,
                            publisher: row.get(2)?,
                            date: row.get(3)?,
                        })
                    },
                )
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn tally(&self) -> Result<CoverTally, CoverError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FILTER (WHERE shown = 'local'),
                            count(*) FILTER (WHERE shown = 'open_library'),
                            count(*) FILTER (WHERE shown = 'internet_archive'),
                            count(*) FILTER (WHERE shown = 'google'),
                            count(*) FILTER (WHERE shown = 'amazon'),
                            count(*) FILTER (WHERE shown IS NULL)
                     FROM (SELECT coalesce(
                               (SELECT source FROM covers
                                WHERE instance_id = instances.id AND position = 1),
                               (SELECT source FROM cover_links
                                WHERE instance_id = instances.id)) AS shown
                           FROM instances)",
                    [],
                    |row| {
                        let count = |column: usize| {
                            // A count is never negative.
                            row.get::<_, i64>(column)
                                .map(|count| u64::try_from(count).unwrap_or(0))
                        };
                        Ok(CoverTally {
                            local: count(0)?,
                            open_library: count(1)?,
                            internet_archive: count(2)?,
                            google: count(3)?,
                            amazon: count(4)?,
                            without: count(5)?,
                        })
                    },
                )
            })
            .map_err(|error| unavailable(&error))
    }

    fn main_covers(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, ShownCover>, CoverError> {
        if instances.is_empty() {
            return Ok(BTreeMap::new());
        }
        // One placeholder per Instance: the values are still bound as parameters. A kept
        // main cover comes before an address (covers.md, item 27).
        let placeholders = vec!["?"; instances.len()].join(", ");
        let sql = format!(
            "SELECT instance_id, id, NULL, NULL, sketch FROM covers
             WHERE position = 1 AND instance_id IN ({placeholders})
             UNION ALL
             SELECT instance_id, NULL, source, address, sketch FROM cover_links
             WHERE instance_id IN ({placeholders})
               AND NOT EXISTS (SELECT 1 FROM covers
                               WHERE covers.instance_id = cover_links.instance_id)"
        );
        let ids = instances.iter().chain(instances).map(|id| id.0);
        self.readers()
            .read(|c| {
                let rows = c
                    .prepare(&sql)?
                    .query_map(rusqlite::params_from_iter(ids), |row| {
                        Ok((
                            InstanceId(row.get(0)?),
                            row.get::<_, Option<i64>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            stored_sketch(row.get(4)?),
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows
                    .into_iter()
                    .filter_map(|(instance, cover, source, address, sketch)| {
                        let shown = match (cover, source, address) {
                            (Some(cover), _, _) => ShownCover::Kept(CoverId(cover), sketch),
                            // An address the rules no longer take is not shown.
                            (None, Some(source), Some(address)) => ShownCover::Outside(
                                CoverLink::stored(&source, &address)?.with_sketch(sketch),
                            ),
                            _ => return None,
                        };
                        Some((instance, shown))
                    })
                    .collect())
            })
            .map_err(|error| unavailable(&error))
    }

    fn file(
        &self,
        cover: CoverId,
        size: CoverSize,
    ) -> Result<Option<(CoverFile, Option<Hiding>)>, CoverError> {
        let sql = match size {
            CoverSize::Image => {
                "SELECT covers.media_type, covers.image, instances.opac_hidden,
                        EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id)
                 FROM covers JOIN instances ON instances.id = covers.instance_id
                 WHERE covers.id = ?1"
            }
            CoverSize::Thumbnail => {
                "SELECT covers.media_type, covers.thumbnail, instances.opac_hidden,
                        EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id)
                 FROM covers JOIN instances ON instances.id = covers.instance_id
                 WHERE covers.id = ?1"
            }
        };
        self.readers()
            .read(|c| {
                c.query_row(sql, params![cover.0], |row| {
                    let media_type: String = row.get(0)?;
                    Ok((
                        CoverFile {
                            format: format(&media_type)?,
                            bytes: row.get(1)?,
                        },
                        Hiding::of(row.get(2)?, row.get(3)?),
                    ))
                })
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn change(&self, actor: StaffId, command: CoverCommand) -> Result<CoverOutput, CoverError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Cover(command))
            .map_err(|error| match error {
                SubmitError::Busy => CoverError::Busy,
                SubmitError::Closed => CoverError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Cover(output)) => Ok(output),
            Ok(_) => Err(CoverError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Cover(refusal))) => {
                Err(CoverError::Refused(refusal))
            }
            Err(failure) => Err(CoverError::Unavailable(failure.to_string())),
        }
    }
}

/// The sketch a row kept, checked again; one the rules no longer take is left out.
fn stored_sketch(text: Option<String>) -> Option<CoverSketch> {
    text.and_then(|text| CoverSketch::try_from(text).ok())
}
