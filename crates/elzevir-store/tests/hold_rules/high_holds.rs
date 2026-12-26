// SPDX-License-Identifier: GPL-3.0-or-later
//! The shorter loan when many patrons wait for the record, at checkout (evolution item
//! W2-20, PR 3c; docs/specs/circulation/high-holds.md, part c), replayed against
//! `koha-high-holds-checkout.tsv`, recorded on the oracle by
//! `tools/koha-parity/high_holds_checkout.pl`.

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
    OptionName, OptionSet,
};
use elzevir_app::loans::{CheckedOut, CheckoutRefusal};
use elzevir_domain::checkout::{Alert, Confirm};
use elzevir_domain::high_holds::HighHolds;
use jiff::Zoned;

use super::*;

const RECORDING: &str = include_str!("koha-high-holds-checkout.tsv");

/// How the desk asks for a checkout.
#[derive(Clone, Copy, Default)]
struct Asked {
    on_site: bool,
    confirmed: bool,
    keep_loan_period: bool,
    chosen_due: Option<jiff::civil::Date>,
}

impl Library {
    pub(super) fn choose(&self, choice: ChoiceKey, value: ChoiceValue) {
        let row_version = self.store.circulation_row().unwrap().row_version;
        let saved = submit(
            &self.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value,
                row_version,
                reason: Some("Council of November".to_owned()),
            }),
        );
        assert!(saved.is_ok(), "{saved:?}");
    }

    /// Turns the check on, static, with `threshold` and a shorter loan of `days`.
    fn shorten_after(&self, threshold: u32, days: u32) {
        self.choose(ChoiceKey::DecreaseLoanHighHolds, ChoiceValue::Boolean(true));
        self.choose(
            ChoiceKey::DecreaseLoanHighHoldsValue,
            ChoiceValue::WholeNumber(threshold),
        );
        self.choose(
            ChoiceKey::DecreaseLoanHighHoldsDuration,
            ChoiceValue::WholeNumber(days),
        );
    }

    fn lend_as(
        &self,
        patron: PatronId,
        barcode: &str,
        asked: Asked,
    ) -> Result<CheckedOut, CheckoutRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site: asked.on_site,
                confirmed: asked.confirmed,
                exception: None,
                keep_loan_period: asked.keep_loan_period,
                later_in_list: false,
                chosen_due: asked.chosen_due,
                automatic_renewal: false,
                at: AT.parse().unwrap(),
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(lent))) => Ok(lent),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkout(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }
}

/// The recording's library: a record with Items A and B on the shelf, held first by the
/// borrower and then by three other patrons; a 14-day loan, and a 3-day one once more
/// than `threshold` patrons wait.
fn waiting(threshold: u32) -> (Library, PatronId) {
    let library = library(Some("1"));
    library.item("000A", ItemStatus::default());
    library.item("000B", ItemStatus::default());
    let borrower = library.patron("000800");
    for (place, card) in (1..).zip(["000800", "000801", "000802", "000803"]) {
        let patron = if place == 1 {
            borrower
        } else {
            library.patron(card)
        };
        assert_eq!(
            library.hold(patron, "000A", HoldLevel::Record, false),
            Ok(place)
        );
    }
    library.shorten_after(threshold, 3);
    (library, borrower)
}

/// Days from the checkout to `due`, and the time it is due.
fn due_after(due: &Zoned) -> (String, String) {
    let today = AT.parse::<Zoned>().unwrap().date();
    let days = (due.date() - today).get_days();
    (days.to_string(), due.strftime("%H:%M").to_string())
}

/// One line of the recording, as Elzevir answered: confirmations, alerts, holds, shorter
/// loan, due days and due time. Only the shortening's own keys are named, as the
/// recording's library has nothing else to confirm.
fn answered(outcome: &Result<CheckedOut, CheckoutRefusal>, lends: bool) -> [String; 6] {
    let none = || "-".to_owned();
    let high = |shortened: &HighHolds| {
        let (days, time) = due_after(&shortened.due);
        [
            shortened.holds.to_string(),
            shortened.duration.to_string(),
            days,
            time,
        ]
    };
    match outcome {
        Err(CheckoutRefusal::NeedsConfirmation(confirms)) => {
            let [Confirm::HighHolds { shortened, .. }] = confirms.as_slice() else {
                panic!("{confirms:?}");
            };
            let [holds, duration, days, time] = high(shortened);
            ["HIGHHOLDS".to_owned(), none(), holds, duration, days, time]
        }
        Ok(lent) if lends => {
            let (days, time) = due_after(&lent.due);
            [none(), none(), none(), none(), days, time]
        }
        Ok(lent) => match lent.alerts.as_slice() {
            [Alert::LoanNotShortened(shortened)] => {
                let [holds, duration, days, time] = high(shortened);
                [none(), "HIGHHOLDS".to_owned(), holds, duration, days, time]
            }
            [] => [none(), none(), none(), none(), none(), none()],
            other => panic!("{other:?}"),
        },
        Err(other) => panic!("{other:?}"),
    }
}

/// Every desk case of the recording comes to Koha's answer: the confirmation, the alert
/// that the loan period was kept, the on-site checkout that asks too, the shorter and the
/// kept due dates, and a threshold equal to the holds, which shortens nothing.
#[test]
fn the_desk_shortens_the_loan_as_koha_does() {
    let mut replayed = 0;
    for line in RECORDING.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let (case, koha) = (fields[0], &fields[1..7]);
        let threshold = if case == "threshold equal to the holds" {
            3
        } else {
            2
        };
        let (library, borrower) = waiting(threshold);
        let asks = |asked: Asked| library.lend_as(borrower, "000A", asked);
        let (outcome, lends) = match case {
            "desk asks" | "threshold equal to the holds" => (asks(Asked::default()), false),
            "desk keeps the loan period" => (
                asks(Asked {
                    keep_loan_period: true,
                    ..Asked::default()
                }),
                false,
            ),
            "desk on site asks" => (
                asks(Asked {
                    on_site: true,
                    ..Asked::default()
                }),
                false,
            ),
            // SIP2 resubmits confirmed what asks to be confirmed (high-holds.md, item 14);
            // its message is proven in `elzevir-sip2`.
            "desk lends confirmed" | "SIP2 lends" => (
                asks(Asked {
                    confirmed: true,
                    ..Asked::default()
                }),
                true,
            ),
            "desk lends keeping the loan period" => (
                asks(Asked {
                    keep_loan_period: true,
                    ..Asked::default()
                }),
                true,
            ),
            other => panic!("unknown case {other}"),
        };
        assert_eq!(answered(&outcome, lends), koha, "{case}");
        replayed += 1;
    }
    assert_eq!(replayed, 7);
}

/// The confirmed loan says it was shortened, with the holds and the shorter loan.
#[test]
fn a_confirmed_loan_says_it_was_shortened() {
    let (library, borrower) = waiting(2);
    let lent = library
        .lend_as(
            borrower,
            "000A",
            Asked {
                confirmed: true,
                ..Asked::default()
            },
        )
        .unwrap();
    let [Alert::LoanShortened(shortened)] = lent.alerts.as_slice() else {
        panic!("{:?}", lent.alerts);
    };
    assert_eq!((shortened.holds, shortened.duration), (3, 3));
    assert_eq!(shortened.due, lent.due);
}

/// An on-site loan ends the same day and stays so: a shorter loan of days would lengthen
/// it (DEV-0008).
#[test]
fn an_on_site_loan_is_not_lengthened() {
    let (library, borrower) = waiting(2);
    let lent = library
        .lend_as(
            borrower,
            "000A",
            Asked {
                on_site: true,
                confirmed: true,
                ..Asked::default()
            },
        )
        .unwrap();
    assert_eq!(due_after(&lent.due), ("0".to_owned(), "23:59".to_owned()));
}

/// The dynamic count adds the record's Items the borrower could hold, less those with an
/// ignored status: two Items and a threshold of 1 let three holds wait; with the lost Item
/// left out they no longer do.
#[test]
fn the_dynamic_count_reads_the_records_items() {
    let shortened = |ignored: &str| {
        let library = library(Some("1"));
        library.item("000A", ItemStatus::default());
        library.item(
            "000B",
            ItemStatus {
                lost: 1,
                ..ItemStatus::default()
            },
        );
        let borrower = library.patron("000800");
        for card in ["000801", "000802", "000803"] {
            let patron = library.patron(card);
            assert!(
                library
                    .hold(patron, "000A", HoldLevel::Record, false)
                    .is_ok()
            );
        }
        library.shorten_after(1, 3);
        library.choose(
            ChoiceKey::DecreaseLoanHighHoldsControl,
            ChoiceValue::Option(OptionName("dynamic")),
        );
        if !ignored.is_empty() {
            library.choose(
                ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses,
                ChoiceValue::OptionSet(OptionSet::from_text(ignored).unwrap()),
            );
        }
        // The borrower holds nothing, so the Item can fill another's hold as well.
        match library.lend_as(borrower, "000A", Asked::default()) {
            Err(CheckoutRefusal::NeedsConfirmation(confirms)) => confirms
                .iter()
                .any(|reason| matches!(reason, Confirm::HighHolds { .. })),
            other => panic!("{other:?}"),
        }
    };
    assert!(!shortened(""));
    assert!(shortened("itemlost"));
}

/// Pass 2 probe `p2_rule_kinds_without_effect`, `decreaseloanholds` part, inverted: until
/// W2-20 the rule changed no loan; now a value, even 0, sets the shorter loan, and an empty
/// one leaves `decreaseLoanHighHoldsDuration`.
#[test]
fn decreaseloanholds_decides_since_w2_20() {
    let due = |rule: Option<&str>| {
        let (library, borrower) = waiting(2);
        if let Some(value) = rule {
            submit(
                &library.store,
                WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                    scope: RuleScopeKey::default(),
                    values: vec![("decreaseloanholds".to_owned(), Some(value.to_owned()))],
                })),
            )
            .unwrap();
        }
        let lent = library
            .lend_as(
                borrower,
                "000A",
                Asked {
                    confirmed: true,
                    ..Asked::default()
                },
            )
            .unwrap();
        due_after(&lent.due).0
    };
    assert_eq!(
        [None, Some("1"), Some("0"), Some("")].map(due),
        ["3", "1", "0", "3"]
    );
}

/// A date chosen up to the shorter loan already brings the Item back in time and asks
/// nothing; a later one asks for the shorter loan, which then wins, or keeps the date
/// chosen when the desk keeps the loan period (checkout.md, item 37).
#[test]
fn a_chosen_date_meets_the_shorter_loan() {
    let today = AT.parse::<Zoned>().unwrap().date();
    let after = |days: i64| today.checked_add(jiff::Span::new().days(days)).unwrap();
    let chosen = |days| Asked {
        chosen_due: Some(after(days)),
        ..Asked::default()
    };
    let lent = |asked: Asked| {
        let (library, borrower) = waiting(2);
        library.lend_as(borrower, "000A", asked)
    };
    let sooner = lent(chosen(2)).unwrap();
    assert_eq!(sooner.due.date(), after(2));
    assert_eq!(sooner.alerts, []);
    let asks = lent(chosen(5));
    let Err(CheckoutRefusal::NeedsConfirmation(confirms)) = &asks else {
        panic!("{asks:?}");
    };
    assert!(
        matches!(confirms.as_slice(), [Confirm::HighHolds { .. }]),
        "{confirms:?}"
    );
    let confirmed = Asked {
        confirmed: true,
        ..chosen(5)
    };
    let shorter = lent(confirmed).unwrap().due;
    let usual = lent(Asked {
        confirmed: true,
        ..Asked::default()
    });
    assert_eq!(shorter, usual.unwrap().due);
    let kept = lent(Asked {
        keep_loan_period: true,
        ..confirmed
    });
    assert_eq!(kept.unwrap().due.date(), after(5));
}
