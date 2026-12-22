// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha's search and record addresses need from the switch: the Instance of a
//! `biblionumber` and the places of Koha's codes (docs/specs/catalog/advanced-search.md,
//! items 51 and 52), read from the edge tables the core never reads.

use std::collections::BTreeMap;

use elzevir_app::koha_addresses::KohaPlaces;
use elzevir_domain::catalog::{InstanceId, MatchRule};
use rusqlite::{Connection, params};

/// The Instance imported with Koha's `biblionumber`; the lowest when, against the rule,
/// two hold it.
pub(crate) fn instance(
    connection: &Connection,
    biblionumber: u64,
) -> rusqlite::Result<Option<InstanceId>> {
    let mut statement = connection.prepare_cached(
        "SELECT MIN(instance_id) FROM (
             SELECT instance_id FROM match_keys WHERE rule = ?1 AND key = ?2
             UNION SELECT instance_id FROM import_identities
             WHERE entity = 'instance' AND system = 'koha.biblionumber' AND external_id = ?2)",
    )?;
    let id: Option<i64> = statement.query_row(
        params![MatchRule::KohaBiblionumber.code(), biblionumber.to_string()],
        |row| row.get(0),
    )?;
    Ok(id.map(InstanceId))
}

/// Each Koha code of a branch (kind 1), shelving location (kind 2), collection (kind 3) and
/// item type (kind 4) with the rows it became.
pub(crate) fn places(connection: &Connection) -> rusqlite::Result<KohaPlaces> {
    let mut statement = connection
        .prepare_cached("SELECT kind, code, local_id FROM koha_codes WHERE kind IN (1, 2, 3, 4) ORDER BY kind, code, local_id")?;
    let mut places = KohaPlaces::default();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let kind: i64 = row.get(0)?;
        let codes: &mut BTreeMap<String, Vec<i64>> = match kind {
            1 => &mut places.branches,
            2 => &mut places.locations,
            3 => &mut places.collections,
            _ => &mut places.item_types,
        };
        codes.entry(row.get(1)?).or_default().push(row.get(2)?);
    }
    Ok(places)
}
