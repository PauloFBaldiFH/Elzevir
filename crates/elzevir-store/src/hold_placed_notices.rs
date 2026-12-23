// SPDX-License-Identifier: GPL-3.0-or-later
//! The e-mails that a hold was placed, to its patron and to the patron's branch
//! (docs/specs/circulation/renewal-and-hold-placed-notices.md, items 4 to 6).

use elzevir_app::circulation_settings::Impact;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use rusqlite::{Connection, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// A hold just placed, as its two messages need it.
struct Placed {
    patron: PatronId,
    /// The patron's branch and its e-mail address, when it has one.
    home: (i64, Option<String>),
    /// The pickup branch and its name.
    pickup: (i64, String),
    title: String,
}

/// Queues the messages the library sends about `hold`, just placed. A patron or a branch
/// without an address gets nothing.
///
/// Koha: `C4::Reserves::AddReserve` with `EmailPatronWhenHoldIsPlaced` and
/// `emailLibrarianWhenHoldIsPlaced`.
pub(crate) fn queue(
    connection: &Connection,
    hold: i64,
    at: &Zoned,
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    let to_patron = policy.hold_placed_patron_email().value;
    let to_library = policy.hold_placed_library_email().value;
    if !to_patron && !to_library {
        return Ok(());
    }
    let placed = connection.query_row(
        "SELECT h.patron_id, p.branch_id, b.email, h.pickup_id, k.name, n.title
         FROM holds h
         JOIN patrons p ON p.id = h.patron_id
         JOIN branches b ON b.id = p.branch_id
         JOIN branches k ON k.id = h.pickup_id
         JOIN instances n ON n.id = h.instance_id
         WHERE h.id = ?1",
        [hold],
        |row| {
            Ok(Placed {
                patron: PatronId(row.get(0)?),
                home: (row.get(1)?, row.get(2)?),
                pickup: (row.get(3)?, row.get(4)?),
                title: row.get(5)?,
            })
        },
    )?;
    if to_library && let Some(to) = given(placed.home.1.as_deref()) {
        let kind = NoticeTextKind::HoldPlacedToLibrary;
        insert(connection, &placed, (kind, placed.home.0, to), at)?;
    }
    if to_patron {
        let by = Transports {
            email: true,
            sms: false,
        };
        for (_, to) in destinations(connection, placed.patron, by)? {
            if let Some(to) = to {
                let kind = NoticeTextKind::HoldPlaced;
                insert(connection, &placed, (kind, placed.pickup.0, &to), at)?;
            }
        }
    }
    Ok(())
}

/// The address without blanks around it, unless nothing is left.
pub(crate) fn given(address: Option<&str>) -> Option<&str> {
    address.map(str::trim).filter(|address| !address.is_empty())
}

/// Queues one message, from `branch` to the address `to`, with the title it names.
fn insert(
    connection: &Connection,
    placed: &Placed,
    (kind, branch, to): (NoticeTextKind, i64, &str),
    at: &Zoned,
) -> rusqlite::Result<()> {
    let notice = NewNotice {
        patron: placed.patron,
        kind: kind.as_str(),
        branch,
        transport: Transport::Email,
        to: Some(to),
    };
    let queued = insert_notice(connection, &notice, at)?;
    connection
        .execute(
            "INSERT INTO notice_placed_holds (notice_id, title, pickup) VALUES (?1, ?2, ?3)",
            params![queued, placed.title, placed.pickup.1],
        )
        .map(drop)
}

/// The e-mail address of the branch `notice` comes from, when it has one: where the message
/// to the library goes again (item 8).
pub(crate) fn branch_address(
    connection: &Connection,
    notice: i64,
) -> rusqlite::Result<Option<String>> {
    let address: Option<String> = connection.query_row(
        "SELECT b.email FROM notices n JOIN branches b ON b.id = n.branch_id WHERE n.id = ?1",
        [notice],
        |row| row.get(0),
    )?;
    Ok(given(address.as_deref()).map(ToOwned::to_owned))
}

/// How many branches there are, and how many have no e-mail address to receive the message
/// to the library (item 5).
pub(crate) fn impact(connection: &Connection) -> rusqlite::Result<Impact> {
    connection.query_row(
        "SELECT count(*), count(*) FILTER (WHERE trim(coalesce(email, '')) = '') FROM branches",
        [],
        |row| {
            Ok(Impact::BranchesWithoutEmail {
                branches: u64::from(row.get::<_, u32>(0)?),
                without: u64::from(row.get::<_, u32>(1)?),
            })
        },
    )
}
