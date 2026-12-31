// SPDX-License-Identifier: GPL-3.0-or-later
//! Why a loan is not asked back, with the rule that decided and the next step
//! (docs/specs/circulation/recall.md, item 23).

use elzevir_app::recalls::RecallRefused;
use elzevir_data::RuleKind;
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::recall::RecallRefusal;
use elzevir_web_templates::I18n;

use super::{Sources, next_for_rule, no_rule, rule_source};

/// The refusal as one line.
pub(super) fn explained(t: &I18n, refused: &RecallRefused, sources: &Sources<'_>) -> String {
    let key = refused.message_key();
    let from = |rule: Option<&CirculationRule>, kind| match rule {
        Some(rule) => rule_source(t, rule.kind, &rule.value, &rule.scope, sources),
        None => no_rule(t, kind),
    };
    let by_rule = |fact: String, source: String, next| {
        [fact, source, next_for_rule(t, next, sources)].join(" ")
    };
    let counted = |count: u32| t.get_numbers(key, &[("count", u64::from(count))]);
    let RecallRefused::Rules(refusal) = refused else {
        return t.get(key);
    };
    match refusal {
        RecallRefusal::NotAllowed { rule } => by_rule(
            t.get(key),
            from(rule.as_deref(), RuleKind::RecallsAllowed),
            "recall-next-wait",
        ),
        RecallRefusal::TooMany { open, rule } => by_rule(
            counted(*open),
            from(Some(rule), rule.kind),
            "recall-next-withdraw",
        ),
        RecallRefusal::TooManyOnRecord { open, rule } => by_rule(
            counted(*open),
            from(rule.as_deref(), RuleKind::RecallsPerRecord),
            if *open == 0 {
                "recall-next-wait"
            } else {
                "recall-next-withdraw"
            },
        ),
        RecallRefusal::OnShelf { rule } => {
            by_rule(t.get(key), from(Some(rule), rule.kind), "recall-next-pull")
        }
        RecallRefusal::NotFirst { ahead } => counted(*ahead),
        RecallRefusal::NotInQueue
        | RecallRefusal::NotNow
        | RecallRefusal::NothingOnLoan
        | RecallRefusal::AlreadyRecalled => t.get(key),
    }
}
