// SPDX-License-Identifier: GPL-3.0-or-later
//! What the staff API reads that no screen does, on `SQLite`
//! (docs/specs/operations/staff-api.md, section 4).

use std::collections::BTreeMap;

use elzevir_app::staff::StaffId;
use elzevir_app::staff_api_reads::{
    HoldLine, HoldState, HoldsAsked, HoldsFound, ItemNamed, PatronLine, PatronNamed, PatronsAsked,
    PatronsFound, StaffApiReadError, StaffApiReads, Waiting,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::hold::{Found, HoldId};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::cached::CachedStatements as _;
use crate::{ElzevirStore, StoreError};

fn unavailable(error: impl std::fmt::Display) -> StaffApiReadError {
    StaffApiReadError(error.to_string())
}

fn item(db: &Connection, named: &ItemNamed) -> rusqlite::Result<Option<(InstanceId, ItemId)>> {
    let read = |row: &Row<'_>| Ok((InstanceId(row.get(0)?), ItemId(row.get(1)?)));
    let found = match named {
        ItemNamed::Id(id) => db
            .query_row_cached(
                "SELECT instance_id, id FROM items WHERE id = ?1",
                [id.0],
                read,
            )
            .optional()?,
        ItemNamed::Barcode(barcode) => db
            .query_row_cached(
                "SELECT instance_id, id FROM items WHERE barcode = ?1",
                [crate::policy::scanned_barcode(db, barcode)?],
                read,
            )
            .optional()?,
    };
    match found {
        Some((instance, _)) if crate::record_bin::withdrawn(db, instance)? => Ok(None),
        found => Ok(found),
    }
}

/// The holds that nothing was set aside for yet, the suspended ones too, as the queue of the
/// title counts them (docs/specs/circulation/holds.md, item 61).
fn waiting(db: &Connection, instance: InstanceId) -> rusqlite::Result<Option<Waiting>> {
    let hidden = db
        .query_row_cached(
            "SELECT EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id)
             FROM instances WHERE id = ?1",
            [instance.0],
            |row| row.get(0),
        )
        .optional()?;
    let Some(hidden) = hidden else {
        return Ok(None);
    };
    if crate::record_bin::withdrawn(db, instance)? {
        return Ok(None);
    }
    let mut waiting = Waiting {
        hidden,
        ..Waiting::default()
    };
    let counts: BTreeMap<Option<i64>, u32> = db
        .prepare_cached(
            "SELECT item_id, count(*) FROM holds
             WHERE instance_id = ?1 AND found IS NULL GROUP BY item_id",
        )?
        .query_map([instance.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (item, count) in counts {
        match item {
            Some(item) => {
                waiting.of_items.insert(ItemId(item), count);
            }
            None => waiting.any = count,
        }
    }
    Ok(Some(waiting))
}

/// The patron named so, if `actor` sees them. The card of today comes before one somebody else
/// had: a number is only taken again when its first owner has another.
fn patron_named(
    db: &Connection,
    actor: StaffId,
    named: &PatronNamed,
) -> Result<Option<PatronId>, StoreError> {
    let (sql, number) = match named {
        PatronNamed::Card(card) => (
            "SELECT id FROM (
                 SELECT id, 0 AS turn FROM patrons WHERE cardnumber = ?1
                 UNION ALL
                 SELECT patron_id, 1 FROM patron_former_cards WHERE cardnumber = ?1)
             ORDER BY turn LIMIT 1",
            card.as_str(),
        ),
        PatronNamed::ExternalId(number) => (
            "SELECT id FROM patrons WHERE external_id = ?1",
            number.as_str(),
        ),
        PatronNamed::IdNumber(cpf) => ("SELECT id FROM patrons WHERE cpf = ?1", cpf.digits()),
    };
    let found = db
        .query_row_cached(sql, [number], |row| row.get(0).map(PatronId))
        .optional()?;
    let Some(patron) = found else {
        return Ok(None);
    };
    let hidden = crate::patron_sight::hides(db, Some(actor.0), patron)?;
    Ok((!hidden).then_some(patron))
}

/// Of whom `?1` is the sight, as [`crate::patron_sight::branches`] writes it; the others are
/// what was asked, and each `NULL` asks nothing.
const ASKED: &str = "FROM patrons p
     JOIN branches b ON b.id = p.branch_id
     JOIN patron_categories c ON c.id = p.category_id
     WHERE p.anonymized_at IS NULL
       AND (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))
       AND (?2 IS NULL OR p.branch_id = ?2)
       AND (?3 IS NULL OR p.category_id = ?3)
       AND (?4 IS NULL OR p.expires >= ?4)
       AND (?5 IS NULL OR p.expires <= ?5)";

fn line(row: &Row<'_>) -> rusqlite::Result<PatronLine> {
    let expires: String = row.get(7)?;
    Ok(PatronLine {
        id: PatronId(row.get(0)?),
        cardnumber: row.get(1)?,
        external_id: row.get(2)?,
        branch: BranchId(row.get(3)?),
        branch_name: row.get(4)?,
        category: PatronCategoryId(row.get(5)?),
        category_name: row.get(6)?,
        expires: expires.parse().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(7, Type::Text, Box::<jiff::Error>::new(error))
        })?,
    })
}

fn patrons(
    db: &Connection,
    actor: StaffId,
    asked: &PatronsAsked,
    (offset, limit): (usize, usize),
) -> Result<PatronsFound, StoreError> {
    // One snapshot: the count and the page are of the same patrons.
    let db = db.unchecked_transaction()?;
    let sight = crate::patron_sight::seen_by(&db, actor)?;
    let day = |day: Option<Date>| day.map(|day| day.to_string());
    let (from, until) = (day(asked.ends_from), day(asked.ends_until));
    let (branch, category) = (
        asked.branch.map(|branch| branch.0),
        asked.category.map(|category| category.0),
    );
    let total: i64 = db.query_row_cached(
        &format!("SELECT count(*) {ASKED}"),
        params![sight, branch, category, from, until],
        |row| row.get(0),
    )?;
    let rows = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    let lines = db
        .prepare_cached(&format!(
            "SELECT p.id, p.cardnumber, p.external_id, b.id, b.name, c.id, c.name, p.expires
             {ASKED} ORDER BY p.id LIMIT ?6 OFFSET ?7"
        ))?
        .query_map(
            params![
                sight,
                branch,
                category,
                from,
                until,
                rows(limit),
                rows(offset)
            ],
            line,
        )?
        .collect::<Result<_, _>>()?;
    Ok(PatronsFound {
        lines,
        total: total.unsigned_abs(),
    })
}

/// The same for the holds: `?1` is the sight, and each `NULL` asks nothing.
const HOLDS_ASKED: &str = "FROM holds h
     JOIN patrons p ON p.id = h.patron_id
     JOIN instances n ON n.id = h.instance_id
     JOIN branches b ON b.id = h.pickup_id
     WHERE (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))
       AND (?2 IS NULL OR h.id = ?2)
       AND (?3 IS NULL OR h.patron_id = ?3)
       AND (?4 IS NULL OR h.instance_id = ?4)
       AND (?5 IS NULL OR h.pickup_id = ?5)
       AND (?6 IS NULL OR coalesce(h.found, '') = ?6)";

fn day(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Date>> {
    row.get::<_, Option<String>>(at)?
        .map(|day| crate::holds::date(&day, at))
        .transpose()
}

fn hold_line(row: &Row<'_>) -> rusqlite::Result<HoldLine> {
    let found: Option<String> = row.get(10)?;
    let state = found
        .as_deref()
        .and_then(Found::from_code)
        .map_or(HoldState::Pending, HoldState::SetAside);
    let placed_on: String = row.get(8)?;
    Ok(HoldLine {
        id: HoldId(row.get(0)?),
        patron: PatronId(row.get(1)?),
        instance: InstanceId(row.get(2)?),
        title: row.get(3)?,
        item: row.get::<_, Option<i64>>(4)?.map(ItemId),
        item_only: row.get(5)?,
        pickup: BranchId(row.get(6)?),
        pickup_name: row.get(7)?,
        placed_on: crate::holds::date(&placed_on, 8)?,
        starts_on: day(row, 9)?,
        state,
        position: row.get(11)?,
        // Before it is set aside this column has the day it leaves the queue.
        expires_on: day(row, 12)?.filter(|_| state != HoldState::Pending),
        suspended: crate::holds::suspension(row.get(13)?, row.get(14)?, 14)?,
    })
}

fn holds(
    db: &Connection,
    actor: StaffId,
    asked: &HoldsAsked,
    (offset, limit): (usize, usize),
) -> Result<HoldsFound, StoreError> {
    let db = db.unchecked_transaction()?;
    let sight = crate::patron_sight::seen_by(&db, actor)?;
    let state = asked.state.map(|state| match state {
        HoldState::Pending => "",
        HoldState::SetAside(found) => found.code(),
    });
    let rows = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    let named = params![
        sight,
        asked.hold.map(|hold| hold.0),
        asked.patron.map(|patron| patron.0),
        asked.instance.map(|instance| instance.0),
        asked.pickup.map(|pickup| pickup.0),
        state,
    ];
    let count = format!("SELECT count(*) {HOLDS_ASKED}");
    let total: i64 = db.query_row_cached(&count, named, |row| row.get(0))?;
    let page = format!(
        "SELECT h.id, h.patron_id, h.instance_id, n.title, h.item_id, h.item_level, h.pickup_id,
                b.name, h.placed_on, h.starts_on, h.found, h.priority, h.expires_on,
                h.suspended, h.suspended_until
         {HOLDS_ASKED}
         ORDER BY h.instance_id, h.found IS NULL, h.priority, h.id
         LIMIT {} OFFSET {}",
        rows(limit),
        rows(offset)
    );
    let lines = db
        .prepare(&page)?
        .query_map(named, hold_line)?
        .collect::<Result<_, _>>()?;
    Ok(HoldsFound {
        lines,
        total: total.unsigned_abs(),
    })
}

impl StaffApiReads for ElzevirStore {
    fn holds(
        &self,
        actor: StaffId,
        asked: &HoldsAsked,
        page: (usize, usize),
    ) -> Result<HoldsFound, StaffApiReadError> {
        self.readers()
            .read(|db| holds(db, actor, asked, page))
            .map_err(unavailable)
    }

    fn item(&self, named: &ItemNamed) -> Result<Option<(InstanceId, ItemId)>, StaffApiReadError> {
        self.readers()
            .read(|db| item(db, named))
            .map_err(unavailable)
    }

    fn waiting(&self, instance: InstanceId) -> Result<Option<Waiting>, StaffApiReadError> {
        self.readers()
            .read(|db| waiting(db, instance))
            .map_err(unavailable)
    }

    fn patron_named(
        &self,
        actor: StaffId,
        named: &PatronNamed,
    ) -> Result<Option<PatronId>, StaffApiReadError> {
        self.readers()
            .read(|db| patron_named(db, actor, named))
            .map_err(unavailable)
    }

    fn patrons(
        &self,
        actor: StaffId,
        asked: &PatronsAsked,
        page: (usize, usize),
    ) -> Result<PatronsFound, StaffApiReadError> {
        self.readers()
            .read(|db| patrons(db, actor, asked, page))
            .map_err(unavailable)
    }
}
