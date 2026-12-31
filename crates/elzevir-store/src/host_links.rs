// SPDX-License-Identifier: GPL-3.0-or-later
//! The index of parts and hosts (docs/specs/catalog/parts-and-host.md, items 5, 7, 8, 11
//! and 12). A host entry (`773`) lives in the part's statements and a named part (`774`) in
//! the host's; this module keeps tables that only index them: each Instance's own control
//! number, the control numbers each entry names, and the Instance of this catalog each
//! entry resolves to. The writer rebuilds them whenever an Instance's statements are
//! written, so they never disagree with the descriptions.

use std::collections::BTreeSet;

use elzevir_app::host_view::describe;
use elzevir_app::hosts::{
    ControlNumber, TitleFit, described_host, described_part, host_keys, own_control_number,
    part_keys, resolve, title_fit,
};
use elzevir_app::search::REINDEX_INSTANCE;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::cached::CachedStatements;
use crate::schema::{MERGES_VERSION, PARTS_VERSION};
use crate::statements::read_statements;
use crate::writer::WriteTx;

/// Which kind of entry an Instance (the owner) holds: its hosts (`773`) or the parts it
/// names (`774`). The other Instance is the target.
#[derive(Clone, Copy)]
enum Side {
    Hosts,
    Parts,
}

impl Side {
    const BOTH: [Side; 2] = [Side::Hosts, Side::Parts];

    fn keys(self, statements: &[Statement]) -> Vec<Vec<ControlNumber>> {
        match self {
            Side::Hosts => host_keys(statements),
            Side::Parts => part_keys(statements),
        }
    }

    /// The title each entry gives the Instance it names, in entry order.
    fn titles(self, statements: &[Statement]) -> Vec<Option<String>> {
        let described = match self {
            Side::Hosts => described_host,
            Side::Parts => described_part,
        };
        statements
            .iter()
            .filter_map(described)
            .map(|described| describe(described).title)
            .collect()
    }

    fn delete_keys(self) -> &'static str {
        match self {
            Side::Hosts => "DELETE FROM host_keys WHERE part_id = ?1",
            Side::Parts => "DELETE FROM part_keys WHERE host_id = ?1",
        }
    }

    fn insert_key(self) -> &'static str {
        match self {
            Side::Hosts => {
                "INSERT INTO host_keys (part_id, entry, rank, number, agency) \
                 VALUES (?1, ?2, ?3, ?4, ?5)"
            }
            Side::Parts => {
                "INSERT INTO part_keys (host_id, entry, rank, number, agency) \
                 VALUES (?1, ?2, ?3, ?4, ?5)"
            }
        }
    }

    fn select_keys(self) -> &'static str {
        match self {
            Side::Hosts => {
                "SELECT entry, number, agency FROM host_keys WHERE part_id = ?1 \
                 ORDER BY entry, rank"
            }
            Side::Parts => {
                "SELECT entry, number, agency FROM part_keys WHERE host_id = ?1 \
                 ORDER BY entry, rank"
            }
        }
    }

    fn owners(self) -> &'static str {
        match self {
            Side::Hosts => "SELECT DISTINCT part_id FROM host_keys ORDER BY part_id",
            Side::Parts => "SELECT DISTINCT host_id FROM part_keys ORDER BY host_id",
        }
    }

    fn owners_naming(self) -> &'static str {
        match self {
            Side::Hosts => "SELECT part_id FROM host_keys WHERE number = ?1",
            Side::Parts => "SELECT host_id FROM part_keys WHERE number = ?1",
        }
    }

    fn delete_links(self) -> &'static str {
        match self {
            Side::Hosts => "DELETE FROM instance_hosts WHERE part_id = ?1",
            Side::Parts => "DELETE FROM instance_parts WHERE host_id = ?1",
        }
    }

    fn delete_link(self) -> &'static str {
        match self {
            Side::Hosts => "DELETE FROM instance_hosts WHERE part_id = ?1 AND entry = ?2",
            Side::Parts => "DELETE FROM instance_parts WHERE host_id = ?1 AND entry = ?2",
        }
    }

    fn insert_link(self) -> &'static str {
        match self {
            Side::Hosts => {
                "INSERT INTO instance_hosts (part_id, entry, host_id) VALUES (?1, ?2, ?3)"
            }
            Side::Parts => {
                "INSERT INTO instance_parts (host_id, entry, part_id) VALUES (?1, ?2, ?3)"
            }
        }
    }

    fn select_links(self) -> &'static str {
        match self {
            Side::Hosts => {
                "SELECT entry, host_id FROM instance_hosts WHERE part_id = ?1 ORDER BY entry"
            }
            Side::Parts => {
                "SELECT entry, part_id FROM instance_parts WHERE host_id = ?1 ORDER BY entry"
            }
        }
    }

    fn owners_linking(self) -> &'static str {
        match self {
            Side::Hosts => "SELECT part_id FROM instance_hosts WHERE host_id = ?1",
            Side::Parts => "SELECT host_id FROM instance_parts WHERE part_id = ?1",
        }
    }

    /// The parts whose hosts changed when `owner`'s links on this side did: the owner
    /// itself for its host entries, the parts that came or went for the parts it names.
    fn reindexed(self, owner: i64, moved: &Relinked) -> BTreeSet<i64> {
        match self {
            Side::Hosts if moved.changed => BTreeSet::from([owner]),
            Side::Hosts => BTreeSet::new(),
            Side::Parts => moved.targets.clone(),
        }
    }

    /// Whether linking `owner` to `target` would make an Instance part of itself (item 4).
    fn closes_circle(
        self,
        connection: &Connection,
        owner: i64,
        target: i64,
    ) -> Result<bool, StoreError> {
        match self {
            Side::Hosts => reaches(connection, target, owner),
            Side::Parts => reaches(connection, owner, target),
        }
    }
}

/// Rebuilds the index of `instance` from its statements as just written, then relinks the
/// entries its control number answers or answered. An Instance whose links change gets a
/// new version (item 11). Migrations older than the index's last one leave it alone: that
/// migration builds it whole.
pub(crate) fn refresh(
    connection: &Connection,
    instance: i64,
    statements: &[Statement],
) -> Result<(), StoreError> {
    let version: i64 = connection.query_row_cached("PRAGMA user_version", [], |row| row.get(0))?;
    if version < PARTS_VERSION {
        return Ok(());
    }
    let before = stored_number(connection, instance)?;
    let own = own_control_number(statements);
    set_number(connection, instance, own.as_ref())?;
    for side in Side::BOTH {
        index(connection, side, instance, statements)?;
        let moved = relink(connection, side, instance)?;
        queue_reindex(connection, &side.reindexed(instance, &moved))?;
    }
    if before == own {
        return Ok(());
    }
    for side in Side::BOTH {
        let mut owners = select_ids(connection, side.owners_linking(), instance)?;
        for number in [&before, &own].into_iter().flatten() {
            owners.extend(owners_naming(connection, side, &number.number)?);
        }
        owners.remove(&instance);
        for owner in owners {
            relink_other(connection, side, owner)?;
        }
    }
    Ok(())
}

/// Builds the whole index from the stored statements (migration 146, which also rebuilds
/// what migration 143 built for host entries alone).
pub(crate) fn backfill(connection: &Connection) -> Result<(), StoreError> {
    let instances: Vec<i64> = connection
        .prepare("SELECT id FROM instances ORDER BY id")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for &instance in &instances {
        let statements = read_statements(
            connection,
            EntityRef {
                entity: EntityKind::Instance,
                id: instance,
            },
        )?;
        set_number(
            connection,
            instance,
            own_control_number(&statements).as_ref(),
        )?;
        for side in Side::BOTH {
            index(connection, side, instance, &statements)?;
        }
    }
    for side in Side::BOTH {
        for owner in all_owners(connection, side)? {
            relink(connection, side, owner)?;
        }
    }
    Ok(())
}

/// Resolves every stored entry again by the rules of today (migration 489): until the title
/// had a say (item 8), an entry with a number of another catalog could be linked to an unrelated
/// record that has the same number here. Only an Instance whose links change gets a new version
/// (item 11). No description, no Item and no record changes.
///
/// The links that the rules would not make go first, all of them, so that none of them keeps a
/// right one out by closing a circle (item 4); a link that stands is never moved by the order.
pub(crate) fn link_all_again(connection: &Connection) -> Result<(), StoreError> {
    let mut stored = Vec::new();
    for side in Side::BOTH {
        for owner in all_owners(connection, side)? {
            let before = links(connection, side, owner)?;
            let targets = targets(connection, side, owner)?;
            for link in &before {
                if !targets.contains(link) {
                    connection.execute_cached(side.delete_link(), params![owner, link.0])?;
                }
            }
            stored.push((side, owner, before));
        }
    }
    for (side, owner, before) in stored {
        relink(connection, side, owner)?;
        let after = links(connection, side, owner)?;
        settle(connection, side, owner, &Relinked::between(&before, &after))?;
    }
    Ok(())
}

/// Every Instance with an entry on `side`.
fn all_owners(connection: &Connection, side: Side) -> Result<Vec<i64>, StoreError> {
    Ok(connection
        .prepare(side.owners())?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

/// Replaces the control number of `instance`.
fn set_number(
    connection: &Connection,
    instance: i64,
    own: Option<&ControlNumber>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "DELETE FROM control_numbers WHERE instance_id = ?1",
        params![instance],
    )?;
    if let Some(own) = own {
        connection.execute_cached(
            "INSERT INTO control_numbers (instance_id, number, agency) VALUES (?1, ?2, ?3)",
            params![
                instance,
                own.number,
                own.agency.as_deref().unwrap_or_default()
            ],
        )?;
    }
    Ok(())
}

/// Replaces the keys of the entries `owner` holds on `side`.
fn index(
    connection: &Connection,
    side: Side,
    owner: i64,
    statements: &[Statement],
) -> Result<(), StoreError> {
    connection.execute_cached(side.delete_keys(), params![owner])?;
    let mut insert = connection.prepare_cached(side.insert_key())?;
    for (entry, keys) in (0_i64..).zip(side.keys(statements)) {
        for (rank, key) in (0_i64..).zip(keys) {
            insert.execute(params![
                owner,
                entry,
                rank,
                key.number,
                key.agency.unwrap_or_default()
            ])?;
        }
    }
    Ok(())
}

/// What resolving an owner's entries again changed.
struct Relinked {
    /// Whether any link changed, its entry number included.
    changed: bool,
    /// The targets that gained or lost their link to the owner.
    targets: BTreeSet<i64>,
}

impl Relinked {
    /// What changed from the links `before` to those `after`.
    fn between(before: &[(i64, i64)], after: &[(i64, i64)]) -> Self {
        let targets = |links: &[(i64, i64)]| -> BTreeSet<i64> {
            links.iter().map(|&(_, target)| target).collect()
        };
        Self {
            changed: after != before,
            targets: targets(before)
                .symmetric_difference(&targets(after))
                .copied()
                .collect(),
        }
    }
}

/// The Instance each entry `owner` holds on `side` names, with the entry's number (item 8).
fn targets(connection: &Connection, side: Side, owner: i64) -> Result<Vec<(i64, i64)>, StoreError> {
    let entries = entry_keys(connection, side, owner)?;
    // Only a number without an agency asks for the title.
    let titles = if entries.iter().any(|(_, keys)| without_agency(keys)) {
        let entity = EntityRef {
            entity: EntityKind::Instance,
            id: owner,
        };
        side.titles(&read_statements(connection, entity)?)
    } else {
        Vec::new()
    };
    let own = own_code(connection)?;
    let mut targets = Vec::with_capacity(entries.len());
    for (entry, keys) in entries {
        let title = usize::try_from(entry).ok().and_then(|at| titles.get(at));
        let title = title.and_then(Option::as_deref);
        if let Some(target) = named(connection, &own, &keys, title)? {
            targets.push((entry, target));
        }
    }
    Ok(targets)
}

/// Resolves every entry `owner` holds on `side` again (item 8). An entry stays unlinked
/// when its keys name no single record, name the owner itself, name an Instance already
/// linked by an earlier entry, or would make an Instance part of itself (item 4).
fn relink(connection: &Connection, side: Side, owner: i64) -> Result<Relinked, StoreError> {
    let before = links(connection, side, owner)?;
    connection.execute_cached(side.delete_links(), params![owner])?;
    let mut chosen = BTreeSet::new();
    for (entry, target) in targets(connection, side, owner)? {
        if target == owner
            || chosen.contains(&target)
            || side.closes_circle(connection, owner, target)?
        {
            continue;
        }
        chosen.insert(target);
        connection.execute_cached(side.insert_link(), params![owner, entry, target])?;
    }
    Ok(Relinked::between(&before, &links(connection, side, owner)?))
}

/// Queues `parts` for the index once the command commits, under the command's audit row,
/// since a part's document holds its hosts (item 25). Outside a command (no audit row yet)
/// nothing is queued: the index is rebuilt from scratch then.
fn queue_reindex(connection: &Connection, parts: &BTreeSet<i64>) -> Result<(), StoreError> {
    for part in parts {
        connection
            .prepare_cached(
                "INSERT INTO effect_outbox (audit_seq, kind, payload)
                 SELECT max(seq), ?1, json_object('instance', ?2) FROM audit_log
                 HAVING count(*) > 0",
            )?
            .execute(params![REINDEX_INSTANCE, part])?;
    }
    Ok(())
}

/// Queues every part of `host` for the index, by either field: a change to its title
/// changes theirs (item 25).
pub(crate) fn reindex_parts(tx: &WriteTx<'_>, host: InstanceId) -> Result<(), StoreError> {
    tx.connection().execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object('instance', part_id)
         FROM (SELECT part_id FROM instance_hosts WHERE host_id = ?3
               UNION SELECT part_id FROM instance_parts WHERE host_id = ?3)
         ORDER BY part_id",
        params![tx.audit_seq(), REINDEX_INSTANCE, host.0],
    )?;
    Ok(())
}

/// The stored keys of each entry `owner` holds on `side`, in entry order.
fn entry_keys(
    connection: &Connection,
    side: Side,
    owner: i64,
) -> Result<Vec<(i64, Vec<ControlNumber>)>, StoreError> {
    let mut keys: Vec<(i64, Vec<ControlNumber>)> = Vec::new();
    let mut rows = connection.prepare_cached(side.select_keys())?;
    let mut rows = rows.query(params![owner])?;
    while let Some(row) = rows.next()? {
        let entry: i64 = row.get(0)?;
        let agency: String = row.get(2)?;
        let key = ControlNumber {
            number: row.get(1)?,
            agency: Some(agency).filter(|a| !a.is_empty()),
        };
        match keys.last_mut() {
            Some((current, entry_keys)) if *current == entry => entry_keys.push(key),
            _ => keys.push((entry, vec![key])),
        }
    }
    Ok(keys)
}

/// Whether one of `keys` says no agency, so that the title has a say in what it names.
pub(crate) fn without_agency(keys: &[ControlNumber]) -> bool {
    keys.iter().any(|key| key.agency.is_none())
}

/// The library's own code, empty while it has none or the column does not exist yet:
/// migrations older than it resolve entries too.
pub(crate) fn own_code(connection: &Connection) -> Result<String, StoreError> {
    let has: bool = connection.query_row_cached(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                        WHERE name = 'organization_code')",
        [],
        |row| row.get(0),
    )?;
    if !has {
        return Ok(String::new());
    }
    Ok(connection
        .query_row_cached(
            "SELECT coalesce(organization_code, '') FROM staff_settings WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

/// The one Instance that `keys` name (item 8) in an entry that gives it `title`.
pub(crate) fn named(
    connection: &Connection,
    own: &str,
    keys: &[ControlNumber],
    title: Option<&str>,
) -> Result<Option<i64>, StoreError> {
    let fit = |instance: i64| -> Result<TitleFit, StoreError> {
        let stored: Option<String> = connection
            .query_row_cached(
                "SELECT title FROM instances WHERE id = ?1",
                [instance],
                |row| row.get(0),
            )
            .optional()?;
        Ok(stored.map_or(TitleFit::Other, |stored| title_fit(title, &stored)))
    };
    resolve(
        keys,
        own,
        |number, agency| find(connection, number, agency),
        fit,
    )
}

/// At most two Instances with `number` and, when given, `agency`. A record that was merged
/// answers with the one that stayed (record-merge.md, item 5).
pub(crate) fn find(
    connection: &Connection,
    number: &str,
    agency: Option<&str>,
) -> Result<Vec<i64>, StoreError> {
    let version: i64 = connection.query_row_cached("PRAGMA user_version", [], |row| row.get(0))?;
    // Older migrations resolve entries too, before there were merges.
    let sql = if version < MERGES_VERSION {
        "SELECT instance_id FROM control_numbers
         WHERE number = ?1 AND (?2 IS NULL OR agency = ?2) LIMIT 2"
    } else {
        "WITH RECURSIVE up (id) AS (
             SELECT instance_id FROM control_numbers
             WHERE number = ?1 AND (?2 IS NULL OR agency = ?2)
             UNION
             SELECT kept_id FROM record_merges
             WHERE number = ?1 AND (?2 IS NULL OR agency = ?2) AND active = 1 AND entity_kind = 3
             UNION
             SELECT m.kept_id FROM record_merges m JOIN up ON m.absorbed_id = up.id
             WHERE m.active = 1 AND m.entity_kind = 3)
         SELECT id FROM up WHERE EXISTS (SELECT 1 FROM instances i WHERE i.id = up.id) LIMIT 2"
    };
    Ok(connection
        .prepare_cached(sql)?
        .query_map(params![number, agency], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

/// Every Instance with an entry that leads to `instance`, or that names `number`, by side.
pub(crate) struct Owners([BTreeSet<i64>; 2]);

/// The Instances whose entries may lead elsewhere once `instance`, of control number
/// `number`, is merged or is back.
pub(crate) fn owners(
    connection: &Connection,
    instance: i64,
    number: Option<&ControlNumber>,
) -> Result<Owners, StoreError> {
    let of = |side: Side| -> Result<BTreeSet<i64>, StoreError> {
        let mut owners = select_ids(connection, side.owners_linking(), instance)?;
        if let Some(number) = number {
            owners.extend(owners_naming(connection, side, &number.number)?);
        }
        Ok(owners)
    };
    Ok(Owners([of(Side::Hosts)?, of(Side::Parts)?]))
}

/// Drops every link to `instance`, which is about to leave the catalog.
pub(crate) fn unlink(connection: &Connection, instance: i64) -> Result<(), StoreError> {
    for sql in [
        "DELETE FROM instance_hosts WHERE host_id = ?1",
        "DELETE FROM instance_parts WHERE part_id = ?1",
    ] {
        connection.execute_cached(sql, params![instance])?;
    }
    Ok(())
}

/// Resolves every entry of `owners` again. One whose links change gets a new version (item
/// 11).
pub(crate) fn link_again(connection: &Connection, owners: &Owners) -> Result<(), StoreError> {
    for (side, owners) in Side::BOTH.into_iter().zip(&owners.0) {
        for &owner in owners {
            relink_other(connection, side, owner)?;
        }
    }
    Ok(())
}

fn relink_other(connection: &Connection, side: Side, owner: i64) -> Result<(), StoreError> {
    let moved = relink(connection, side, owner)?;
    settle(connection, side, owner, &moved)
}

/// Gives `owner` a new version when its links changed, and queues for the index the parts whose
/// hosts changed (items 11 and 25).
fn settle(
    connection: &Connection,
    side: Side,
    owner: i64,
    moved: &Relinked,
) -> Result<(), StoreError> {
    if moved.changed {
        connection.execute_cached(
            "UPDATE instances SET row_version = row_version + 1 WHERE id = ?1",
            params![owner],
        )?;
    }
    queue_reindex(connection, &side.reindexed(owner, moved))
}

/// Whether one of the two is among the hosts of the other, at any distance.
pub(crate) fn related(connection: &Connection, one: i64, other: i64) -> Result<bool, StoreError> {
    Ok(reaches(connection, one, other)? || reaches(connection, other, one)?)
}

/// Whether linking `part` to `host` would make an Instance part of itself (item 4).
pub(crate) fn would_close_circle(
    connection: &Connection,
    part: i64,
    host: i64,
) -> Result<bool, StoreError> {
    Side::Hosts.closes_circle(connection, part, host)
}

/// Whether `part` is among `host` and the hosts above it, by either kind of link.
fn reaches(connection: &Connection, host: i64, part: i64) -> Result<bool, StoreError> {
    Ok(connection
        .prepare_cached(
            "WITH RECURSIVE
                 edges(part_id, host_id) AS (
                     SELECT part_id, host_id FROM instance_hosts
                     UNION ALL
                     SELECT part_id, host_id FROM instance_parts
                 ),
                 up(id) AS (
                     SELECT ?1
                     UNION
                     SELECT e.host_id FROM edges e JOIN up ON e.part_id = up.id
                 )
             SELECT 1 FROM up WHERE id = ?2 LIMIT 1",
        )?
        .query_row(params![host, part], |_| Ok(()))
        .optional()?
        .is_some())
}

fn links(connection: &Connection, side: Side, owner: i64) -> Result<Vec<(i64, i64)>, StoreError> {
    Ok(connection
        .prepare_cached(side.select_links())?
        .query_map(params![owner], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

pub(crate) fn stored_number(
    connection: &Connection,
    instance: i64,
) -> Result<Option<ControlNumber>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT number, agency FROM control_numbers WHERE instance_id = ?1")?
        .query_row(params![instance], |row| {
            let agency: String = row.get(1)?;
            Ok(ControlNumber {
                number: row.get(0)?,
                agency: Some(agency).filter(|a| !a.is_empty()),
            })
        })
        .optional()?)
}

fn select_ids(connection: &Connection, sql: &str, id: i64) -> Result<BTreeSet<i64>, StoreError> {
    Ok(connection
        .prepare_cached(sql)?
        .query_map(params![id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

fn owners_naming(
    connection: &Connection,
    side: Side,
    number: &str,
) -> Result<BTreeSet<i64>, StoreError> {
    Ok(connection
        .prepare_cached(side.owners_naming())?
        .query_map(params![number], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}
