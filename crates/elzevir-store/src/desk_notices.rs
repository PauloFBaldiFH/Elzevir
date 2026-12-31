// SPDX-License-Identifier: GPL-3.0-or-later
//! The checkout, renewal and check-in notices
//! (docs/specs/circulation/message-preferences.md, items 10 to 12), and the one of a loan asked
//! back (docs/specs/circulation/recall.md, item 28).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// Which notice a desk operation queues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeskNotice {
    /// A loan (Koha: `CHECKOUT`, message `Item_Checkout`).
    Checkout,
    /// A renewal (Koha: `RENEWAL`, message `Item_Checkout`).
    Renewal,
    /// A loan ended (Koha: `CHECKIN`, message `Item_Check_in`).
    Checkin,
    /// A loan was asked back (Koha: `RETURN_RECALLED_ITEM`, message `Recall_Requested`).
    AskedBack,
}

impl DeskNotice {
    /// The kind of the notice.
    const fn kind(self) -> &'static str {
        match self {
            Self::Checkout => NoticeTextKind::Checkout.as_str(),
            Self::Renewal => NoticeTextKind::Renewed.as_str(),
            Self::Checkin => NoticeTextKind::Checkin.as_str(),
            Self::AskedBack => NoticeTextKind::AskedBack.as_str(),
        }
    }

    /// The kind of the preference that asks for it: a renewal goes to whoever wants the
    /// checkout's.
    const fn preference(self) -> &'static str {
        match self {
            Self::Checkout | Self::Renewal => "CHECKOUT",
            Self::Checkin => "CHECKIN",
            Self::AskedBack => "RECALL",
        }
    }
}

/// One Item a desk notice is about.
pub(crate) struct DeskItem<'a> {
    /// The Item.
    pub item: i64,
    /// The new due date of a checkout, a renewal or a loan asked back; `None` for a check-in.
    pub due: Option<&'a str>,
}

/// Queues `notice` for `patron`, from `branch`, by each transport the patron wants: the
/// Item joins the patron's notice of the kind and transport that has not gone out, or
/// starts a new one. A patron without the address or mobile number gets it as failed, and
/// the day's Items join that one. Says whether a notice will go.
///
/// Koha: `C4::Circulation::SendCirculationAlert`, with `C4::Message::find_last_message`
/// and `append`.
pub(crate) fn queue_desk_notice(
    connection: &Connection,
    notice: DeskNotice,
    patron: PatronId,
    branch: BranchId,
    item: &DeskItem<'_>,
    at: &Zoned,
) -> rusqlite::Result<bool> {
    let wanted: Option<(bool, bool)> = connection
        .query_row(
            "SELECT email, sms FROM due_notice_preferences WHERE patron_id = ?1 AND kind = ?2",
            params![patron.0, notice.preference()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((email, sms)) = wanted else {
        return Ok(false);
    };
    let mut told = false;
    let day = at.date().to_string();
    for (transport, to) in destinations(connection, patron, Transports { email, sms })? {
        told |= to.is_some();
        let open: Option<i64> = connection
            .query_row(
                "SELECT id FROM notices
                 WHERE patron_id = ?1 AND kind = ?2 AND transport = ?5
                   AND CASE WHEN ?3 THEN status = 'pending'
                            ELSE status = 'failed' AND to_address IS NULL AND day = ?4 END
                 ORDER BY id DESC LIMIT 1",
                params![
                    patron.0,
                    notice.kind(),
                    to.is_some(),
                    day,
                    transport.as_str()
                ],
                |row| row.get(0),
            )
            .optional()?;
        let id = if let Some(id) = open {
            id
        } else {
            let new = NewNotice {
                patron,
                kind: notice.kind(),
                branch: branch.0,
                transport,
                to: to.as_deref(),
            };
            insert_notice(connection, &new, at)?
        };
        connection.execute(
            "INSERT INTO notice_items (notice_id, item_id, due) VALUES (?1, ?2, ?3)
             ON CONFLICT (notice_id, item_id) DO UPDATE SET due = excluded.due",
            params![id, item.item, item.due],
        )?;
    }
    Ok(told)
}
