// SPDX-License-Identifier: GPL-3.0-or-later
//! The guarantor links of a patron record merged into another
//! (docs/specs/circulation/patrons.md, item 33c).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_enrolment::LinksLeft;
use elzevir_domain::guarantor::MAX_GUARANTORS;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, params};

use crate::{CommandFailed, StoreError, WriteTx};

/// Who a link names on the other side of the record that goes.
struct Link {
    id: i64,
    patron: Option<PatronId>,
    name: String,
}

/// Gives `keeper` the links of `merged` that the rules let it have (guarantors.md, item 4)
/// and leaves the others for the record to take with it; who had `merged` as guarantor and
/// whom `merged` had, of the links left. A link between the two records, and one `keeper`
/// already has, need nobody told: the person is the same.
///
/// Koha loses them all: `borrower_relationships` goes with the record deleted.
pub(crate) fn carry(
    tx: &WriteTx<'_>,
    keeper: PatronId,
    merged: PatronId,
) -> Result<(LinksLeft, LinksLeft), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    connection
        .execute(
            "DELETE FROM patron_guarantors
             WHERE (guarantee_id = ?1 AND guarantor_id = ?2)
                OR (guarantee_id = ?2 AND guarantor_id = ?1)
                OR (guarantor_id = ?2 AND guarantee_id IN (
                        SELECT guarantee_id FROM patron_guarantors WHERE guarantor_id = ?1))
                OR (guarantee_id = ?2 AND EXISTS (
                        SELECT 1 FROM patron_guarantors k WHERE k.guarantee_id = ?1
                         AND (k.guarantor_id = patron_guarantors.guarantor_id
                              OR k.name = patron_guarantors.name)))",
            params![keeper.0, merged.0],
        )
        .map_err(StoreError::from)?;
    let guarantees = left(tx, guarantees(connection, keeper, merged)?)?;
    let guarantors = left(tx, guarantors(connection, keeper, merged)?)?;
    Ok((guarantees, guarantors))
}

/// Moves the links where `merged` answers for someone: `keeper` must have no guarantor and a
/// category that may guarantee.
fn guarantees(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> Result<Vec<Link>, StoreError> {
    let links = links(
        connection,
        "SELECT g.id, p.id, NULL, coalesce(p.preferred_name, p.first_name), p.surname
         FROM patron_guarantors g JOIN patrons p ON p.id = g.guarantee_id
         WHERE g.guarantor_id = ?1 ORDER BY p.surname COLLATE NAMES, p.first_name COLLATE NAMES, p.id",
        merged,
    )?;
    let may: bool = connection.query_row(
        "SELECT c.may_guarantee <> 0 AND NOT EXISTS (
                    SELECT 1 FROM patron_guarantors g WHERE g.guarantee_id = p.id)
         FROM patrons p JOIN patron_categories c ON c.id = p.category_id WHERE p.id = ?1",
        [keeper.0],
        |row| row.get(0),
    )?;
    if !may {
        return Ok(links);
    }
    connection.execute(
        "UPDATE patron_guarantors SET guarantor_id = ?1 WHERE guarantor_id = ?2",
        params![keeper.0, merged.0],
    )?;
    Ok(Vec::new())
}

/// Moves the links where someone answers for `merged`: `keeper` must answer for nobody and
/// have a category with guarantors, five at most and one of them outside the library.
fn guarantors(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> Result<Vec<Link>, StoreError> {
    let links = links(
        connection,
        "SELECT g.id, p.id, g.name, coalesce(p.preferred_name, p.first_name), p.surname
         FROM patron_guarantors g LEFT JOIN patrons p ON p.id = g.guarantor_id
         WHERE g.guarantee_id = ?1
         ORDER BY g.guarantor_id IS NULL, p.surname COLLATE NAMES, p.first_name COLLATE NAMES, g.id",
        merged,
    )?;
    let (may, mut has, mut outside): (bool, i64, bool) = connection.query_row(
        "SELECT c.guarantee <> 0 AND NOT EXISTS (
                    SELECT 1 FROM patron_guarantors g WHERE g.guarantor_id = p.id),
                (SELECT count(*) FROM patron_guarantors g WHERE g.guarantee_id = p.id),
                EXISTS (SELECT 1 FROM patron_guarantors g
                         WHERE g.guarantee_id = p.id AND g.guarantor_id IS NULL)
         FROM patrons p JOIN patron_categories c ON c.id = p.category_id WHERE p.id = ?1",
        [keeper.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut left = Vec::new();
    for link in links {
        let second_outside = link.patron.is_none() && outside;
        let full = usize::try_from(has).is_ok_and(|has| has >= MAX_GUARANTORS);
        if !may || full || second_outside {
            left.push(link);
            continue;
        }
        connection.execute(
            "UPDATE patron_guarantors SET guarantee_id = ?1 WHERE id = ?2",
            params![keeper.0, link.id],
        )?;
        has += 1;
        outside |= link.patron.is_none();
    }
    Ok(left)
}

fn links(connection: &Connection, sql: &str, merged: PatronId) -> rusqlite::Result<Vec<Link>> {
    connection
        .prepare_cached(sql)?
        .query_map([merged.0], |row| {
            let outside: Option<String> = row.get(2)?;
            let first: Option<String> = row.get(3)?;
            let surname: Option<String> = row.get(4)?;
            let own = [first, surname].into_iter().flatten().collect::<Vec<_>>();
            Ok(Link {
                id: row.get(0)?,
                patron: row.get::<_, Option<i64>>(1)?.map(PatronId),
                name: outside.unwrap_or_else(|| own.join(" ")),
            })
        })?
        .collect()
}

/// Names the people the account that merges may see and counts the others
/// (docs/specs/operations/staff-profiles.md, item 42b).
fn left(tx: &WriteTx<'_>, links: Vec<Link>) -> Result<LinksLeft, StoreError> {
    let mut told = LinksLeft::default();
    for link in links {
        let hidden = match link.patron {
            Some(patron) => crate::patron_sight::hides(tx.connection(), tx.actor(), patron)?,
            None => false,
        };
        if hidden {
            told.elsewhere += 1;
        } else {
            told.names.push(link.name);
        }
    }
    Ok(told)
}
