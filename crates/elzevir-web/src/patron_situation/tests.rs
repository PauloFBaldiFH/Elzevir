// SPDX-License-Identifier: GPL-3.0-or-later
//! Every line of the situation states the operation, the fact with its value, the source
//! and the next step, in both languages, with the action the account may take
//! (docs/specs/circulation/patrons.md, items 45 and 46).

use elzevir_app::restrictions::RuleRestriction;
use elzevir_domain::catalog::Money;
use elzevir_domain::checkout::{Owed, Passed};
use elzevir_domain::policy::Source;
use elzevir_domain::renewal::{RenewalExceptions, RenewalRefusal};
use elzevir_domain::suspension::SuspensionEnd;
use jiff::civil::date;

use super::*;

fn languages() -> [(I18n, &'static str, &'static str); 2] {
    [
        (I18n::english().unwrap(), "Source:", "Next:"),
        (I18n::portuguese().unwrap(), "Origem:", "Próximo passo:"),
    ]
}

fn debt() -> Owed {
    Owed {
        owed: Money(2_300),
        passed: Passed::Library {
            limit: Money(2_000),
            origin: Source::Institution { row_version: 4 },
        },
    }
}

fn every_kind() -> Vec<SituationLine> {
    vec![
        SituationLine::Checkout(CheckoutLine::Impossible(Impossible::Suspended(
            SuspensionEnd::WhenLifted,
        ))),
        SituationLine::Checkout(CheckoutLine::Impossible(Impossible::PatronExpired(date(
            2026, 12, 1,
        )))),
        SituationLine::Checkout(CheckoutLine::Impossible(Impossible::Debt(debt()))),
        SituationLine::Checkout(CheckoutLine::Confirm(Confirm::Debt(Owed {
            owed: Money(300),
            passed: Passed::AnyDebt(Source::KohaDefault),
        }))),
        SituationLine::Checkout(CheckoutLine::Alert(Alert::Debt(Owed {
            owed: Money(300),
            passed: Passed::AnyDebt(Source::KohaDefault),
        }))),
        SituationLine::Renewal(RenewalRefusal::Overdue {
            origin: Source::Institution { row_version: 4 },
        }),
        SituationLine::Hold(HoldRefusal::Restricted),
        SituationLine::Hold(HoldRefusal::HoldLimit { limit: 50 }),
    ]
}

fn suspension(t: &I18n) -> Vec<RestrictionRow> {
    restriction_rows(
        t,
        &[HeldRestriction {
            cause: RestrictionCause::Rule(RuleRestriction {
                kind: RestrictionKind::Suspension,
                since: date(2026, 12, 1),
                origin: None,
            }),
            end: SuspensionEnd::WhenLifted,
        }],
        &Names::default(),
    )
}

/// docs/specs/circulation/notices.md, item 17e.
#[test]
fn a_failed_notice_says_what_to_correct_in_both_languages() {
    for ((t, _, next), mobile) in languages().into_iter().zip(["mobile", "celular"]) {
        let rows = restriction_rows(
            &t,
            &[HeldRestriction {
                cause: RestrictionCause::Rule(RuleRestriction {
                    kind: RestrictionKind::FailedNotice,
                    since: date(2026, 12, 1),
                    origin: None,
                }),
                end: SuspensionEnd::WhenLifted,
            }],
            &Names::default(),
        );
        assert!(matches!(
            rows[0].lift,
            RestrictionLift::Kind("NOTICE_FAILURE_SUSPENSION")
        ));
        for part in [next, "e-mail", mobile] {
            assert!(rows[0].text.contains(part), "{}", rows[0].text);
        }
    }
}

#[test]
fn every_line_states_operation_fact_source_and_next_step_in_both_languages() {
    for (t, source, next) in languages() {
        let names = Names::default();
        let sources = Sources {
            names: &names,
            may_change_rules: false,
            may_change_choices: false,
            may_open_exception: false,
            renewals: RenewalExceptions::NONE,
        };
        let allowed = Allowed {
            renew_enrolment: true,
            pay: true,
            lift: true,
        };
        let shown = rows(&t, &every_kind(), &suspension(&t), (&sources, &allowed));
        assert_eq!(shown.len(), 8);
        for row in &shown {
            for part in [&row.operation, &row.fact, &row.source, &row.next] {
                assert!(!part.is_empty(), "{row:?}");
                assert!(!part.contains("{ $"), "{row:?}");
            }
            assert!(row.source.starts_with(source), "{row:?}");
            assert!(row.next.starts_with(next), "{row:?}");
        }
        assert!(shown[2].fact.contains("23"), "{:?}", shown[2]);
        assert_eq!(
            shown.iter().map(|row| row.tone).collect::<Vec<_>>(),
            [
                "refused", "refused", "refused", "warn", "warn", "refused", "refused", "refused"
            ]
        );
        assert!(matches!(&shown[0].action, SituationAction::Lift(rows) if rows.len() == 1));
        assert_eq!(shown[1].action, SituationAction::RenewEnrolment);
        assert_eq!(shown[2].action, SituationAction::Pay);
        assert_eq!(shown[5].action, SituationAction::None);
    }
}

#[test]
fn an_account_without_the_permission_gets_no_action() {
    let t = I18n::english().unwrap();
    let names = Names::default();
    let sources = Sources {
        names: &names,
        may_change_rules: false,
        may_change_choices: false,
        may_open_exception: false,
        renewals: RenewalExceptions::NONE,
    };
    let allowed = Allowed {
        renew_enrolment: false,
        pay: false,
        lift: false,
    };
    let shown = rows(&t, &every_kind(), &suspension(&t), (&sources, &allowed));
    // Lifting needs manage restrictions (staff-profiles.md, item 43a).
    assert!(shown.iter().all(|row| row.action == SituationAction::None));
}
