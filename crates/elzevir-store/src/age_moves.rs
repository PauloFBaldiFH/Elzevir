// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads who moves to the next category by itself
//! (docs/specs/circulation/category-ages.md, items 16 to 21).

use elzevir_app::age_moves::{AgeMove, AgeMovesReader};
use elzevir_app::patron_batches::MAX_PATRONS;
use elzevir_app::patrons::PatronDeskError;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Zoned;
use rusqlite::{Connection, named_params};

use crate::outside_ages::{OVER, rest, year};
use crate::patron_batches::GIVEN_BACK;
use crate::{ElzevirStore, StoreError};

/// Whether something keeps patron `p` in category `c`: a guarantor the category
/// `:next` never has, a batch that took them out of it and was undone, or a change of
/// category by a batch since `:midnight`.
const KEPT: &str = "(EXISTS (SELECT 1 FROM patron_categories n
             WHERE n.id = :next AND n.guarantee = 0)
      AND EXISTS (SELECT 1 FROM patron_guarantors g WHERE g.guarantee_id = p.id))
    OR EXISTS (SELECT 1 FROM patron_batch_rows r JOIN operation_batches b ON b.id = r.batch_id
                WHERE r.patron_id = p.id
                  AND json_extract(b.change, '$.category') IS NOT NULL
                  AND (b.started_at >= :midnight
                       OR (r.state = :given_back
                           AND json_extract(r.before, '$.category') = c.id)))";

impl AgeMovesReader for ElzevirStore {
    fn age_moves(
        &self,
        at: &Zoned,
        waiting: Option<PatronCategoryId>,
    ) -> Result<Vec<AgeMove>, PatronDeskError> {
        self.readers()
            .read(|c| age_moves(c, at, waiting))
            .map_err(|error: StoreError| PatronDeskError::Unavailable(error.to_string()))
    }
}

/// How many patrons would move now, for the preview of the choice (item 16).
pub(crate) fn to_move(connection: &Connection, at: &Zoned) -> rusqlite::Result<u64> {
    let mut patrons = 0;
    for pair in pairs(connection)? {
        patrons += grown(connection, pair, at)?.0.len();
    }
    Ok(u64::try_from(patrons).unwrap_or(u64::MAX))
}

/// Each category that has a next one, with it.
fn pairs(connection: &Connection) -> rusqlite::Result<Vec<(PatronCategoryId, PatronCategoryId)>> {
    connection
        .prepare_cached(
            "SELECT id, next_category_id FROM patron_categories
             WHERE next_category_id IS NOT NULL ORDER BY id",
        )?
        .query_map([], |row| {
            Ok((PatronCategoryId(row.get(0)?), PatronCategoryId(row.get(1)?)))
        })?
        .collect()
}

fn age_moves(
    connection: &Connection,
    at: &Zoned,
    waiting: Option<PatronCategoryId>,
) -> Result<Vec<AgeMove>, StoreError> {
    let mut moves = Vec::new();
    for (from, to) in pairs(connection)? {
        if waiting.is_some_and(|waiting| waiting == from || waiting == to) {
            continue;
        }
        let Some(enrolment) = crate::patrons::enrolment_of(connection, to)? else {
            continue;
        };
        let (patrons, staying) = grown(connection, (from, to), at)?;
        moves.push(AgeMove {
            from,
            to,
            enrolment,
            patrons,
            staying,
        });
    }
    Ok(moves)
}

/// The patrons over the ages of `from` who go to `to`, at most as many as a batch takes,
/// and how many others stay.
fn grown(
    connection: &Connection,
    (from, to): (PatronCategoryId, PatronCategoryId),
    at: &Zoned,
) -> rusqlite::Result<(Vec<PatronId>, u64)> {
    let day = at.date();
    let next = crate::category_ages::range_of(connection, to)?;
    let midnight = at
        .start_of_day()
        .map_or(0, |start| start.timestamp().as_second());
    let mut read = connection.prepare_cached(&format!(
        "SELECT p.id, p.date_of_birth, {KEPT}
         FROM patron_categories c CROSS JOIN patrons p
         WHERE c.id = :from AND p.category_id = c.id AND p.anonymized_at IS NULL AND {OVER}
         ORDER BY p.id"
    ))?;
    let mut rows = read.query(named_params! {
        ":from": from.0,
        ":next": to.0,
        ":year": year(day),
        ":rest": rest(day),
        ":midnight": midnight,
        ":given_back": GIVEN_BACK,
    })?;
    let (mut patrons, mut staying) = (Vec::new(), 0);
    while let Some(row) = rows.next()? {
        let born = crate::pending::civil(&row.get::<_, String>(1)?, 1)?.date();
        if row.get(2)? || next.outside(Some(born), day).is_some() {
            staying += 1;
        } else if patrons.len() < MAX_PATRONS {
            patrons.push(PatronId(row.get(0)?));
        }
    }
    Ok((patrons, staying))
}
