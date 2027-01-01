// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of an overdue suspension and the automatic renewal of who owes (evolution
//! roadmap item W2-28; docs/specs/circulation/notices.md, item 17a; automatic-renewal.md,
//! item 5a).

use elzevir_app::circulation_rules::OverdueNoticeRule;
use elzevir_app::circulation_settings::{MoneyLimit, OptionName};
use elzevir_app::loans::LoanId;
use elzevir_app::return_claims::{MakeClaim, ReturnClaimCommand};
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::patron::PatronCategoryId;

use super::debt::{owing, save_money};
use super::*;

fn at(day: &str) -> Zoned {
    format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

fn choose(library: &Library, end: &'static str) {
    save_money(
        library,
        Choice(ChoiceKey::OverdueRestrictionEnd),
        ChoiceValue::Option(OptionName(end)),
        Some("board decision"),
    )
    .unwrap();
}

/// The patron has `0001`, due on 22 November, and `0002`, due on 29 November; the notice of
/// the second day overdue suspended them on the 24th.
fn suspended(dir: &tempfile::TempDir) -> Library {
    let library = lending(dir);
    for (barcode, day) in [("0001", "2026-11-01"), ("0002", "2026-11-08")] {
        library
            .lend(barcode, &format!("{day}T10:00:00-03:00"), false)
            .unwrap();
    }
    let category = PatronCategoryId(library.read("SELECT category_id FROM patrons LIMIT 1"));
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
            OverdueNoticeRule {
                branch: None,
                category,
                levels: vec![OverdueLevel {
                    level: NoticeLevel::First,
                    delay: 2,
                    transports: Transports {
                        email: false,
                        print: false,
                    },
                    restrict: true,
                }],
                read: None,
            },
        )),
    )
    .unwrap();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::QueueOverdueNotices {
            at: at("2026-11-24"),
        }),
    )
    .unwrap();
    assert_eq!(restrictions(&library), 1);
    library
}

fn restrictions(library: &Library) -> i64 {
    library.read("SELECT count(*) FROM patron_restrictions WHERE kind = 'OVERDUES'")
}

fn give_back(library: &Library, barcode: &str, day: &str) {
    library
        .give_back(barcode, library.annex, &format!("{day}T10:00:00-03:00"))
        .unwrap();
}

/// The restrictions left after `0001`, the only late loan, is renewed with the choice at `end`.
pub(super) fn left_after_a_renewal(end: Option<&'static str>) -> i64 {
    let dir = tempfile::tempdir().unwrap();
    let library = suspended(&dir);
    if let Some(end) = end {
        choose(&library, end);
    }
    library
        .renew("0001", "2026-11-24T11:00:00-03:00", true)
        .unwrap();
    restrictions(&library)
}

/// EMP-17 of the audit of 2026-12: a renewal lifted the restriction even where the library chose
/// that only the staff do (docs/specs/circulation/renewal.md, item 6b).
#[test]
fn a_renewal_ends_the_suspension_as_the_library_chose() {
    for (end, left) in [
        (None, 1),
        (Some("no"), 1),
        (Some("when_no_overdue"), 0),
        (Some("when_no_overdue_causing_debarment"), 0),
    ] {
        assert_eq!(left_after_a_renewal(end), left, "{end:?}");
    }
}

/// By default the staff end it. The other two values look at the loan that stays: on the
/// 30th `0002` is a day late, which is overdue and is not yet late enough to suspend.
#[test]
fn a_return_ends_the_suspension_as_the_library_chose() {
    for (end, day, left) in [
        (None, "2026-11-25", 1),
        (Some("when_no_overdue"), "2026-11-25", 0),
        (Some("when_no_overdue"), "2026-11-30", 1),
        (Some("when_no_overdue_causing_debarment"), "2026-11-30", 0),
        (Some("when_no_overdue_causing_debarment"), "2026-12-01", 1),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = suspended(&dir);
        if let Some(end) = end {
            choose(&library, end);
        }
        give_back(&library, "0001", day);
        assert_eq!(restrictions(&library), left, "{end:?} on {day}");
    }
}

/// Koha looks when any loan ends, so a lost Item counts as a returned one.
#[test]
fn a_lost_item_that_ends_the_loan_ends_the_suspension_too() {
    let dir = tempfile::tempdir().unwrap();
    let library = suspended(&dir);
    choose(&library, "when_no_overdue");
    set_status(
        &library,
        "0001",
        (StatusKind::Lost, 0, 1),
        "2026-11-25T10:00:00-03:00",
    )
    .unwrap();
    assert_eq!(restrictions(&library), 0);
}

/// `0002`, late too, is claimed as returned or given up, and its loan stays open.
fn out_of_the_notices(library: &Library, how: &str) {
    let (item, loan): (i64, i64) = (
        library.read("SELECT id FROM items WHERE barcode = '0002'"),
        library.read(
            "SELECT l.id FROM loans l JOIN items i ON i.id = l.item_id WHERE barcode = '0002'",
        ),
    );
    if how == "claimed" {
        let claim = ReturnClaimCommand::Make(MakeClaim {
            patron: library.patron,
            loan: LoanId(loan),
            item: ItemId(item),
            note: None,
            charge: false,
            give_back: false,
            desk: library.annex,
            at: at("2026-11-25"),
        });
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ReturnClaim(claim)),
        )
        .unwrap();
    } else {
        rusqlite::Connection::open(library.read::<String>("SELECT file FROM pragma_database_list"))
            .unwrap()
            .execute("UPDATE items SET lost = 1 WHERE id = ?1", [item])
            .unwrap();
    }
}

/// The notices leave a lost Item alone, one the patron says was returned included, so it does not
/// keep the suspension where only what would suspend does. Where any delay keeps it, it is one
/// still, as in Koha.
#[test]
fn an_item_the_notices_leave_alone_does_not_keep_the_suspension() {
    for (how, end, left) in [
        ("claimed", "when_no_overdue_causing_debarment", 0),
        ("lost", "when_no_overdue_causing_debarment", 0),
        ("claimed", "when_no_overdue", 1),
        ("lost", "when_no_overdue", 1),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = suspended(&dir);
        choose(&library, end);
        out_of_the_notices(&library, how);
        give_back(&library, "0001", "2026-12-05");
        assert_eq!(restrictions(&library), left, "{how} {end}");
    }
}

/// A branch with rules for another category alone sends this patron no notice and restricts
/// nobody of theirs (item 7), so a loan of it does not keep the suspension either.
#[test]
fn a_branch_whose_rules_are_of_another_category_does_not_keep_the_suspension() {
    let dir = tempfile::tempdir().unwrap();
    let library = suspended(&dir);
    choose(&library, "when_no_overdue_causing_debarment");
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(child)))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Infantil".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
            OverdueNoticeRule {
                branch: Some(library.annex),
                category: child,
                levels: vec![OverdueLevel {
                    level: NoticeLevel::First,
                    delay: 5,
                    transports: Transports {
                        email: false,
                        print: false,
                    },
                    restrict: false,
                }],
                read: None,
            },
        )),
    )
    .unwrap();
    give_back(&library, "0001", "2026-12-05");
    assert_eq!(restrictions(&library), 0);
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::QueueOverdueNotices {
            at: at("2026-12-05"),
        }),
    )
    .unwrap();
    assert_eq!(restrictions(&library), 0, "the notices of the day agree");
}

/// The patron owes 6.00 and the library has no renewal limit: with the choice on, any debt
/// refuses the automatic renewal, and before the date is looked at.
#[test]
fn the_automatic_renewal_refuses_who_owes_when_the_library_chose_so() {
    for (on, result) in [(false, "auto_too_soon"), (true, "auto_too_much_owing")] {
        let dir = tempfile::tempdir().unwrap();
        let library = owing(&dir);
        library.rules(&[("auto_renew", "1"), ("renewalsallowed", "2")]);
        save_money(
            &library,
            Choice(ChoiceKey::DebtBlocksAutomaticRenewal),
            ChoiceValue::Boolean(on),
            Some("board decision"),
        )
        .unwrap();
        // The debt would stop the loan itself, and Koha's limit for renewals is far above it.
        for limit in [ChoiceKey::CheckoutDebtLimit, ChoiceKey::RenewalDebtLimit] {
            save_money(
                &library,
                Choice(limit),
                ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
                Some("board decision"),
            )
            .unwrap();
        }
        // Due on the 18th; the run looks at it on the 12th.
        library
            .lend("0001", "2026-11-11T10:00:00-03:00", true)
            .unwrap();
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::AutoRenew {
                at: at("2026-11-12"),
            }),
        )
        .unwrap();
        assert_eq!(
            library.read::<String>("SELECT auto_renew_result FROM loans"),
            result
        );
    }
}
