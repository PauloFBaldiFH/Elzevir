// SPDX-License-Identifier: GPL-3.0-or-later
//! What the responses of vendors do to the lines of the orders
//! (docs/specs/acquisitions/edifact.md, items 49 to 56).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::baskets::BasketId;
use elzevir_app::edi::{
    EdiKind, EdiMessage, EdiMessageId, EdiOutput, EdiRefusal, LineFate, LineSeen, Standing,
    VendorSaid, WhyNothing, kept_words, line_of,
};
use elzevir_app::order_cancellations::{LineCancel, MAX_CANCEL_REASON};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use jiff::Zoned;
use rusqlite::{Connection, params};

use super::koha::{Numbered, numbered};
use super::{Failed, read, refused, storage};
use crate::WriteTx;
use crate::baskets::Manager;
use crate::cached::CachedStatements;

/// The lines of a message; `None` when there is no such message, or its file no longer reads.
fn lines(db: &Connection, id: EdiMessageId) -> rusqlite::Result<Option<Vec<LineSeen>>> {
    let file = read::file(db, id)?;
    Ok(file
        .and_then(|file| elzevir_app::edi::seen(&file.bytes, file.at, &[]))
        .map(|seen| seen.lines))
}

/// An order line that a line of a message names.
struct Named {
    id: LineId,
    row_version: i64,
    fate: LineFate,
}

/// What a line of a message of `vendor` does, with the order line it names (item 49).
fn named(
    db: &Connection,
    line: &LineSeen,
    vendor: i64,
) -> rusqlite::Result<Result<Named, WhyNothing>> {
    let Some(number) = line.order_line.as_deref().and_then(line_of) else {
        return Ok(Err(WhyNothing::NoSuchLine));
    };
    let id = match numbered(db, number, vendor)? {
        Numbered::Nowhere => return Ok(Err(WhyNothing::NoSuchLine)),
        Numbered::Two => return Ok(Err(WhyNothing::TwoLines)),
        Numbered::Line(id) => id,
    };
    db.prepare_cached(
        "SELECT l.row_version, l.status, l.basket_id, b.vendor_id
         FROM order_lines l JOIN baskets b ON b.id = l.basket_id WHERE l.id = ?1",
    )?
    .query_row([id.0], |row| {
        let status: String = row.get(1)?;
        let status = LineStatus::from_name(&status).ok_or_else(|| read::unknown(1, &status))?;
        let basket = BasketId(row.get(2)?);
        let same_vendor = row.get::<_, i64>(3)? == vendor;
        Ok(Ok(Named {
            id,
            row_version: row.get(0)?,
            fate: LineFate::of(&line.action, basket, status, same_vendor),
        }))
    })
}

/// What each line of a response does; empty for another kind of message.
pub(super) fn fates(db: &Connection, id: EdiMessageId) -> rusqlite::Result<Vec<LineFate>> {
    let Some(message) = read::message(db, id)?.filter(|one| one.kind == EdiKind::Response) else {
        return Ok(Vec::new());
    };
    (lines(db, id)?.unwrap_or_default().iter())
        .map(|line| {
            let named = named(db, line, message.vendor.0)?;
            Ok(named.map_or_else(LineFate::Nothing, |named| named.fate))
        })
        .collect()
}

/// The message, of this kind and as it was read, when it may be applied (items 51, 52, 68
/// and 77).
pub(super) fn to_apply(
    db: &Connection,
    (id, row_version): (EdiMessageId, i64),
    kind: EdiKind,
) -> Result<EdiMessage, Failed> {
    let message = (read::message(db, id).map_err(storage)?)
        .ok_or_else(|| refused(EdiRefusal::UnknownMessage))?;
    let wrong = if message.row_version != row_version {
        EdiRefusal::Stale
    } else if message.kind != kind {
        match kind {
            EdiKind::Quote => EdiRefusal::NotAQuote,
            EdiKind::Response => EdiRefusal::NotAResponse,
            EdiKind::Invoice => EdiRefusal::NotAnInvoice,
        }
    } else if message.applied {
        EdiRefusal::Applied
    } else if message.test {
        EdiRefusal::IsTest
    } else if message.standing != Standing::Waiting {
        EdiRefusal::NotWaiting
    } else {
        return Ok(message);
    };
    Err(refused(wrong))
}

/// Keeps that the message was applied.
pub(super) fn applied(db: &Connection, id: EdiMessageId) -> rusqlite::Result<()> {
    db.execute_cached(
        "UPDATE edi_messages
         SET standing = 'done', applied = 1, row_version = row_version + 1 WHERE id = ?1",
        [id.0],
    )?;
    Ok(())
}

/// Does to the lines of the orders what a response says (items 51 to 53), or nothing at all.
///
/// Koha: `Koha::EDI::process_ordrsp`
pub(super) fn respond(
    tx: &WriteTx<'_>,
    (id, row_version): (EdiMessageId, i64),
    said: &[String],
    at: &Zoned,
) -> Result<EdiOutput, Failed> {
    let db = tx.connection();
    let message = to_apply(db, (id, row_version), EdiKind::Response)?;
    let lines = lines(db, id).map_err(storage)?.unwrap_or_default();
    // The words are of these lines and of no others.
    if lines.len() != said.len() {
        return Err(refused(EdiRefusal::Stale));
    }
    let manager = Manager::read(db, tx.actor())?;
    let mut baskets = BTreeSet::new();
    let (mut cancelled, mut noted, mut nothing, mut copies_kept) = (0, 0, 0, 0);
    for (line, words) in lines.iter().zip(said) {
        let found = named(db, line, message.vendor.0).map_err(storage)?;
        let Some((found, basket)) = found.ok().and_then(|found| {
            let basket = found.fate.basket()?;
            Some((found, basket))
        }) else {
            nothing += 1;
            continue;
        };
        if baskets.insert(basket) {
            managed(db, manager.as_ref(), basket)?;
        }
        let words = kept_words(words);
        if matches!(found.fate, LineFate::Cancels(_)) {
            let asked = LineCancel {
                id: found.id,
                row_version: found.row_version,
                reason: None,
                delete_record: false,
                at: at.clone(),
            };
            let reason =
                (!words.is_empty()).then(|| words.chars().take(MAX_CANCEL_REASON).collect());
            let done = crate::order_cancellations::cancel_for(
                tx,
                manager.as_ref(),
                &asked,
                |_: &Connection| Ok(reason),
            )?;
            copies_kept += done.items_kept();
            cancelled += 1;
        } else {
            noted += 1;
        }
        let vendor = VendorSaid {
            action: line.action.clone(),
            text: words,
            available_on: line.available_on,
        };
        note(db, found.id, &vendor, Some(id)).map_err(storage)?;
    }
    if baskets.is_empty() {
        return Err(refused(EdiRefusal::NothingToApply));
    }
    applied(db, id).map_err(storage)?;
    Ok(EdiOutput::Responded {
        message: id,
        baskets: baskets.into_iter().collect(),
        cancelled,
        noted,
        nothing,
        copies_kept,
    })
}

/// Who asks may manage the basket (item 51).
fn managed(db: &Connection, manager: Option<&Manager>, basket: BasketId) -> Result<(), Failed> {
    let Some(manager) = manager else {
        return Ok(());
    };
    let creator: Option<i64> = db
        .prepare_cached("SELECT creator_id FROM baskets WHERE id = ?1")
        .and_then(|mut query| query.query_row([basket.0], |row| row.get(0)))
        .map_err(storage)?;
    if manager.manages(db, basket, creator.map(StaffId))? {
        Ok(())
    } else {
        Err(refused(EdiRefusal::BasketNotYours(basket)))
    }
}

/// Keeps what the vendor said of a line in place of what it said before (item 53).
pub(crate) fn note(
    db: &Connection,
    line: LineId,
    said: &VendorSaid,
    message: Option<EdiMessageId>,
) -> rusqlite::Result<()> {
    db.execute_cached(
        "INSERT OR REPLACE INTO order_line_vendor_says
             (line_id, action, said, available_on, message_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            line.0,
            said.action,
            said.text,
            said.available_on.map(|day| day.to_string()),
            message.map(|message| message.0),
        ],
    )?;
    Ok(())
}

/// What the vendor last said of each line of a basket.
pub(crate) fn of_basket(
    db: &Connection,
    basket: BasketId,
) -> rusqlite::Result<BTreeMap<LineId, VendorSaid>> {
    db.prepare_cached(
        "SELECT s.line_id, s.action, s.said, s.available_on
         FROM order_line_vendor_says s JOIN order_lines l ON l.id = s.line_id
         WHERE l.basket_id = ?1",
    )?
    .query_map([basket.0], |row| {
        let day: Option<String> = row.get(3)?;
        let day = day.map(|day| day.parse().map_err(|_| read::unknown(3, &day)));
        Ok((
            LineId(row.get(0)?),
            VendorSaid {
                action: row.get(1)?,
                text: row.get(2)?,
                available_on: day.transpose()?,
            },
        ))
    })?
    .collect()
}
