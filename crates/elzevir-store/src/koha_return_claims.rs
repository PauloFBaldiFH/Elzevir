// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's open return claims, in the write of loans and holds
//! (docs/specs/circulation/return-claims.md, items 30 to 32).

use elzevir_app::koha_migration::{CirculationLeftover, KohaCirculationMigrated, KohaClaim};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::koha_circulation::{Found, item, patron};

/// Each open claim, on the loan that came. A loan that already has one counts as migrated
/// before.
pub(crate) fn add_claims(
    connection: &Connection,
    claims: &[KohaClaim],
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for claim in claims {
        match add_claim(connection, claim)? {
            Ok(true) => done.claims += 1,
            Ok(false) => done.claims_existing += 1,
            Err(why) => done.claims_left.push((claim.id, why)),
        }
    }
    Ok(())
}

fn add_claim(connection: &Connection, claim: &KohaClaim) -> Result<Found<bool>, StoreError> {
    let patron = match patron(connection, claim.borrowernumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let item = match item(connection, &claim.item)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let loan: Option<(i64, i64)> = connection
        .query_row(
            "SELECT l.id, i.lost FROM loans l JOIN items i ON i.id = l.item_id
             WHERE l.item_id = ?1 AND l.patron_id = ?2",
            [item, patron],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((loan, lost)) = loan else {
        return Ok(Err(CirculationLeftover::LoanEnded));
    };
    // The status the claim gave is the one the Item has, unless it was lost before.
    let given = (lost > 0 && !claim.lost_before).then_some(lost);
    let added = connection.execute(
        "INSERT INTO return_claims (patron_id, loan_id, item_id, made_at, note, status_given,
                                    charged)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
         WHERE NOT EXISTS (SELECT 1 FROM return_claims WHERE loan_id = ?2)",
        params![
            patron,
            loan,
            item,
            claim.made_at,
            claim.note,
            given,
            claim.charged
        ],
    )?;
    Ok(Ok(added > 0))
}
