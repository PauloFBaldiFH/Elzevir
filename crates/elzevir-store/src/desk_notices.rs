// SPDX-License-Identifier: GPL-3.0-or-later
//! The checkout and check-in notices, queued at the desk
//! (docs/specs/circulation/message-preferences.md, items 10 to 12).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

/// Which notice a desk operation queues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeskNotice {
    /// A loan (Koha: `CHECKOUT`, message `Item_Checkout`).
    Checkout,
    /// A loan ended (Koha: `CHECKIN`, message `Item_Check_in`).
    Checkin,
}

impl DeskNotice {
    /// The kind of the notice and of the preference.
    const fn kind(self) -> &'static str {
        match self {
            Self::Checkout => "CHECKOUT",
            Self::Checkin => "CHECKIN",
        }
    }
}

/// One Item a desk notice is about.
pub(crate) struct DeskItem<'a> {
    /// The Item.
    pub item: i64,
    /// The new due date of a checkout; `None` for a check-in.
    pub due: Option<&'a str>,
}

/// Queues `notice` for `patron`, from `branch`, when the patron wants it by e-mail: the
/// Item joins the patron's notice of the kind that has not gone out, or starts a new one.
/// A patron without an address gets it as failed, and the day's Items join that one.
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
) -> rusqlite::Result<()> {
    let wanted: Option<Option<String>> = connection
        .query_row(
            "SELECT p.email FROM patrons p
             JOIN due_notice_preferences d
               ON d.patron_id = p.id AND d.kind = ?2 AND d.email = 1
             WHERE p.id = ?1",
            params![patron.0, notice.kind()],
            |row| row.get(0),
        )
        .optional()?;
    // SMS waits for its sender (message-preferences.md, part 8.2d).
    let Some(email) = wanted else {
        return Ok(());
    };
    let address = email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty());
    let day = at.date().to_string();
    let open: Option<i64> = connection
        .query_row(
            "SELECT id FROM notices
             WHERE patron_id = ?1 AND kind = ?2 AND transport = 'email'
               AND CASE WHEN ?3 THEN status = 'pending'
                        ELSE status = 'failed' AND to_address IS NULL AND day = ?4 END
             ORDER BY id DESC LIMIT 1",
            params![patron.0, notice.kind(), address.is_some(), day],
            |row| row.get(0),
        )
        .optional()?;
    let id = if let Some(id) = open {
        id
    } else {
        connection.execute(
            "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, status,
                                  day, created_at)
             VALUES (?1, ?2, ?3, 'email', ?4, ?5, ?6, ?7)",
            params![
                patron.0,
                notice.kind(),
                branch.0,
                address,
                if address.is_some() {
                    "pending"
                } else {
                    "failed"
                },
                day,
                at.to_string()
            ],
        )?;
        connection.last_insert_rowid()
    };
    connection.execute(
        "INSERT INTO notice_items (notice_id, item_id, due) VALUES (?1, ?2, ?3)
         ON CONFLICT (notice_id, item_id) DO UPDATE SET due = excluded.due",
        params![id, item.item, item.due],
    )?;
    Ok(())
}
