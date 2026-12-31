// SPDX-License-Identifier: GPL-3.0-or-later
//! The automatic renewals of a day by Koha's numbers, for the comparison with Koha's run on
//! the same copy (docs/specs/circulation/automatic-renewal.md, items 21 to 23).

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::koha_auto_renewals::{KohaRenewedLoan, renewal_letter_code};
use elzevir_app::koha_due_notices::KohaDueNotice;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::due_notices::{koha_key, koha_number};
use crate::koha_migration::Keyed;
use crate::places::Coded;
use crate::{ElzevirStore, StoreError};

/// A stored moment as Koha writes it: `YYYY-MM-DD HH:MM:SS` in the library's zone.
fn koha_datetime(stored: &str, zone: &TimeZone) -> rusqlite::Result<String> {
    let at: Zoned = elzevir_domain::moment::stored(stored).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            Type::Text,
            "a stored due date is not a zoned date and time".into(),
        )
    })?;
    Ok(at
        .with_time_zone(zone.clone())
        .datetime()
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string())
}

/// The Item's `itemnumber`.
fn itemnumber(connection: &Connection, item: i64) -> rusqlite::Result<u64> {
    let number = koha_key(
        connection,
        "SELECT external_id FROM item_origins WHERE system = 'koha.itemnumber' AND item_id = ?1",
        [item],
        "Item",
    )?;
    koha_number(&number, "Item")
}

/// The patron's `borrowernumber`.
fn borrowernumber(connection: &Connection, patron: i64) -> rusqlite::Result<u64> {
    let number = koha_key(
        connection,
        "SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
        params![Keyed::Patron as i64, patron],
        "patron",
    )?;
    koha_number(&number, "patron")
}

/// Every loan marked for automatic renewal, as `issues` keeps it; a loan of an Item without
/// a Koha number has nothing to be compared with.
fn loans(connection: &Connection, zone: &TimeZone) -> rusqlite::Result<Vec<KohaRenewedLoan>> {
    let mut statement = connection.prepare(
        "SELECT l.item_id, l.patron_id, l.auto_renew_result, l.due, l.renewals FROM loans l
         WHERE l.auto_renew = 1 AND EXISTS (SELECT 1 FROM item_origins o
                                            WHERE o.item_id = l.item_id
                                              AND o.system = 'koha.itemnumber')
         ORDER BY l.item_id",
    )?;
    let rows: Vec<(i64, i64, Option<String>, String, u32)> = statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut loans = Vec::with_capacity(rows.len());
    for (item, patron, result, due, renewals) in rows {
        loans.push(KohaRenewedLoan {
            itemnumber: itemnumber(connection, item)?,
            borrowernumber: borrowernumber(connection, patron)?,
            result,
            due: koha_datetime(&due, zone)?,
            renewals,
        });
    }
    loans.sort();
    Ok(loans)
}

/// The result notices queued on `day`, with the letter the patron's preference gives.
fn notices(connection: &Connection, day: Date) -> rusqlite::Result<Vec<KohaDueNotice>> {
    let mut statement = connection.prepare(
        "SELECT id, patron_id, branch_id FROM notices
         WHERE kind = 'RENEWAL' AND transport = 'email' AND day = ?1 ORDER BY id",
    )?;
    let rows: Vec<(i64, i64, i64)> = statement
        .query_map([day.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut notices = Vec::with_capacity(rows.len());
    for (id, patron, branch) in rows {
        let digest =
            crate::due_notices::read(connection, DueNoticeOwner::Patron(PatronId(patron)))?
                .renewal
                .is_some_and(|renewal| renewal.digest);
        let items: Vec<i64> = connection
            .prepare("SELECT item_id FROM notice_items WHERE notice_id = ?1")?
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut itemnumbers = Vec::with_capacity(items.len());
        for item in items {
            itemnumbers.push(itemnumber(connection, item)?);
        }
        itemnumbers.sort_unstable();
        notices.push(KohaDueNotice {
            borrowernumber: borrowernumber(connection, patron)?,
            letter_code: renewal_letter_code(digest).to_owned(),
            branchcode: koha_key(
                connection,
                "SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = ?2",
                params![Coded::Branch as i64, branch],
                "branch",
            )?,
            itemnumbers,
            message_transport_type: "email".to_owned(),
        });
    }
    Ok(notices)
}

impl ElzevirStore {
    /// The loans marked for automatic renewal, and the e-mail result notices queued on
    /// `day`, by Koha's numbers (docs/specs/circulation/automatic-renewal.md, item 22).
    ///
    /// # Errors
    ///
    /// When storage fails, or a patron, branch or Item did not come from Koha.
    pub fn koha_auto_renewals(
        &self,
        day: Date,
        zone: &TimeZone,
    ) -> Result<(Vec<KohaRenewedLoan>, Vec<KohaDueNotice>), StoreError> {
        self.readers()
            .read(|c| -> rusqlite::Result<_> { Ok((loans(c, zone)?, notices(c, day)?)) })
            .map_err(StoreError::from)
    }
}
