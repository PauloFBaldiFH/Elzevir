// SPDX-License-Identifier: GPL-3.0-or-later
//! What the switch's report says of Koha's overdue notice triggers
//! (docs/specs/migration/koha-cutover.md, item 7d).

use std::collections::BTreeMap;

use elzevir_app::koha_migration::{KohaPlan, KohaRulesMigrated, OverdueLeftover};
use elzevir_domain::notice::NoticeLevel;

const fn level_name(level: NoticeLevel) -> &'static str {
    match level {
        NoticeLevel::First => "first",
        NoticeLevel::Second => "second",
        NoticeLevel::Third => "third",
    }
}

pub(crate) const fn leftover(why: OverdueLeftover) -> &'static str {
    match why {
        OverdueLeftover::Incomplete => "no overduerules_id",
        OverdueLeftover::NoCategory => "no categorycode, so Koha finds no way to send it",
        OverdueLeftover::UnknownBranch => "branchcode not in the Elzevir",
        OverdueLeftover::UnknownCategory => "categorycode not in the Elzevir",
        OverdueLeftover::CategoryWithoutNotices => {
            "the patron category has overdue notices turned off in Koha"
        }
        OverdueLeftover::NoFirstDelay => "no days for the first notice, so Koha skips the row",
        OverdueLeftover::NoLevel => "no notice with days and a letter, so Koha sends none",
        OverdueLeftover::Days => "days of zero or not rising from one notice to the next",
        OverdueLeftover::AlreadyThere => "the branch and category already have a rule",
    }
}

/// The overdue notice rules set and left out, by `overduerules_id`.
pub(crate) fn report(plan: &KohaPlan, done: &KohaRulesMigrated) -> String {
    let read = &plan.overdue_read;
    let mut left = read.left.clone();
    left.extend(done.overdue_left.iter().copied());
    left.sort();
    let mut lines = vec![format!(
        "overdue notice rules: {} set, {} left out",
        done.overdue_rules.saturating_sub(read.silent.len()),
        left.len()
    )];
    lines.extend(
        left.iter()
            .map(|(id, why)| format!("  overduerules id {id}: {}", leftover(*why))),
    );
    lines.extend(read.silent.iter().map(|id| {
        format!(
            "  overduerules id {id}: its branch keeps one rule that does nothing, so that it \
             does not start to use the rules of any branch"
        )
    }));
    lines.extend(read.by_phone.iter().map(|(id, level)| {
        format!(
            "  overduerules id {id}, {} notice: Koha sends it to the phone, which Elzevir's \
             overdue notices do not use; choose e-mail or paper in Administration > Notices",
            level_name(*level)
        )
    }));
    let mut letters: BTreeMap<NoticeLevel, Vec<&str>> = BTreeMap::new();
    for (level, letter) in &read.letters {
        letters.entry(*level).or_default().push(letter);
    }
    lines.extend(letters.iter().map(|(level, letters)| {
        format!(
            "  text of the {} notice: Koha's letters {} do not come; write it in \
             Administration > Notices",
            level_name(*level),
            letters.join(", ")
        )
    }));
    if done.overdue_rules > 0 {
        lines
            .push("  the overdue notices of today are Koha's: Elzevir's start tomorrow".to_owned());
    }
    lines.push(
        "daily runs of today that are Koha's: the automatic renewals, the notices before and on \
         the due date and those of enrolments about to end; Elzevir's start tomorrow"
            .to_owned(),
    );
    let mut text = lines.join("\n");
    text.push('\n');
    text
}
