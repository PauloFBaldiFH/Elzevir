// SPDX-License-Identifier: GPL-3.0-or-later
//! Every checkout and renewal refusal states the fact, the value, the source and the next
//! step, in both languages (docs/specs/circulation/checkout.md, items 24 to 29).

use elzevir_app::catalog::Named;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::checkout::TooManyReason;
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::patron::PatronCategoryId;

use super::*;

fn names() -> Names {
    Names {
        branches: vec![Named {
            id: BranchId(1),
            name: "Central".to_owned(),
        }],
        categories: vec![(PatronCategoryId(2), "Students".to_owned())],
        policies: vec![Named {
            id: PolicyId(3),
            name: "Reference".to_owned(),
        }],
    }
}

const SCOPE: RuleScopeKey = RuleScopeKey {
    branch: Some(BranchId(1)),
    category: Some(PatronCategoryId(2)),
    policy: None,
};

fn limit(rule: Option<RuleScopeKey>) -> TooMany {
    TooMany {
        reason: TooManyReason::Checkouts,
        count: 2,
        max_allowed: "2".to_owned(),
        rule,
        kind: RuleKind::Maxissueqty,
    }
}

/// A debt of the guarantees or the family: over the category's limit, or under it when
/// any debt asks to confirm.
fn owed(owed: i64, limit: Option<i64>) -> Owed {
    Owed {
        owed: Money(owed),
        passed: match limit {
            Some(limit) => Passed::Category {
                limit: Money(limit),
            },
            None => Passed::AnyDebt(Source::KohaDefault),
        },
    }
}

/// The patron's own debt over the library's limit, resolved from `origin`.
fn own(owed: i64, limit: i64, origin: Source) -> Owed {
    Owed {
        owed: Money(owed),
        passed: Passed::Library {
            limit: Money(limit),
            origin,
        },
    }
}

fn soonest() -> jiff::Zoned {
    "2026-12-28T10:00[America/Sao_Paulo]".parse().unwrap()
}

fn impossible_reasons() -> Vec<Impossible> {
    vec![
        Impossible::Suspended(SuspensionEnd::Day(jiff::civil::date(2027, 1, 5))),
        Impossible::Suspended(SuspensionEnd::WhenLifted),
        Impossible::PatronExpired(jiff::civil::date(2026, 11, 30)),
        Impossible::GuaranteesDebt(owed(600, Some(500))),
        Impossible::FamilyDebt(owed(1_200, Some(1_000))),
        Impossible::Debt(own(750, 500, Source::KohaDefault)),
        Impossible::TooMany(limit(Some(SCOPE))),
        Impossible::NotForLoan(1),
        Impossible::Withdrawn,
        Impossible::Restricted,
        Impossible::Held {
            held: HeldFor::Waiting,
            origin: Source::Institution { row_version: 3 },
        },
        Impossible::Overdue(OverdueLoans {
            count: 1,
            origin: Source::KohaDefault,
        }),
    ]
}

fn confirm_reasons() -> Vec<Confirm> {
    vec![
        Confirm::Renew,
        Confirm::IssuedToAnother,
        Confirm::Overdue(OverdueLoans {
            count: 2,
            origin: Source::Institution { row_version: 3 },
        }),
        Confirm::GuaranteesDebt(owed(300, None)),
        Confirm::FamilyDebt(owed(300, None)),
        Confirm::Debt(owed(250, None)),
        Confirm::PatronCannotBorrow,
        Confirm::TooMany(limit(None)),
        Confirm::NotForLoan(1),
        Confirm::Lost {
            lost: 1,
            origin: Source::KohaDefault,
        },
        Confirm::Held(HeldFor::Waiting),
        Confirm::Held(HeldFor::InTransit),
        Confirm::Held(HeldFor::Reserved),
        Confirm::TitleOnLoan {
            origin: Source::Institution { row_version: 3 },
        },
    ]
}

fn renewal_reasons() -> Vec<RenewalRefusal> {
    vec![
        RenewalRefusal::OnSite,
        RenewalRefusal::TooMany {
            renewals: 1,
            rule: Some(Box::new(CirculationRule {
                kind: RuleKind::Renewalsallowed,
                scope: SCOPE,
                value: "1".to_owned(),
            })),
        },
        RenewalRefusal::TooMany {
            renewals: 0,
            rule: None,
        },
        RenewalRefusal::Restricted {
            origin: Source::Institution { row_version: 3 },
        },
        RenewalRefusal::Overdue {
            origin: Source::KohaDefault,
        },
        RenewalRefusal::TooMuchOwing {
            owed: Money(10_050),
            limit: Money(10_000),
            origin: Source::KohaDefault,
        },
        RenewalRefusal::OnHold,
        RenewalRefusal::TooSoon {
            soonest: soonest(),
            rule: Box::new(CirculationRule {
                kind: RuleKind::Norenewalbefore,
                scope: RuleScopeKey::default(),
                value: "3".to_owned(),
            }),
        },
    ]
}

fn texts(t: &I18n, refusal: &CirculationRefusal, may_change_rules: bool) -> Vec<String> {
    let names = names();
    let sources = Sources {
        names: &names,
        may_change_rules,
        may_change_choices: may_change_rules,
        may_open_exception: false,
    };
    loan_refusal_notices(t, refusal, &sources)
        .into_iter()
        .map(|notice| {
            assert!(notice.refused);
            notice.text
        })
        .collect()
}

fn renewal_texts(t: &I18n, reason: RenewalRefusal) -> Vec<String> {
    texts(
        t,
        &CirculationRefusal::Renew(RenewRefusal::Refused(reason)),
        false,
    )
}

fn languages() -> [(I18n, &'static str, &'static str); 2] {
    [
        (I18n::english().unwrap(), "Source:", "Next:"),
        (I18n::portuguese().unwrap(), "Origem:", "Próximo passo:"),
    ]
}

/// Every line, in both languages: one line per reason, no placeholder left, the source
/// and the next step in that order after the fact.
#[test]
fn every_refusal_states_fact_source_and_next_step_in_both_languages() {
    for (t, source, next) in languages() {
        let mut lines = texts(
            &t,
            &CirculationRefusal::Checkout(CheckoutRefusal::Impossible(impossible_reasons())),
            false,
        );
        assert_eq!(lines.len(), impossible_reasons().len());
        let asked = texts(
            &t,
            &CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirm_reasons())),
            false,
        );
        assert_eq!(asked.len(), confirm_reasons().len());
        lines.extend(asked);
        for reason in renewal_reasons() {
            lines.extend(renewal_texts(&t, reason));
        }
        for line in &lines {
            assert!(!line.contains('{') && !line.contains('$'), "{line}");
            let source_at = line.find(source).unwrap_or_else(|| panic!("{line}"));
            assert!(source_at > 0, "the fact comes first: {line}");
            let rule_step = line.contains("Administração") || line.contains("Administration");
            assert!(
                line.get(source_at..)
                    .is_some_and(|rest| rest.contains(next))
                    || rule_step,
                "{line}"
            );
        }
    }
}

/// The values: count and limit, amounts and their limit, dates, in both languages.
#[test]
fn each_refusal_carries_its_value_and_limit() {
    for (t, _, _) in languages() {
        let lines = texts(
            &t,
            &CirculationRefusal::Checkout(CheckoutRefusal::Impossible(impossible_reasons())),
            true,
        );
        let at = |index: usize| lines.get(index).cloned().unwrap_or_default();
        let day = |date| shown(&t, date);
        assert!(
            at(0).contains(&day(jiff::civil::date(2027, 1, 5))),
            "{}",
            at(0)
        );
        assert!(
            at(2).contains(&day(jiff::civil::date(2026, 11, 30))),
            "{}",
            at(2)
        );
        for (index, amount, limit) in [(3, 600, 500), (4, 1_200, 1_000), (5, 750, 500)] {
            assert!(
                at(index).contains(&money(&t, Money(amount))),
                "{}",
                at(index)
            );
            assert!(
                at(index).contains(&money(&t, Money(limit))),
                "{}",
                at(index)
            );
        }
        let limit_line = at(6);
        let count = if limit_line.contains(" of ") {
            "2 of 2"
        } else {
            "2 de 2"
        };
        assert!(limit_line.contains(count), "{limit_line}");
        assert!(limit_line.contains(&rule_label(&t, RuleKind::Maxissueqty)));
        let too_soon = renewal_texts(&t, renewal_reasons().remove(7)).concat();
        assert!(too_soon.contains(&due_text(&t, &soonest())), "{too_soon}");
        assert!(too_soon.contains(&rule_label(&t, RuleKind::Norenewalbefore)));
        let owing = renewal_texts(&t, renewal_reasons().remove(5)).concat();
        let separator = t.get("money-decimal-separator");
        assert!(owing.contains(&format!("100{separator}50")), "{owing}");
        assert!(owing.contains(&format!("100{separator}00")), "{owing}");
        assert!(owing.contains("FineNoRenewals"), "{owing}");
    }
}

/// The source of a rule value is the scope of the rule that decided, by name; with no
/// rule, the line says that none covers the loan.
#[test]
fn the_source_names_the_rule_that_decided() {
    let t = I18n::english().unwrap();
    let with_rule = texts(
        &t,
        &CirculationRefusal::Checkout(CheckoutRefusal::Impossible(vec![Impossible::TooMany(
            limit(Some(SCOPE)),
        )])),
        false,
    )
    .concat();
    assert_eq!(
        with_rule,
        "The loan limit is reached: 2 of 2. Source: the circulation rule “Current checkouts \
         allowed”, 2, set for Central · Students · any. Next: return a loan first. Only an \
         account with the Circulation policy permission changes this rule."
    );
    let renewals = renewal_texts(&t, renewal_reasons().remove(1)).concat();
    assert!(
        renewals.starts_with(
            "This loan was renewed 1 times; the rule allows 1. Source: the circulation rule \
             “Renewals allowed”, 1, set for Central · Students · any."
        ),
        "{renewals}"
    );
    let no_rule = renewal_texts(&t, renewal_reasons().remove(2)).concat();
    assert!(
        no_rule.contains("no circulation rule “Renewals allowed” covers this branch"),
        "{no_rule}"
    );
    let unlimited = texts(
        &t,
        &CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(vec![Confirm::TooMany(
            limit(None),
        )])),
        false,
    )
    .concat();
    assert!(unlimited.contains("no circulation rule “Current checkouts allowed”"));
    let portuguese = I18n::portuguese().unwrap();
    let em_portugues = renewal_texts(&portuguese, renewal_reasons().remove(1)).concat();
    assert!(
        em_portugues.contains("regra de circulação “Renovações permitidas”, 1, definida para Central · Students · qualquer"),
        "{em_portugues}"
    );
}

/// A value nothing else set says it is Koha's default, by the preference's name.
#[test]
fn a_value_at_kohas_default_is_named_as_such() {
    let t = I18n::english().unwrap();
    let lines =
        texts(
            &t,
            &CirculationRefusal::Checkout(CheckoutRefusal::Impossible(vec![Impossible::Debt(
                own(750, 500, Source::KohaDefault),
            )])),
            true,
        )
        .concat();
    assert_eq!(
        lines,
        "The patron owes 7.50; the limit is 5.00. Source: Koha's default for noissuescharge; \
         the library set no other value. Next: receive a payment in the patron's account."
    );
    let any_debt = texts(
        &t,
        &CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(vec![Confirm::Debt(
            owed(250, None),
        )])),
        false,
    )
    .concat();
    assert!(
        any_debt.contains("Koha's default for AllFinesNeedOverride"),
        "{any_debt}"
    );
}

/// Several reasons: one line each, in the order the decision found them.
#[test]
fn several_reasons_keep_the_order_of_the_decision() {
    let t = I18n::english().unwrap();
    let lines = texts(
        &t,
        &CirculationRefusal::Checkout(CheckoutRefusal::Impossible(vec![
            Impossible::Suspended(SuspensionEnd::WhenLifted),
            Impossible::PatronExpired(jiff::civil::date(2026, 11, 30)),
            Impossible::Withdrawn,
        ])),
        false,
    );
    let facts: Vec<&str> = lines
        .iter()
        .map(|line| line.split(" Source:").next().unwrap_or_default())
        .collect();
    assert_eq!(
        facts,
        [
            "The patron is suspended until the staff lift it.",
            "The patron's enrolment ended on 2026-11-30.",
            "The item is withdrawn.",
        ]
    );
}

/// The next step of a rule names where it changes only for an account that may change it.
#[test]
fn the_rule_step_depends_on_the_account() {
    let t = I18n::english().unwrap();
    let refusal =
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(vec![Confirm::TooMany(
            limit(Some(SCOPE)),
        )]));
    let admin = texts(&t, &refusal, true).concat();
    assert!(admin.ends_with(
        "Next: return a loan first, or ask someone with the Desk exceptions permission to \
         open an exception. The rule is changed under Administration › Circulation rules."
    ));
    let desk = texts(&t, &refusal, false).concat();
    assert!(
        desk.ends_with("Only an account with the Circulation policy permission changes this rule.")
    );
    assert!(!desk.contains("Circulation rules."));
}

/// A line about another patron's data gives the amount or the fact, never that patron.
#[test]
fn another_patrons_data_is_not_named() {
    let t = I18n::english().unwrap();
    let lines = texts(
        &t,
        &CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(vec![
            Confirm::GuaranteesDebt(owed(300, Some(200))),
            Confirm::IssuedToAnother,
            Confirm::Held(HeldFor::Waiting),
        ])),
        false,
    );
    assert_eq!(
        lines.first().map(String::as_str),
        Some(
            "The patron's guarantees owe 3.00, over the limit of 2.00. Source: the patron \
             category's limit for what guarantees owe. Next: receive a payment first, or ask \
             someone with the Desk exceptions permission to open an exception."
        )
    );
    assert_eq!(
        lines.get(2).map(String::as_str),
        Some(
            "The item is waiting for another patron's hold. Source: the hold queue. Next: \
             confirm to lend it anyway, or leave it for the hold."
        )
    );
}

/// Other refusals keep their single message.
#[test]
fn other_refusals_keep_their_message() {
    let t = I18n::english().unwrap();
    assert_eq!(
        texts(
            &t,
            &CirculationRefusal::Renew(RenewRefusal::NotOnLoan),
            false
        ),
        ["This item is not on loan."]
    );
}

/// The source shown is the one the operation was given, whatever it is: the library's saved
/// choice at its version, with who changes it by account, or the `elzevir.toml` key. Nothing
/// is resolved again for the line (ADR 0021, §3; checkout, item 26).
#[test]
fn the_source_is_the_one_the_operation_was_given() {
    let saved = Source::Institution { row_version: 4 };
    let refusal =
        CirculationRefusal::Checkout(CheckoutRefusal::Impossible(vec![Impossible::Debt(own(
            750, 500, saved,
        ))]));
    let t = I18n::english().unwrap();
    assert_eq!(
        texts(&t, &refusal, true).concat(),
        "The patron owes 7.50; the limit is 5.00. Source: noissuescharge, the library's choice \
         (version 4 of the choices). Next: receive a payment in the patron's account. The \
         choice is changed under Administration › Policy choices."
    );
    let desk = texts(&t, &refusal, false).concat();
    assert!(
        desk.ends_with(
            "Only an account with the Money and patron blocks permission changes this choice."
        ),
        "{desk}"
    );
    // No `elzevir.toml` key sets this limit today; the line is the same for any key.
    let filed = renewal_texts(
        &t,
        RenewalRefusal::TooMuchOwing {
            owed: Money(10_050),
            limit: Money(10_000),
            origin: Source::File("[circulation] fine_no_renewals"),
        },
    )
    .concat();
    assert!(
        filed.contains(
            "Source: FineNoRenewals, set in elzevir.toml by [circulation] fine_no_renewals. \
             Next: receive a payment in the patron's account."
        ),
        "{filed}"
    );
    assert!(!filed.contains("Administration"), "{filed}");
    let portuguese = I18n::portuguese().unwrap();
    let lost = texts(
        &portuguese,
        &CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(vec![Confirm::Lost {
            lost: 1,
            origin: saved,
        }])),
        false,
    )
    .concat();
    assert!(
        lost.contains("Origem: IssueLostItem, escolha da biblioteca (versão 4 das escolhas)."),
        "{lost}"
    );
    let overdue = renewal_texts(
        &portuguese,
        RenewalRefusal::Overdue {
            origin: Source::KohaDefault,
        },
    )
    .concat();
    assert!(
        overdue.contains("Origem: o padrão do Koha para OverduesBlockRenewing"),
        "{overdue}"
    );
}
