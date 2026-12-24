// SPDX-License-Identifier: GPL-3.0-or-later
//! Why a rule restricted a patron, in words, at the desk and in the patron's account
//! (docs/specs/circulation/suspension.md, items 25 to 29). The words come from the values
//! kept with the restriction, not from the rules of today.

use elzevir_app::restrictions::{HeldRestriction, RestrictionCause, RuleRestriction};
use elzevir_data::RuleKind;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::suspension::{
    LateSuspension, RestrictingNotice, RestrictionOrigin, SuspensionEnd,
};
use elzevir_web_templates::I18n;

use crate::circulation::suspension_text;
use crate::circulation_rules::Names;
use crate::patrons::shown;

/// Whether explaining `restrictions` names the scope of a rule, which needs [`Names`].
pub(crate) fn names_a_rule(restrictions: &[HeldRestriction]) -> bool {
    restrictions.iter().any(|held| {
        matches!(
            held.cause,
            RestrictionCause::Rule(RuleRestriction {
                origin: Some(
                    RestrictionOrigin::LateReturn(_) | RestrictionOrigin::OverdueNotice(_)
                ),
                ..
            })
        )
    })
}

/// A count as the messages take it: a number never below zero.
fn count(days: i64) -> u64 {
    u64::try_from(days).unwrap_or(0)
}

/// The numbers of a late check-in that the messages name.
fn numbers(late: &LateSuspension) -> [(&'static str, u64); 4] {
    [
        ("late", count(late.days_late)),
        ("grace", count(late.grace)),
        ("days", count(late.days)),
        ("period", count(late.period)),
    ]
}

/// Until when the suspension holds, with its calculation when it is known: "Suspended until
/// 5 January 2027: 3 days late, 2 days of suspension for each."
pub(crate) fn until_and_why(t: &I18n, end: SuspensionEnd, made: &RuleRestriction) -> String {
    match (end, made.origin) {
        (SuspensionEnd::Day(day), Some(RestrictionOrigin::LateReturn(late))) => t
            .get_numbers_and_texts(
                "patron-suspended-late",
                &numbers(&late),
                &[("date", &shown(t, day))],
            ),
        _ => suspension_text(t, end, "patron-suspended", "patron-suspended-lifted"),
    }
}

/// What the staff read of a restriction a rule made: since when, why, and the rule with its
/// value and scope.
pub(crate) fn for_staff(t: &I18n, made: &RuleRestriction, names: &Names) -> String {
    let mut said = vec![t.get_with("suspension-since", "date", &shown(t, made.since))];
    match made.origin {
        None => said.push(t.get("suspension-origin-unknown")),
        Some(RestrictionOrigin::Koha) => said.push(t.get("suspension-origin-koha")),
        Some(RestrictionOrigin::Spreadsheet) => said.push(t.get("suspension-origin-sheet")),
        Some(RestrictionOrigin::LateReturn(late)) => {
            said.push(returned(t, "suspension-late", &late));
            claimed(t, "suspension-claimed", &late, &mut said);
            said.push(rule(t, &late, names));
            limits(t, &late, &mut said);
        }
        Some(RestrictionOrigin::OverdueNotice(notice)) => {
            said.push(by_notice(t, &notice, names));
        }
        Some(RestrictionOrigin::FailedNotice) => said.push(t.get("suspension-origin-failed")),
    }
    said.join(" ")
}

/// What the patron reads of it in their own account: the same facts, without the name of a
/// rule or where it was set.
pub(crate) fn for_patron(t: &I18n, made: &RuleRestriction) -> String {
    let mut said = vec![t.get_with("suspension-since", "date", &shown(t, made.since))];
    match made.origin {
        // Where the library's records came from says nothing to the patron: they ask.
        None | Some(RestrictionOrigin::Koha | RestrictionOrigin::Spreadsheet) => {
            said.push(t.get("opac-suspension-ask"));
        }
        Some(RestrictionOrigin::LateReturn(late)) => {
            said.push(returned(t, "opac-suspension-late", &late));
            claimed(t, "opac-suspension-claimed", &late, &mut said);
            said.push(t.get_numbers("opac-suspension-days", &numbers(&late)));
            limits(t, &late, &mut said);
        }
        Some(RestrictionOrigin::OverdueNotice(notice)) => said.push(t.get_with(
            "opac-suspension-notice",
            "level",
            &notice.level.number().to_string(),
        )),
        // The line before says it whole: which message, and what to correct.
        Some(RestrictionOrigin::FailedNotice) => {}
    }
    said.join(" ")
}

/// The late check-in: when the loan was due, when it came back, the days late and the grace.
fn returned(t: &I18n, key: &str, late: &LateSuspension) -> String {
    let said = t.get_numbers_and_texts(
        key,
        &numbers(late),
        &[
            ("due", &shown(t, late.due)),
            ("returned", &shown(t, late.returned)),
        ],
    );
    if late.grace > 0 {
        let grace = t.get_numbers("suspension-grace", &numbers(late));
        format!("{said} {grace}")
    } else {
        said
    }
}

/// The day the patron claimed they had already returned the item, where the days late stop.
fn claimed(t: &I18n, key: &str, late: &LateSuspension, said: &mut Vec<String>) {
    if let Some(day) = late.claimed {
        said.push(t.get_with(key, "date", &shown(t, day)));
    }
}

/// The `finedays` rule that decided, by its label, its value then and its scope.
fn rule(t: &I18n, late: &LateSuspension, names: &Names) -> String {
    let [branch, category, policy] = scope(t, &late.rule, names);
    t.get_texts(
        "suspension-rule",
        &[
            ("rule", &t.get(&rule_key(RuleKind::Finedays))),
            ("value", &late.days.to_string()),
            ("branch", &branch),
            ("category", &category),
            ("policy", &policy),
        ],
    )
}

fn rule_key(kind: RuleKind) -> String {
    format!("rule-kind-{}", kind.koha_name())
}

/// The names of a rule's scope as it was: one deleted since is said to be, not taken for
/// "any".
fn scope(t: &I18n, rule: &RuleScopeKey, names: &Names) -> [String; 3] {
    let known = [
        rule.branch
            .is_none_or(|id| names.branches.iter().any(|row| row.id == id)),
        rule.category
            .is_none_or(|id| names.categories.iter().any(|(row, _)| *row == id)),
        rule.policy
            .is_none_or(|id| names.policies.iter().any(|row| row.id == id)),
    ];
    let mut said = names.scope(t, rule);
    for (name, known) in said.iter_mut().zip(known) {
        if !known {
            *name = t.get("suspension-rule-gone");
        }
    }
    said
}

/// What else shaped the end: the longest suspension, the suspension before it, and the days
/// left out.
fn limits(t: &I18n, late: &LateSuspension, said: &mut Vec<String>) {
    if let Some(max) = late.limited_to {
        said.push(t.get_numbers("suspension-limited", &[("max", count(max))]));
    }
    if let Some(day) = late.added_to {
        said.push(t.get_with("suspension-added", "date", &shown(t, day)));
    }
    if late.open_days_only {
        said.push(t.get("suspension-open-days"));
    }
}

fn by_notice(t: &I18n, notice: &RestrictingNotice, names: &Names) -> String {
    let [branch, category, _] = scope(t, &notice.rule, names);
    t.get_texts(
        "suspension-notice",
        &[
            ("level", &notice.level.number().to_string()),
            ("branch", &branch),
            ("category", &category),
        ],
    )
}

#[cfg(test)]
mod tests;
