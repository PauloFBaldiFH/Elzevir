// SPDX-License-Identifier: GPL-3.0-or-later
//! An Instance's Items saved as one batch, all or nothing, and read for the grid
//! (docs/specs/catalog/items.md).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use elzevir_app::call_number::SavedVolume;
use elzevir_app::catalog::{
    CatalogOutput, CatalogReadError, CatalogRefusal, CodeLists, ItemData, ItemNotes, ItemOrigin,
    ItemStatus, Named, Place,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::items::{
    AutomaticBarcodes, GridItem, ItemColumn, ItemFields, ItemGridSource, ItemRow, ItemsUpdate,
    ReplacementPrice, RowProblem, RowRefusal, repeated_barcodes,
};
use elzevir_app::staff_profiles::Reach;
use elzevir_app::temporary_places::{PlacesPage, PlacesWanted};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::automatic_barcodes::AutomaticRun;
use crate::catalog::{Places, insert_item, lookup, record_changed, refused, status_at};
use crate::editing::{check_version, version};
use crate::policy::scanned_barcode;
use crate::registries::{barcode_prefix, with_first_place};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Saved = Result<CatalogOutput, CommandFailed<WriteRefusal>>;

/// `catalog.save_items` (items 3 to 9).
pub(crate) fn save_items(tx: &WriteTx<'_>, update: &ItemsUpdate) -> Saved {
    let connection = tx.connection();
    let instance = update.instance;
    let current = version(
        connection,
        "SELECT row_version FROM instances WHERE id = ?1",
        instance.0,
    )?
    .ok_or_else(|| refused(CatalogRefusal::UnknownInstance(instance)))?;
    check_version(update.row_version, current)?;
    if update.rows.is_empty() {
        return Ok(CatalogOutput::ItemsSaved {
            instance,
            row_version: current,
            items: Vec::new(),
            automatic: Vec::new(),
        });
    }
    let update = &with_read_barcodes(connection, update).map_err(StoreError::from)?;
    let reach = crate::items_apart::items_kept_to(tx)?;
    let mut refusals = refusals(connection, instance, &update.rows, &reach)?;
    if !refusals.is_empty() {
        refusals.sort_by_key(|refusal| refusal.row);
        return Err(refused(CatalogRefusal::ItemRows(refusals)));
    }
    let automatic = automatic_barcodes(connection, update)?;
    // Barcodes may move between rows of the batch (item 6): the existing rows let go of
    // theirs first, so no intermediate state breaks the unique index.
    for id in update.rows.iter().filter_map(|row| row.id) {
        connection
            .execute(
                "UPDATE items SET barcode = NULL WHERE id = ?1",
                params![id.0],
            )
            .map_err(StoreError::from)?;
    }
    let mut items = Vec::with_capacity(update.rows.len());
    for (row, given) in update.rows.iter().zip(&automatic) {
        let item = match (row.id, given) {
            (Some(id), _) => {
                update_item(connection, id, &row.fields)?;
                id
            }
            (None, Some(barcode)) => {
                let fields = ItemFields {
                    barcode: Some(barcode.clone()),
                    ..row.fields.clone()
                };
                add_grid_item(connection, instance, &fields)?
            }
            (None, None) => add_grid_item(connection, instance, &row.fields)?,
        };
        if let ReplacementPrice::Is(price) = row.replacement_price {
            connection
                .execute(
                    "UPDATE items SET replacement_price_cents = ?2 WHERE id = ?1",
                    params![item.0, price.map(|price| price.0)],
                )
                .map_err(StoreError::from)?;
        }
        items.push(item);
    }
    record_changed(tx, instance)?;
    let row_version = version(
        connection,
        "SELECT row_version FROM instances WHERE id = ?1",
        instance.0,
    )?
    .unwrap_or(current + 1);
    Ok(CatalogOutput::ItemsSaved {
        instance,
        row_version,
        items,
        automatic,
    })
}

/// The batch with each barcode read the way a scan of it will be (docs/specs/circulation/
/// checkout.md, item 12a), so a label scanned into the grid is found at the desk.
///
/// Koha: `Koha::Item::store`, `cataloguing/additem.pl`.
fn with_read_barcodes<'a>(
    connection: &Connection,
    update: &'a ItemsUpdate,
) -> rusqlite::Result<Cow<'a, ItemsUpdate>> {
    let mut update = Cow::Borrowed(update);
    for index in 0..update.rows.len() {
        let Some(typed) = update
            .rows
            .get(index)
            .and_then(|row| row.fields.barcode.as_deref())
        else {
            continue;
        };
        let read = scanned_barcode(connection, typed)?;
        if read != typed {
            let read = read.into_owned();
            if let Some(row) = update.to_mut().rows.get_mut(index) {
                row.fields.barcode = Some(read);
            }
        }
    }
    Ok(update)
}

/// The automatic barcode of each new row left without one, in the batch's order, given
/// before anything is written (automatic-barcodes.md, items 8 and 9): consecutive in row
/// order, never one a row of the batch types, and each row's own home branch prefix for
/// the branch format. A row that cannot get one refuses the batch on its barcode cell.
fn automatic_barcodes(
    connection: &Connection,
    update: &ItemsUpdate,
) -> Result<Vec<Option<String>>, CommandFailed<WriteRefusal>> {
    let mut given = vec![None; update.rows.len()];
    let Some(AutomaticBarcodes { format, today }) = update.automatic else {
        return Ok(given);
    };
    if format == AutoBarcode::Off {
        return Ok(given);
    }
    let mut run = AutomaticRun::new(format, today);
    for barcode in update
        .rows
        .iter()
        .filter_map(|row| row.fields.barcode.as_deref())
    {
        run.reserve(barcode);
    }
    let mut refusals = Vec::new();
    for (position, (row, slot)) in update.rows.iter().zip(&mut given).enumerate() {
        // Only new Items get one; a saved Item without a barcode keeps it empty.
        if row.id.is_some() || row.fields.barcode.is_some() {
            continue;
        }
        let prefix =
            barcode_prefix(connection, row.fields.home_branch).map_err(StoreError::from)?;
        let problem = match run
            .next(connection, prefix.as_ref())
            .map_err(StoreError::from)?
        {
            Ok(barcode) => {
                *slot = barcode;
                continue;
            }
            Err(AutomaticRefusal::NoPrefix) => RowProblem::NoBarcodePrefix,
            Err(AutomaticRefusal::Exhausted | AutomaticRefusal::AllTaken) => {
                RowProblem::NoAutomaticBarcode
            }
        };
        refusals.push(RowRefusal {
            row: position,
            column: ItemColumn::Barcode,
            problem,
        });
    }
    if refusals.is_empty() {
        Ok(given)
    } else {
        Err(refused(CatalogRefusal::ItemRows(refusals)))
    }
}

/// Every cell of the batch the catalog refuses (item 5), found before anything is
/// written.
fn refusals(
    connection: &Connection,
    instance: InstanceId,
    rows: &[ItemRow],
    reach: &Reach,
) -> Result<Vec<RowRefusal>, StoreError> {
    let mut refusals = repeated_barcodes(rows);
    refusals.extend(crate::cataloging_rules::rows_numbers(connection, rows)?);
    let mut owned = Vec::with_capacity(rows.len());
    for row in rows {
        owned.push(match row.id {
            Some(id) => {
                let instance_of_item: Option<i64> = connection
                    .query_row(
                        "SELECT instance_id FROM items WHERE id = ?1",
                        params![id.0],
                        |row| row.get(0),
                    )
                    .optional()?;
                instance_of_item == Some(instance.0)
            }
            None => true,
        });
    }
    // The barcode each existing Item of the batch ends with.
    let moving: HashMap<i64, Option<&str>> = rows
        .iter()
        .zip(&owned)
        .filter(|(_, owned)| **owned)
        .filter_map(|(row, _)| row.id.map(|id| (id.0, row.fields.barcode.as_deref())))
        .collect();
    for (position, (row, owned)) in rows.iter().zip(&owned).enumerate() {
        let mut refuse = |column, problem| {
            refusals.push(RowRefusal {
                row: position,
                column,
                problem,
            });
        };
        if !owned {
            refuse(ItemColumn::Row, RowProblem::UnknownItem);
        }
        check_places(connection, &row.fields, &mut refuse)?;
        if let Some((column, problem)) =
            crate::items_apart::row_problem(connection, reach, row.id, &row.fields)?
        {
            refuse(column, problem);
        }
        if let Some(id) = row.id
            && let Some(kept) =
                crate::course_rules::keep_home(connection, id, row.fields.home_branch)?
        {
            refuse(ItemColumn::HomeBranch, kept.problem());
        }
        if let Some(barcode) = &row.fields.barcode {
            let holder = lookup(
                connection,
                "SELECT id FROM items WHERE barcode = ?1",
                barcode,
            )?;
            // Taken, unless by this row's own Item or by an Item of the batch that lets
            // go of it.
            let taken = holder.is_some_and(|holder| {
                Some(ItemId(holder)) != row.id
                    && moving
                        .get(&holder)
                        .is_none_or(|ends_with| *ends_with == Some(barcode.as_str()))
            });
            if taken {
                refuse(ItemColumn::Barcode, RowProblem::BarcodeTaken);
            }
        }
    }
    Ok(refusals)
}

pub(crate) fn check_places(
    connection: &Connection,
    fields: &ItemFields,
    mut refuse: impl FnMut(ItemColumn, RowProblem),
) -> Result<(), StoreError> {
    if !exists(
        connection,
        "SELECT 1 FROM branches WHERE id = ?1",
        fields.home_branch.0,
    )? {
        refuse(ItemColumn::HomeBranch, RowProblem::UnknownBranch);
    }
    if !exists(
        connection,
        "SELECT 1 FROM branches WHERE id = ?1",
        fields.holding_branch.0,
    )? {
        refuse(ItemColumn::HoldingBranch, RowProblem::UnknownBranch);
    }
    if !exists(
        connection,
        "SELECT 1 FROM circulation_policies WHERE id = ?1",
        fields.policy.0,
    )? {
        refuse(ItemColumn::Policy, RowProblem::UnknownPolicy);
    }
    // A shelving place or collection belongs to one branch: the Item's home one.
    let in_branch = |sql: &str, id: i64| -> Result<bool, StoreError> {
        Ok(connection
            .query_row(sql, params![id, fields.home_branch.0], |_| Ok(()))
            .optional()?
            .is_some())
    };
    if let Some(location) = fields.location
        && !in_branch(
            "SELECT 1 FROM sublocations WHERE id = ?1 AND branch_id = ?2",
            location.0,
        )?
    {
        refuse(ItemColumn::Location, RowProblem::NotInBranch);
    }
    if let Some(collection) = fields.collection
        && !in_branch(
            "SELECT 1 FROM collections WHERE id = ?1 AND branch_id = ?2",
            collection.0,
        )?
    {
        refuse(ItemColumn::Collection, RowProblem::NotInBranch);
    }
    Ok(())
}

fn exists(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// The rows a grid row names, checked in `refusals` inside the same savepoint.
fn places(fields: &ItemFields) -> Places {
    Places {
        home: fields.home_branch.0,
        holding: fields.holding_branch.0,
        policy: fields.policy.0,
        location: fields.location.map(|id| id.0),
        collection: fields.collection.map(|id| id.0),
    }
}

pub(crate) fn update_item(
    connection: &Connection,
    id: ItemId,
    fields: &ItemFields,
) -> Result<(), CommandFailed<WriteRefusal>> {
    write_item(connection, id, fields, false)
}

/// A retained shelving location or collection cannot follow an Item to another home branch.
pub(crate) fn check_retained_places(
    connection: &Connection,
    id: ItemId,
    places: &Places,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let invalid = connection
        .query_row(
            "SELECT home_branch <> ?2 AND ((sublocation_id IS NOT NULL AND ?3 IS NULL)
                OR (collection_id IS NOT NULL AND ?4 IS NULL)) FROM items WHERE id = ?1",
            params![id.0, places.home, places.location, places.collection],
            |r| r.get::<_, bool>(0),
        )
        .map_err(StoreError::from)?;
    if invalid {
        return Err(refused(CatalogRefusal::ImportConflict(
            "retained Item location or collection belongs to a different home library".into(),
        )));
    }
    if crate::course_rules::keep_home(connection, id, BranchId(places.home))
        .map_err(StoreError::from)?
        .is_some()
    {
        return Err(refused(CatalogRefusal::ImportConflict(
            "a course or a temporary place keeps the Item in a location or a collection of its home library".into(),
        )));
    }
    Ok(())
}

pub(crate) fn write_item(
    connection: &Connection,
    id: ItemId,
    fields: &ItemFields,
    preserve_absent: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let places = places(fields);
    if preserve_absent {
        check_retained_places(connection, id, &places)?;
    }
    connection
        .execute(
            "UPDATE items SET barcode = ?2, inventory_number = CASE WHEN ?12 THEN coalesce(?3,inventory_number) ELSE ?3 END, home_branch = ?4,
                              holding_branch = ?5, policy_id = ?6, call_number = CASE WHEN ?12 THEN coalesce(?7,call_number) ELSE ?7 END,
                              sublocation_id = CASE WHEN ?12 THEN coalesce(?8,sublocation_id) ELSE ?8 END, collection_id = CASE WHEN ?12 THEN coalesce(?9,collection_id) ELSE ?9 END, copy_number = CASE WHEN ?12 THEN coalesce(?10,copy_number) ELSE ?10 END,
                              price_cents = CASE WHEN ?12 THEN coalesce(?11,price_cents) ELSE ?11 END, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                fields.barcode,
                fields.inventory_number,
                places.home,
                places.holding,
                places.policy,
                fields.call_number,
                places.location,
                places.collection,
                fields.copy_number,
                fields.price.map(|money| money.0),preserve_absent
            ],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// A new Item: the grid's columns, normal status and nothing else (item 2).
pub(crate) fn add_grid_item(
    connection: &Connection,
    instance: InstanceId,
    fields: &ItemFields,
) -> Result<ItemId, CommandFailed<WriteRefusal>> {
    let places = with_first_place(connection, places(fields))?;
    let item = ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: fields.barcode.clone(),
        inventory_number: fields.inventory_number.clone(),
        home_branch: String::new(),
        holding_branch: String::new(),
        item_type: String::new(),
        call_number: fields.call_number.clone(),
        location: None,
        collection: None,
        price: fields.price,
        replacement_price: None,
        copy_number: fields.copy_number.clone(),
        status: ItemStatus::default(),
        acquired_on: None,
        notes: ItemNotes::default(),
        origin: ItemOrigin::default(),
    };
    insert_item(connection, instance, &item, &places)
}

impl ItemGridSource for ElzevirStore {
    fn barcodes_starting(&self, head: &str) -> Result<Vec<String>, CatalogReadError> {
        self.readers()
            .read(|c| crate::item_list::barcodes_starting(c, head))
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn temporary_places(
        &self,
        wanted: &PlacesWanted,
        offset: usize,
    ) -> Result<PlacesPage, CatalogReadError> {
        self.readers()
            .read(|c| crate::temporary_places::page(c, wanted, offset))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn temporary_place_numbers(&self, wanted: &PlacesWanted) -> Result<Vec<i64>, CatalogReadError> {
        self.readers()
            .read(|c| crate::temporary_places::numbers(c, wanted))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn listed_items(
        &self,
        list: &elzevir_app::item_list::ItemList,
    ) -> Result<Vec<elzevir_app::item_list::ListLine>, CatalogReadError> {
        self.readers()
            .read(|c| crate::item_list::listed_items(c, list))
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn shelf_matches(
        &self,
        instance: InstanceId,
        probes: &[elzevir_app::call_number::ShelfProbe],
    ) -> Result<Vec<Vec<elzevir_app::call_number::ShelfMatch>>, CatalogReadError> {
        self.readers()
            .read(|c| crate::shelf::matches(c, instance, probes))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn shelf_place(
        &self,
        query: &elzevir_app::call_number::ShelfQuery,
    ) -> Result<elzevir_app::call_number::ShelfPlace, CatalogReadError> {
        self.readers()
            .read(|c| crate::shelf::place(c, query))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn author_numbers(
        &self,
        instance: InstanceId,
        area: &elzevir_app::call_number::ShelfProbe,
    ) -> Result<Vec<String>, CatalogReadError> {
        self.readers()
            .read(|c| crate::shelf::author_numbers(c, instance, area))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn class_entries(
        &self,
        instance: InstanceId,
        area: &elzevir_app::call_number::ShelfProbe,
        class: &str,
    ) -> Result<Vec<elzevir_app::call_number::ClassEntry>, CatalogReadError> {
        self.readers()
            .read(|c| crate::shelf::class_entries(c, instance, area, class))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn hub_title(
        &self,
        hub: elzevir_domain::catalog::HubId,
    ) -> Result<Option<String>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.query_row("SELECT title FROM hubs WHERE id = ?1", [hub.0], |row| {
                    row.get(0)
                })
                .optional()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn kept_numbers(&self, instance: InstanceId) -> Result<HashSet<ItemId>, CatalogReadError> {
        self.readers()
            .read(|c| crate::kept_numbers::of_instance(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn volumes(
        &self,
        instance: InstanceId,
    ) -> Result<HashMap<ItemId, SavedVolume>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare(
                    "SELECT item_issues.item_id, enumeration, chronology, statement
                     FROM items JOIN item_issues ON item_issues.item_id = items.id
                     WHERE items.instance_id = ?1",
                )?;
                statement
                    .query_map([instance.0], |row| {
                        let part = |at| row.get::<_, Option<String>>(at);
                        let [enumeration, chronology, designation] = [part(1)?, part(2)?, part(3)?];
                        let saved = SavedVolume::new(
                            enumeration.as_deref(),
                            chronology.as_deref(),
                            designation.as_deref(),
                        );
                        Ok((ItemId(row.get(0)?), saved))
                    })?
                    .collect()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn instance_of(&self, item: ItemId) -> Result<Option<InstanceId>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT instance_id FROM items WHERE id = ?1",
                    params![item.0],
                    |row| row.get(0).map(InstanceId),
                )
                .optional()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn grid_items(&self, instance: InstanceId) -> Result<Vec<GridItem>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare(
                    "SELECT items.id, barcode, inventory_number, home_branch, holding_branch,
                            policy_id, call_number, sublocation_id, collection_id,
                            copy_number, price_cents,
                            not_for_loan, damaged, lost, withdrawn, restricted,
                            replacement_price_cents
                     FROM items
                     WHERE instance_id = ?1 ORDER BY items.id",
                )?;
                statement
                    .query_map(params![instance.0], |row| {
                        Ok(GridItem {
                            id: ItemId(row.get(0)?),
                            fields: ItemFields {
                                barcode: row.get(1)?,
                                inventory_number: row.get(2)?,
                                home_branch: BranchId(row.get(3)?),
                                holding_branch: BranchId(row.get(4)?),
                                policy: PolicyId(row.get(5)?),
                                call_number: row.get(6)?,
                                location: row.get::<_, Option<i64>>(7)?.map(SublocationId),
                                collection: row.get::<_, Option<i64>>(8)?.map(CollectionId),
                                copy_number: row.get(9)?,
                                price: row.get::<_, Option<i64>>(10)?.map(Money),
                            },
                            replacement_price: row.get::<_, Option<i64>>(16)?.map(Money),
                            status: status_at(row, 11)?,
                            courses: crate::course_rules::named_of(c, ItemId(row.get(0)?))?,
                            taken: crate::temporary_places::of_item(c, ItemId(row.get(0)?))?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }
}

/// The registries with their names, by name (item 29).
pub(crate) fn code_lists(c: &Connection) -> Result<CodeLists, rusqlite::Error> {
    let mut branches =
        c.prepare("SELECT id, name FROM branches ORDER BY name COLLATE NAMES, id")?;
    let branches = branches
        .query_map([], |row| {
            Ok(Named {
                id: BranchId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut policies =
        c.prepare("SELECT id, name FROM circulation_policies ORDER BY name COLLATE NAMES, id")?;
    let policies = policies
        .query_map([], |row| {
            Ok(Named {
                id: PolicyId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CodeLists {
        branches,
        contacts: crate::registries::contacts(c)?,
        barcode_prefixes: crate::registries::barcode_prefixes(c)?,
        work_networks: crate::registries::work_networks(c)?,
        requests_mails: crate::registries::requests_mails(c)?,
        registration_branches: crate::self_registration::branches_marked(c)?,
        new_item_places: crate::registries::new_item_places(c)?,
        read_here: crate::desk_statuses::read_here(c)?,
        not_public: crate::registries::not_public(c)?,
        without_pickup: crate::registries::without_pickup(c)?,
        policies,
        // Read by the screens that make Items.
        not_lent_in_koha: std::collections::BTreeSet::new(),
        locations: places_of(
            c,
            "SELECT id, branch_id, name FROM sublocations ORDER BY name COLLATE NAMES, id",
            SublocationId,
        )?,
        collections: places_of(
            c,
            "SELECT id, branch_id, name FROM collections ORDER BY name COLLATE NAMES, id",
            CollectionId,
        )?,
        groups: crate::branch_groups::stored(c)?,
        edge: edge_names(c)?,
        // The repository's names are read by the screen that shows them.
        digital_collections: std::collections::BTreeMap::new(),
    })
}

/// The Koha codes of the edge with the names of their rows, in code order.
fn edge_names(c: &Connection) -> Result<Vec<NamedCode>, rusqlite::Error> {
    let mut statement = c.prepare(
        "SELECT k.kind, k.code, COALESCE(b.name, s.name, l.name, p.name) FROM koha_codes k
         LEFT JOIN branches b ON k.kind = 1 AND b.id = k.local_id
         LEFT JOIN sublocations s ON k.kind = 2 AND s.id = k.local_id
         LEFT JOIN collections l ON k.kind = 3 AND l.id = k.local_id
         LEFT JOIN circulation_policies p ON k.kind = 4 AND p.id = k.local_id
         ORDER BY k.kind, k.code, k.local_id",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind, code, name)| {
            let table = match kind {
                1 => CodeTable::Branch,
                2 => CodeTable::Location,
                3 => CodeTable::Collection,
                _ => CodeTable::ItemType,
            };
            // A code whose row is gone names nothing.
            name.map(|name| NamedCode { table, code, name })
        })
        .collect())
}

/// Every row of a per-branch list.
fn places_of<Id>(
    c: &Connection,
    sql: &'static str,
    id: fn(i64) -> Id,
) -> Result<Vec<Place<Id>>, rusqlite::Error> {
    let mut statement = c.prepare(sql)?;
    statement
        .query_map([], |row| {
            Ok(Place {
                id: id(row.get(0)?),
                branch: BranchId(row.get(1)?),
                name: row.get(2)?,
            })
        })?
        .collect()
}
