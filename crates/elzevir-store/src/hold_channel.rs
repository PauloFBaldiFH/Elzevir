// SPDX-License-Identifier: GPL-3.0-or-later
//! The channel a hold was placed through, kept with it from its placement to its history
//! (docs/specs/circulation/holds.md, item 7).

use elzevir_app::holds::HoldChannel;
use rusqlite::Connection;

/// The migration of the channel: the column of both tables of holds when missing, and the channel of the
/// active holds whose placement is in the log. Running it again changes nothing.
pub(crate) fn migrate(connection: &Connection) -> rusqlite::Result<()> {
    for table in ["holds", "ended_holds"] {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = 'channel')",
            [table],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN channel INTEGER CHECK (channel BETWEEN 1 AND 4)"
            ))?;
        }
    }
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS ended_holds_by_instance ON ended_holds (instance_id)",
    )?;
    // The command has the patron and the moment the hold has. An ended hold keeps no moment,
    // so nothing tells which command placed it.
    connection.execute(
        "UPDATE holds SET channel = CASE placed.by_patron WHEN 1 THEN ?1 ELSE ?2 END
         FROM (SELECT json_extract(command, '$.Circulation.PlaceHold.patron') AS patron,
                      json_extract(command, '$.Circulation.PlaceHold.at') AS at,
                      json_extract(command, '$.Circulation.PlaceHold.by_patron') AS by_patron
               FROM audit_log WHERE kind = 'circ.place_hold') AS placed
         WHERE holds.channel IS NULL AND holds.patron_id = placed.patron
           AND holds.created_at = placed.at",
        [HoldChannel::Patron.code(), HoldChannel::Staff.code()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The channel of each hold, by its number.
    fn channels(connection: &Connection) -> Vec<(i64, Option<u8>)> {
        connection
            .prepare("SELECT id, channel FROM holds ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_hold_from_before_takes_the_channel_of_its_command() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let connection = crate::schema::open_writer(&path).unwrap();
        let log = |at: &str, by: &str| {
            let command =
                format!(r#"{{"Circulation":{{"PlaceHold":{{"patron":1,"at":"{at}"{by}}}}}}}"#);
            connection
                .execute(
                    "INSERT INTO audit_log (kind, command) VALUES ('circ.place_hold', ?1)",
                    [command],
                )
                .unwrap();
        };
        // The oldest commands do not say, because only the staff could place a hold.
        log("2024-03-01T09:00:00-05:00[America/New_York]", "");
        log(
            "2024-03-02T09:00:00-05:00[America/New_York]",
            r#","by_patron":false"#,
        );
        log(
            "2024-03-03T09:00:00-05:00[America/New_York]",
            r#","by_patron":true"#,
        );
        connection
            .execute_batch(
                "INSERT INTO branches (id, name) VALUES (1, 'East');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                    VALUES (1, 'Adult', 12);
                 INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                      expires)
                    VALUES (1, 'P1', 'Fictional', 1, 1, '2024-01-01', '2030-01-01');
                 INSERT INTO works (id, title) VALUES (1, 'Tides');
                 INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Tides');
                 INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on,
                                    created_at)
                 SELECT value, 1, 1, 1, value, '2024-03-0' || value,
                        '2024-03-0' || value || 'T09:00:00-05:00[America/New_York]'
                 FROM json_each('[1, 2, 3, 4]');",
            )
            .unwrap();
        let (staff, patron) = (HoldChannel::Staff.code(), HoldChannel::Patron.code());
        // No command placed the last one.
        let known = [
            (1, Some(staff)),
            (2, Some(staff)),
            (3, Some(patron)),
            (4, None),
        ];
        connection
            .execute_batch(
                "ALTER TABLE holds DROP COLUMN channel;
                 ALTER TABLE ended_holds DROP COLUMN channel;",
            )
            .unwrap();
        for _ in 0..2 {
            migrate(&connection).unwrap();
            assert_eq!(channels(&connection), known);
        }
    }
}
