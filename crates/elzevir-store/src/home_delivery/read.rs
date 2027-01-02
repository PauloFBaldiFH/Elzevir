// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the books taken home read.

use elzevir_app::home_delivery::{
    Helper, Period, Person, Plan, Service, Visit, VisitId, VisitLine, Waiting,
};
use elzevir_domain::home_delivery::{DayPart, ENDING_DAYS, Frequency, next_visit, weekday};
use elzevir_domain::patron::PatronId;
use jiff::ToSpan as _;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

/// The name of the patron of this alias, as the lists say it.
macro_rules! name {
    ($patron:literal) => {
        concat!(
            "trim(coalesce(",
            $patron,
            ".preferred_name, ",
            $patron,
            ".first_name, '') || ' ' || ",
            $patron,
            ".surname)"
        )
    };
}

/// A visit `v` with who helps in it, from column 0 to 8.
const VISIT: &str = concat!(
    "SELECT v.id, v.row_version, v.day, v.part, c.id, ",
    name!("c"),
    ", d.id, ",
    name!("d"),
    ", v.patron_id"
);

/// Where [`VISIT`] comes from.
const FROM: &str = "FROM home_delivery_visits v
     LEFT JOIN home_delivery_visit_helpers hc ON hc.visit_id = v.id AND hc.task = 'choose'
     LEFT JOIN patrons c ON c.id = hc.patron_id
     LEFT JOIN home_delivery_visit_helpers hd ON hd.visit_id = v.id AND hd.task = 'deliver'
     LEFT JOIN patrons d ON d.id = hd.patron_id";

/// The parts of a day in their order.
const PART_ORDER: &str = "CASE v.part WHEN 'morning' THEN 0 WHEN 'afternoon' THEN 1 ELSE 2 END";

/// The day in a column.
pub(super) fn day(row: &Row<'_>, column: usize) -> rusqlite::Result<Date> {
    let text: String = row.get(column)?;
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

fn visit(row: &Row<'_>) -> rusqlite::Result<Visit> {
    let part: String = row.get(3)?;
    let person = |at: usize| -> rusqlite::Result<Option<Person>> {
        let id: Option<i64> = row.get(at)?;
        id.map(|id| {
            Ok(Person {
                patron: PatronId(id),
                name: row.get(at + 1)?,
            })
        })
        .transpose()
    };
    Ok(Visit {
        id: VisitId(row.get(0)?),
        row_version: row.get(1)?,
        day: day(row, 2)?,
        part: DayPart::from_name(&part)
            .ok_or_else(|| rusqlite::Error::FromSqlConversionFailure(3, Type::Text, part.into()))?,
        chooser: person(4)?,
        deliverer: person(6)?,
    })
}

/// How many patrons are in the service.
pub(crate) fn in_service(db: &Connection) -> rusqlite::Result<u64> {
    db.query_row("SELECT count(*) FROM home_delivery_profiles", [], |row| {
        row.get(0).map(i64::unsigned_abs)
    })
}

/// The patron, when they are in the service. The visits ahead come first, the next one at the
/// top, and then the past ones, the last one at the top.
pub(super) fn service(
    db: &Connection,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<Option<Service>> {
    let Some(mut service) = db
        .prepare_cached(
            "SELECT row_version, weekday, weeks, materials, subjects, authors, note, until,
                    agreed_on
             FROM home_delivery_profiles WHERE patron_id = ?1",
        )?
        .query_row([patron.0], |row| {
            let agreed: bool = row.get::<_, Option<String>>(8)?.is_some();
            Ok(Service {
                row_version: row.get(0)?,
                plan: Plan {
                    weekday: row.get(1)?,
                    weeks: row.get(2)?,
                    materials: row.get(3)?,
                    subjects: row.get(4)?,
                    authors: row.get(5)?,
                    note: row.get(6)?,
                },
                until: day(row, 7)?,
                agreed_on: agreed.then(|| day(row, 8)).transpose()?,
                visits: Vec::new(),
            })
        })
        .optional()?
    else {
        return Ok(None);
    };
    service.visits = db
        .prepare_cached(&format!(
            "{VISIT} {FROM} WHERE v.patron_id = ?1 ORDER BY v.day, {PART_ORDER}"
        ))?
        .query_map([patron.0], visit)?
        .collect::<rusqlite::Result<_>>()?;
    let past = service
        .visits
        .iter()
        .filter(|visit| visit.day < today)
        .count();
    service.visits.rotate_left(past);
    let ahead = service.visits.len() - past;
    if let Some(past) = service.visits.get_mut(ahead..) {
        past.reverse();
    }
    Ok(Some(service))
}

/// Who helps, of the branches `seen`.
pub(super) fn helpers(
    db: &Connection,
    seen: Option<&str>,
    today: Date,
) -> rusqlite::Result<Vec<Helper>> {
    db.prepare_cached(concat!(
        "SELECT p.id, ",
        name!("p"),
        ", p.cardnumber, h.chooses, h.delivers,
                (SELECT count(DISTINCT v.id) FROM home_delivery_visit_helpers x
                 JOIN home_delivery_visits v ON v.id = x.visit_id
                 WHERE x.patron_id = p.id AND v.day >= ?2)
         FROM home_delivery_helpers h JOIN patrons p ON p.id = h.patron_id
         WHERE ?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1))
         ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id"
    ))?
    .query_map(params![seen, today.to_string()], |row| {
        Ok(Helper {
            person: Person {
                patron: PatronId(row.get(0)?),
                name: row.get(1)?,
            },
            card: row.get(2)?,
            chooses: row.get(3)?,
            delivers: row.get(4)?,
            visits: row.get(5).map(i64::unsigned_abs)?,
        })
    })?
    .collect()
}

/// The visits of a period to the patrons of the branches `seen` (item 13).
pub(super) fn visits(
    db: &Connection,
    seen: Option<&str>,
    period: Period,
) -> rusqlite::Result<Vec<VisitLine>> {
    let name = name!("p");
    db.prepare_cached(&format!(
        "{VISIT}, {name}, p.address, p.phone, p.mobile_number, s.note {FROM}
         JOIN patrons p ON p.id = v.patron_id
         JOIN home_delivery_profiles s ON s.patron_id = v.patron_id
         WHERE v.day BETWEEN ?2 AND ?3
           AND (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))
           AND (?4 IS NULL OR hc.patron_id = ?4 OR hd.patron_id = ?4)
         ORDER BY v.day, {PART_ORDER}, p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, v.id"
    ))?
    .query_map(
        params![
            seen,
            period.from.to_string(),
            period.to.to_string(),
            period.helper.map(|helper| helper.0),
        ],
        |row| {
            let phones: [Option<String>; 2] = [row.get(11)?, row.get(12)?];
            Ok(VisitLine {
                person: Person {
                    patron: PatronId(row.get(8)?),
                    name: row.get(9)?,
                },
                address: row.get(10)?,
                phones: (phones.into_iter().flatten())
                    .filter(|phone| !phone.is_empty())
                    .collect(),
                note: row.get(13)?,
                visit: visit(row)?,
            })
        },
    )?
    .collect()
}

/// Who somebody has to think of: still to be asked, ending, or with no visit ahead (item 13).
pub(super) fn waiting(
    db: &Connection,
    seen: Option<&str>,
    today: Date,
) -> rusqlite::Result<Vec<Waiting>> {
    let soon = today.saturating_add(i64::from(ENDING_DAYS).days());
    let all = db
        .prepare_cached(concat!(
            "SELECT p.id, ",
            name!("p"),
            ", s.until, s.agreed_on IS NULL, coalesce(p.expires < ?2, 0), s.weekday, s.weeks,
                    EXISTS (SELECT 1 FROM home_delivery_visits v
                            WHERE v.patron_id = p.id AND v.day >= ?2),
                    (SELECT max(v.day) FROM home_delivery_visits v WHERE v.patron_id = p.id)
             FROM home_delivery_profiles s JOIN patrons p ON p.id = s.patron_id
             WHERE ?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1))
             ORDER BY s.until, p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id"
        ))?
        .query_map(params![seen, today.to_string()], |row| {
            let until = day(row, 2)?;
            let preferred = row.get::<_, Option<i8>>(5)?.and_then(weekday);
            let frequency = Frequency::new(row.get(6)?).unwrap_or(Frequency::WhenAsked);
            let has_visit: bool = row.get(7)?;
            let last = row
                .get::<_, Option<String>>(8)?
                .map(|_| day(row, 8))
                .transpose()?;
            Ok(Waiting {
                person: Person {
                    patron: PatronId(row.get(0)?),
                    name: row.get(1)?,
                },
                until,
                to_ask: row.get(3)?,
                no_visit: (!has_visit && frequency != Frequency::WhenAsked)
                    .then(|| next_visit(preferred, frequency, last, today)),
                ending: until <= soon,
                expired: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<Waiting>>>()?;
    Ok((all.into_iter())
        .filter(|one| one.to_ask || one.ending || one.no_visit.is_some())
        .collect())
}
