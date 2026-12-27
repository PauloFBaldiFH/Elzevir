// SPDX-License-Identifier: GPL-3.0-or-later
//! The pickup branches a patron may not choose because the title is on the shelf there
//! (docs/specs/circulation/holds.md, item 4.10; evolution roadmap item W2-28).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::{ItemAtBranch, closed_pickups};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use rusqlite::{Connection, params};

use crate::{CommandFailed, StoreError};

/// Migration 351: whether a hold may be picked up where the title is on the shelf, empty at
/// first, and the patron categories that always may, none at first, as in Koha.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing(
        connection,
        &[(
            "pickup_where_on_shelf",
            "ALTER TABLE circulation_settings ADD COLUMN pickup_where_on_shelf INTEGER
                 CHECK (pickup_where_on_shelf IN (0, 1))",
        )],
    )?;
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_categories')
                         WHERE name = 'shelf_pickup_allowed')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE patron_categories ADD COLUMN shelf_pickup_allowed INTEGER NOT NULL
             DEFAULT 0 CHECK (shelf_pickup_allowed IN (0, 1));",
    )
}

/// The branches closed to a patron of `category` who holds the Instance; none where the
/// library, or the category, allows any, and none for the staff, who may always choose: in
/// Koha only `opac-reserve.pl` reads the choice.
pub(crate) fn closed(
    connection: &Connection,
    (placer, category): (HoldPlacer, PatronCategoryId),
    instance: i64,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<BranchId>> {
    if placer == HoldPlacer::Staff || policy.pickup_where_on_shelf().value {
        return Ok(Vec::new());
    }
    let allowed: bool = connection.query_row(
        "SELECT shelf_pickup_allowed FROM patron_categories WHERE id = ?1",
        [category.0],
        |row| row.get(0),
    )?;
    if allowed {
        return Ok(Vec::new());
    }
    let mut statement = connection.prepare_cached(
        "SELECT i.holding_branch, i.not_for_loan,
                EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
         FROM items i WHERE i.instance_id = ?1",
    )?;
    let items = statement
        .query_map([instance], |row| {
            Ok(ItemAtBranch {
                holding: BranchId(row.get(0)?),
                not_for_loan: row.get(1)?,
                lent: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(closed_pickups(&items))
}

/// Applies [`elzevir_app::patrons::CategoryChange::SetShelfPickup`]: whether the category's
/// patrons may pick a hold up where the title is on the shelf, whatever the library chose.
pub(crate) fn allow(
    connection: &Connection,
    category: PatronCategoryId,
    allowed: bool,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patron_categories SET shelf_pickup_allowed = ?2,
                    row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, allowed],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(crate::patrons::refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(Some(category)))
}
