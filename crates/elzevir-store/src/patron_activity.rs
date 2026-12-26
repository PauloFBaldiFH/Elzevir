// SPDX-License-Identifier: GPL-3.0-or-later
//! The day a patron was last active, where the library chose what counts as activity
//! (docs/specs/circulation/lgpd.md, items 61 to 65).

use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use rusqlite::{Connection, params};

/// Keeps `day` as the last one `patron` was active, when the library counts `activity`. The
/// day never goes back, and the edit version stays: a form open at the desk is still good.
///
/// Koha: `Koha::Patron::update_lastseen`.
pub(crate) fn note(
    connection: &Connection,
    policy: &CirculationPolicy,
    (patron, activity, day): (PatronId, Activity, Date),
) -> rusqlite::Result<()> {
    if policy.patron_activity().value.contains(activity) {
        connection.execute(
            "UPDATE patrons SET last_active_on = ?2
             WHERE id = ?1 AND anonymized_at IS NULL
               AND (last_active_on IS NULL OR last_active_on < ?2)",
            params![patron.0, day.to_string()],
        )?;
    }
    Ok(())
}

/// Whether noting `activity` on `day` would change the record: a terminal asks about the same
/// card many times a day, and only the first is written.
pub(crate) fn news(
    connection: &Connection,
    policy: &CirculationPolicy,
    (patron, activity, day): (PatronId, Activity, Date),
) -> rusqlite::Result<bool> {
    if !policy.patron_activity().value.contains(activity) {
        return Ok(false);
    }
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patrons
                        WHERE id = ?1 AND anonymized_at IS NULL
                          AND (last_active_on IS NULL OR last_active_on < ?2))",
        params![patron.0, day.to_string()],
        |row| row.get(0),
    )
}

/// The daily run of a library that counts nothing: the days kept before go (item 63).
pub(crate) fn retain(
    connection: &Connection,
    policy: &CirculationPolicy,
) -> rusqlite::Result<usize> {
    if !policy.patron_activity().value.is_empty() {
        return Ok(0);
    }
    connection.execute(
        "UPDATE patrons SET last_active_on = NULL WHERE last_active_on IS NOT NULL",
        [],
    )
}
