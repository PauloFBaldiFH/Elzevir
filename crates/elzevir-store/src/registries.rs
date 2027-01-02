// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.change_registry`: branches, shelving places, collections and circulation
//! policies created, renamed and deleted by the library
//! (docs/specs/catalog/complete-bibframe.md, items 23d and 23f), and the barcode prefix
//! of each branch (docs/specs/catalog/automatic-barcodes.md, item 6) and the shelving place
//! where its new Items start (docs/specs/catalog/items.md, items 44 to 47).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::registries::{
    BranchContact, RegistryChange, RegistryEntry, RegistryList, RegistryRefusal, checked,
};
use elzevir_domain::barcode_format::BarcodePrefix;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_domain::work_network::WorkNetwork;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::{Places, refused};
use crate::next_id::next_id;
use crate::places::{self, Coded};
use crate::{CommandFailed, StoreError, WriteTx};

type Changed = Result<CatalogOutput, CommandFailed<WriteRefusal>>;

/// The constant SQL of one registry.
struct Table {
    coded: Coded,
    exists: &'static str,
    /// The id and the name of each row of the same list: `?1` the row (null for a new one),
    /// `?2` the branch of a per-branch list.
    names: &'static str,
    rename: &'static str,
    /// Counts what uses the row. What names it by a foreign key may be left out: the
    /// database refuses to delete the row, and [`delete_unused`] says it is in use.
    users: &'static str,
    delete: &'static str,
}

const BRANCHES: Table = Table {
    coded: Coded::Branch,
    exists: "SELECT 1 FROM branches WHERE id = ?1",
    names: "SELECT id, name FROM branches WHERE ?1 IS ?1 AND ?2 IS NULL",
    rename: "UPDATE branches SET name = ?2, row_version = row_version + 1 WHERE id = ?1",
    users: "SELECT (SELECT count(*) FROM items WHERE home_branch = ?1 OR holding_branch = ?1)
                 + (SELECT count(*) FROM sublocations WHERE branch_id = ?1)
                 + (SELECT count(*) FROM collections WHERE branch_id = ?1)
                 + (SELECT count(*) FROM call_number_profiles
                    WHERE json_extract(profile, '$.scope') = CAST(?1 AS TEXT))
                 + (SELECT count(*) FROM patrons WHERE branch_id = ?1)
                 + (SELECT count(*) FROM interlibrary_requests WHERE branch_id = ?1)
                 + (SELECT count(*) FROM interlibrary_batches WHERE branch_id = ?1)
                 + (SELECT count(*) FROM sip_terminals WHERE branch_id = ?1)
                 + (SELECT count(*) FROM self_service_stations WHERE branch_id = ?1)
                 + (SELECT count(*) FROM sales WHERE branch_id = ?1)
                 + (SELECT count(*) FROM rotation_stages WHERE branch_id = ?1)
                 + (SELECT count(*) FROM edi_own_codes WHERE branch_id = ?1)
                 + (SELECT count(*) FROM item_limits WHERE branch_id = ?1)
                 + (SELECT count(*) FROM sale_article_branches WHERE branch_id = ?1)
                 + (SELECT count(*) FROM sip_sort_rules
                    WHERE branch_id = ?1 OR home_branch = ?1)
                 + (SELECT count(*) FROM circulation_rules WHERE branch_id = ?1)
                 + (SELECT count(*) FROM circulation_exceptions WHERE branch_id = ?1)
                 + (SELECT count(*) FROM overdue_notice_rules WHERE branch_id = ?1)
                 + (SELECT count(*) FROM account_lines WHERE branch_id = ?1)
                 + (SELECT count(*) FROM patron_discharges WHERE branch_id = ?1)
                 + (SELECT count(*) FROM patron_sign_in_providers WHERE newcomer_branch = ?1)",
    delete: "DELETE FROM branches WHERE id = ?1",
};

const SUBLOCATIONS: Table = Table {
    coded: Coded::Sublocation,
    exists: "SELECT 1 FROM sublocations WHERE id = ?1",
    names: "SELECT id, name FROM sublocations
             WHERE branch_id = coalesce(?2, (SELECT branch_id FROM sublocations WHERE id = ?1))",
    rename: "UPDATE sublocations SET name = ?2, row_version = row_version + 1 WHERE id = ?1",
    users: "SELECT (SELECT count(*) FROM items WHERE sublocation_id = ?1)
                 + (SELECT count(*) FROM items_in_passing p JOIN items i
                        ON i.id = p.item_id AND i.sublocation_id = p.at_sublocation
                    WHERE p.own_sublocation = ?1)
                 + (SELECT count(*) FROM shelf_rules
                    WHERE from_sublocation = ?1 OR to_sublocation = ?1)
                 + (SELECT count(*) FROM items_without_renewal WHERE sublocation_id = ?1)
                 + (SELECT count(*) FROM course_item_rules WHERE sublocation_id = ?1)
                 + (SELECT count(*) FROM item_temporary_places WHERE sublocation_id = ?1)
                 + (SELECT count(*) FROM sip_sort_rules WHERE sublocation_id = ?1)
                 + (SELECT count(*) FROM branch_new_item_places WHERE sublocation_id = ?1)",
    delete: "DELETE FROM sublocations WHERE id = ?1",
};

const COLLECTIONS: Table = Table {
    coded: Coded::Collection,
    exists: "SELECT 1 FROM collections WHERE id = ?1",
    names: "SELECT id, name FROM collections
             WHERE branch_id = coalesce(?2, (SELECT branch_id FROM collections WHERE id = ?1))",
    rename: "UPDATE collections SET name = ?2, row_version = row_version + 1 WHERE id = ?1",
    users: "SELECT (SELECT count(*) FROM items WHERE collection_id = ?1)
                 + (SELECT count(*) FROM items_without_renewal WHERE collection_id = ?1)
                 + (SELECT count(*) FROM course_item_rules WHERE collection_id = ?1)
                 + (SELECT count(*) FROM sip_sort_rules WHERE collection_id = ?1)
                 + (SELECT count(*) FROM call_number_profiles
                    WHERE json_extract(profile, '$.scope') = (SELECT branch_id || '/' || id
                        FROM collections WHERE id = ?1))",
    delete: "DELETE FROM collections WHERE id = ?1",
};

const POLICIES: Table = Table {
    coded: Coded::Policy,
    exists: "SELECT 1 FROM circulation_policies WHERE id = ?1",
    names: "SELECT id, name FROM circulation_policies WHERE ?1 IS ?1 AND ?2 IS NULL",
    rename: "UPDATE circulation_policies SET name = ?2, row_version = row_version + 1
             WHERE id = ?1",
    users: "SELECT (SELECT count(*) FROM items WHERE policy_id = ?1)
                 + (SELECT count(*) FROM items_without_renewal WHERE policy_id = ?1)
                 + (SELECT count(*) FROM course_item_rules WHERE policy_id = ?1)
                 + (SELECT count(*) FROM sip_sort_rules WHERE policy_id = ?1)
                 + (SELECT count(*) FROM circulation_rules WHERE policy_id = ?1)
                 + (SELECT count(*) FROM subscription_policies
                    WHERE new_items = ?1 OR previous_issues = ?1)",
    delete: "DELETE FROM circulation_policies WHERE id = ?1",
};

const fn table_of(entry: RegistryEntry) -> (&'static Table, i64) {
    match entry {
        RegistryEntry::Branch(BranchId(id)) => (&BRANCHES, id),
        RegistryEntry::Sublocation(SublocationId(id)) => (&SUBLOCATIONS, id),
        RegistryEntry::Collection(CollectionId(id)) => (&COLLECTIONS, id),
        RegistryEntry::Policy(PolicyId(id)) => (&POLICIES, id),
    }
}

fn refuse(refusal: RegistryRefusal) -> CommandFailed<WriteRefusal> {
    refused(CatalogRefusal::Registry(refusal))
}

fn found(
    connection: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, args, |_| Ok(()))
        .optional()?
        .is_some())
}

/// Whether another row than `row` has the name in its list, that of `branch` when it is new.
fn name_taken(
    connection: &Connection,
    table: &Table,
    name: &str,
    (row, branch): (Option<i64>, Option<i64>),
) -> Result<bool, StoreError> {
    let taken = crate::names::taken(connection, table.names, params![row, branch], name, row)?;
    Ok(taken)
}

/// `catalog.change_registry`.
pub(crate) fn change_registry(tx: &WriteTx<'_>, change: &RegistryChange) -> Changed {
    let connection = tx.connection();
    let change = checked(change.clone()).map_err(refuse)?;
    let entry = match change {
        RegistryChange::Create { list, name } => Some(create(connection, list, &name)?),
        RegistryChange::Rename { entry, name } => {
            let (table, id) = table_of(entry);
            exists(connection, table, id)?;
            if name_taken(connection, table, &name, (Some(id), None))? {
                return Err(refuse(RegistryRefusal::NameTaken));
            }
            connection
                .execute(table.rename, params![id, name])
                .map_err(StoreError::from)?;
            Some(entry)
        }
        RegistryChange::Delete(entry) => {
            let (table, id) = table_of(entry);
            exists(connection, table, id)?;
            if !delete_unused(connection, entry)? {
                return Err(refuse(RegistryRefusal::InUse));
            }
            None
        }
        RegistryChange::Contact {
            branch,
            contact,
            read,
        } => {
            exists(connection, &BRANCHES, branch.0)?;
            crate::read_marks::unchanged(
                read.as_ref(),
                || {
                    let stored = contacts(connection)?;
                    let of = stored.into_iter().find(|(id, _)| *id == branch);
                    let contact = of.map(|(_, contact)| contact).unwrap_or_default();
                    Ok::<_, rusqlite::Error>(Some(ReadMark::of(&contact)))
                },
                CatalogRefusal::Registry(RegistryRefusal::Stale),
            )?;
            set_contact(connection, branch, &contact)?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::BarcodePrefix { branch, prefix } => {
            exists(connection, &BRANCHES, branch.0)?;
            set_barcode_prefix(connection, branch, prefix.as_deref())?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::Registration { branch, offered } => {
            exists(connection, &BRANCHES, branch.0)?;
            crate::self_registration::offer_branch(connection, branch, offered)?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::WorkNetwork { branch, network } => {
            exists(connection, &BRANCHES, branch.0)?;
            set_work_network(connection, branch.0, network.as_deref())?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::RequestsMail { branch, email } => {
            exists(connection, &BRANCHES, branch.0)?;
            set_requests_mail(connection, branch.0, email.as_deref())?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::NewItemPlace { branch, place } => {
            exists(connection, &BRANCHES, branch.0)?;
            set_new_item_place(connection, branch, place)?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::InTheOpac { branch, shown } => {
            exists(connection, &BRANCHES, branch.0)?;
            show_in_the_opac(connection, branch, shown).map_err(StoreError::from)?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::HoldPickup { branch, taken } => {
            exists(connection, &BRANCHES, branch.0)?;
            take_pickup(connection, branch, taken).map_err(StoreError::from)?;
            Some(RegistryEntry::Branch(branch))
        }
        RegistryChange::KohaNewItemPlace { code } => {
            koha_new_item_place(connection, &code)?;
            None
        }
    };
    Ok(CatalogOutput::RegistryChanged(entry))
}

/// Whether a delete was refused because another row names the one that would go: a past loan,
/// a cash session, a rule.
fn names_it(error: &rusqlite::Error) -> bool {
    error
        .sqlite_error()
        .is_some_and(|error| error.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY)
}

/// Deletes `entry` when nothing uses it; whether it went.
pub(crate) fn delete_unused(
    connection: &Connection,
    entry: RegistryEntry,
) -> Result<bool, StoreError> {
    let (table, id) = table_of(entry);
    let users: i64 = connection.query_row_cached(table.users, params![id], |row| row.get(0))?;
    if users > 0 {
        return Ok(false);
    }
    match connection.execute_cached(table.delete, params![id]) {
        Ok(_) => {}
        Err(error) if names_it(&error) => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    // Its Koha code names nothing now.
    connection.execute_cached(
        "DELETE FROM koha_codes WHERE kind = ?1 AND local_id = ?2",
        params![table.coded as i64, id],
    )?;
    Ok(true)
}

fn exists(
    connection: &Connection,
    table: &Table,
    id: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if found(connection, table.exists, params![id])? {
        Ok(())
    } else {
        Err(refuse(RegistryRefusal::Unknown))
    }
}

fn create(
    connection: &Connection,
    list: RegistryList,
    name: &str,
) -> Result<RegistryEntry, CommandFailed<WriteRefusal>> {
    let (table, branch, insert) = match list {
        RegistryList::Branches => (
            &BRANCHES,
            None,
            concat!(
                "INSERT INTO branches (id, name) VALUES (",
                next_id!(branches),
                ", ?1)"
            ),
        ),
        RegistryList::Policies => (
            &POLICIES,
            None,
            concat!(
                "INSERT INTO circulation_policies (id, name) VALUES (",
                next_id!(circulation_policies),
                ", ?1)"
            ),
        ),
        RegistryList::Sublocations(branch) => (
            &SUBLOCATIONS,
            Some(branch),
            "INSERT INTO sublocations (name, branch_id) VALUES (?1, ?2)",
        ),
        RegistryList::Collections(branch) => (
            &COLLECTIONS,
            Some(branch),
            "INSERT INTO collections (name, branch_id) VALUES (?1, ?2)",
        ),
    };
    if let Some(branch) = branch {
        exists(connection, &BRANCHES, branch.0)?;
    }
    let branch = branch.map(|branch| branch.0);
    if name_taken(connection, table, name, (None, branch))? {
        return Err(refuse(RegistryRefusal::NameTaken));
    }
    match branch {
        Some(branch) => connection.execute(insert, params![name, branch]),
        None => connection.execute(insert, params![name]),
    }
    .map_err(StoreError::from)?;
    let id = connection.last_insert_rowid();
    Ok(match list {
        RegistryList::Branches => RegistryEntry::Branch(BranchId(id)),
        RegistryList::Policies => RegistryEntry::Policy(PolicyId(id)),
        RegistryList::Sublocations(_) => RegistryEntry::Sublocation(SublocationId(id)),
        RegistryList::Collections(_) => RegistryEntry::Collection(CollectionId(id)),
    })
}

fn set_contact(
    connection: &Connection,
    branch: BranchId,
    contact: &BranchContact,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE branches SET address = ?2, phone = ?3, email = ?4, url = ?5,
                             row_version = row_version + 1
         WHERE id = ?1",
        params![
            branch.0,
            contact.address,
            contact.phone,
            contact.email,
            contact.url
        ],
    )?;
    Ok(())
}

/// Sets or removes the barcode prefix of `branch`; a prefix another branch has, case
/// ignored, is refused (automatic-barcodes.md, item 6).
fn set_barcode_prefix(
    connection: &Connection,
    branch: BranchId,
    prefix: Option<&str>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(prefix) = prefix else {
        connection
            .execute(
                "DELETE FROM branch_barcode_prefixes WHERE branch_id = ?1",
                params![branch.0],
            )
            .map_err(StoreError::from)?;
        return Ok(());
    };
    let taken = found(
        connection,
        "SELECT 1 FROM branch_barcode_prefixes WHERE prefix = ?1 AND branch_id <> ?2",
        params![prefix, branch.0],
    )?;
    if taken {
        return Err(refuse(RegistryRefusal::PrefixTaken));
    }
    connection
        .execute(
            "INSERT INTO branch_barcode_prefixes (branch_id, prefix) VALUES (?1, ?2)
             ON CONFLICT (branch_id) DO UPDATE SET prefix = excluded.prefix",
            params![branch.0, prefix],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// Sets or removes the network of `branch`. Two branches may have the same one, as two desks
/// behind one address do.
pub(crate) fn set_work_network(
    connection: &Connection,
    branch: i64,
    network: Option<&str>,
) -> Result<(), StoreError> {
    match network {
        None => connection.execute(
            "DELETE FROM branch_work_networks WHERE branch_id = ?1",
            params![branch],
        )?,
        Some(network) => connection.execute(
            "INSERT INTO branch_work_networks (branch_id, network) VALUES (?1, ?2)
             ON CONFLICT (branch_id) DO UPDATE SET network = excluded.network",
            params![branch, network],
        )?,
    };
    Ok(())
}

/// The network of every branch that has one.
pub(crate) fn work_networks(
    c: &Connection,
) -> Result<BTreeMap<BranchId, WorkNetwork>, rusqlite::Error> {
    let mut statement = c.prepare_cached("SELECT branch_id, network FROM branch_work_networks")?;
    let rows = statement.query_map([], |row| {
        Ok((BranchId(row.get(0)?), row.get::<_, String>(1)?))
    })?;
    let mut networks = BTreeMap::new();
    for row in rows {
        let (branch, text) = row?;
        // The writer checks every network; a row that is not one anyway is left out rather
        // than failing the page.
        if let Ok(Some(network)) = WorkNetwork::parse(&text) {
            networks.insert(branch, network);
        }
    }
    Ok(networks)
}

/// Sets or removes the address `branch` reads the messages about requests to other libraries
/// at (interlibrary-loan.md, item 99).
pub(crate) fn set_requests_mail(
    connection: &Connection,
    branch: i64,
    email: Option<&str>,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE branches SET requests_email = ?2, row_version = row_version + 1 WHERE id = ?1",
        params![branch, email],
    )?;
    Ok(())
}

/// The address of every branch that has one for requests.
pub(crate) fn requests_mails(
    c: &Connection,
) -> Result<BTreeMap<BranchId, String>, rusqlite::Error> {
    c.prepare_cached("SELECT id, requests_email FROM branches WHERE requests_email IS NOT NULL")?
        .query_map([], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
        .collect()
}

/// Sets or removes the shelving place where the new Items of `branch` start: one of the
/// branch's own (items.md, item 44).
fn set_new_item_place(
    connection: &Connection,
    branch: BranchId,
    place: Option<SublocationId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(place) = place else {
        connection
            .execute(
                "DELETE FROM branch_new_item_places WHERE branch_id = ?1",
                params![branch.0],
            )
            .map_err(StoreError::from)?;
        return Ok(());
    };
    let set = connection
        .execute(
            "INSERT INTO branch_new_item_places (branch_id, sublocation_id)
             SELECT branch_id, id FROM sublocations WHERE id = ?2 AND branch_id = ?1
             ON CONFLICT (branch_id) DO UPDATE SET sublocation_id = excluded.sublocation_id",
            params![branch.0, place.0],
        )
        .map_err(StoreError::from)?;
    if set == 0 {
        return Err(refuse(RegistryRefusal::Unknown));
    }
    Ok(())
}

/// Shows `branch` in the OPAC, or keeps it out of there (docs/specs/opac/branches.md,
/// item 11).
pub(crate) fn show_in_the_opac(
    connection: &Connection,
    branch: BranchId,
    shown: bool,
) -> rusqlite::Result<()> {
    let sql = if shown {
        "DELETE FROM branches_not_public WHERE branch_id = ?1"
    } else {
        "INSERT OR IGNORE INTO branches_not_public (branch_id) VALUES (?1)"
    };
    connection.execute(sql, params![branch.0]).map(drop)
}

/// Lets holds be picked up at `branch`, or not (docs/specs/circulation/holds.md, item 5b).
pub(crate) fn take_pickup(
    connection: &Connection,
    branch: BranchId,
    taken: bool,
) -> rusqlite::Result<()> {
    let sql = if taken {
        "DELETE FROM branches_without_pickup WHERE branch_id = ?1"
    } else {
        "INSERT OR IGNORE INTO branches_without_pickup (branch_id) VALUES (?1)"
    };
    connection.execute(sql, params![branch.0]).map(drop)
}

/// The branches where no hold is picked up.
pub(crate) fn without_pickup(c: &Connection) -> rusqlite::Result<BTreeSet<BranchId>> {
    c.prepare_cached("SELECT branch_id FROM branches_without_pickup")?
        .query_map([], |row| row.get(0).map(BranchId))?
        .collect()
}

/// The branches the public does not see.
pub(crate) fn not_public(c: &Connection) -> rusqlite::Result<BTreeSet<BranchId>> {
    c.prepare("SELECT branch_id FROM branches_not_public")?
        .query_map([], |row| row.get(0).map(BranchId))?
        .collect()
}

/// Koha's one code for every branch: each branch starts its new Items at its own shelving
/// place with that code, created where the branch has none, as an Item with the code would
/// create it (items.md, item 47).
///
/// Koha: `NewItemsDefaultLocation`.
fn koha_new_item_place(
    connection: &Connection,
    code: &str,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let branches: Vec<i64> = connection
        .prepare("SELECT id FROM branches ORDER BY id")
        .and_then(|mut all| all.query_map([], |row| row.get(0))?.collect())
        .map_err(StoreError::from)?;
    for branch in branches {
        let place = places::place(connection, &places::SUBLOCATIONS, branch, code, None)?;
        set_new_item_place(connection, BranchId(branch), Some(SublocationId(place)))?;
    }
    Ok(())
}

/// `places` with the first shelving place of its home branch when it names none
/// (items.md, items 44 and 45). For an Item made here, never for one an import brings.
///
/// Koha: `Koha::Item::store`.
pub(crate) fn with_first_place(
    connection: &Connection,
    places: Places,
) -> Result<Places, StoreError> {
    if places.location.is_some() {
        return Ok(places);
    }
    let location = connection
        .query_row_cached(
            "SELECT sublocation_id FROM branch_new_item_places WHERE branch_id = ?1",
            params![places.home],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Places { location, ..places })
}

/// Where the new Items of each branch that chose a place start.
pub(crate) fn new_item_places(
    c: &Connection,
) -> Result<BTreeMap<BranchId, SublocationId>, rusqlite::Error> {
    c.prepare("SELECT branch_id, sublocation_id FROM branch_new_item_places")?
        .query_map([], |row| {
            Ok((BranchId(row.get(0)?), SublocationId(row.get(1)?)))
        })?
        .collect()
}

/// Gives a branch that came from Koha its Koha code as barcode prefix, when the branch
/// has none, the code is one, and no other branch has it (automatic-barcodes.md,
/// item 6).
pub(crate) fn prefix_from_koha_code(
    connection: &Connection,
    branch: i64,
    code: &str,
) -> Result<(), StoreError> {
    let Ok(prefix) = BarcodePrefix::parse(code) else {
        // A Koha code with a space, a dash or more than ten characters cannot start a
        // barcode here; the library types a prefix instead.
        return Ok(());
    };
    // Both the branch's own prefix and one taken by another branch keep what is there.
    connection.execute(
        "INSERT OR IGNORE INTO branch_barcode_prefixes (branch_id, prefix) VALUES (?1, ?2)",
        params![branch, prefix.as_str()],
    )?;
    Ok(())
}

/// The barcode prefix of `branch`, if it has one.
pub(crate) fn barcode_prefix(
    connection: &Connection,
    branch: BranchId,
) -> Result<Option<BarcodePrefix>, rusqlite::Error> {
    let text: Option<String> = connection
        .query_row(
            "SELECT prefix FROM branch_barcode_prefixes WHERE branch_id = ?1",
            params![branch.0],
            |row| row.get(0),
        )
        .optional()?;
    // The table's CHECK keeps every stored prefix valid.
    Ok(text.and_then(|text| BarcodePrefix::parse(&text).ok()))
}

/// The barcode prefix of every branch that has one, in branch name order.
pub(crate) fn barcode_prefixes(
    c: &Connection,
) -> Result<Vec<(BranchId, BarcodePrefix)>, rusqlite::Error> {
    let mut statement = c.prepare(
        "SELECT p.branch_id, p.prefix FROM branch_barcode_prefixes p
         JOIN branches b ON b.id = p.branch_id
         ORDER BY b.name COLLATE NAMES, b.id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((BranchId(row.get(0)?), row.get::<_, String>(1)?))
    })?;
    let mut prefixes = Vec::new();
    for row in rows {
        let (branch, text) = row?;
        // The table's CHECK keeps every stored prefix valid; a row that is not one
        // anyway is left out rather than failing the page.
        if let Ok(prefix) = BarcodePrefix::parse(&text) {
            prefixes.push((branch, prefix));
        }
    }
    Ok(prefixes)
}

/// The contact data of every branch that has some, by branch id.
pub(crate) fn contacts(c: &Connection) -> Result<Vec<(BranchId, BranchContact)>, rusqlite::Error> {
    let mut statement = c.prepare(
        "SELECT id, address, phone, email, url FROM branches
         WHERE coalesce(address, phone, email, url) IS NOT NULL ORDER BY id",
    )?;
    statement
        .query_map([], |row| {
            Ok((
                BranchId(row.get(0)?),
                BranchContact {
                    address: row.get(1)?,
                    phone: row.get(2)?,
                    email: row.get(3)?,
                    url: row.get(4)?,
                },
            ))
        })?
        .collect()
}
