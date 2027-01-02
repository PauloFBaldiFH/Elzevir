// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging a duplicate patron record into the one kept, on SQLite
//! (docs/specs/circulation/patrons.md, items 32 to 36).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_enrolment::{MergeChanges, Merged};
use elzevir_app::patrons::PatronRefusal;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// What moves as it is, by table (item 33).
const MOVED: [&str; 31] = [
    "UPDATE loans SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE holds SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE account_lines SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE returned_loans SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE item_last_borrowers SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE ended_holds SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE bookings SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE ended_bookings SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE patron_origins SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE patron_former_cards SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE suggestions SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE interlibrary_requests SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE record_reports SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE page_problems SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE return_claims SET patron_id = ?1 WHERE patron_id = ?2",
    // One request for a discharge waits at a time: the kept record's stays (discharge.md,
    // edge case 3a).
    "DELETE FROM patron_discharges
     WHERE patron_id = ?2 AND issued_at IS NULL AND closed_at IS NULL
       AND EXISTS (SELECT 1 FROM patron_discharges
                   WHERE patron_id = ?1 AND issued_at IS NULL AND closed_at IS NULL)",
    "UPDATE offline_lines SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE patron_discharges SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE patron_messages SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE patron_sign_in_links SET patron_id = ?1 WHERE patron_id = ?2",
    // A call that opened both names the one that stays; the other line goes with its record.
    "UPDATE OR IGNORE system_call_patrons SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE system_requests SET patron_id = ?1 WHERE patron_id = ?2",
    "UPDATE submissions SET patron_id = ?1 WHERE patron_id = ?2",
    // Card batch entries, in place (docs/specs/circulation/patron-cards.md, item 33).
    crate::card_batches::MERGED,
    // A request to erase the person's data that waits (patron-account.md, item 83).
    crate::patron_erasure::MERGED[0],
    crate::patron_erasure::MERGED[1],
    // Their answer to the privacy policy (privacy-policy-consent.md, item 10).
    crate::policy_answers::MERGED,
    // Whether the person gave something (docs/specs/acquisitions/gifts.md, item 12).
    crate::donors::MERGED[0],
    crate::donors::MERGED[1],
    crate::donors::MERGED[2],
    // The Koha number of the record that goes leads to the one kept, at the edge.
    "UPDATE koha_keys SET local_id = ?1 WHERE kind = 2 AND local_id = ?2",
];

/// What goes with the record (item 34): the links to guarantors that did not move; its own
/// preferences, password link, chats and request to change its details.
const DROPPED: [&str; 10] = [
    // Undoing a batch never writes on another person (patron-batches.md, item 2).
    "DELETE FROM patron_batch_rows WHERE patron_id = ?1",
    "DELETE FROM patron_guarantors WHERE guarantee_id = ?1 OR guarantor_id = ?1",
    "DELETE FROM due_notice_preferences WHERE patron_id = ?1",
    "DELETE FROM patron_password_recovery WHERE patron_id = ?1",
    "DELETE FROM telegram_links WHERE patron_id = ?1",
    "DELETE FROM patron_detail_requests WHERE patron_id = ?1",
    "DELETE FROM patron_erasure_requests WHERE patron_id = ?1",
    "DELETE FROM patron_policy_answers WHERE patron_id = ?1",
    // Searches kept with a consent given to one account (own-searches.md, item 15).
    "DELETE FROM patron_search_keepers WHERE patron_id = ?1",
    "DELETE FROM patrons WHERE id = ?1",
];

/// Items 32 to 35.
///
/// Koha: `Koha::Patron::merge_with`.
pub(crate) fn merge(
    tx: &WriteTx<'_>,
    keeper: PatronId,
    cardnumber: &str,
    today: Date,
) -> Result<Merged, Failed> {
    let connection = tx.connection();
    let kept: Option<i64> = connection
        .query_row(
            "SELECT id FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [keeper.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    if kept.is_none() {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    let Some((merged, current, last_issued)) = cardholder(connection, cardnumber)? else {
        return Err(refused(PatronRefusal::NoCardholder));
    };
    if merged == keeper {
        return Err(refused(PatronRefusal::MergeWithItself));
    }
    let count = |sql: &str| -> Result<u32, StoreError> {
        Ok(connection.query_row(sql, [merged.0], |row| row.get(0))?)
    };
    let mut done = Merged {
        patron: keeper,
        merged,
        cardnumber: current.clone(),
        loans: count("SELECT count(*) FROM loans WHERE patron_id = ?1")?,
        holds: count("SELECT count(*) FROM holds WHERE patron_id = ?1")?,
        account_lines: count("SELECT count(*) FROM account_lines WHERE patron_id = ?1")?,
        changed: MergeChanges::default(),
    };
    let run = |sql: &str, values: &[&dyn rusqlite::ToSql]| -> Result<usize, StoreError> {
        Ok(connection.execute(sql, values)?)
    };
    // Before the history moves: what the record kept agreed to decides (item 33a).
    (done.changed.unnamed_loans, done.changed.unnamed_holds) =
        unname_history(connection, keeper, merged)?;
    let moving = crate::merged_holds::of(connection, merged).map_err(StoreError::from)?;
    for sql in MOVED {
        run(sql, params![keeper.0, merged.0])?;
    }
    done.changed.ended_holds = crate::merged_holds::end_repeated(tx, keeper, &moving)?;
    (done.changed.guarantees_left, done.changed.guarantors_left) =
        crate::merged_guarantors::carry(tx, keeper, merged)?;
    // A kept result still has the card and the name of the record that goes.
    crate::reports::library::kept::forget_patron(connection, merged).map_err(StoreError::from)?;
    move_notices(connection, keeper, merged)?;
    move_field_values(connection, keeper, merged)?;
    move_restrictions(connection, keeper, merged)?;
    crate::manual_restrictions::merge_history(connection, keeper, merged)
        .map_err(StoreError::from)?;
    // Its number stays taken and still finds the person (item 34).
    run(
        "INSERT OR REPLACE INTO patron_former_cards (cardnumber, patron_id, replaced_on)
         VALUES (?1, ?2, ?3)",
        params![current, keeper.0, today.to_string()],
    )?;
    run(
        "UPDATE patrons SET last_issued_on = CASE
             WHEN ?2 IS NULL THEN last_issued_on
             WHEN last_issued_on IS NULL THEN ?2
             ELSE max(last_issued_on, ?2) END,
             row_version = row_version + 1
         WHERE id = ?1",
        params![keeper.0, last_issued],
    )?;
    run(
        "UPDATE patrons SET last_active_on = o.last_active_on FROM patrons o
         WHERE patrons.id = ?1 AND o.id = ?2 AND o.last_active_on IS NOT NULL
           AND (patrons.last_active_on IS NULL OR patrons.last_active_on < o.last_active_on)",
        params![keeper.0, merged.0],
    )?;
    // Lists, shares and the entries the record added (docs/specs/opac/lists.md, item 29).
    crate::patron_list_privacy::merge(connection, keeper, merged).map_err(StoreError::from)?;
    // New-issue alert requests (docs/specs/serials/history-and-alerts.md, item 24).
    crate::serial_alerts::merge(connection, keeper, merged).map_err(StoreError::from)?;
    // Places on routing lists (docs/specs/serials/routing-lists.md, item 19).
    crate::routing_list_privacy::merge(connection, keeper, merged).map_err(StoreError::from)?;
    // Books at home (docs/specs/circulation/home-delivery.md, item 15).
    crate::home_delivery::merge(connection, keeper, merged).map_err(StoreError::from)?;
    for sql in DROPPED {
        run(sql, params![merged.0])?;
    }
    Ok(done)
}

/// Takes the name off the returned loans and the ended holds of the record that goes when the
/// one kept keeps no reading history; how many of each (item 33a).
fn unname_history(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> Result<(u32, u32), StoreError> {
    if crate::patron_reading_history::consents(connection, keeper)? {
        return Ok((0, 0));
    }
    let unname = |sql: &str| -> Result<u32, StoreError> {
        let rows = connection.execute(sql, [merged.0])?;
        Ok(u32::try_from(rows).unwrap_or(u32::MAX))
    };
    Ok((
        unname("UPDATE returned_loans SET patron_id = NULL WHERE patron_id = ?1")?,
        unname("UPDATE ended_holds SET patron_id = NULL WHERE patron_id = ?1")?
            + unname("UPDATE ended_bookings SET patron_id = NULL WHERE patron_id = ?1")?,
    ))
}

/// The patron on file who has or had `cardnumber`, with their current number and last
/// checkout day.
fn cardholder(
    connection: &Connection,
    cardnumber: &str,
) -> Result<Option<(PatronId, String, Option<String>)>, StoreError> {
    Ok(connection
        .query_row(
            "SELECT id, cardnumber, last_issued_on FROM patrons
             WHERE anonymized_at IS NULL
               AND (cardnumber = ?1
                    OR id IN (SELECT patron_id FROM patron_former_cards WHERE cardnumber = ?1))
             LIMIT 1",
            [cardnumber],
            |row| Ok((PatronId(row.get(0)?), row.get(1)?, row.get(2)?)),
        )
        .optional()?)
}

/// Notices move; an overdue notice the record kept already has for the same level, branch,
/// transport and day takes the items of the other one, which goes (item 33).
fn move_notices(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> Result<(), StoreError> {
    for sql in [
        "UPDATE OR IGNORE notices SET patron_id = ?1 WHERE patron_id = ?2",
        "UPDATE OR IGNORE notice_items SET notice_id = (
             SELECT kept.id FROM notices AS kept JOIN notices AS gone
               ON kept.kind = gone.kind AND coalesce(kept.level, 0) = coalesce(gone.level, 0)
              AND kept.branch_id = gone.branch_id AND kept.transport = gone.transport
              AND kept.day = gone.day
             WHERE gone.id = notice_items.notice_id AND kept.patron_id = ?1)
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?2)",
        "DELETE FROM notice_items WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?2)",
        "DELETE FROM notices WHERE patron_id = ?2",
    ] {
        connection.execute(sql, params![keeper.0, merged.0])?;
    }
    Ok(())
}

/// A field that does not repeat keeps the value of the record kept, as in Koha; the other
/// values move (item 33).
fn move_field_values(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> Result<(), StoreError> {
    for sql in [
        "DELETE FROM patron_field_values
         WHERE patron_id = ?2
           AND field_id IN (SELECT id FROM patron_fields WHERE repeatable = 0)
           AND field_id IN (SELECT field_id FROM patron_field_values WHERE patron_id = ?1)",
        "UPDATE patron_field_values SET patron_id = ?1 WHERE patron_id = ?2",
    ] {
        connection.execute(sql, params![keeper.0, merged.0])?;
    }
    Ok(())
}

/// A kind both records hold keeps the later end, and one without an end wins: Koha keeps
/// both and restricts the patron until the later one (item 33). The later end comes with its
/// own origin and day (suspension.md, item 26). The staff's own restrictions
/// all go to the record kept: each is a decision of its own (suspension.md, item 19).
fn move_restrictions(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> Result<(), StoreError> {
    for sql in [
        "UPDATE patron_restrictions AS kept
         SET expires = gone.expires, created_at = gone.created_at, origin = gone.origin
         FROM patron_restrictions AS gone
         WHERE kept.patron_id = ?1 AND gone.patron_id = ?2 AND gone.kind = kept.kind
           AND kept.kind <> 'MANUAL' AND kept.expires IS NOT NULL
           AND (gone.expires IS NULL OR gone.expires > kept.expires)",
        "DELETE FROM patron_restrictions
         WHERE patron_id = ?2 AND kind <> 'MANUAL'
           AND kind IN (SELECT kind FROM patron_restrictions WHERE patron_id = ?1)",
        "UPDATE patron_restrictions SET patron_id = ?1 WHERE patron_id = ?2",
    ] {
        connection.execute(sql, params![keeper.0, merged.0])?;
    }
    Ok(())
}
