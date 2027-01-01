// SPDX-License-Identifier: GPL-3.0-or-later
//! The fine of a late loan that is renewed, and the restriction an overdue notice made,
//! against the cases recorded on the Koha oracle by `tools/koha-parity/renewal_closes_fine.pl`
//! (docs/specs/circulation/renewal.md, items 6a and 6b).

use elzevir_app::circulation_settings::OptionName;
use elzevir_domain::circulation::RenewalBase;
use jiff::ToSpan;

use super::debt::{limit, save_money};
use super::*;

const ORACLE: &str = include_str!("../data/koha-renewal-fine-oracle.tsv");
pub(super) const LENT: &str = "2026-11-02T10:00:00-03:00";
/// When a loan of seven days made on [`LENT`] is due.
pub(super) const DUE: &str = "2026-11-09T23:59:00-03:00[America/Sao_Paulo]";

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

/// One day of fine is 1.00 with no grace, and a renewal counts from now, as recorded.
pub(super) fn counting_from_now(dir: &tempfile::TempDir) -> Library {
    let library = library_with(
        dir,
        CirculationFile {
            renewal_base: Some(RenewalBase::Now),
            ..CirculationFile::default()
        },
    );
    library.rules(&[
        ("maxissueqty", "999"),
        ("issuelength", "7"),
        ("renewalsallowed", "5"),
        ("renewalperiod", "7"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("firstremind", "0"),
    ]);
    library
}

/// Ten in the morning, `days` after the day of `due`.
pub(super) fn after(due: &Zoned, days: i64) -> Zoned {
    due.checked_add(days.days())
        .unwrap()
        .with()
        .hour(10)
        .minute(0)
        .build()
        .unwrap()
}

/// `0.5` or `2.00` in cents.
pub(super) fn cents(amount: &str) -> i64 {
    let (units, hundredths) = amount.split_once('.').unwrap_or((amount, "0"));
    units.parse::<i64>().unwrap() * 100 + format!("{hundredths:0<2}").parse::<i64>().unwrap()
}

impl Library {
    /// The overdue fines of the patron as the recorder writes them.
    pub(super) fn fines(&self, patron: PatronId) -> String {
        self.read::<String>(&format!(
            "SELECT coalesce(group_concat(printf('%d.%02d/%d.%02d/%s', amount / 100, amount % 100,
                                                 outstanding / 100, outstanding % 100, status), ';'),
                             '-')
             FROM (SELECT * FROM account_lines
                   WHERE patron_id = {} AND debit_type = 'OVERDUE' ORDER BY id)",
            patron.0
        ))
    }

    pub(super) fn renew_at(&self, barcode: &str, at: Zoned) -> Renewed {
        let command = WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: true,
            exception: None,
            desk: None,
            at,
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        }));
        match submit(&self.store, command) {
            Ok(WriteOutput::Circulation(CirculationOutput::Renewed(done))) => done,
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn daily_run(&self, at: Zoned) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ChargeOverdues { at }),
        )
        .unwrap();
    }
}

/// The recorded cases that Elzevir can be in: it always charges on return (decision F-01).
#[test]
fn a_renewal_charges_the_fine_of_a_late_loan_and_closes_it_as_koha_does() {
    let mut replayed = 0;
    for max in ["-", "2.00"] {
        let dir = tempfile::tempdir().unwrap();
        let library = counting_from_now(&dir);
        if max != "-" {
            save_money(
                &library,
                Choice(ChoiceKey::OverdueFineCap),
                limit(cents(max)),
                Some("fictional cap"),
            )
            .unwrap();
        }
        let due: Zoned = DUE.parse().unwrap();
        for case in cases("fine") {
            let [late, grown, paid, on_return, cap, renewed, again] = case[..] else {
                panic!("{case:?}");
            };
            if on_return == "0" || cap != max {
                continue;
            }
            replayed += 1;
            let barcode = format!("{replayed:04}");
            let patron = library.another_patron(&format!("FICT{replayed:04}"), library.central);
            library.item(&barcode, ItemStatus::default());
            let lent = library.lend_to(patron, &barcode, LENT, false).unwrap();
            assert_eq!(lent.due, due);
            if grown != "0" {
                library.daily_run(after(&due, grown.parse().unwrap()));
            }
            if paid != "0" {
                submit(
                    &library.store,
                    WriteCommand::Circulation(CirculationCommand::Pay(PaymentRequest {
                        patron,
                        kind: PaymentKind::Payment,
                        amount: Money(cents(paid)),
                        lines: Vec::new(),
                        desk: library.central,
                        at: after(&due, grown.parse().unwrap()),
                        send: None,
                        method: None,
                        register: None,
                        terminal: None,
                    })),
                )
                .unwrap();
            }
            let done = library.renew_at(&barcode, after(&due, late.parse().unwrap()));
            assert_eq!(library.fines(patron), renewed, "{case:?}");
            library.daily_run(after(&done.due, 1));
            assert_eq!(library.fines(patron), again, "{case:?}");
            library
                .give_back(&barcode, library.central, "2026-12-30T10:00:00-03:00")
                .unwrap();
        }
    }
    assert_eq!(replayed, 36);
}

#[test]
fn a_renewal_says_the_fine_it_charged() {
    let dir = tempfile::tempdir().unwrap();
    let library = counting_from_now(&dir);
    library.item("0001", ItemStatus::default());
    let due = library.lend("0001", LENT, false).unwrap().due;
    let late = library.renew_at("0001", after(&due, 3));
    assert_eq!(late.fine, Some(Money(300)));
    assert_eq!(library.renew_at("0001", after(&late.due, 0)).fine, None);
    assert_eq!(library.fines(library.patron), "3.00/3.00/RENEWED");
}

#[test]
fn a_renewal_that_leaves_no_overdue_loan_lifts_the_overdue_restriction_as_koha_does() {
    let cases = cases("restriction");
    assert_eq!(cases.len(), 4);
    for case in cases {
        let [late, another, stays] = case[..] else {
            panic!("{case:?}");
        };
        let dir = tempfile::tempdir().unwrap();
        let library = counting_from_now(&dir);
        // Koha does it whatever the preference says; here the library chose it (DEV-0094).
        save_money(
            &library,
            Choice(ChoiceKey::OverdueRestrictionEnd),
            ChoiceValue::Option(OptionName("when_no_overdue")),
            Some("fictional"),
        )
        .unwrap();
        // Lent a week later, the loan is not late on the day of the renewal.
        for (barcode, late) in [("0001", late), ("0002", another)] {
            library.item(barcode, ItemStatus::default());
            let lent = if late == "1" {
                LENT
            } else {
                "2026-11-09T10:00:00-03:00"
            };
            library.lend(barcode, lent, true).unwrap();
        }
        rusqlite::Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
                 VALUES (?1, 'OVERDUES', NULL, ?2)",
                rusqlite::params![library.patron.0, DUE],
            )
            .unwrap();
        library.renew_at("0001", after(&DUE.parse().unwrap(), 3));
        let left: i64 = library.read("SELECT count(*) FROM patron_restrictions");
        assert_eq!(left.to_string(), stays, "{case:?}");
    }
}
