// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library asks of who catalogs, beyond the marks of the quality rules
//! (docs/specs/catalog/quality-rules.md, items 34 to 40): an inventory number for one Item
//! alone, and headings of authorities the catalog already has.

use elzevir_app::catalog::{
    AuthorityLink, CatalogCommand, CatalogRefusal, NewContribution, NewHeading, NewRecord,
    NewSubject, RecordItems, WorkChange,
};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::items::{ItemColumn, ItemRow, RowProblem, RowRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{AuthorityLinkKind, ItemId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::CommandFailed;
use crate::catalog::{HeadingSource, refused};
use crate::error::StoreError;
use crate::staff_profiles::Standing;
use crate::writer::WriteTx;

/// Whether another Item than `item` may not have the inventory number of one (item 34).
fn unique_inventory_numbers(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(crate::policy::technical_row(connection)?.unique_inventory_number == Some(true))
}

/// The Item that has `number`, other than `item`.
fn numbered(
    connection: &Connection,
    number: &str,
    item: Option<ItemId>,
) -> rusqlite::Result<Option<ItemId>> {
    connection
        .prepare_cached(
            "SELECT id FROM items WHERE inventory_number = ?1 AND id IS NOT ?2 LIMIT 1",
        )?
        .query_row(params![number, item.map(|item| item.0)], |row| {
            row.get(0).map(ItemId)
        })
        .optional()
}

/// The rows of the grid whose number another Item has, or another row takes (item 35): only
/// those that change it, so an Item that shares a number since before the rule can still be
/// edited. A number an Item of the batch lets go of is free.
pub(crate) fn rows_numbers(
    connection: &Connection,
    rows: &[ItemRow],
) -> rusqlite::Result<Vec<RowRefusal>> {
    let mut refusals = Vec::new();
    if !unique_inventory_numbers(connection)? {
        return Ok(refusals);
    }
    for (position, row) in rows.iter().enumerate() {
        let Some(number) = row.fields.inventory_number.as_deref() else {
            continue;
        };
        if let Some(id) = row.id
            && number_of(connection, id)?.as_deref() == Some(number)
        {
            continue;
        }
        let shared = rows.iter().enumerate().any(|(other, one)| {
            other != position && one.fields.inventory_number.as_deref() == Some(number)
        });
        let problem = if shared {
            Some(RowProblem::InventoryNumberShared)
        } else {
            let mut holders =
                connection.prepare_cached("SELECT id FROM items WHERE inventory_number = ?1")?;
            let holders = holders
                .query_map(params![number], |found| found.get(0).map(ItemId))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            // No other row has the number, so an Item of the batch that holds it lets go.
            holders
                .iter()
                .any(|holder| rows.iter().all(|row| row.id != Some(*holder)))
                .then_some(RowProblem::InventoryNumberTaken)
        };
        refusals.extend(problem.map(|problem| RowRefusal {
            row: position,
            column: ItemColumn::InventoryNumber,
            problem,
        }));
    }
    Ok(refusals)
}

/// Why `copies` new Items cannot all get `number` (item 35): an Item has it, or more than
/// one of them would.
pub(crate) fn new_copies_number(
    connection: &Connection,
    number: Option<&str>,
    copies: usize,
) -> rusqlite::Result<Option<(ItemColumn, RowProblem)>> {
    let Some(number) = number else {
        return Ok(None);
    };
    if !unique_inventory_numbers(connection)? {
        return Ok(None);
    }
    let problem = if numbered(connection, number, None)?.is_some() {
        Some(RowProblem::InventoryNumberTaken)
    } else {
        (copies > 1).then_some(RowProblem::InventoryNumberShared)
    };
    Ok(problem.map(|problem| (ItemColumn::InventoryNumber, problem)))
}

/// The inventory number a copy of an Item that has `number` is born with (item 35): none
/// while each number belongs to one Item.
pub(crate) fn copied_number(
    connection: &Connection,
    number: Option<String>,
) -> rusqlite::Result<Option<String>> {
    if unique_inventory_numbers(connection)? {
        return Ok(None);
    }
    Ok(number)
}

/// How many Items share their inventory number with another one (item 36).
pub(crate) fn shared_numbers(connection: &Connection) -> rusqlite::Result<u64> {
    let items: i64 = connection.query_row(
        "SELECT coalesce(sum(items), 0) FROM (
           SELECT count(*) AS items FROM items WHERE inventory_number IS NOT NULL
           GROUP BY inventory_number HAVING count(*) > 1)",
        [],
        |row| row.get(0),
    )?;
    Ok(items.unsigned_abs())
}

/// The inventory number `item` has.
fn number_of(connection: &Connection, item: ItemId) -> rusqlite::Result<Option<String>> {
    Ok(connection
        .prepare_cached("SELECT inventory_number FROM items WHERE id = ?1")?
        .query_row(params![item.0], |row| row.get(0))
        .optional()?
        .flatten())
}

/// Why `item` cannot get the number a change of a list gives it (item 35): the first Item of
/// the list takes it, and the others are told that it has it.
pub(crate) fn list_number(
    connection: &Connection,
    item: ItemId,
    before: Option<&str>,
    after: Option<&str>,
) -> rusqlite::Result<Option<(ItemColumn, RowProblem)>> {
    let Some(number) = after.filter(|_| after != before) else {
        return Ok(None);
    };
    if !unique_inventory_numbers(connection)? {
        return Ok(None);
    }
    Ok(numbered(connection, number, Some(item))?.map(|_| {
        (
            ItemColumn::InventoryNumber,
            RowProblem::InventoryNumberTaken,
        )
    }))
}

/// Whether who sent the command may only choose headings the catalog has (item 37). Who may
/// change the catalog's rules still creates them, and no account is the code itself (tests,
/// the command line), as for every command.
fn only_existing_headings(tx: &WriteTx<'_>) -> Result<bool, StoreError> {
    let connection = tx.connection();
    let Some(actor) = tx.actor() else {
        return Ok(false);
    };
    if crate::policy::technical_row(connection)?.existing_headings_only != Some(true) {
        return Ok(false);
    }
    Ok(match crate::staff_profiles::standing(connection, actor)? {
        Standing::Active(granted) => !granted.contains(&Permission::CatalogPolicy),
        Standing::NoAccount | Standing::Disabled => true,
    })
}

/// Checks what `command` catalogs whole; what is changed is checked where it is changed. A
/// record of Biblivre comes of an import, which asks nothing of its headings.
pub(crate) fn check_command(
    tx: &WriteTx<'_>,
    command: &CatalogCommand,
) -> Result<(), CommandFailed<WriteRefusal>> {
    match command {
        CatalogCommand::AddRecord(record)
            if matches!(record.items, RecordItems::Biblivre { .. }) =>
        {
            Ok(())
        }
        CatalogCommand::AddRecord(record) | CatalogCommand::AddWork(record) => {
            check_record(tx, None, record)
        }
        CatalogCommand::AddPart(part) => check_record(tx, None, &part.record),
        _ => Ok(()),
    }
}

/// Refuses the headings of `record` that no authority has (item 37). A record read from a
/// file or from another catalog brings its own headings.
pub(crate) fn check_record(
    tx: &WriteTx<'_>,
    beside: Option<i64>,
    record: &NewRecord,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if matches!(HeadingSource::of(record), HeadingSource::Import(_)) {
        return Ok(());
    }
    check(tx, beside, &record.contributions, &record.subjects)
}

/// Refuses the headings of an edit of `work` that no authority has (item 37).
pub(crate) fn check_changes(
    tx: &WriteTx<'_>,
    work: i64,
    changes: &[WorkChange],
) -> Result<(), CommandFailed<WriteRefusal>> {
    for change in changes {
        match change {
            WorkChange::Contributions(contributions) => check(tx, Some(work), contributions, &[])?,
            WorkChange::Subjects(subjects) => check(tx, Some(work), &[], subjects)?,
            _ => {}
        }
    }
    Ok(())
}

/// Refuses what [`check`] refuses, for one heading typed as text, such as the new name of an
/// authority in one Work: it would be a new authority.
pub(crate) fn check_new(
    tx: &WriteTx<'_>,
    subject: bool,
    heading: &str,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if !only_existing_headings(tx)? {
        return Ok(());
    }
    Err(refused(CatalogRefusal::HeadingsNotInCatalog(vec![
        NewHeading {
            subject,
            row: 0,
            heading: heading.to_owned(),
        },
    ])))
}

/// Refuses the headings that would create an authority, all of them. `work` is the Work they
/// are written in or beside: a heading it already has stays.
pub(crate) fn check(
    tx: &WriteTx<'_>,
    work: Option<i64>,
    contributions: &[NewContribution],
    subjects: &[NewSubject],
) -> Result<(), CommandFailed<WriteRefusal>> {
    if (contributions.is_empty() && subjects.is_empty()) || !only_existing_headings(tx)? {
        return Ok(());
    }
    let connection = tx.connection();
    let mut new = Vec::new();
    for (row, contribution) in contributions.iter().enumerate() {
        if !agent_known(connection, work, contribution)? {
            new.push(NewHeading {
                subject: false,
                row,
                heading: contribution.heading.clone(),
            });
        }
    }
    for (row, subject) in subjects.iter().enumerate() {
        // A term taken from no list is no authority (local-subjects.md, item 3).
        if !subject.uncontrolled && !subject_known(connection, work, subject)? {
            new.push(NewHeading {
                subject: true,
                row,
                heading: subject.heading.clone(),
            });
        }
    }
    if new.is_empty() {
        Ok(())
    } else {
        Err(refused(CatalogRefusal::HeadingsNotInCatalog(new)))
    }
}

/// Whether the heading was approved from an authority file, which is how a library that
/// chose this rule still gets new authorities (item 38).
fn approved(links: &[AuthorityLink]) -> bool {
    links
        .iter()
        .any(|link| link.kind == AuthorityLinkKind::AuthorityRecord)
}

/// Whether an agent has the kind and heading of `contribution`: the one chosen, the one the
/// Work names, or the only form a typed heading joins, which has no link.
fn agent_known(
    connection: &Connection,
    work: Option<i64>,
    contribution: &NewContribution,
) -> Result<bool, StoreError> {
    if approved(&contribution.identifiers) {
        return Ok(true);
    }
    Ok(connection
        .prepare_cached(
            "SELECT 1 FROM agents a WHERE a.kind = ?1 AND a.heading = ?2
               AND (a.id = ?3 OR a.identity = '' OR EXISTS (
                 SELECT 1 FROM authority_uses c WHERE c.work_id = ?4 AND c.agent_id = a.id))",
        )?
        .exists(params![
            contribution.kind.code(),
            contribution.heading,
            contribution.authority.map(|agent| agent.0),
            work
        ])?)
}

/// Whether a subject has the kind, heading and thesaurus of `subject`, as [`agent_known`].
fn subject_known(
    connection: &Connection,
    work: Option<i64>,
    subject: &NewSubject,
) -> Result<bool, StoreError> {
    if approved(&subject.identifiers) {
        return Ok(true);
    }
    Ok(connection
        .prepare_cached(
            "SELECT 1 FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
             WHERE s.kind = ?1 AND s.heading = ?2 AND t.code IS ?3 AND NOT s.uncontrolled
               AND (s.id = ?4 OR s.identity = '' OR EXISTS (
                 SELECT 1 FROM work_subjects w WHERE w.work_id = ?5 AND w.subject_id = s.id))",
        )?
        .exists(params![
            subject.kind.code(),
            subject.heading,
            subject.thesaurus,
            subject.authority.map(|id| id.0),
            work
        ])?)
}
