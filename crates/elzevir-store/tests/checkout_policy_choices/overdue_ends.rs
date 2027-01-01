// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of an overdue suspension and the automatic renewal of who owes (evolution
//! roadmap item W2-28; docs/specs/circulation/notices.md, item 17a; automatic-renewal.md,
//! item 5a).

use elzevir_app::circulation_rules::OverdueNoticeRule;
use elzevir_app::circulation_settings::{MoneyLimit, OptionName};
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
