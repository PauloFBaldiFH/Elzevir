// SPDX-License-Identifier: GPL-3.0-or-later
//! Who reads a subscribed title, and which records the search is told can be read today
//! (docs/specs/acquisitions/electronic-resources.md, section 8).

use std::collections::BTreeSet;

use elzevir_app::modules::Module;
use elzevir_app::online_collection::access::{
    Audience, AudienceList, HeldPlatform, HeldTitle, is_read_today,
};
use elzevir_app::online_collection::packages::PackageId;
use elzevir_app::online_collection::platforms::PlatformId;
use elzevir_app::online_collection::titles::{SLICE, TitleId, TitlesRefusal};
use elzevir_domain::acquisitions::access::Grant;
use elzevir_domain::acquisitions::agreement::AgreementState;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::patron::PatronCategoryId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, day, refused, storage, titles, word};
use crate::cached::CachedStatements as _;

const HELD: &str = "SELECT k.id, k.name, k.in_use, p.id,
        CASE WHEN p.public_name = '' THEN p.name ELSE p.public_name END,
        p.address, p.needs_proxy, t.listed, t.left_on, t.id
    FROM online_titles t
    JOIN online_packages k ON k.id = t.package_id
    LEFT JOIN online_platforms p ON p.id = k.platform_id";

/// Every title of a package tied to the Instance, those that left too.
pub(super) fn held(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Vec<HeldTitle>> {
    all_held(
        connection,
        &format!("{HELD} WHERE t.instance_id = ?1 ORDER BY k.id, t.id"),
        instance.0,
    )
}

/// The title, when it has no record and its package shows those (item 71).
pub(super) fn held_loose(
    connection: &Connection,
    title: TitleId,
) -> rusqlite::Result<Vec<HeldTitle>> {
    all_held(
        connection,
        &format!(
            "{HELD} JOIN online_shown_packages s ON s.package_id = k.id
             WHERE t.id = ?1 AND t.instance_id IS NULL"
        ),
        title.0,
    )
}

fn all_held(connection: &Connection, sql: &str, id: i64) -> rusqlite::Result<Vec<HeldTitle>> {
    let mut held = connection
        .prepare_cached(sql)?
        .query_map([id], held_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for one in &mut held {
        one.audience = audience(connection, one.package)?;
        one.grants = grants(connection, one.package)?;
    }
    Ok(held)
}

/// A title, with whom it is for and what its agreements give still to be read.
fn held_row(row: &Row<'_>) -> rusqlite::Result<HeldTitle> {
    let platform: Option<i64> = row.get(3)?;
    Ok(HeldTitle {
        id: TitleId(row.get(9)?),
        package: PackageId(row.get(0)?),
        package_name: row.get(1)?,
        is_in_use: row.get(2)?,
        audience: Audience::Everybody,
        platform: platform
            .map(|id| {
                Ok::<_, rusqlite::Error>(HeldPlatform {
                    id: PlatformId(id),
                    name: row.get(4)?,
                    address: row.get(5)?,
                    needs_proxy: row.get(6)?,
                })
            })
            .transpose()?,
        grants: Vec::new(),
        title: titles::json(row, 7)?,
        left_on: day(row, 8)?,
    })
}

/// Whom the package is for.
pub(super) fn audience(connection: &Connection, package: PackageId) -> rusqlite::Result<Audience> {
    let in_library = connection
        .prepare_cached("SELECT in_library FROM online_package_audiences WHERE package_id = ?1")?
        .query_row([package.0], |row| row.get(0))
        .optional()?;
    let Some(in_library) = in_library else {
        return Ok(Audience::Everybody);
    };
    let all = |sql: &str| -> rusqlite::Result<Vec<i64>> {
        connection
            .prepare_cached(sql)?
            .query_map([package.0], |row| row.get(0))?
            .collect()
    };
    let categories = all(
        "SELECT category_id FROM online_package_categories WHERE package_id = ?1
         ORDER BY category_id",
    )?;
    let branches = all(
        "SELECT branch_id FROM online_package_branches WHERE package_id = ?1 ORDER BY branch_id",
    )?;
    Ok(Audience::Some(AudienceList {
        categories: categories.into_iter().map(PatronCategoryId).collect(),
        branches: branches.into_iter().map(BranchId).collect(),
        in_library,
    }))
}

/// Makes the package for `audience`, and for nobody else.
pub(super) fn say_audience(
    connection: &Connection,
    package: PackageId,
    audience: &Audience,
) -> rusqlite::Result<()> {
    // Its categories and branches go with it, by the foreign keys.
    connection.execute_cached(
        "DELETE FROM online_package_audiences WHERE package_id = ?1",
        [package.0],
    )?;
    let Audience::Some(list) = audience else {
        return Ok(());
    };
    connection.execute_cached(
        "INSERT INTO online_package_audiences (package_id, in_library) VALUES (?1, ?2)",
        params![package.0, list.in_library],
    )?;
    for category in &list.categories {
        connection.execute_cached(
            "INSERT INTO online_package_categories (package_id, category_id) VALUES (?1, ?2)",
            [package.0, category.0],
        )?;
    }
    for branch in &list.branches {
        connection.execute_cached(
            "INSERT INTO online_package_branches (package_id, branch_id) VALUES (?1, ?2)",
            [package.0, branch.0],
        )?;
    }
    Ok(())
}

/// What the agreements of the package give.
fn grants(connection: &Connection, package: PackageId) -> rusqlite::Result<Vec<Grant>> {
    let agreements: Vec<(i64, Grant)> = connection
        .prepare_cached(
            "SELECT a.id, a.state, a.is_perpetual FROM online_package_agreements u
             JOIN online_agreements a ON a.id = u.agreement_id
             WHERE u.package_id = ?1 ORDER BY a.id",
        )?
        .query_map([package.0], |row| {
            let grant = Grant {
                is_active: word(row, 1, AgreementState::named)? == AgreementState::Active,
                is_perpetual: row.get(2)?,
                periods: Vec::new(),
            };
            Ok((row.get(0)?, grant))
        })?
        .collect::<rusqlite::Result<_>>()?;
    agreements
        .into_iter()
        .map(|(id, grant)| {
            let periods = connection
                .prepare_cached(
                    "SELECT start_day, end_day FROM online_agreement_periods
                     WHERE agreement_id = ?1 ORDER BY position",
                )?
                .query_map([id], |row| Ok((day(row, 0)?, day(row, 1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Grant { periods, ..grant })
        })
        .collect()
}

/// Records looked at in one read.
const LOOKED: usize = 500;

/// Those of the next Instances after `after`, by number, that turned since the search last
/// heard of them, and the last one looked at (item 41). It only reads: the writer hears of
/// those that turned, and of no other.
pub(super) fn turned(
    connection: &Connection,
    today: Date,
    after: Option<InstanceId>,
) -> rusqlite::Result<(Vec<InstanceId>, Option<InstanceId>)> {
    let most = i64::try_from(LOOKED).unwrap_or(i64::MAX);
    let next: Vec<InstanceId> = connection
        .prepare_cached(
            "SELECT instance_id FROM online_titles WHERE instance_id > ?1
             UNION SELECT instance_id FROM online_open_instances WHERE instance_id > ?1
             ORDER BY 1 LIMIT ?2",
        )?
        .query_map([after.map_or(0, |one| one.0), most], |row| {
            row.get(0).map(InstanceId)
        })?
        .collect::<rusqlite::Result<_>>()?;
    let last = next.last().copied();
    let mut turned = Vec::new();
    for instance in next {
        if is_told(connection, instance)? != is_read_today(&held(connection, instance)?, today) {
            turned.push(instance);
        }
    }
    Ok((turned, last))
}

/// Whether the search was told that somebody can read the Instance.
fn is_told(connection: &Connection, instance: InstanceId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM online_open_instances WHERE instance_id = ?1")?
        .exists([instance.0])
}

/// Tells the search of those of `instances` that turned, and says how many they were. What
/// was read a moment before is looked at again.
pub(super) fn refresh(
    connection: &Connection,
    today: Date,
    instances: &[InstanceId],
) -> Result<usize, Failed> {
    if instances.len() > SLICE {
        return Err(refused(TitlesRefusal::TooManyRows));
    }
    let mut told = 0_usize;
    for instance in instances {
        if turn(connection, *instance, today).map_err(storage)? {
            told = told.saturating_add(1);
        }
    }
    Ok(told)
}

/// Notes whether the Instance can be read `today`, and tells the search when it turned.
fn turn(connection: &Connection, instance: InstanceId, today: Date) -> rusqlite::Result<bool> {
    let changed = if is_read_today(&held(connection, instance)?, today) {
        connection.execute_cached(
            "INSERT OR IGNORE INTO online_open_instances (instance_id) VALUES (?1)",
            [instance.0],
        )?
    } else {
        connection.execute_cached(
            "DELETE FROM online_open_instances WHERE instance_id = ?1",
            [instance.0],
        )?
    };
    if changed > 0 {
        connection.execute_cached(
            "INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (?1)",
            [instance.0],
        )?;
    }
    Ok(changed > 0)
}

/// Tells the search of every Instance that can be read today: the module was turned on or
/// off.
pub(crate) fn tell_all(connection: &Connection) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT OR IGNORE INTO availability_changes (instance_id)
         SELECT instance_id FROM online_open_instances",
        [],
    )
}

/// Those of `instances` that somebody can read today; none while the module is off.
pub(crate) fn open_among(
    connection: &Connection,
    instances: &[InstanceId],
) -> rusqlite::Result<BTreeSet<InstanceId>> {
    let ids = serde_json::Value::from(instances.iter().map(|one| one.0).collect::<Vec<_>>());
    connection
        .prepare_cached(
            "SELECT o.instance_id FROM json_each(?1) asked
             JOIN online_open_instances o ON o.instance_id = asked.value
             WHERE EXISTS (SELECT 1 FROM module_settings WHERE module = ?2 AND is_on = 1)",
        )?
        .query_map(
            params![ids.to_string(), Module::ElectronicResources.info().key],
            |row| row.get(0).map(InstanceId),
        )?
        .collect()
}
