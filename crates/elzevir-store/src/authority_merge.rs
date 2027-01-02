// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.merge_authorities` (docs/specs/catalog/authority-merge.md, items 1 to 12):
//! the links of the authority removed move, in place, to the one kept, which takes its
//! heading as a variant form.

use std::collections::BTreeSet;

use elzevir_app::authority_duplicates::{
    AuthorityRow, DistinctAuthorities, DuplicateInput, shared,
};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, BatchId, InstanceId, SubjectId, WorkId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::authority_records_aside::{self as records_aside, Record};
use crate::authority_unmerge::{Keeping, open_batch};
use crate::catalog::{record_changed, refused};
use crate::edition_contributions;
use crate::{CommandFailed, StoreError, WriteTx};

/// The statements of one class of authority: constants, never built from input.
struct Class {
    /// Its name in `authority_merges`.
    name: &'static str,
    /// `?1` the authority: its kind, `row_version` and heading.
    row: &'static str,
    /// `?1` the authority: the Works that name it.
    works: &'static str,
    /// `?1` removed, `?2` kept, `?3` kept's new version: moves the record (item 6).
    move_record: &'static str,
    /// `?1` the authority: its variant forms, in order.
    variants: &'static str,
    /// `?1` the authority, `?2` position, `?3` heading.
    add_variant: &'static str,
    /// `?1` the authority: a new `row_version`, returned.
    bump: &'static str,
    /// `?1` the authority.
    delete: &'static str,
    /// The links of an Instance to authorities of the class.
    of_edition: &'static Contributions,
}

const AGENT: Class = Class {
    name: "agent",
    row: "SELECT kind, row_version, heading FROM agents WHERE id = ?1",
    works: "SELECT DISTINCT work_id FROM contributions WHERE agent_id = ?1",
    move_record: "UPDATE authority_nodes SET agent_id = ?2, agent_version = ?3 WHERE agent_id = ?1",
    variants: "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
    add_variant: "INSERT INTO agent_variants (agent_id, position, heading) VALUES (?1, ?2, ?3)",
    bump: "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
    delete: "DELETE FROM agents WHERE id = ?1",
    of_edition: &OF_EDITION,
};

const SUBJECT: Class = Class {
    name: "subject",
    row: "SELECT kind, row_version, heading FROM subjects WHERE id = ?1",
    works: "SELECT DISTINCT work_id FROM work_subjects WHERE subject_id = ?1",
    move_record: "UPDATE authority_nodes SET subject_id = ?2, subject_version = ?3
                  WHERE subject_id = ?1",
    variants: "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
    add_variant: "INSERT INTO subject_variants (subject_id, position, heading)
                  VALUES (?1, ?2, ?3)",
    bump: "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1
           RETURNING row_version",
    delete: "DELETE FROM subjects WHERE id = ?1",
    of_edition: &PLACES_OF_EDITION,
};

/// An authority as the merge reads it.
struct Row {
    kind: u8,
    version: i64,
    heading: String,
}

/// Merges `merge.pair.from` into `merge.pair.into`, all or nothing (items 1 to 12).
pub(crate) fn merge_authorities(
    tx: &WriteTx<'_>,
    merge: &AuthorityMerge,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let change = serde_json::json!({ "merge_authorities": merge.pair });
    let batch = open_batch(tx, &change, 1)?;
    merge_in_batch(tx, merge, batch)
}

/// The authority `from` goes, and what the library keeps of it leads to `into`.
fn remove_merged(tx: &WriteTx<'_>, class: &Class, from: i64, into: i64) -> Result<(), StoreError> {
    let connection = tx.connection();
    // Earlier merges into the removed authority now lead to the one kept (edge case 4).
    connection.execute(
        "UPDATE authority_merges SET kept = ?3 WHERE class = ?1 AND kept = ?2",
        params![class.name, from, into],
    )?;
    connection.execute(
        "INSERT OR REPLACE INTO authority_merges (class, removed, kept, audit_seq)
             VALUES (?1, ?2, ?3, ?4)",
        params![class.name, from, into, tx.audit_seq()],
    )?;
    // The removed authority's "Not the same" marks go with it (item 18).
    connection.execute(
        "DELETE FROM authority_distinct WHERE class = ?1 AND (low = ?2 OR high = ?2)",
        params![class.name, from],
    )?;
    connection.execute(class.delete, params![from])?;
    Ok(())
}

const fn class_of_pair(pair: MergedPair) -> (&'static Class, i64, i64) {
    match pair {
        MergedPair::Agents { from, into } => (&AGENT, from.0, into.0),
        MergedPair::Subjects { from, into } => (&SUBJECT, from.0, into.0),
    }
}

/// [`merge_authorities`] as part of `batch`.
pub(crate) fn merge_in_batch(
    tx: &WriteTx<'_>,
    merge: &AuthorityMerge,
    batch: BatchId,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (class, from, into) = class_of_pair(merge.pair);
    if from == into {
        return Err(refused(CatalogRefusal::MergeIntoItself));
    }
    let unknown = |authority: LinkedAuthority| {
        refused(match authority {
            LinkedAuthority::Agent(id) => CatalogRefusal::UnknownAgent(id),
            LinkedAuthority::Subject(id) => CatalogRefusal::UnknownSubject(id),
        })
    };
    let removed = row(connection, class, from)?.ok_or_else(|| unknown(merge.pair.from()))?;
    let kept = row(connection, class, into)?.ok_or_else(|| unknown(merge.pair.into()))?;
    for (read, current) in [
        (merge.from_version, removed.version),
        (merge.into_version, kept.version),
    ] {
        if read != current {
            return Err(refused(CatalogRefusal::Stale { read, current }));
        }
    }
    if removed.kind != kept.kind {
        return Err(refused(CatalogRefusal::MergeKindDiffers));
    }
    let records = (
        Record::of(connection, merge.pair.from()).map_err(StoreError::from)?,
        Record::of(connection, merge.pair.into()).map_err(StoreError::from)?,
    );
    if let (Some(gone), Some(stays)) = records {
        return merge_records(tx, merge.pair, (gone, stays), batch);
    }
    let keeping = Keeping::start(tx, merge.pair, batch)?;
    let moved = move_into(tx, merge.pair, (&removed, &kept), keeping)?;
    Ok(CatalogOutput::AuthoritiesMerged {
        kept: merge.pair.into(),
        entry: tx.audit_seq(),
        removed: merge.pair.from(),
        works: moved,
    })
}

/// Merges two authorities that each have a record: one record is one authority, so its agent
/// and its subject merge together, and the record of the one removed is set aside (items 70
/// to 72).
fn merge_records(
    tx: &WriteTx<'_>,
    pair: MergedPair,
    (gone, stays): (Record, Record),
    batch: BatchId,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let mut pairs = vec![MergedPair::Subjects {
        from: gone.subject,
        into: stays.subject,
    }];
    match (gone.agent, stays.agent) {
        (Some(from), Some(into)) => pairs.push(MergedPair::Agents { from, into }),
        (None, None) => {}
        // The record of a name and that of a title of the same author.
        _ => return Err(refused(CatalogRefusal::MergeKindDiffers)),
    }
    let mut halves = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let (class, from, into) = class_of_pair(pair);
        let read = |id| {
            row(connection, class, id)?
                .ok_or_else(|| StoreError::Serialize("a record names no authority".to_owned()))
        };
        let (removed, kept) = (read(from)?, read(into)?);
        if removed.kind != kept.kind {
            return Err(refused(CatalogRefusal::MergeKindDiffers));
        }
        // Both are read before the record goes, which is where part of it is.
        halves.push((pair, removed, kept, Keeping::start(tx, pair, batch)?));
    }
    let aside = records_aside::set_aside(connection, gone, stays)?;
    let mut works: Vec<WorkId> = Vec::new();
    for (half, removed, kept, mut keeping) in halves {
        keeping.record_aside(aside, gone.other_half(half.from()));
        for work in move_into(tx, half, (&removed, &kept), keeping)? {
            if !works.contains(&work) {
                works.push(work);
            }
        }
    }
    // The relations of the two records are one's now (authorities.md, item 122).
    crate::authority_own_relations::no_circle(connection, pair.into())?;
    works.sort_by_key(|work| work.0);
    Ok(CatalogOutput::AuthoritiesMerged {
        kept: pair.into(),
        entry: tx.audit_seq(),
        removed: pair.from(),
        works,
    })
}

/// The links, the names and the rest of the authority removed go to the one kept, and it is
/// deleted: the Works whose links changed. At most one of the two has a record.
fn move_into(
    tx: &WriteTx<'_>,
    pair: MergedPair,
    (removed, kept): (&Row, &Row),
    keeping: Keeping,
) -> Result<Vec<WorkId>, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (class, from, into) = class_of_pair(pair);
    let moves_record = Record::of(connection, pair.from())
        .map_err(StoreError::from)?
        .is_some();
    let changed = works(connection, class, from)?;
    let touched = works(connection, class, into)?;
    let editions = edition_contributions::naming(connection, pair.from())?;
    let also = edition_contributions::naming(connection, pair.into())?;
    for edition in &editions {
        let before = keeping.edition_links(connection, *edition)?;
        merge_contributions(connection, class.of_edition, edition.0, from, into)?;
        keeping.edition(connection, *edition, &before)?;
    }
    for work in &changed {
        let before = keeping.links(connection, *work)?;
        match pair {
            MergedPair::Agents { .. } => {
                merge_contributions(connection, &OF_WORK, work.0, from, into)?;
            }
            MergedPair::Subjects { .. } => merge_subjects(connection, *work, from, into)?,
        }
        keeping.work(connection, *work, &before)?;
    }
    add_variants(connection, class, from, into, removed, kept)?;
    crate::authority_search_terms::merge(connection, pair.from(), pair.into())?;
    crate::authority_notes::merge(connection, pair.from(), pair.into())
        .map_err(StoreError::from)?;
    let identifiers =
        crate::authority_own_identifiers::of_both(connection, pair.into(), pair.from())
            .map_err(StoreError::from)?;
    let in_step = records_aside::in_step(connection, pair.into())
        .map_err(StoreError::from)?
        .unwrap_or_default();
    let version: i64 = connection
        .query_row(class.bump, params![into], |row| row.get(0))
        .map_err(StoreError::from)?;
    if in_step {
        records_aside::keep_in_step(connection, pair.into()).map_err(StoreError::from)?;
    }
    if moves_record {
        connection
            .execute(class.move_record, params![from, into, version])
            .map_err(StoreError::from)?;
    }
    // After the record moved, which is where the identifiers of an authority with one are.
    crate::authority_own_identifiers::write(connection, pair.into(), &identifiers)
        .map_err(StoreError::from)?;
    crate::authority_own_relations::merge(connection, pair.from(), pair.into())?;
    keeping.finish(connection)?;
    remove_merged(tx, class, from, into)?;
    let mut all = changed.clone();
    all.extend(touched.into_iter().filter(|work| !changed.contains(work)));
    works_changed(tx, &all)?;
    edition_contributions::changed(tx, editions.iter().chain(&also), &all)?;
    // A Work one of whose editions named it counts as a Work that did (authorities.md,
    // item 94).
    let mut changed = changed;
    for edition in &editions {
        let work = edition_contributions::work_of(connection, *edition)?;
        if !changed.contains(&work) {
            changed.push(work);
        }
    }
    Ok(changed)
}

/// Gives `works` and their Instances new versions, and tells the index (item 8).
pub(crate) fn works_changed(tx: &WriteTx<'_>, works: &[WorkId]) -> Result<(), StoreError> {
    let connection = tx.connection();
    for work in works {
        connection.execute(
            "UPDATE works SET row_version = row_version + 1 WHERE id = ?1",
            params![work.0],
        )?;
        for instance in instances(connection, *work)? {
            record_changed(tx, instance)?;
        }
    }
    Ok(())
}

fn row(connection: &Connection, class: &Class, id: i64) -> Result<Option<Row>, StoreError> {
    Ok(connection
        .query_row(class.row, params![id], |row| {
            Ok(Row {
                kind: row.get(0)?,
                version: row.get(1)?,
                heading: row.get(2)?,
            })
        })
        .optional()?)
}

fn works(connection: &Connection, class: &Class, id: i64) -> Result<Vec<WorkId>, StoreError> {
    let mut statement = connection.prepare_cached(class.works)?;
    let mut works: Vec<WorkId> = statement
        .query_map(params![id], |row| row.get(0).map(WorkId))?
        .collect::<Result<_, _>>()?;
    works.sort_by_key(|work| work.0);
    Ok(works)
}

fn instances(connection: &Connection, work: WorkId) -> Result<Vec<InstanceId>, StoreError> {
    let mut statement =
        connection.prepare_cached("SELECT id FROM instances WHERE work_id = ?1 ORDER BY id")?;
    let ids = statement
        .query_map(params![work.0], |row| row.get(0).map(InstanceId))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}

/// A link of a Work, as the merge reads it: its position, the authority it names and,
/// for a contribution, its role and main-entry mark.
#[derive(Clone)]
struct Link {
    position: i64,
    authority: i64,
    role: Option<i64>,
    role_term: Option<String>,
    primary: bool,
}

/// Which link of a pair stays (the lower position) and which goes (item 4).
fn stay_and_gone(one: &Link, other: &Link) -> (Link, Link) {
    if one.position < other.position {
        (one.clone(), other.clone())
    } else {
        (other.clone(), one.clone())
    }
}

/// The statements of the contributions of a Work or of an Instance: constants, never built
/// from input. `?1` is the owner.
pub(crate) struct Contributions {
    /// Position, agent, role, role term and main-entry mark of each, in order.
    read: &'static str,
    /// `?2` a position, `?3` the agent it names now.
    rename: &'static str,
    /// `?2` the one that stays, `?3` the one that goes: joins the identifiers.
    join: &'static str,
    /// `?2` the one that goes.
    remove: &'static str,
    /// `?2` the one that stays, `?3` its agent, `?4` whether it is the main entry.
    keep: &'static str,
}

/// The statements of `Contributions` for a table, the one of its identifiers and the column
/// of its owner.
macro_rules! contributions_of {
    ($table:literal, $authority:literal, $said:literal, $identifiers:literal, $link:literal,
     $owner:literal, $keep:literal) => {
        Contributions {
            read: concat!(
                "SELECT position, ",
                $authority,
                ", ",
                $said,
                " FROM ",
                $table,
                " WHERE ",
                $owner,
                " = ?1 ORDER BY position"
            ),
            rename: concat!(
                "UPDATE ",
                $table,
                " SET ",
                $authority,
                " = ?3 WHERE ",
                $owner,
                " = ?1 AND position = ?2"
            ),
            join: concat!(
                "INSERT INTO ",
                $identifiers,
                " (",
                $owner,
                ", ",
                $link,
                ", position, kind, value)
                 SELECT ?1, ?2,
                        (SELECT coalesce(max(position), -1) FROM ",
                $identifiers,
                " WHERE ",
                $owner,
                " = ?1 AND ",
                $link,
                " = ?2) + row_number() OVER (ORDER BY g.position),
                        g.kind, g.value
                 FROM ",
                $identifiers,
                " g WHERE g.",
                $owner,
                " = ?1 AND g.",
                $link,
                " = ?3 AND NOT EXISTS (SELECT 1 FROM ",
                $identifiers,
                " s WHERE s.",
                $owner,
                " = ?1 AND s.",
                $link,
                " = ?2 AND s.kind = g.kind AND s.value = g.value)"
            ),
            remove: concat!(
                "DELETE FROM ",
                $table,
                " WHERE ",
                $owner,
                " = ?1 AND position = ?2"
            ),
            keep: $keep,
        }
    };
}

/// The contributions of a Work.
pub(crate) const OF_WORK: Contributions = contributions_of!(
    "contributions",
    "agent_id",
    "role, role_term, is_primary",
    "contribution_identifiers",
    "contribution",
    "work_id",
    "UPDATE contributions SET agent_id = ?3, is_primary = ?4
     WHERE work_id = ?1 AND position = ?2"
);
/// The contributions of one Instance, none of which is a main entry.
const OF_EDITION: Contributions = contributions_of!(
    "instance_contributions",
    "agent_id",
    "role, role_term, 0",
    "instance_contribution_identifiers",
    "contribution",
    "instance_id",
    "UPDATE instance_contributions SET agent_id = ?3
     WHERE instance_id = ?1 AND position = ?2 AND ?4 = 0"
);

/// The places of publication of one Instance, which have no role to tell apart
/// (authorities.md, item 101).
const PLACES_OF_EDITION: Contributions = contributions_of!(
    "instance_places",
    "subject_id",
    "NULL, NULL, 0",
    "instance_place_identifiers",
    "place",
    "instance_id",
    "UPDATE instance_places SET subject_id = ?3
     WHERE instance_id = ?1 AND position = ?2 AND ?4 = 0"
);

/// The contributions of `owner` naming `from` name `into`, in place; one that doubles a
/// contribution of `into` in the same role goes (items 3 and 4).
pub(crate) fn merge_contributions(
    connection: &Connection,
    sql: &Contributions,
    owner: i64,
    from: i64,
    into: i64,
) -> Result<(), StoreError> {
    let mut statement = connection.prepare_cached(sql.read)?;
    let mut links: Vec<Link> = statement
        .query_map(params![owner], |row| {
            Ok(Link {
                position: row.get(0)?,
                authority: row.get(1)?,
                role: row.get(2)?,
                role_term: row.get(3)?,
                primary: row.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let moving: Vec<i64> = links
        .iter()
        .filter(|link| link.authority == from)
        .map(|link| link.position)
        .collect();
    for position in moving {
        let Some(link) = links.iter().find(|link| link.position == position).cloned() else {
            continue;
        };
        let twin = links
            .iter()
            .find(|other| {
                other.authority == into
                    && other.role == link.role
                    && other.role_term == link.role_term
            })
            .cloned();
        let Some(twin) = twin else {
            connection.execute(sql.rename, params![owner, position, into])?;
            if let Some(moved) = links.iter_mut().find(|l| l.position == position) {
                moved.authority = into;
            }
            continue;
        };
        let (stay, gone) = stay_and_gone(&link, &twin);
        connection.execute(sql.join, params![owner, stay.position, gone.position])?;
        connection.execute(sql.remove, params![owner, gone.position])?;
        connection.execute(
            sql.keep,
            params![owner, stay.position, into, stay.primary || gone.primary],
        )?;
        links.retain(|l| l.position != gone.position);
        if let Some(kept) = links.iter_mut().find(|l| l.position == stay.position) {
            kept.authority = into;
            kept.primary = stay.primary || gone.primary;
        }
    }
    Ok(())
}

/// The subject entries of `work` naming `from` name `into`, in place; one that doubles an
/// entry of `into` goes (items 3 and 4).
pub(crate) fn merge_subjects(
    connection: &Connection,
    work: WorkId,
    from: i64,
    into: i64,
) -> Result<(), StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT position, subject_id FROM work_subjects WHERE work_id = ?1 ORDER BY position",
    )?;
    let mut links: Vec<Link> = statement
        .query_map(params![work.0], |row| {
            Ok(Link {
                position: row.get(0)?,
                authority: row.get(1)?,
                role: None,
                role_term: None,
                primary: false,
            })
        })?
        .collect::<Result<_, _>>()?;
    let moving: Vec<i64> = links
        .iter()
        .filter(|link| link.authority == from)
        .map(|link| link.position)
        .collect();
    for position in moving {
        let Some(link) = links.iter().find(|link| link.position == position).cloned() else {
            continue;
        };
        let Some(twin) = links.iter().find(|other| other.authority == into).cloned() else {
            connection.execute(
                "UPDATE work_subjects SET subject_id = ?3 WHERE work_id = ?1 AND position = ?2",
                params![work.0, position, into],
            )?;
            if let Some(moved) = links.iter_mut().find(|l| l.position == position) {
                moved.authority = into;
            }
            continue;
        };
        let (stay, gone) = stay_and_gone(&link, &twin);
        connection.execute(
            "INSERT INTO subject_identifiers (work_id, subject, position, kind, value)
             SELECT ?1, ?2,
                    (SELECT coalesce(max(position), -1) FROM subject_identifiers
                     WHERE work_id = ?1 AND subject = ?2)
                    + row_number() OVER (ORDER BY g.position),
                    g.kind, g.value
             FROM subject_identifiers g
             WHERE g.work_id = ?1 AND g.subject = ?3
               AND NOT EXISTS (SELECT 1 FROM subject_identifiers s
                               WHERE s.work_id = ?1 AND s.subject = ?2
                                 AND s.kind = g.kind AND s.value = g.value)",
            params![work.0, stay.position, gone.position],
        )?;
        connection.execute(
            "DELETE FROM work_subjects WHERE work_id = ?1 AND position = ?2",
            params![work.0, gone.position],
        )?;
        connection.execute(
            "UPDATE work_subjects SET subject_id = ?3 WHERE work_id = ?1 AND position = ?2",
            params![work.0, stay.position, into],
        )?;
        links.retain(|l| l.position != gone.position);
        if let Some(kept) = links.iter_mut().find(|l| l.position == stay.position) {
            kept.authority = into;
        }
    }
    Ok(())
}

/// The heading of the authority removed and its variants become variants of the one kept,
/// after its own, each once and never its heading (item 5).
fn add_variants(
    connection: &Connection,
    class: &Class,
    from: i64,
    into: i64,
    removed: &Row,
    kept: &Row,
) -> Result<(), StoreError> {
    let mut statement = connection.prepare_cached(class.variants)?;
    let mut held: Vec<String> = statement
        .query_map(params![into], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let theirs: Vec<String> = statement
        .query_map(params![from], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for heading in std::iter::once(removed.heading.clone()).chain(theirs) {
        if heading == kept.heading || held.contains(&heading) {
            continue;
        }
        let position = i64::try_from(held.len()).unwrap_or(i64::MAX);
        connection.execute(class.add_variant, params![into, position, heading])?;
        held.push(heading);
    }
    Ok(())
}

/// How many Works name both authorities of `pair` (items 4 and 14).
pub(crate) fn named_by_both(
    connection: &Connection,
    pair: MergedPair,
) -> Result<usize, rusqlite::Error> {
    let (sql, from, into) = match pair {
        MergedPair::Agents { from, into } => (
            "SELECT count(DISTINCT a.work_id) FROM authority_uses a
             JOIN authority_uses b ON b.work_id = a.work_id
             WHERE a.agent_id = ?1 AND b.agent_id = ?2",
            from.0,
            into.0,
        ),
        MergedPair::Subjects { from, into } => (
            "SELECT count(DISTINCT a.work_id) FROM work_subjects a
             JOIN work_subjects b ON b.work_id = a.work_id
             WHERE a.subject_id = ?1 AND b.subject_id = ?2",
            from.0,
            into.0,
        ),
    };
    let count: i64 = connection.query_row(sql, params![from, into], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or_default())
}

/// The authority kept for `removed`: one row, since a later merge rewrites the earlier
/// ones that led to the authority it removes (item 7, edge case 4).
pub(crate) fn merged_into(
    connection: &Connection,
    removed: LinkedAuthority,
) -> Result<Option<LinkedAuthority>, rusqlite::Error> {
    let (class, id) = match removed {
        LinkedAuthority::Agent(id) => (AGENT.name, id.0),
        LinkedAuthority::Subject(id) => (SUBJECT.name, id.0),
    };
    let kept: Option<i64> = connection
        .query_row(
            "SELECT kept FROM authority_merges WHERE class = ?1 AND removed = ?2",
            params![class, id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(kept.map(|kept| match removed {
        LinkedAuthority::Agent(_) => LinkedAuthority::Agent(AgentId(kept)),
        LinkedAuthority::Subject(_) => LinkedAuthority::Subject(SubjectId(kept)),
    }))
}

/// Marks `marked.others` as not the same as `marked.one` (item 18): every authority must
/// exist and be of the same class; a pair already marked stays as it is.
pub(crate) fn mark_distinct(
    tx: &WriteTx<'_>,
    marked: &DistinctAuthorities,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (class, one) = class_of(marked.one);
    let unknown = |authority: LinkedAuthority| {
        refused(match authority {
            LinkedAuthority::Agent(id) => CatalogRefusal::UnknownAgent(id),
            LinkedAuthority::Subject(id) => CatalogRefusal::UnknownSubject(id),
        })
    };
    for authority in std::iter::once(marked.one).chain(marked.others.iter().copied()) {
        let (other_class, id) = class_of(authority);
        if other_class.name != class.name {
            return Err(refused(CatalogRefusal::MergeKindDiffers));
        }
        if row(connection, class, id)?.is_none() {
            return Err(unknown(authority));
        }
    }
    for other in &marked.others {
        let (_, other) = class_of(*other);
        if other == one {
            return Err(refused(CatalogRefusal::MergeIntoItself));
        }
        connection
            .execute(
                "INSERT OR IGNORE INTO authority_distinct (class, low, high) VALUES (?1, ?2, ?3)",
                params![class.name, one.min(other), one.max(other)],
            )
            .map_err(StoreError::from)?;
    }
    Ok(CatalogOutput::MarkedDistinct)
}

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

/// Every agent and subject with its usage, the external identifiers they carry, and the
/// pairs marked distinct (items 17 and 18).
pub(crate) fn duplicate_input(connection: &Connection) -> Result<DuplicateInput, rusqlite::Error> {
    let mut rows = Vec::new();
    for (sql, agent) in [
        (
            "SELECT a.id, a.kind, a.heading, coalesce(u.works, 0), l.value FROM agents a
             LEFT JOIN (SELECT agent_id, count(DISTINCT work_id) AS works FROM authority_uses
                        GROUP BY agent_id) u ON u.agent_id = a.id
             LEFT JOIN (SELECT agent_id, min(value) AS value FROM (
                            SELECT c.agent_id, i.value FROM contribution_identifiers i
                            JOIN contributions c ON c.work_id = i.work_id
                                                AND c.position = i.contribution
                            UNION ALL
                            SELECT c.agent_id, i.value FROM instance_contribution_identifiers i
                            JOIN instance_contributions c ON c.instance_id = i.instance_id
                                                         AND c.position = i.contribution)
                        GROUP BY agent_id) l ON l.agent_id = a.id",
            true,
        ),
        (
            "SELECT s.id, s.kind, s.heading, coalesce(u.works, 0), t.code FROM subjects s
             LEFT JOIN (SELECT subject_id, count(DISTINCT work_id) AS works FROM subject_uses
                        GROUP BY subject_id) u ON u.subject_id = s.id
             LEFT JOIN terms t ON t.id = s.thesaurus",
            false,
        ),
    ] {
        let mut statement = connection.prepare(sql)?;
        let found = statement.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let works: i64 = row.get(3)?;
            Ok(AuthorityRow {
                authority: linked(agent, id),
                kind: row.get(1)?,
                heading: row.get(2)?,
                source: row.get(4)?,
                works: u64::try_from(works).unwrap_or_default(),
            })
        })?;
        for row in found {
            rows.push(row?);
        }
    }
    Ok(DuplicateInput {
        rows,
        identifiers: identifiers(connection)?,
        variants: variants(connection)?,
        distinct: marked_distinct(connection)?,
    })
}

/// The last command that may have changed an authority or its links: any but those of the
/// circulation desk, which come all day long.
pub(crate) fn last_change(connection: &Connection) -> Result<i64, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT seq FROM audit_log WHERE kind NOT GLOB 'circ.*' ORDER BY seq DESC LIMIT 1",
        )?
        .query_row([], |row| row.get(0))
        .optional()
        .map(Option::unwrap_or_default)
}

/// The authorities that carry an identifier another one carries, with those identifiers
/// (item 47).
pub(crate) fn shared_identifiers(
    connection: &Connection,
) -> Result<DuplicateInput, rusqlite::Error> {
    let all = identifiers(connection)?;
    let kept: Vec<(String, LinkedAuthority)> = shared(&all)
        .into_iter()
        .flat_map(|(value, carriers)| carriers.into_iter().map(move |a| (value.to_string(), a)))
        .collect();
    let carriers: BTreeSet<(bool, i64)> = kept
        .iter()
        .map(|(_, authority)| match authority {
            LinkedAuthority::Agent(id) => (true, id.0),
            LinkedAuthority::Subject(id) => (false, id.0),
        })
        .collect();
    let mut agents = connection.prepare(
        "SELECT a.kind, a.heading,
                (SELECT count(DISTINCT work_id) FROM authority_uses WHERE agent_id = a.id),
                (SELECT min(value) FROM (
                    SELECT i.value FROM contributions c JOIN contribution_identifiers i
                      ON i.work_id = c.work_id AND i.contribution = c.position
                    WHERE c.agent_id = a.id
                    UNION ALL
                    SELECT i.value FROM instance_contributions c
                    JOIN instance_contribution_identifiers i
                      ON i.instance_id = c.instance_id AND i.contribution = c.position
                    WHERE c.agent_id = a.id))
         FROM agents a WHERE a.id = ?1",
    )?;
    let mut subjects = connection.prepare(
        "SELECT s.kind, s.heading,
                (SELECT count(DISTINCT work_id) FROM subject_uses WHERE subject_id = s.id),
                (SELECT code FROM terms WHERE id = s.thesaurus)
         FROM subjects s WHERE s.id = ?1",
    )?;
    let mut rows = Vec::new();
    for (agent, id) in &carriers {
        let statement = if *agent { &mut agents } else { &mut subjects };
        rows.push(statement.query_row([id], |row| {
            Ok(AuthorityRow {
                authority: linked(*agent, *id),
                kind: row.get(0)?,
                heading: row.get(1)?,
                source: row.get(3)?,
                works: u64::try_from(row.get::<_, i64>(2)?).unwrap_or_default(),
            })
        })?);
    }
    Ok(DuplicateInput {
        rows,
        identifiers: kept,
        variants: Vec::new(),
        distinct: marked_distinct(connection)?,
    })
}

/// Every variant form and the authority that has it, of its own or of its record.
fn variants(connection: &Connection) -> Result<Vec<(String, LinkedAuthority)>, rusqlite::Error> {
    let mut variants = Vec::new();
    for (sql, agent) in [
        (
            "SELECT heading, agent_id FROM agent_variants
             UNION SELECT v.heading, n.agent_id FROM authority_variants v
             JOIN authority_nodes n ON n.id = v.node_id WHERE n.agent_id IS NOT NULL",
            true,
        ),
        (
            "SELECT heading, subject_id FROM subject_variants
             UNION SELECT v.heading, n.subject_id FROM authority_variants v
             JOIN authority_nodes n ON n.id = v.node_id WHERE n.subject_id IS NOT NULL",
            false,
        ),
    ] {
        let mut statement = connection.prepare(sql)?;
        let found = statement.query_map([], |row| Ok((row.get(0)?, linked(agent, row.get(1)?))))?;
        for variant in found {
            variants.push(variant?);
        }
    }
    Ok(variants)
}

/// Every external identifier and the authority that carries it: those of its links, those
/// of its record, and the record's own key.
fn identifiers(connection: &Connection) -> Result<Vec<(String, LinkedAuthority)>, rusqlite::Error> {
    let mut identifiers = Vec::new();
    for (sql, agent) in [
        (
            "SELECT DISTINCT i.value, c.agent_id FROM contribution_identifiers i
             JOIN contributions c ON c.work_id = i.work_id AND c.position = i.contribution
             UNION SELECT i.value, c.agent_id FROM instance_contribution_identifiers i
             JOIN instance_contributions c ON c.instance_id = i.instance_id
                                          AND c.position = i.contribution
             UNION SELECT i.value, n.agent_id FROM authority_identifiers i
             JOIN authority_nodes n ON n.id = i.node_id WHERE n.agent_id IS NOT NULL
             UNION SELECT '(' || agency || ')' || external_id, agent_id FROM authority_nodes
             WHERE agent_id IS NOT NULL
             UNION SELECT value, agent_id FROM agent_own_identifiers",
            true,
        ),
        (
            "SELECT DISTINCT i.value, w.subject_id FROM subject_identifiers i
             JOIN work_subjects w ON w.work_id = i.work_id AND w.position = i.subject
             UNION SELECT i.value, p.subject_id FROM instance_place_identifiers i
             JOIN instance_places p ON p.instance_id = i.instance_id AND p.position = i.place
             UNION SELECT i.value, n.subject_id FROM authority_identifiers i
             JOIN authority_nodes n ON n.id = i.node_id WHERE n.agent_id IS NULL
             UNION SELECT '(' || agency || ')' || external_id, subject_id FROM authority_nodes
             WHERE agent_id IS NULL
             UNION SELECT value, subject_id FROM subject_own_identifiers",
            false,
        ),
    ] {
        let mut statement = connection.prepare(sql)?;
        let found = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, linked(agent, row.get(1)?)))
        })?;
        for pair in found {
            identifiers.push(pair?);
        }
    }
    Ok(identifiers)
}

/// The pairs marked "Not the same" (item 18).
fn marked_distinct(
    connection: &Connection,
) -> Result<Vec<(LinkedAuthority, LinkedAuthority)>, rusqlite::Error> {
    connection
        .prepare("SELECT class, low, high FROM authority_distinct")?
        .query_map([], |row| {
            let agent = row.get::<_, String>(0)? == AGENT.name;
            Ok((linked(agent, row.get(1)?), linked(agent, row.get(2)?)))
        })?
        .collect()
}

const fn linked(agent: bool, id: i64) -> LinkedAuthority {
    if agent {
        LinkedAuthority::Agent(AgentId(id))
    } else {
        LinkedAuthority::Subject(SubjectId(id))
    }
}
