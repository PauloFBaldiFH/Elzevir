// SPDX-License-Identifier: GPL-3.0-or-later
//! The dates of a checkout and of a renewal that fall in the past or give the patron nothing,
//! against the cases recorded on the Koha oracle by `tools/koha-parity/renewal_dates.pl`
//! (docs/specs/circulation/checkout.md, item 34a; renewal.md, items 5a, 5b and 6b;
//! automatic-renewal.md, item 5). Where Elzevir differs, the test says by which deviation.

use elzevir_domain::circulation::RenewalBase;
use jiff::ToSpan as _;

use super::overdue_ends::left_after_a_renewal;
use super::renewal_fines::after;
use super::*;

const ORACLE: &str = include_str!("../data/koha-renewal-dates-oracle.tsv");

/// The day of the replay, at ten in the morning.
const TODAY: &str = "2026-11-18T10:00:00-03:00[America/Sao_Paulo]";

/// The cases of `kind`, field by field.
fn cases(kind: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(kind)).then(|| fields.collect())
        })
        .collect()
}

fn today() -> Zoned {
    TODAY.parse().unwrap()
}

/// The day `days` from today, as a rule writes it.
fn day(days: &str) -> String {
    let days: i64 = days.parse().unwrap();
    (today().date() + days.days()).to_string()
}

/// A moment as the recorder writes it: days from today, and the time.
fn told(moment: &Zoned) -> String {
    let days = (moment.date() - today().date()).get_days();
    format!("{days} {}", moment.strftime("%H:%M"))
}

/// The days of a moment the recorder wrote.
fn days_of(recorded: &str) -> i64 {
    recorded.split_once(' ').unwrap().0.parse().unwrap()
}

/// The recorder's rule: fourteen days, 1.00 a day of fine with no grace.
fn recorded_library(dir: &tempfile::TempDir, base: RenewalBase) -> Library {
    let library = library_with(
        dir,
        CirculationFile {
            renewal_base: Some(base),
            automatic_renewal_base: Some(base),
            ..CirculationFile::default()
        },
    );
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "99"),
        ("issuelength", "14"),
        ("renewalsallowed", "5"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("firstremind", "0"),
    ]);
    library
}

/// Lends `0001` for fourteen days, to be due `due` days from today.
fn lend_due(library: &Library, due: &str) {
    let lent = after(&today(), due.parse::<i64>().unwrap() - 14);
    let lent = lent.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string();
    let lent = library.lend("0001", &lent, false).unwrap();
    assert_eq!(told(&lent.due), format!("{due} 23:59"));
}

/// Koha: `C4::Circulation::CanBookBeIssued` (`INVALID_DATE`).
#[test]
fn a_hard_due_date_that_has_passed_is_asked_about_where_koha_asks() {
    let cases = cases("checkout");
    assert_eq!(cases.len(), 5);
    for case in cases {
        let [hard, compare, due, asks] = case[..] else {
            panic!("{case:?}");
        };
        let dir = tempfile::tempdir().unwrap();
        let library = recorded_library(&dir, RenewalBase::DueDate);
        library.rules(&[("hardduedate", &day(hard)), ("hardduedatecompare", compare)]);
        match library.lend("0001", "2026-11-18T10:00:00-03:00", false) {
            Ok(_) => assert_eq!(asks, "no", "{case:?}"),
            Err(CheckoutRefusal::NeedsConfirmation(reasons)) => {
                let [Confirm::RulesDuePast(ours)] = reasons.as_slice() else {
                    panic!("{case:?}: {reasons:?}");
                };
                assert_eq!((asks, due), ("yes", told(ours).as_str()), "{case:?}");
            }
            Err(other) => panic!("{case:?}: {other:?}"),
        }
    }
}

/// Koha: `C4::Circulation::AddRenewal`.
#[test]
fn a_renewal_gives_the_due_date_koha_gives_or_a_later_one() {
    let cases = cases("renewal");
    assert_eq!(cases.len(), 7);
    let (mut refused, mut from_now) = (0, 0);
    for case in cases {
        let [due, base, period, until, new_due, renewals, fines] = case[..] else {
            panic!("{case:?}");
        };
        let dir = tempfile::tempdir().unwrap();
        let base = RenewalBase::from_koha(base).unwrap();
        let library = recorded_library(&dir, base);
        lend_due(&library, due);
        if period != "-" {
            library.rules(&[("renewalperiod", period)]);
        }
        if until != "-" {
            library.rules(&[("hardduedate", &day(until)), ("hardduedatecompare", "-1")]);
        }
        let answer = library.renew("0001", "2026-11-18T10:00:00-03:00", true);
        let before: i64 = due.parse().unwrap();
        if days_of(new_due) <= before {
            // DEV-0090: Koha renews it and gives no more time.
            refused += 1;
            let refusal = answer.unwrap_err();
            let RenewRefusal::Refused(RenewalRefusal::NoMoreTime { .. }) = refusal else {
                panic!("{case:?}: {refusal:?}");
            };
            assert_eq!(library.read::<i64>("SELECT renewals FROM loans"), 0);
            assert_eq!(library.fines(library.patron), "-", "{case:?}");
            continue;
        }
        let answer = answer.unwrap();
        assert_eq!(answer.renewals.to_string(), renewals, "{case:?}");
        if days_of(new_due) < 0 {
            // DEV-0091: Koha gives a day that has passed; ours counts from the renewal.
            from_now += 1;
            assert_eq!(told(&answer.due), format!("{period} 23:59"), "{case:?}");
        } else {
            assert_eq!(told(&answer.due), new_due, "{case:?}");
        }
        let ours = library
            .read::<Option<String>>(
                "SELECT group_concat(printf('%d.%02d/%s', amount / 100, amount % 100, status), ';')
                 FROM account_lines WHERE debit_type = 'OVERDUE'",
            )
            .unwrap_or_else(|| "-".to_owned());
        assert_eq!(ours, fines, "{case:?}");
    }
    assert_eq!((refused, from_now), (4, 1));
}

/// Koha: `C4::Circulation::GetSoonestRenewDate`. Elzevir compares the exact time.
#[test]
fn an_automatic_renewal_starts_when_koha_starts_it_or_on_the_due_day() {
    let cases = cases("automatic");
    assert_eq!(cases.len(), 6);
    for case in cases {
        let [before, precision, soonest] = case[..] else {
            panic!("{case:?}");
        };
        if precision != "exact_time" {
            continue;
        }
        let (days, time) = soonest.split_once(' ').unwrap();
        let mut time: jiff::civil::Time = time.parse().unwrap();
        if before == "-" {
            // DEV-0092: Koha waits for the minute it is due; ours is renewed on the day.
            assert_eq!(soonest, "6 23:59", "{case:?}");
            time = jiff::civil::Time::midnight();
        }
        let first = after(&today(), days.parse().unwrap())
            .with()
            .time(time)
            .build()
            .unwrap();
        // The run works once a day, so each moment has a library of its own.
        for (at, renewals) in [(&first - 1.second(), 0), (first, 1)] {
            let dir = tempfile::tempdir().unwrap();
            let library = recorded_library(&dir, RenewalBase::DueDate);
            library.rules(&[("renewalperiod", "7"), ("auto_renew", "1")]);
            lend_due(&library, "6");
            if before != "-" {
                library.rules(&[("noautorenewalbefore", before)]);
            }
            submit(
                &library.store,
                WriteCommand::Circulation(CirculationCommand::AutoRenew { at }),
            )
            .unwrap();
            let made: i64 = library.read("SELECT renewals FROM loans");
            assert_eq!(made, renewals, "{case:?}");
        }
    }
}

/// Koha: `C4::Circulation::AddRenewal`, which ends the restriction whatever the preference.
#[test]
fn a_renewal_ends_the_restriction_where_koha_does_unless_the_library_chose_not_to() {
    let cases = cases("restriction");
    assert_eq!(cases.len(), 3);
    for case in cases {
        let [end, stays] = case[..] else {
            panic!("{case:?}");
        };
        let ours = left_after_a_renewal(Some(end));
        // DEV-0094: with "no", only the staff end it.
        assert_eq!((stays, ours), ("no", i64::from(end == "no")), "{case:?}");
    }
}
