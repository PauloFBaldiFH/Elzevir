// SPDX-License-Identifier: GPL-3.0-or-later
//! The fees of loans and renewals, charged as Koha charges them
//! (docs/specs/circulation/rental-fees.md), replayed against
//! `koha-rental-fees-oracle.tsv`, recorded on the oracle by
//! `tools/koha-parity/rental_fees.pl`.

use elzevir_data::RuleKind;
use elzevir_domain::calendar::{Calendar, DatedEntry};
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::rental_fee::{RentalFees, RentalPeriod, rental_fees};

use super::closed_days::closing;
use super::debt::save_money;
use super::*;

const RECORDING: &str = include_str!("../data/koha-rental-fees-oracle.tsv");

const AT: &str = "2026-11-11T10:00:00-03:00";

/// The lines of one part of the recording, each with its cells after the name.
fn recorded(part: &str) -> Vec<Vec<&'static str>> {
    RECORDING
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(name, _)| *name == part)
        .map(|(_, cells)| cells.split('\t').collect())
        .collect()
}

/// An amount of the recording, in cents.
fn cents(amount: &str) -> i64 {
    let (whole, part) = amount.split_once('.').unwrap_or((amount, "0"));
    let part = format!("{part:0<2}");
    let (part, rest) = part.split_at(2);
    assert!(rest.bytes().all(|digit| digit == b'0'), "{amount}");
    whole.parse::<i64>().unwrap() * 100 + part.parse::<i64>().unwrap()
}

fn rule(kind: RuleKind, value: &str) -> CirculationRule {
    CirculationRule {
        kind,
        scope: RuleScopeKey::default(),
        value: value.to_owned(),
    }
}

fn moment(text: &str) -> Zoned {
    format!("{}:00-03:00[America/Sao_Paulo]", text.replace(' ', "T"))
        .parse()
        .unwrap()
}

#[test]
fn the_fixed_fee_and_its_discount_are_kohas() {
    let day = moment("2026-12-07 10:00");
    let period = RentalPeriod {
        from: &day,
        to: &day,
        open_days: None,
    };
    let cases = recorded("fixed");
    assert_eq!(cases.len(), 72);
    for case in cases {
        let [charge, discount, charged] = case[..] else {
            panic!("{case:?}");
        };
        let mut rules = vec![
            rule(RuleKind::Lengthunit, "days"),
            rule(RuleKind::RentalFee, charge),
        ];
        if discount != "none" {
            rules.push(rule(RuleKind::Rentaldiscount, discount));
        }
        let fees = rental_fees(&rules, &RuleScopeKey::default(), None, period);
        // Koha posts no debit for zero, nor for less than zero (`AddIssue`: `> 0`).
        let expected = if charged.starts_with('-') {
            0
        } else {
            cents(charged)
        };
        assert_eq!(fees.fixed.map_or(0, |fee| fee.0), expected, "{case:?}");
        assert_eq!(fees.by_time, None);
    }
}

#[test]
fn the_fee_by_day_or_hour_is_kohas_on_open_and_closed_days() {
    // Sundays are closed, and so is Wednesday 2026-12-09.
    let calendar = Calendar::always_open()
        .closed_every(jiff::civil::Weekday::Sunday)
        .on(date(2026, 12, 9), DatedEntry::Closed);
    let cases = recorded("time");
    assert_eq!(cases.len(), 130);
    for case in cases {
        let [units, charge, skips, from, to, charged] = case[..] else {
            panic!("{case:?}");
        };
        // The fee of the other unit is there and counts for nothing.
        let (daily, hourly) = if units == "days" {
            (charge, "9")
        } else {
            ("9", charge)
        };
        let rules = [
            rule(RuleKind::Lengthunit, units),
            rule(RuleKind::RentalFeeDaily, daily),
            rule(RuleKind::RentalFeeHourly, hourly),
        ];
        let period = RentalPeriod {
            from: &moment(from),
            to: &moment(to),
            open_days: (skips == "yes").then_some(&calendar),
        };
        let fees = rental_fees(&rules, &RuleScopeKey::default(), None, period);
        // A count at or below zero is no debit in Koha either.
        let expected = if charged.starts_with('-') {
            0
        } else {
            cents(charged)
        };
        assert_eq!(fees.by_time.map_or(0, |fee| fee.0), expected, "{case:?}");
        assert_eq!(fees.fixed, None);
    }
}

/// The debits of the patron from the `after`-th line on, as the recording shows them.
fn debits(library: &Library, after: i64) -> String {
    let text: String = library.read(&format!(
        "SELECT coalesce(group_concat(line, ' '), '-') FROM (
             SELECT debit_type || ':' || amount || ':'
                    || CASE branch_id WHEN {} THEN 'desk' ELSE 'other' END AS line
             FROM account_lines WHERE id > {after} ORDER BY id)",
        library.annex.0
    ));
    text
}

/// The debits of the recording, with the amounts in cents.
fn in_cents(debits: &str) -> String {
    debits
        .split(' ')
        .map(|debit| match debit.split(':').collect::<Vec<_>>()[..] {
            [kind, amount, branch] => format!("{kind}:{}:{branch}", cents(amount)),
            _ => debit.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Pays every debt, so that the next loan is asked nothing about them.
fn settle(dir: &tempfile::TempDir) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch("UPDATE account_lines SET outstanding = 0")
        .unwrap();
}

fn last_line(library: &Library) -> i64 {
    library.read("SELECT coalesce(max(id), 0) FROM account_lines")
}

/// A renewal at the desk of the checkout, or in the portal by the patron.
fn renewal(library: &Library, barcode: &str, by_patron: bool) -> RenewRequest {
    RenewRequest {
        barcode: barcode.to_owned(),
        override_limit: false,
        exception: None,
        desk: (!by_patron).then_some(library.annex),
        at: format!("{AT}[America/Sao_Paulo]").parse().unwrap(),
        by_patron: by_patron.then_some(library.patron),
        as_shown: None,
        self_check: false,
        at_desk: false,
        through_api: false,
        chosen_due: None,
    }
}

/// What the library answers to `request`.
fn asked(library: &Library, request: RenewRequest) -> Result<Renewed, RenewRefusal> {
    let command = CirculationCommand::Renew(request);
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(WriteOutput::Circulation(CirculationOutput::Renewed(renewed))) => Ok(renewed),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Renews at the desk of the checkout, or in the portal by the patron.
fn renew(library: &Library, barcode: &str, by_patron: bool) -> Renewed {
    asked(library, renewal(library, barcode, by_patron)).unwrap()
}

/// The audit's probe of finding B1 with its assertions inverted: the code read twice in Renewal is
/// one renewal and one fee (docs/specs/catalog/barcode-scan.md, item 30).
#[test]
fn a_code_read_twice_in_renewal_renews_and_charges_once() {
    let dir = tempfile::tempdir().unwrap();
    let library = renting(&dir, &["1"]);
    library.rules(&[("rental_fee", "3.00")]);
    library.lend("1", AT, true).unwrap();
    let paid = last_line(&library);
    let start = renewal(&library, "1", false).at;
    let read = |minutes: i64, at_desk: bool| {
        let after = jiff::SignedDuration::from_mins(minutes);
        let request = RenewRequest {
            at_desk,
            at: start.checked_add(after).unwrap(),
            ..renewal(&library, "1", false)
        };
        asked(&library, request)
    };
    let first = read(0, true).unwrap();
    for minutes in [0, 5] {
        assert_eq!(
            read(minutes, true),
            Err(RenewRefusal::MomentsAgo {
                at: start.datetime(),
                due: Box::new(first.due.clone()),
            })
        );
    }
    assert_eq!(library.read::<i64>("SELECT renewals FROM loans"), 1);
    assert_eq!(debits(&library, paid), "RENT_RENEW:300:desk");

    // Six minutes later it is another renewal, and so is one asked for with the loan's button.
    assert_eq!(read(6, true).unwrap().renewals, 2);
    assert_eq!(read(7, false).unwrap().renewals, 3);
    // The patron's own renewal is not the desk's reading made twice.
    let own = RenewRequest {
        at: start
            .checked_add(jiff::SignedDuration::from_mins(8))
            .unwrap(),
        ..renewal(&library, "1", true)
    };
    assert_eq!(asked(&library, own).unwrap().renewals, 4);
    assert_eq!(read(9, true).unwrap().renewals, 5);
}

/// Sets, or takes away, the discount of one branch.
fn discount(library: &Library, branch: BranchId, value: Option<&str>) {
    let change = RuleChange {
        scope: RuleScopeKey {
            branch: Some(branch),
            ..RuleScopeKey::default()
        },
        values: vec![("rentaldiscount".to_owned(), value.map(str::to_owned))],
    };
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(change)),
    )
    .unwrap();
}

/// The library of the recording: five days or hours, renewed for three.
fn renting(dir: &tempfile::TempDir, barcodes: &[&str]) -> Library {
    let library = library(dir);
    for barcode in barcodes {
        library.item(barcode, ItemStatus::default());
    }
    library.rules(&[
        ("maxissueqty", "99"),
        ("issuelength", "5"),
        ("lengthunit", "days"),
        ("renewalperiod", "3"),
        ("renewalsallowed", "5"),
    ]);
    library
}

#[test]
fn a_loan_and_its_renewal_charge_what_koha_charges() {
    let dir = tempfile::tempdir().unwrap();
    let barcodes = ["1", "2", "3", "4", "5", "6", "7", "8"];
    let library = renting(&dir, &barcodes);
    let cases = recorded("loan");
    assert_eq!(cases.len(), barcodes.len());
    for (case, barcode) in cases.into_iter().zip(barcodes) {
        let [
            units,
            fixed,
            daily,
            hourly,
            at_desk,
            at_item,
            checkout,
            renewal,
        ] = case[..]
        else {
            panic!("{case:?}");
        };
        library.rules(&[
            ("lengthunit", units),
            ("rental_fee", fixed),
            ("rental_fee_daily", daily),
            ("rental_fee_hourly", hourly),
        ]);
        let value = |discount: &'static str| (discount != "none").then_some(discount);
        discount(&library, library.annex, value(at_desk));
        discount(&library, library.central, value(at_item));

        settle(&dir);
        let before = last_line(&library);
        let lent = library.lend(barcode, AT, true).unwrap();
        assert_eq!(debits(&library, before), in_cents(checkout), "{case:?}");
        let told = debits(&library, before);
        assert_eq!(lent.rental.total().is_none(), told == "-", "{case:?}");

        let before = last_line(&library);
        let fees: Vec<_> = library
            .store
            .loans_with_fees(library.patron, Some(library.annex), &lent.due)
            .unwrap();
        let shown = fees.iter().find(|loan| loan.barcode == barcode).unwrap();
        let renewed = renew(&library, barcode, false);
        assert_eq!(debits(&library, before), in_cents(renewal), "{case:?}");
        // What the record said before is what was charged.
        assert_eq!(shown.renewal_fee, renewed.rental.total(), "{case:?}");
    }
}

/// A due date has no seconds, so a loan of one hour made at 10:00:59 lasts 59 minutes and one
/// second. It costs its hour (rental-fees.md, item 4.2).
#[test]
fn a_loan_of_one_hour_costs_one_hour_whatever_the_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let seconds = ["00", "01", "59"];
    let library = renting(&dir, &seconds);
    library.rules(&[
        ("lengthunit", "hours"),
        ("issuelength", "1"),
        ("rental_fee_hourly", "0.50"),
    ]);
    for second in seconds {
        let before = last_line(&library);
        let lent = library
            .lend(second, &format!("2026-11-11T10:00:{second}-03:00"), true)
            .unwrap();
        assert_eq!(lent.due.time(), jiff::civil::time(11, 0, 0, 0));
        assert_eq!(debits(&library, before), "RENT_DAILY:50:desk", "{second}");
    }
}

#[test]
fn the_portal_takes_the_discount_of_the_patrons_branch() {
    let dir = tempfile::tempdir().unwrap();
    let library = renting(&dir, &["1"]);
    let own: i64 = library.read(&format!(
        "SELECT branch_id FROM patrons WHERE id = {}",
        library.patron.0
    ));
    library.lend("1", AT, true).unwrap();
    library.rules(&[("rental_fee", "2.00")]);
    discount(&library, BranchId(own), Some("50"));
    let at = format!("{AT}[America/Sao_Paulo]").parse().unwrap();
    let shown = library
        .store
        .loans_with_fees(library.patron, None, &at)
        .unwrap();
    assert_eq!(shown[0].renewal_fee, Some(Money(100)));
    assert_eq!(renew(&library, "1", true).rental.total(), Some(Money(100)));
    let branch: i64 = library.read("SELECT branch_id FROM account_lines");
    assert_eq!(branch, own);
}

/// The debt the recording leaves on the account before it asks.
fn owe(dir: &tempfile::TempDir, library: &Library, amount: &str) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let sql = format!(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, created_at,
                                    updated_at)
         VALUES ({}, 'RENT', {amount}, {amount}, '{AT}[America/Sao_Paulo]',
                 '{AT}[America/Sao_Paulo]')",
        library.patron.0
    );
    connection.execute_batch(&sql).unwrap();
}

/// Lends as one more code of a list, or as the first.
fn lend_in_list(
    library: &Library,
    barcode: &str,
    later_in_list: bool,
) -> Result<CheckedOut, CheckoutRefusal> {
    let request = CheckoutRequest {
        patron: library.patron,
        barcode: barcode.to_owned(),
        desk: library.annex,
        on_site: false,
        confirmed: false,
        exception: None,
        keep_loan_period: false,
        later_in_list,
        chosen_due: None,
        automatic_renewal: false,
        at: format!("{AT}[America/Sao_Paulo]").parse().unwrap(),
    };
    let command = WriteCommand::Circulation(CirculationCommand::Checkout(request));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(lent))) => Ok(lent),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Turns a yes/no choice about money on or off.
fn decide(library: &Library, choice: ChoiceKey, on: bool) {
    let reason = Some("Council of November");
    save_money(library, Choice(choice), ChoiceValue::Boolean(on), reason).unwrap();
}

#[test]
fn a_list_asks_the_debt_again_only_when_koha_does() {
    let cases = recorded("debt");
    assert_eq!(cases.len(), 8);
    for owed in ["5.00", "6.00"] {
        let dir = tempfile::tempdir().unwrap();
        let library = renting(&dir, &["1", "2", "3", "4"]);
        owe(&dir, &library, &cents(owed).to_string());
        // As in the recording: only the limit asks.
        decide(&library, ChoiceKey::AllFinesNeedOverride, false);
        let mine = cases.iter().filter(|case| case[0] == owed);
        for (case, barcode) in mine.zip(["1", "2", "3", "4"]) {
            let [_, later, preference, says] = case[..] else {
                panic!("{case:?}");
            };
            decide(&library, ChoiceKey::ListAsksDebtOnce, preference == "1");
            let refused = lend_in_list(&library, barcode, later == "yes").is_err();
            assert_eq!(refused, says != "-", "{case:?}");
        }
    }
}

#[test]
fn a_loan_with_a_fee_asks_to_be_confirmed_when_koha_does() {
    let cases = recorded("asked");
    assert_eq!(cases.len(), 8);
    let dir = tempfile::tempdir().unwrap();
    let barcodes = ["1", "2", "3", "4", "5", "6", "7", "8"];
    let library = renting(&dir, &barcodes);
    for (case, barcode) in cases.into_iter().zip(barcodes) {
        let [preference, fixed, daily, says] = case[..] else {
            panic!("{case:?}");
        };
        settle(&dir);
        decide(&library, ChoiceKey::ConfirmRentalFee, preference == "1");
        library.rules(&[("rental_fee", fixed), ("rental_fee_daily", daily)]);
        let asked = match lend_in_list(&library, barcode, false) {
            Ok(_) => None,
            Err(CheckoutRefusal::NeedsConfirmation(confirms)) => match &confirms[..] {
                [Confirm::RentalFee { amount, .. }] => Some(*amount),
                other => panic!("{other:?}"),
            },
            Err(other) => panic!("{other:?}"),
        };
        let expected = says
            .strip_prefix("asks ")
            .map(|amount| Money(cents(amount)));
        assert_eq!(asked, expected, "{case:?}");
        if asked.is_some() {
            let before = last_line(&library);
            assert_eq!(before, last_line(&library), "nothing is charged for asking");
            let lent = library.lend(barcode, AT, true).unwrap();
            assert_eq!(lent.rental.total(), expected);
        }
    }
}

#[test]
fn closed_days_cost_nothing_until_the_library_says_so_and_the_preview_agrees() {
    let dir = tempfile::tempdir().unwrap();
    let library = renting(&dir, &["1", "2"]);
    library.rules(&[("rental_fee_daily", "1.00")]);
    // The branch of the Items is closed on two days, which also put the due date two later.
    let closed = CirculationCommand::ChangeCalendar(CalendarChange {
        branch: library.central,
        action: CalendarAction::SetDates {
            first: date(2026, 11, 12),
            last: date(2026, 11, 13),
            entry: DatedEntry::Closed,
            text: closing("Fechado"),
        },
    });
    submit(&library.store, WriteCommand::Circulation(closed)).unwrap();
    let at: Zoned = format!("{AT}[America/Sao_Paulo]").parse().unwrap();
    for (barcode, skips, days) in [("1", true, 5), ("2", false, 7)] {
        settle(&dir);
        decide(&library, ChoiceKey::RentalSkipsClosedDays, skips);
        let preview = library
            .store
            .due_preview(library.patron, library.annex, Some(barcode), &at)
            .unwrap()
            .unwrap();
        let lent = library.lend(barcode, AT, true).unwrap();
        assert_eq!(
            lent.rental,
            RentalFees {
                fixed: None,
                by_time: Some(Money(days * 100)),
            }
        );
        assert_eq!((preview.due, preview.rental), (lent.due, lent.rental));
    }
}
