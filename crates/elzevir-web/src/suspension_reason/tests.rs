// SPDX-License-Identifier: GPL-3.0-or-later
//! A suspension says why, since when, until when and by which rule, in both languages
//! (docs/specs/circulation/suspension.md, items 27 to 29).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::notice::NoticeLevel;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::suspension::RestrictionKind;
use jiff::civil::date;

use super::*;

fn late() -> LateSuspension {
    LateSuspension {
        until: date(2027, 1, 5),
        due: date(2026, 12, 27),
        returned: date(2026, 12, 30),
        claimed: None,
        days_late: 3,
        grace: 0,
        days: 2,
        period: 1,
        limited_to: None,
        added_to: None,
        open_days_only: false,
        rule: RuleScopeKey {
            category: Some(PatronCategoryId(7)),
            ..RuleScopeKey::default()
        },
    }
}

fn made(origin: Option<RestrictionOrigin>) -> RuleRestriction {
    RuleRestriction {
        kind: RestrictionKind::Suspension,
        since: date(2026, 12, 30),
        origin,
    }
}

fn names() -> Names {
    Names {
        categories: vec![(PatronCategoryId(7), "Comunidade".to_owned())],
        ..Names::default()
    }
}

#[test]
fn the_line_carries_the_calculation() {
    let end = SuspensionEnd::Day(date(2027, 1, 5));
    let made = made(Some(RestrictionOrigin::LateReturn(late())));
    assert_eq!(
        until_and_why(&I18n::portuguese().unwrap(), end, &made),
        "Suspenso até 05/01/2027: 3 dias de atraso, 2 dias de suspensão por dia."
    );
    assert_eq!(
        until_and_why(&I18n::english().unwrap(), end, &made),
        "Suspended until 2027-01-05: 3 days late, 2 days of suspension for each."
    );
}

#[test]
fn the_staff_read_the_rule_and_the_patron_does_not() {
    let t = I18n::portuguese().unwrap();
    let made = made(Some(RestrictionOrigin::LateReturn(late())));
    assert_eq!(
        for_staff(&t, &made, &names()),
        "Desde 30/12/2026. Um exemplar com prazo em 27/12/2026 voltou em 30/12/2026, com 3 \
         dias de atraso. Quem decidiu foi a regra de circulação “Suspensão em dias”, 2, \
         definida para qualquer · Comunidade · qualquer."
    );
    assert_eq!(
        for_patron(&t, &made),
        "Desde 30/12/2026. Você devolveu em 30/12/2026 um exemplar com prazo em 27/12/2026, \
         com 3 dias de atraso. Cada dia de atraso suspende por 2 dias."
    );
}

#[test]
fn what_shaped_the_end_is_said() {
    let t = I18n::english().unwrap();
    let shaped = LateSuspension {
        grace: 1,
        days: 1,
        period: 2,
        limited_to: Some(10),
        added_to: Some(date(2027, 1, 2)),
        open_days_only: true,
        ..late()
    };
    let made = made(Some(RestrictionOrigin::LateReturn(shaped)));
    for text in [for_staff(&t, &made, &names()), for_patron(&t, &made)] {
        for part in [
            "1 day of grace does not count.",
            "The longest suspension, 10 days, limited it.",
            "It was counted from 2027-01-02, the end of the suspension before it.",
            "The days the library is closed do not count.",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    assert!(
        for_patron(&t, &made).contains("Every 2 days late suspend for 1 day."),
        "{}",
        for_patron(&t, &made)
    );
}

#[test]
fn the_day_of_a_claim_is_said_with_the_days_late_it_stopped() {
    let made = made(Some(RestrictionOrigin::LateReturn(LateSuspension {
        returned: date(2027, 1, 4),
        claimed: Some(date(2026, 12, 30)),
        ..late()
    })));
    let t = I18n::english().unwrap();
    assert!(
        for_staff(&t, &made, &names()).contains(
            "came back on 2027-01-04, 3 days late. The patron claimed on 2026-12-30 that they \
             had returned it, and the days after that do not count."
        ),
        "{}",
        for_staff(&t, &made, &names())
    );
    let t = I18n::portuguese().unwrap();
    assert!(
        for_patron(&t, &made).contains(
            "com 3 dias de atraso. Você avisou em 30/12/2026 que já tinha devolvido, e os dias \
             depois disso não contam."
        ),
        "{}",
        for_patron(&t, &made)
    );
}

#[test]
fn an_origin_not_known_is_said_and_not_guessed() {
    let t = I18n::english().unwrap();
    for (origin, said) in [
        (None, "Its origin was not recorded."),
        (
            Some(RestrictionOrigin::Koha),
            "It came from Koha, which does not say which rule made it.",
        ),
        (
            Some(RestrictionOrigin::Spreadsheet),
            "It came from a patron spreadsheet.",
        ),
    ] {
        let made = made(origin);
        assert_eq!(
            for_staff(&t, &made, &names()),
            format!("Since 2026-12-30. {said}")
        );
        assert_eq!(
            for_patron(&t, &made),
            "Since 2026-12-30. Ask the library for the reason."
        );
        let end = SuspensionEnd::Day(date(2027, 1, 5));
        assert_eq!(until_and_why(&t, end, &made), "Suspended until 2027-01-05.");
    }
}

#[test]
fn an_overdue_notice_says_its_level_and_a_deleted_branch_is_not_any() {
    let made = RuleRestriction {
        kind: RestrictionKind::Overdues,
        since: date(2026, 12, 30),
        origin: Some(RestrictionOrigin::OverdueNotice(RestrictingNotice {
            level: NoticeLevel::Second,
            rule: RuleScopeKey {
                branch: Some(BranchId(99)),
                category: Some(PatronCategoryId(7)),
                policy: None,
            },
        })),
    };
    let t = I18n::english().unwrap();
    assert_eq!(
        for_staff(&t, &made, &names()),
        "Since 2026-12-30. Overdue notice 2 restricted the patron, by the overdue rule set for \
         (no longer registered) · Comunidade."
    );
    assert_eq!(
        for_patron(&t, &made),
        "Since 2026-12-30. Overdue notice 2 was sent to you."
    );
}

#[test]
fn a_failed_notice_names_the_choice_to_the_staff_alone() {
    let made = RuleRestriction {
        kind: RestrictionKind::FailedNotice,
        since: date(2026, 12, 30),
        origin: Some(RestrictionOrigin::FailedNotice),
    };
    let t = I18n::english().unwrap();
    assert_eq!(
        for_staff(&t, &made, &names()),
        "Since 2026-12-30. The library chose to restrict a patron whose address is missing or \
         wrong."
    );
    assert_eq!(for_patron(&t, &made), "Since 2026-12-30.");
}
