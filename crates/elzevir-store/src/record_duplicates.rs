// SPDX-License-Identifier: GPL-3.0-or-later
//! Instances that share a number, and the pairs a cataloger told apart
//! (docs/specs/catalog/record-merge.md, section 11).

use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::listing::FamilyHead;
use elzevir_app::matching::MatchKey;
use elzevir_app::record_duplicates::{
    Apart, ApartRow, DuplicateRecordReader, DuplicateRecords, MAX_APART, PER_PAGE, RULES,
    RecordGroup, RecordRow, TellApart, groups,
};
use elzevir_app::record_merge::MergeRefusal;
use elzevir_domain::catalog::{HubId, InstanceId, MatchRule, WorkId};
use elzevir_domain::statement::EntityKind;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::refused;
use crate::record_bin::entity;
use crate::record_merge::standing;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

impl DuplicateRecordReader for ElzevirStore {
    fn duplicate_records(&self) -> Result<Vec<RecordGroup>, CatalogReadError> {
        // Every number of the catalog is read, which costs more than a hub page may spend, so
        // the answer is kept until a command that may change it. The last such command first:
        // one after it only makes the next call read again.
        let readers = self.readers();
        let change = readers
            .read(crate::authority_merge::last_change)
            .map_err(|error| CatalogReadError(error.to_string()))?;
        self.duplicate_records
            .get(change, || {
                readers.read(|c| shared(c).map(|input| groups(&input)))
            })
            .map_err(|error| CatalogReadError(error.to_string()))
    }

    fn told_apart(&self, page: usize) -> Result<(Vec<ApartRow>, usize), CatalogReadError> {
        self.readers()
            .read(|c| told_apart(c, page))
            .map_err(|error| CatalogReadError(error.to_string()))
    }
}

/// What the list is computed from (items 44, 45 and 48).
fn shared(connection: &Connection) -> Result<DuplicateRecords, StoreError> {
    let [books, serials] = RULES.map(MatchRule::code);
    let mut statement = connection.prepare_cached(
        "SELECT k.rule, k.key, k.instance_id
         FROM (SELECT rule, key FROM match_keys WHERE rule IN (?1, ?2)
               GROUP BY rule, key HAVING count(*) > 1) s
         JOIN match_keys k ON k.rule = s.rule AND k.key = s.key
         WHERE NOT EXISTS (SELECT 1 FROM instance_hosts h
                           JOIN match_keys o ON o.rule = k.rule AND o.key = k.key
                                            AND o.instance_id = h.host_id
                           WHERE h.part_id = k.instance_id)
           AND NOT EXISTS (SELECT 1 FROM instance_parts p
                           JOIN match_keys o ON o.rule = k.rule AND o.key = k.key
                                            AND o.instance_id = p.host_id
                           WHERE p.part_id = k.instance_id)
         ORDER BY k.rule, k.key, k.instance_id",
    )?;
    let found = statement.query_map(params![books, serials], |row| {
        Ok((row.get(0)?, row.get(1)?, InstanceId(row.get(2)?)))
    })?;
    let mut keys: Vec<(MatchKey, Vec<InstanceId>)> = Vec::new();
    for carrier in found {
        let (rule, key, instance): (u8, String, InstanceId) = carrier?;
        let rule = RULES
            .into_iter()
            .find(|known| known.code() == rule)
            .ok_or_else(|| StoreError::Sqlite(format!("match rule {rule} was not asked for")))?;
        let key = MatchKey { rule, key };
        match keys.last_mut().filter(|(last, _)| *last == key) {
            Some((_, carriers)) => carriers.push(instance),
            None => keys.push((key, vec![instance])),
        }
    }
    keys.retain(|(_, carriers)| carriers.len() > 1);
    let carriers: BTreeSet<InstanceId> = keys
        .iter()
        .flat_map(|(_, carriers)| carriers.iter().copied())
        .collect();
    Ok(DuplicateRecords {
        rows: carriers
            .into_iter()
            .map(|instance| described(connection, instance))
            .collect::<Result<_, _>>()?,
        keys,
        apart: pairs(connection)?
            .into_iter()
            .filter_map(|pair| now(connection, pair).transpose())
            .collect::<Result<_, _>>()?,
    })
}

fn described(connection: &Connection, instance: InstanceId) -> Result<RecordRow, StoreError> {
    Ok(connection.query_row_cached(
        "SELECT i.title, i.date, i.publisher,
                (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 WHERE c.work_id = i.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
                (SELECT count(*) FROM items WHERE instance_id = i.id), i.work_id, w.hub_id
         FROM instances i JOIN works w ON w.id = i.work_id WHERE i.id = ?1",
        params![instance.0],
        |row| {
            let (work, hub): (i64, Option<i64>) = (row.get(5)?, row.get(6)?);
            Ok(RecordRow {
                instance,
                title: row.get(0)?,
                family: hub.map_or(FamilyHead::Work(WorkId(work)), |hub| {
                    FamilyHead::Hub(HubId(hub))
                }),
                date: row.get(1)?,
                publisher: row.get(2)?,
                agent: row.get(3)?,
                items: u64::try_from(row.get::<_, i64>(4)?).unwrap_or_default(),
            })
        },
    )?)
}

/// The pairs told apart, the last told first, by the numbers they were told with.
fn pairs(connection: &Connection) -> Result<Vec<Apart>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT low_instance_id, high_instance_id FROM records_apart
         ORDER BY audit_seq DESC, low_instance_id, high_instance_id",
    )?;
    let pairs = statement
        .query_map([], |row| {
            Ok(Apart::new(InstanceId(row.get(0)?), InstanceId(row.get(1)?)))
        })?
        .filter_map(Result::transpose)
        .collect::<rusqlite::Result<_>>()?;
    Ok(pairs)
}

/// The two that stand for a pair now; `None` when one was merged into the other.
fn now(connection: &Connection, pair: Apart) -> Result<Option<Apart>, StoreError> {
    let [one, other] = pair.both();
    Ok(Apart::new(
        stands(connection, one)?,
        stands(connection, other)?,
    ))
}

fn stands(connection: &Connection, instance: InstanceId) -> Result<InstanceId, StoreError> {
    standing(connection, entity(EntityKind::Instance, instance.0)).map(|block| InstanceId(block.id))
}

/// Page `page` of the pairs whose two are in the catalog, and how many there are (item 47).
fn told_apart(connection: &Connection, page: usize) -> Result<(Vec<ApartRow>, usize), StoreError> {
    let skipped = page.saturating_sub(1).saturating_mul(PER_PAGE);
    let mut shown = Vec::new();
    let mut total: usize = 0;
    for pair in pairs(connection)? {
        let Some(standing) = now(connection, pair)? else {
            continue;
        };
        let [one, other] = standing.both();
        let (Some(first), Some(second)) = (title(connection, one)?, title(connection, other)?)
        else {
            continue;
        };
        if total >= skipped && shown.len() < PER_PAGE {
            shown.push(ApartRow {
                pair,
                titles: [(one, first), (other, second)],
            });
        }
        total = total.saturating_add(1);
    }
    Ok((shown, total))
}

/// The title of an Instance of the catalog.
fn title(connection: &Connection, instance: InstanceId) -> rusqlite::Result<Option<String>> {
    connection
        .query_row_cached(
            "SELECT title FROM instances WHERE id = ?1",
            params![instance.0],
            |row| row.get(0),
        )
        .optional()
}

/// `catalog.tell_records_apart` (items 46 and 47).
pub(crate) fn tell_apart(
    tx: &WriteTx<'_>,
    told: &TellApart,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    match told {
        TellApart::Join(pair) => {
            let [low, high] = pair.both();
            connection
                .execute_cached(
                    "DELETE FROM records_apart
                     WHERE low_instance_id = ?1 AND high_instance_id = ?2",
                    params![low.0, high.0],
                )
                .map_err(StoreError::from)?;
        }
        TellApart::From { one, others } => {
            if others.len() > MAX_APART {
                let limit = MAX_APART;
                return Err(refused(CatalogRefusal::Merge(MergeRefusal::TooManyApart {
                    limit,
                })));
            }
            for named in told.named() {
                if title(connection, named)
                    .map_err(StoreError::from)?
                    .is_none()
                {
                    return Err(refused(CatalogRefusal::UnknownInstance(named)));
                }
            }
            for other in others {
                let Some(pair) = Apart::new(*one, *other) else {
                    return Err(refused(CatalogRefusal::Merge(MergeRefusal::Same)));
                };
                let [low, high] = pair.both();
                connection
                    .execute_cached(
                        "INSERT OR IGNORE INTO records_apart
                             (low_instance_id, high_instance_id, audit_seq) VALUES (?1, ?2, ?3)",
                        params![low.0, high.0, tx.audit_seq()],
                    )
                    .map_err(StoreError::from)?;
            }
        }
    }
    Ok(CatalogOutput::ToldApart)
}
