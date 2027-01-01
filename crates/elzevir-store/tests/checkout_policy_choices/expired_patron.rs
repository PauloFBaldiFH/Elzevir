// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron whose enrolment ended, alone and at the desk (docs/specs/opac/patron-account.md,
//! item 23a), and the credits in the debt that stops a renewal
//! (docs/specs/circulation/renewal.md, item 2).

use elzevir_app::circulation_settings::{MoneyLimit, OptionSet};
use elzevir_domain::hold::HoldRefusal;

use super::debt::{limit, owing, save_money};
use super::hold_end::taking_holds;
use super::*;

const NOW: &str = "2026-11-20T11:00:00-03:00";

fn block(library: &Library, actions: &str) {
    save_money(
        library,
        Choice(ChoiceKey::ExpiredPatronMayNot),
        ChoiceValue::OptionSet(OptionSet::from_text(actions).unwrap()),
        Some("board decision"),
    )
    .unwrap();
}

fn write(dir: &tempfile::TempDir, sql: &str, value: &str) {
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(sql, [value])
        .unwrap();
}

/// Every patron's enrolment has `day` as its last day.
fn enrolled_until(dir: &tempfile::TempDir, day: &str) {
    write(dir, "UPDATE patrons SET expires = ?1", day);
}

fn renew_alone(library: &Library) -> Result<(), RenewRefusal> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
            barcode: "0001".to_owned(),
            override_limit: false,
            exception: None,
            desk: None,
            at: format!("{NOW}[America/Sao_Paulo]").parse().unwrap(),
            by_patron: Some(library.patron),
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::Renewed(_))) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// The last day of the enrolment still counts; the day after, the patron is refused what the
/// library chose, and only when they ask alone.
#[test]
fn an_expired_patron_places_a_hold_only_at_the_desk_where_the_library_chose_so() {
    for (actions, last_day, refused) in [
        ("", "2026-11-19", false),
        ("renew", "2026-11-19", false),
        ("hold", "2026-11-20", false),
        ("hold", "2026-11-19", true),
        ("hold,renew", "2026-11-19", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = taking_holds(&dir);
        block(&library, actions);
        let patron = library.another_patron("000201", library.central);
        enrolled_until(&dir, last_day);
        let ask = |by_patron| {
            library.hold_asked(
                patron,
                "0001",
                (HoldLevel::Record, library.central),
                by_patron,
            )
        };
        if refused {
            assert_eq!(
                ask(true),
                Err(HoldRefused::Rules(HoldRefusal::Expired)),
                "{actions} {last_day}"
            );
            ask(false).unwrap();
        } else {
            ask(true).unwrap();
        }
    }
}

#[test]
fn an_expired_patron_renews_only_at_the_desk_where_the_library_chose_so() {
    for (actions, last_day, refused) in [
        ("", "2026-11-19", false),
        ("hold", "2026-11-19", false),
        ("renew", "2026-11-20", false),
        ("renew", "2026-11-19", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        library.rules(&[("renewalsallowed", "5"), ("renewalperiod", "14")]);
        library
            .lend("0001", "2026-11-19T10:00:00-03:00", true)
            .unwrap();
        block(&library, actions);
        enrolled_until(&dir, last_day);
        let answer = renew_alone(&library);
        if refused {
            assert_eq!(
                answer,
                Err(RenewRefusal::Expired {
                    on: date(2026, 11, 19)
                })
            );
            library.renew("0001", NOW, false).unwrap();
        } else {
            answer.unwrap();
        }
    }
}

/// How many times the daily run renewed the loan, and the reason it keeps when it did not.
#[test]
fn an_expired_patron_s_loans_stop_renewing_themselves() {
    for (actions, result) in [("hold", "1 "), ("renew", "0 auto_account_expired")] {
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        library.rules(&[
            ("auto_renew", "1"),
            ("renewalsallowed", "5"),
            ("renewalperiod", "14"),
            ("noautorenewalbefore", "30"),
        ]);
        library
            .lend("0001", "2026-11-19T10:00:00-03:00", true)
            .unwrap();
        block(&library, actions);
        enrolled_until(&dir, "2026-11-19");
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::AutoRenew {
                at: format!("{NOW}[America/Sao_Paulo]").parse().unwrap(),
            }),
        )
        .unwrap();
        assert_eq!(
            library.read::<String>(
                "SELECT renewals || ' ' || coalesce(auto_renew_result, '') FROM loans"
            ),
            result
        );
    }
}

/// The patron owes 6.00 and has an unused credit of 2.00, under a limit of 5.00.
#[test]
fn an_unused_credit_lowers_the_renewal_debt_until_the_library_says_no() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    library.rules(&[("renewalsallowed", "5"), ("renewalperiod", "14")]);
    for (choice, value) in [
        (
            ChoiceKey::CheckoutDebtLimit,
            ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
        ),
        (ChoiceKey::RenewalDebtLimit, limit(500)),
    ] {
        save_money(&library, Choice(choice), value, Some("board decision")).unwrap();
    }
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", true)
        .unwrap();
    write(
        &dir,
        "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, created_at,
                                    updated_at)
         VALUES ((SELECT patron_id FROM loans), 'CREDIT', -200, -200, ?1, ?1)",
        NOW,
    );
    library.renew("0001", NOW, false).unwrap();
    save_money(
        &library,
        Choice(ChoiceKey::CreditsLowerRenewalDebt),
        ChoiceValue::Boolean(false),
        Some("board decision"),
    )
    .unwrap();
    let row_version = library.store.circulation_row().unwrap().row_version;
    let refused = RenewRefusal::Refused(RenewalRefusal::TooMuchOwing {
        owed: Money(600),
        limit: Money(500),
        origin: Source::Institution { row_version },
    });
    assert_eq!(library.renew("0001", NOW, false), Err(refused.clone()));
    assert_eq!(renew_alone(&library), Err(refused));
}
