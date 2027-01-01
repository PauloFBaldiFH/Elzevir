// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing a patron's enrolment, replacing their card and merging a duplicate record, on
//! SQLite (docs/specs/circulation/patrons.md, items 27 to 36).

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput};
use elzevir_app::patrons::{PatronField, PatronFields, PatronOutput, PatronRefusal, PatronUpdate};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::enrolment_fee::EnrolmentCharge;
use elzevir_domain::patron::{EnrolmentRenewalBase, PatronCategoryId, PatronId, renewed_expiry};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// Runs the command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &EnrolmentCommand) -> Result<PatronOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        EnrolmentCommand::Renew {
            patron,
            today,
            base,
        } => renew(tx, *patron, *today, *base)?,
        EnrolmentCommand::RenewOwn {
            patron,
            at,
            base,
            phone,
        } => {
            let (today, policy) = (at.date(), tx.circulation_policy()?);
            crate::self_renewal::check(connection, *patron, (today, *base, &policy))?;
            let renewed = renew(tx, *patron, today, *base)?;
            crate::expiry_notices::queue_renewed(connection, *patron, (*phone, at))
                .map_err(StoreError::from)?;
            renewed
        }
        EnrolmentCommand::ReplaceCard {
            patron,
            cardnumber,
            today,
        } => replace_card(connection, *patron, cardnumber.as_deref(), *today)?,
        EnrolmentCommand::Merge {
            keeper,
            cardnumber,
            today,
        } => EnrolmentOutput::Merged(crate::patron_merge::merge(tx, *keeper, cardnumber, *today)?),
        EnrolmentCommand::AcceptRegistration {
            patron,
            waiting,
            category,
        } => accept_registration(tx, *patron, *waiting, *category)?,
    };
    Ok(PatronOutput::Enrolment(output))
}

/// Moves the patron to the category chosen, through the rules of the patron form
/// (docs/specs/opac/patron-account.md, item 40c).
///
/// Koha: `members/memberentry.pl` with `UpdateExpiryDateOnCategoryChange` and
/// `UpdateMessagingPrefsOnCategoryChange`, both offered by default.
fn accept_registration(
    tx: &WriteTx<'_>,
    patron: PatronId,
    waiting: PatronCategoryId,
    category: PatronCategoryId,
) -> Result<EnrolmentOutput, Failed> {
    let connection = tx.connection();
    let (row_version, fields) = crate::patron_details::record(connection, patron)?;
    if fields.category != waiting {
        return Err(refused(PatronRefusal::RegistrationNotWaiting));
    }
    if category == waiting {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    // Read before the category changes: a patron whose notices are still the waiting
    // category's never chose them.
    let own = DueNoticeOwner::Patron(patron);
    let unchosen = crate::due_notices::read(connection, own).map_err(StoreError::from)?
        == crate::due_notices::read(connection, DueNoticeOwner::Category(waiting))
            .map_err(StoreError::from)?;
    let update = PatronUpdate {
        sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
        patron,
        row_version,
        category_notices: false,
        checked_on: None,
        erase: Vec::new(),
        fields: PatronFields {
            category,
            // The category's period, counted from the day they registered.
            expires: None,
            ..fields
        },
    };
    crate::patrons::update_patron(tx, &update)?;
    if unchosen {
        crate::due_notices::start_from_category(connection, patron, category)
            .map_err(StoreError::from)?;
    }
    let (_, fields) = crate::patron_details::record(connection, patron)?;
    let expires = fields
        .expires
        .ok_or_else(|| StoreError::Sqlite(format!("patron {} has no expiry", patron.0)))?;
    Ok(EnrolmentOutput::RegistrationAccepted { patron, expires })
}

/// Item 27, refused as item 28 says; a missing guarantor does not stop it, as in Koha. The
/// fee of the category goes to the account (enrolment-fee.md, item 5).
///
/// Koha: `Koha::Patron::renew_account`.
fn renew(
    tx: &WriteTx<'_>,
    patron: PatronId,
    today: Date,
    base: EnrolmentRenewalBase,
) -> Result<EnrolmentOutput, Failed> {
    let connection = tx.connection();
    let found: Option<(String, i64, i64)> = connection
        .query_row(
            "SELECT expires, category_id, branch_id FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [patron.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((expires, category, branch)) = found else {
        return Err(refused(PatronRefusal::UnknownPatron));
    };
    let expires: Date = expires
        .parse()
        .map_err(|_| StoreError::Sqlite(format!("patron {} has expiry `{expires}`", patron.0)))?;
    let category = PatronCategoryId(category);
    let Some(enrolment) = crate::patrons::enrolment_of(connection, category)? else {
        return Err(refused(PatronRefusal::UnknownCategory));
    };
    let renewed = renewed_expiry(base, enrolment, expires, today)
        .ok_or(refused(PatronRefusal::BadField(PatronField::Expires)))?;
    connection
        .execute(
            "UPDATE patrons SET expires = ?1, row_version = row_version + 1 WHERE id = ?2",
            params![renewed.to_string(), patron.0],
        )
        .map_err(StoreError::from)?;
    let of = (category, BranchId(branch));
    let fee = crate::enrolment_fees::charge(tx, patron, of, EnrolmentCharge::Renewal)?;
    Ok(EnrolmentOutput::Renewed {
        patron,
        expires: renewed,
        fee: fee.map(|fee| fee.amount),
    })
}

/// Items 29 and 30.
fn replace_card(
    connection: &Connection,
    patron: PatronId,
    typed: Option<&str>,
    today: Date,
) -> Result<EnrolmentOutput, Failed> {
    let current: Option<String> = connection
        .query_row(
            "SELECT cardnumber FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [patron.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some(current) = current else {
        return Err(refused(PatronRefusal::UnknownPatron));
    };
    let cardnumber = match typed {
        Some(typed) if typed == current => return Err(refused(PatronRefusal::SameCardnumber)),
        Some(typed) => {
            if held(connection, typed, patron)? {
                return Err(refused(PatronRefusal::CardnumberTaken));
            }
            crate::patrons::check_card(connection, typed, Some(patron))?;
            typed.to_owned()
        }
        None => next_cardnumber(connection)?,
    };
    // The patron's own former number may come back by hand on the patron form; it stays one.
    connection
        .execute(
            "INSERT OR REPLACE INTO patron_former_cards (cardnumber, patron_id, replaced_on)
             VALUES (?1, ?2, ?3)",
            params![current, patron.0, today.to_string()],
        )
        .map_err(StoreError::from)?;
    connection
        .execute(
            "UPDATE patrons SET cardnumber = ?1, row_version = row_version + 1 WHERE id = ?2",
            params![cardnumber, patron.0],
        )
        .map_err(StoreError::from)?;
    Ok(EnrolmentOutput::CardReplaced { patron, cardnumber })
}

/// Whether another patron holds `cardnumber`, now or before a replacement (item 30).
pub(crate) fn held(
    connection: &Connection,
    cardnumber: &str,
    patron: PatronId,
) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM patrons WHERE cardnumber = ?1 AND id <> ?2
             UNION ALL
             SELECT 1 FROM patron_former_cards WHERE cardnumber = ?1 AND patron_id <> ?2",
            params![cardnumber, patron.0],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The card number after the largest one made only of digits, current or former, with the
/// zeros that give it the library's length (docs/specs/opac/patron-account.md, item 38;
/// patrons.md, items 30 and 56).
pub(crate) fn next_cardnumber(connection: &Connection) -> Result<String, Failed> {
    let largest: Option<i64> = connection
        .query_row(
            "SELECT max(number) FROM (
                 SELECT CAST(cardnumber AS INTEGER) AS number FROM patrons
                 WHERE cardnumber <> '' AND cardnumber NOT GLOB '*[^0-9]*'
                 UNION ALL
                 SELECT CAST(cardnumber AS INTEGER) FROM patron_former_cards
                 WHERE cardnumber <> '' AND cardnumber NOT GLOB '*[^0-9]*')",
            [],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    // A digits-only number past `i64::MAX` reads as `i64::MAX`, which has no successor.
    let next = elzevir_app::self_registration::next_cardnumber(largest)
        .ok_or(refused(PatronRefusal::NoCardnumber))?;
    Ok(crate::policy::card_length(connection)?.filled(&next))
}
