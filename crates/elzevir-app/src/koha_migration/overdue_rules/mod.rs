// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's overdue notice triggers (`overduerules` and `overduerules_transport_types`) for
//! the switch (docs/specs/migration/koha-cutover.md, item 7d). A row becomes the overdue
//! notice rule of its branch and patron category, with the levels Koha sends.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports, checked_levels};
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

/// The three levels, with the columns of each in `overduerules`.
const LEVELS: [(NoticeLevel, &str, &str, &str); 3] = [
    (NoticeLevel::First, "delay1", "letter1", "debarred1"),
    (NoticeLevel::Second, "delay2", "letter2", "debarred2"),
    (NoticeLevel::Third, "delay3", "letter3", "debarred3"),
];

/// A row of `overduerules` as an overdue notice rule, with its scope as Koha's codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOverdueRule {
    /// `overduerules_id`.
    pub id: u64,
    /// `branchcode`; `None` is any branch.
    pub branch: Option<String>,
    /// `categorycode`.
    pub category: String,
    /// The levels, already checked as `circ.set_overdue_notice_rules` checks them.
    pub levels: Vec<OverdueLevel>,
}

/// Why a row of `overduerules` does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OverdueLeftover {
    /// No `overduerules_id`.
    Incomplete,
    /// No `categorycode`: Koha finds no method of delivery for it.
    NoCategory,
    /// A `branchcode` the Elzevir does not have.
    UnknownBranch,
    /// A `categorycode` the Elzevir does not have.
    UnknownCategory,
    /// The category does not ask for overdue notices (`overduenoticerequired`).
    CategoryWithoutNotices,
    /// `delay1` is blank: Koha does not read the row.
    NoFirstDelay,
    /// No level has both days and a letter: Koha sends nothing by it.
    NoLevel,
    /// Days of zero, or that do not rise with the levels.
    Days,
    /// The branch and category already have a rule.
    AlreadyThere,
}

/// What reading the overdue rules found besides those that come.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverdueRulesRead {
    /// Rows left out, by `overduerules_id`.
    pub left: Vec<(u64, OverdueLeftover)>,
    /// Levels Koha sends to the phone, which come without that method.
    pub by_phone: Vec<(u64, NoticeLevel)>,
    /// Rows left out that come all the same with one level that does nothing, so that the
    /// branch goes on without the rules of any branch.
    pub silent: Vec<u64>,
    /// The letters the levels that come name, by level.
    pub letters: BTreeSet<(NoticeLevel, String)>,
}

/// How each level of each row goes out: `overduerules_id` and `letternumber`.
type Methods = BTreeMap<(u64, u64), BTreeSet<String>>;

/// Reads `overduerules` into the plan, by `overduerules_id`.
///
/// Koha: `misc/cronjobs/overdue_notices.pl`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut methods = Methods::new();
    for row in rows(Table::OverdueTransports) {
        if let (Some(rule), Some(level), Some(by)) = (
            number(text(row, "overduerules_id").as_deref()),
            number(text(row, "letternumber").as_deref()),
            text(row, "message_transport_type"),
        ) {
            methods.entry((rule, level)).or_default().insert(by);
        }
    }
    let rules = rows(Table::OverdueRules);
    // The row of any branch for each category, whose methods stand in for a branch's.
    let general: BTreeMap<String, u64> = rules
        .iter()
        .filter(|row| text(row, "branchcode").is_none())
        .filter_map(|row| {
            let id = number(text(row, "overduerules_id").as_deref())?;
            Some((text(row, "categorycode")?, id))
        })
        .collect();
    let with_notices: BTreeSet<String> = rows(Table::Categories)
        .iter()
        .filter(|row| text(row, "overduenoticerequired").as_deref() == Some("1"))
        .filter_map(|row| text(row, "categorycode"))
        .collect();
    for row in rules {
        let id = number(text(row, "overduerules_id").as_deref()).unwrap_or(0);
        match scope(row, id, plan) {
            Err(why) => plan.overdue_read.left.push((id, why)),
            Ok((branch, category)) => {
                let by = MethodsOf {
                    rule: id,
                    general: general.get(&category).copied(),
                    methods: &methods,
                };
                match levels(row, &by, with_notices.contains(&category), plan) {
                    Ok(levels) => plan.overdue_rules.push(KohaOverdueRule {
                        id,
                        branch,
                        category,
                        levels,
                    }),
                    Err(why) => plan.overdue_read.left.push((id, why)),
                }
            }
        }
    }
    keep_branches_apart(rules, plan);
    plan.overdue_rules.sort_by_key(|rule| rule.id);
    plan.overdue_read.left.sort();
    plan.overdue_read.by_phone.sort();
}

/// The branch and category of a row, when the dump has both.
fn scope(row: &Row, id: u64, plan: &KohaPlan) -> Result<(Option<String>, String), OverdueLeftover> {
    if id == 0 {
        return Err(OverdueLeftover::Incomplete);
    }
    let branch = text(row, "branchcode");
    if branch
        .as_ref()
        .is_some_and(|code| !plan.branches.iter().any(|branch| branch.code == *code))
    {
        return Err(OverdueLeftover::UnknownBranch);
    }
    let category = text(row, "categorycode").ok_or(OverdueLeftover::NoCategory)?;
    if !plan.categories.iter().any(|known| known.code == category) {
        return Err(OverdueLeftover::UnknownCategory);
    }
    Ok((branch, category))
}

/// How the levels of one row go out.
struct MethodsOf<'a> {
    rule: u64,
    general: Option<u64>,
    methods: &'a Methods,
}

impl MethodsOf<'_> {
    /// The methods of a level: the row's own, or those of the category's row for any
    /// branch when it has none.
    ///
    /// Koha: `C4::Overdues::GetOverdueMessageTransportTypes`, called twice.
    fn of(&self, level: NoticeLevel) -> Option<&BTreeSet<String>> {
        let level = u64::from(level.number());
        self.methods.get(&(self.rule, level)).or_else(|| {
            self.general
                .and_then(|general| self.methods.get(&(general, level)))
        })
    }
}

/// The levels Koha sends by the row, or why it sends none.
fn levels(
    row: &Row,
    by: &MethodsOf<'_>,
    with_notices: bool,
    plan: &mut KohaPlan,
) -> Result<Vec<OverdueLevel>, OverdueLeftover> {
    if !with_notices {
        return Err(OverdueLeftover::CategoryWithoutNotices);
    }
    if text(row, "delay1").is_none() {
        return Err(OverdueLeftover::NoFirstDelay);
    }
    let mut levels = Vec::new();
    let mut by_phone = Vec::new();
    let mut letters = Vec::new();
    for (level, delay, letter, debarred) in LEVELS {
        // Koha skips a level without days or without a letter, its restriction included.
        let (Some(delay), Some(letter)) = (text(row, delay), text(row, letter)) else {
            continue;
        };
        let has = |method: &str| by.of(level).is_some_and(|methods| methods.contains(method));
        levels.push(OverdueLevel {
            level,
            delay: delay.parse().map_err(|_| OverdueLeftover::Days)?,
            transports: Transports {
                email: has("email"),
                print: has("print"),
            },
            restrict: text(row, debarred).is_some_and(|flag| flag != "0"),
        });
        letters.push((level, letter));
        if ["sms", "phone", "itiva"].into_iter().any(has) {
            by_phone.push((by.rule, level));
        }
    }
    if levels.is_empty() {
        return Err(OverdueLeftover::NoLevel);
    }
    let levels = checked_levels(levels).map_err(|_| OverdueLeftover::Days)?;
    plan.overdue_read.by_phone.extend(by_phone);
    plan.overdue_read.letters.extend(letters);
    Ok(levels)
}

/// Gives a branch whose rows all stay in Koha one rule that does nothing: with any row, a
/// branch does not use the rules of any branch, in Koha as in the Elzevir (notices.md,
/// item 7), and without a rule its patrons would start to get those notices.
fn keep_branches_apart(rules: &[Row], plan: &mut KohaPlan) {
    if !plan.overdue_rules.iter().any(|rule| rule.branch.is_none()) {
        return;
    }
    let mut apart: BTreeSet<String> = plan
        .overdue_rules
        .iter()
        .filter_map(|rule| rule.branch.clone())
        .collect();
    for row in rules {
        if text(row, "delay1").is_none() {
            continue;
        }
        let id = number(text(row, "overduerules_id").as_deref()).unwrap_or(0);
        let Ok((Some(branch), category)) = scope(row, id, plan) else {
            continue;
        };
        if apart.insert(branch.clone()) {
            plan.overdue_read.silent.push(id);
            plan.overdue_rules.push(KohaOverdueRule {
                id,
                branch: Some(branch),
                category,
                levels: vec![OverdueLevel {
                    level: NoticeLevel::First,
                    delay: 1,
                    transports: Transports::default(),
                    restrict: false,
                }],
            });
        }
    }
}

#[cfg(test)]
mod tests;
