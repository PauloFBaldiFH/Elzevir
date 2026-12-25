// SPDX-License-Identifier: GPL-3.0-or-later
//! What a discharge and its lifting leave on the record, step by step, against Koha's own
//! code, recorded by `tools/koha-parity/discharges.pl` (docs/specs/circulation/discharge.md,
//! items 12 to 21). Koha's one kind is the closing here.

use elzevir_app::restrictions::RestrictionCause;
use elzevir_domain::suspension::SuspensionEnd;
use jiff::ToSpan;

use super::*;

/// The recording.
const ORACLE: &str = include_str!("../../../elzevir-domain/tests/data/koha-discharges-oracle.tsv");

/// The day of every step.
const TODAY: i8 = 10;

fn day(days: i64) -> String {
    at(TODAY)
        .date()
        .checked_add(days.days())
        .unwrap()
        .to_string()
}

fn lend(library: &Library, patron: PatronId, on_site: bool) {
    library.sql(&format!(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         SELECT 1 + coalesce(max(item_id), 0), {}, 1,
                '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                '2026-12-15T23:59:00-03:00[America/Sao_Paulo]', {} FROM loans",
        patron.0,
        i64::from(on_site)
    ));
}

/// The patron as the words of the case say.
fn person(library: &Library, card: &str, given: &str) -> PatronId {
    let patron = library.person(card);
    let id = patron.0;
    library.sql(&format!(
        "UPDATE patrons SET expires = '{}' WHERE id = {id}",
        day(300)
    ));
    let mut words = given.split_whitespace();
    while let Some(word) = words.next() {
        let mut next = || words.next().unwrap();
        match word {
            "loan" => lend(library, patron, false),
            "onsite" => lend(library, patron, true),
            "debit" => library.owes(patron, next().parse().unwrap(), ManualKind::Charge),
            "credit" => library.owes(patron, next().parse().unwrap(), ManualKind::Credit),
            "part" | "paid" => {
                let owed: i64 = next().parse().unwrap();
                let paid = if word == "part" {
                    next().parse().unwrap()
                } else {
                    owed
                };
                library.owes(patron, owed, ManualKind::Charge);
                library.sql(&format!(
                    "UPDATE account_lines SET outstanding = {} WHERE patron_id = {id}",
                    owed - paid
                ));
            }
            "dependent" | "dependent-loan" => {
                let child = library.person(&format!("{card}D"));
                library.sql(&format!(
                    "INSERT INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
                     VALUES ({}, {id}, 'Mãe')",
                    child.0
                ));
                if word == "dependent" {
                    library.owes(child, next().parse().unwrap(), ManualKind::Charge);
                } else {
                    lend(library, child, false);
                }
            }
            "queued" => library.holds(patron, &[None]),
            "transit" => library.holds(patron, &[Some("T")]),
            "waiting" => library.holds(patron, &[Some("W")]),
            "restricted" => {
                let until = match next() {
                    "-" => "NULL".to_owned(),
                    days => format!("'{}'", day(days.parse().unwrap())),
                };
                library.sql(&format!(
                    "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
                     VALUES ({id}, 'MANUAL', {until},
                             '2026-12-01T10:00:00-03:00[America/Sao_Paulo]')"
                ));
            }
            "expires" => library.sql(&format!(
                "UPDATE patrons SET expires = '{}' WHERE id = {id}",
                day(next().parse().unwrap())
            )),
            "returned" => {}
            other => panic!("{other}"),
        }
    }
    patron
}

fn listed(mut said: Vec<String>) -> String {
    said.retain(|text| !text.is_empty());
    if said.is_empty() {
        "-".to_owned()
    } else {
        said.join("; ")
    }
}

/// The holds and the restrictions as the recording writes them.
fn state(library: &Library, patron: PatronId) -> [String; 2] {
    let holds: Vec<String> = library
        .store
        .readers()
        .read(|c| {
            c.prepare("SELECT coalesce(found, 'queued') FROM holds WHERE patron_id = ?1")?
                .query_map([patron.0], |row| row.get(0))?
                .collect()
        })
        .unwrap();
    let mut restrictions: Vec<(bool, String)> = library
        .held(patron, TODAY)
        .iter()
        .map(|held| {
            let closing = matches!(held.cause, RestrictionCause::Closing(_));
            let end = match held.end {
                SuspensionEnd::WhenLifted => "-".to_owned(),
                SuspensionEnd::Day(until) => (until - at(TODAY).date()).get_days().to_string(),
            };
            let kind = if closing { "DISCHARGE" } else { "MANUAL" };
            (closing, format!("{kind} {end}"))
        })
        .collect();
    restrictions.sort();
    [
        listed(holds),
        listed(restrictions.into_iter().map(|(_, said)| said).collect()),
    ]
}

#[test]
fn a_closing_and_its_reversal_leave_what_koha_leaves() {
    let library = library();
    let (mut case, mut patron, mut closing) = (String::new(), PatronId(0), None);
    let (mut cases, mut steps, mut closed, mut asked) = (0, 0, 0, 0);
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [of, step, done, _, _, holds, ended, restrictions, ends, ..] = fields[..] else {
            panic!("{line}");
        };
        if of != case {
            cases += 1;
            of.clone_into(&mut case);
            let (given, _) = of.split_once('|').unwrap();
            patron = person(&library, &format!("FICT{cases:04}"), given);
            library.sql("DELETE FROM ended_holds");
            closing = None;
        }
        match step {
            "check" => {}
            "request" => match (library.ask(patron, DischargeKind::Closing, TODAY), done) {
                (Ok(_), "yes") => asked += 1,
                (Err(DischargeRefusal::Obstacles(_)), "no")
                | (
                    Err(
                        DischargeRefusal::AskedAlready { .. }
                        | DischargeRefusal::ClosedAlready { .. },
                    ),
                    "already",
                ) => {}
                (other, _) => panic!("{line}: {other:?}"),
            },
            "lend" => lend(&library, patron, false),
            "discharge" => match (library.close(patron, TODAY), done) {
                (Ok(id), "yes") => {
                    closing = Some(id);
                    closed += 1;
                }
                (Err(DischargeRefusal::Obstacles(_)), "no")
                | (Err(DischargeRefusal::ClosedAlready { .. }), "already") => {}
                (other, _) => panic!("{line}: {other:?}"),
            },
            "lift" => {
                library
                    .reverse(patron, closing.take().unwrap(), (TODAY, "Engano"))
                    .unwrap();
            }
            other => panic!("{other}"),
        }
        assert_eq!(state(&library, patron), [holds, restrictions], "{line}");
        let cancelled =
            library.count("SELECT count(*) FROM ended_holds WHERE outcome = 'CANCELLED'");
        assert_eq!(
            listed(vec![
                "cancelled/none".to_owned();
                usize::try_from(cancelled).unwrap()
            ]),
            ended,
            "{line}"
        );
        // DEV-0030: Koha leaves the end of the enrolment, and here a closing brings it to its
        // day.
        let koha: i64 = ends.parse().unwrap();
        let here = if closing.is_some() { koha.min(0) } else { koha };
        assert_eq!(
            library.text(&format!(
                "SELECT expires FROM patrons WHERE id = {}",
                patron.0
            )),
            day(here),
            "{line}"
        );
        steps += 1;
    }
    assert_eq!((cases, steps, closed), (27, 68, 17));
    assert!(asked > 0, "no request was recorded as accepted");
}
