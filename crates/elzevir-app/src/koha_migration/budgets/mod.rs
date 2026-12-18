// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's budgets and funds for the switch: `aqbudgetperiods`, `aqbudgets` and
//! `aqbudgetborrowers` read and turned into what the writer adds
//! (docs/specs/acquisitions/budgets.md, item 22).
//!
//! The plan keeps Koha's numbers and codes: the writer finds the branch through the
//! switched branches and the staff through their logins, and gives each fund its parent
//! once the parent is written, so the funds of a budget come parents first.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, parse_scaled};
use elzevir_domain::acquisitions::budget::{Budget, MAX_DESCRIPTION};
use elzevir_domain::acquisitions::fund::{Fund, FundAccess, FundCode, MAX_NOTES, Percent};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};

/// A row of `aqbudgetperiods` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaBudgetRow {
    /// `budget_period_id`, Koha's key.
    pub id: u64,
    /// `budget_period_startdate`.
    pub first_day: Option<Date>,
    /// `budget_period_enddate`.
    pub last_day: Option<Date>,
    /// `budget_period_description`.
    pub description: Option<String>,
    /// `budget_period_total`, as written.
    pub total: Option<String>,
    /// `budget_period_active`.
    pub active: bool,
    /// `budget_period_locked`.
    pub locked: bool,
    /// Whether `sort1_authcat` or `sort2_authcat` holds a value.
    pub sorted: bool,
}

/// A row of `aqbudgets` as the dump has it, staff already as logins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaFundRow {
    /// `budget_id`, Koha's key.
    pub id: u64,
    /// `budget_period_id`, its budget.
    pub budget: Option<u64>,
    /// `budget_parent_id`.
    pub parent: Option<u64>,
    /// `budget_code`.
    pub code: Option<String>,
    /// `budget_name`.
    pub name: Option<String>,
    /// `budget_branchcode`.
    pub branch: Option<String>,
    /// `budget_amount`, as written.
    pub allocated: Option<String>,
    /// `budget_encumb`, a percentage, as written.
    pub warn_percent: Option<String>,
    /// `budget_expend`, as written.
    pub warn_amount: Option<String>,
    /// `budget_notes`.
    pub notes: Option<String>,
    /// `budget_permission`.
    pub permission: i64,
    /// The login of `budget_owner_id`, when the switch brings that staff account.
    pub owner: Option<String>,
    /// The logins of its `aqbudgetborrowers`, when the switch brings their accounts.
    pub users: BTreeSet<String>,
    /// Owner and users named whose staff account the switch does not bring.
    pub staff_missing: usize,
    /// Whether `sort1_authcat` or `sort2_authcat` holds a value.
    pub sorted: bool,
}

/// A Koha fund, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaFund {
    /// Koha's `budget_id`, kept at the edge.
    pub koha_id: u64,
    /// Koha's number of its parent, written before it.
    pub parent: Option<u64>,
    /// Koha's branch code; the writer finds the switched branch.
    pub branch: Option<String>,
    /// The fund, without parent and branch, which the writer fills in.
    pub fund: Fund,
    /// The login of its owner.
    pub owner: Option<String>,
    /// The logins of its users.
    pub users: BTreeSet<String>,
}

/// A Koha budget with its funds, parents before their children.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBudget {
    /// Koha's `budget_period_id`, kept at the edge.
    pub koha_id: u64,
    /// The budget.
    pub budget: Budget,
    /// Its funds, each after its parent.
    pub funds: Vec<KohaFund>,
}

/// The budgets of one switch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBudgetsBatch {
    /// The budgets, by Koha number.
    pub budgets: Vec<KohaBudget>,
}

/// Why a Koha budget does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BudgetLeftOut {
    /// It has no first or no last day.
    NoDays,
    /// Its last day comes before its first.
    LastBeforeFirst,
    /// A field the Elzevir cannot keep even after the fallbacks of item 22.
    Unreadable,
}

/// Why a Koha fund does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FundLeftOut {
    /// Its budget does not come, or the dump has none.
    NoBudget,
    /// Its parent is not in the dump.
    NoParent,
    /// Its parent belongs to another budget.
    ParentElsewhere,
    /// Its parents lead back to it.
    Loop,
    /// Its allocated amount is negative or has more than 12 whole digits.
    BadAmount,
    /// A fund of its budget with a lower Koha number has the same code, without regard
    /// to case.
    CodeTwice,
    /// A fund above it does not come: the Koha number of the nearest one.
    UnderLeftOut(u64),
    /// A field the Elzevir cannot keep even after the fallbacks of item 22.
    Unreadable,
}

/// What reading the budgets found, for the report (item 22).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BudgetsRead {
    /// Budgets that do not come, by Koha number.
    pub budgets_left: Vec<(u64, BudgetLeftOut)>,
    /// Funds that do not come, by Koha number.
    pub funds_left: Vec<(u64, FundLeftOut)>,
    /// Budgets without a description, given their days.
    pub described_by_days: usize,
    /// Descriptions cut to 200 characters.
    pub descriptions_cut: usize,
    /// Totals that are negative or too large, which come as none.
    pub totals_dropped: usize,
    /// Funds without a code, given their Koha number.
    pub coded_by_number: usize,
    /// Funds without a name, given their code.
    pub named_by_code: usize,
    /// Notes cut to 10,000 characters.
    pub notes_cut: usize,
    /// Thresholds that are negative, unreadable or above 1,000%, which come as none.
    pub thresholds_dropped: usize,
    /// Percentages rounded to the hundredth.
    pub percents_rounded: usize,
    /// Funds whose children were given more than it, by Koha number.
    pub over_given_funds: Vec<u64>,
    /// Budgets whose top funds were given more than its total, by Koha number.
    pub over_given_budgets: Vec<u64>,
    /// Owners and users named whose staff account the switch does not bring.
    pub staff_missing: usize,
    /// Budgets and funds with `sort1_authcat` or `sort2_authcat`, not brought.
    pub sorted: usize,
    /// Rows of `aqbudgets_planning`, not brought.
    pub planning: usize,
}

/// Whether either sort category holds a value.
fn sorted(row: &Row) -> bool {
    ["sort1_authcat", "sort2_authcat"]
        .iter()
        .any(|column| text(row, column).is_some())
}

/// Whether a flag column is set; NULL is not.
fn flag(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

/// Reads the budget tables into the plan, after the staff (item 22).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let logins: BTreeSet<&str> = plan
        .staff_accounts
        .accounts
        .iter()
        .map(|account| account.login.as_str())
        .collect();
    let staff: BTreeMap<u64, String> = rows(Table::Borrowers)
        .iter()
        .filter_map(|row| {
            let login = text(row, "userid").filter(|login| logins.contains(login.as_str()))?;
            Some((number(text(row, "borrowernumber").as_deref())?, login))
        })
        .collect();
    for row in rows(Table::Budgets) {
        let Some(id) = number(text(row, "budget_period_id").as_deref()) else {
            continue;
        };
        plan.budgets.push(KohaBudgetRow {
            id,
            first_day: date(text(row, "budget_period_startdate").as_deref()),
            last_day: date(text(row, "budget_period_enddate").as_deref()),
            description: text(row, "budget_period_description"),
            total: text(row, "budget_period_total"),
            active: flag(row, "budget_period_active"),
            locked: flag(row, "budget_period_locked"),
            sorted: sorted(row),
        });
    }
    let mut users: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for row in rows(Table::FundUsers) {
        let fund = number(text(row, "budget_id").as_deref());
        let borrower = number(text(row, "borrowernumber").as_deref());
        if let (Some(fund), Some(borrower)) = (fund, borrower) {
            users.entry(fund).or_default().push(borrower);
        }
    }
    for row in rows(Table::Funds) {
        let Some(id) = number(text(row, "budget_id").as_deref()) else {
            continue;
        };
        let mut koha = KohaFundRow {
            id,
            budget: number(text(row, "budget_period_id").as_deref()),
            parent: number(text(row, "budget_parent_id").as_deref()),
            code: text(row, "budget_code"),
            name: text(row, "budget_name"),
            branch: text(row, "budget_branchcode"),
            allocated: text(row, "budget_amount"),
            warn_percent: text(row, "budget_encumb"),
            warn_amount: text(row, "budget_expend"),
            notes: text(row, "budget_notes"),
            permission: text(row, "budget_permission")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            sorted: sorted(row),
            ..KohaFundRow::default()
        };
        let mut login = |borrower: u64| {
            let found = staff.get(&borrower).cloned();
            koha.staff_missing += usize::from(found.is_none());
            found
        };
        koha.owner = number(text(row, "budget_owner_id").as_deref()).and_then(&mut login);
        koha.users = users
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|borrower| login(*borrower))
            .collect();
        plan.funds.push(koha);
    }
    plan.fund_planning = rows(Table::FundPlanning).len();
    plan.budgets.sort_by_key(|row| row.id);
    plan.funds.sort_by_key(|row| row.id);
}

/// A decimal Koha wrote, which may be negative, in millionths; `None` when unreadable
/// or larger than `max`.
pub(super) fn millionths(text: &str, max: i64) -> Option<i64> {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let value = parse_scaled(digits, 6, DecimalMark::Point, max).ok()?;
    Some(if negative { -value } else { value })
}

/// An amount Koha wrote: `Err(())` when negative, unreadable or too large.
fn amount(text: Option<&str>) -> Result<Amount, ()> {
    let Some(text) = text else {
        return Ok(Amount::ZERO);
    };
    millionths(text, i64::MAX)
        .and_then(|value| Amount::from_millionths(value).ok())
        .ok_or(())
}

/// The first `limit` characters of `text`, and whether it was cut.
fn cut(text: &str, limit: usize) -> (String, bool) {
    if text.chars().count() > limit {
        (text.chars().take(limit).collect(), true)
    } else {
        (text.to_owned(), false)
    }
}

impl KohaPlan {
    /// The budgets and funds that come, and what was left out or changed (item 22).
    #[must_use]
    pub fn budgets_batch(&self) -> (KohaBudgetsBatch, BudgetsRead) {
        let mut read = BudgetsRead {
            planning: self.fund_planning,
            sorted: self.budgets.iter().filter(|row| row.sorted).count()
                + self.funds.iter().filter(|row| row.sorted).count(),
            staff_missing: self.funds.iter().map(|row| row.staff_missing).sum(),
            ..BudgetsRead::default()
        };
        let mut budgets: BTreeMap<u64, KohaBudget> = BTreeMap::new();
        for row in &self.budgets {
            match budget(row, &mut read) {
                Ok(budget) => {
                    budgets.insert(
                        row.id,
                        KohaBudget {
                            koha_id: row.id,
                            budget,
                            funds: Vec::new(),
                        },
                    );
                }
                Err(why) => read.budgets_left.push((row.id, why)),
            }
        }
        let funds = self.kept_funds(&budgets, &mut read);
        for (budget_id, budget) in &mut budgets {
            budget.funds = tree_order(funds.values().filter(|fund| fund.budget == *budget_id));
            over_given(budget, &mut read);
        }
        read.funds_left.sort_unstable();
        (
            KohaBudgetsBatch {
                budgets: budgets.into_values().collect(),
            },
            read,
        )
    }

    /// The funds that come, by Koha number, each with its budget's Koha number.
    fn kept_funds(
        &self,
        budgets: &BTreeMap<u64, KohaBudget>,
        read: &mut BudgetsRead,
    ) -> BTreeMap<u64, Placed> {
        let all: BTreeMap<u64, &KohaFundRow> = self.funds.iter().map(|row| (row.id, row)).collect();
        let mut left: BTreeMap<u64, FundLeftOut> = BTreeMap::new();
        let mut placed: BTreeMap<u64, Placed> = BTreeMap::new();
        for row in &self.funds {
            match own_problem(row, &all, budgets) {
                Some(why) => {
                    left.insert(row.id, why);
                }
                None => match fund(row, read) {
                    Ok(fund) => {
                        placed.insert(row.id, fund);
                    }
                    Err(why) => {
                        left.insert(row.id, why);
                    }
                },
            }
        }
        let parents: BTreeMap<u64, Option<u64>> =
            self.funds.iter().map(|row| (row.id, row.parent)).collect();
        // Loops and funds under a left-out one first, so a code is kept by a fund that
        // comes; then the codes, then again what fell under a repeated code.
        settle(&mut placed, &mut left, &parents);
        let mut codes: BTreeSet<(u64, String)> = BTreeSet::new();
        let repeated: Vec<u64> = placed
            .iter()
            .filter(|(_, fund)| !codes.insert((fund.budget, fund.koha.fund.code.key())))
            .map(|(id, _)| *id)
            .collect();
        for id in repeated {
            placed.remove(&id);
            left.insert(id, FundLeftOut::CodeTwice);
        }
        settle(&mut placed, &mut left, &parents);
        read.funds_left.extend(left);
        placed
    }
}

/// A fund that comes and the Koha number of its budget.
struct Placed {
    budget: u64,
    koha: KohaFund,
}

/// What keeps a fund out before its fields are read: its budget, its parent or its
/// amount.
fn own_problem(
    row: &KohaFundRow,
    all: &BTreeMap<u64, &KohaFundRow>,
    budgets: &BTreeMap<u64, KohaBudget>,
) -> Option<FundLeftOut> {
    let budget = row.budget.filter(|budget| budgets.contains_key(budget));
    let Some(budget) = budget else {
        return Some(FundLeftOut::NoBudget);
    };
    if let Some(parent) = row.parent {
        match all.get(&parent) {
            None => return Some(FundLeftOut::NoParent),
            Some(parent) if parent.budget != Some(budget) => {
                return Some(FundLeftOut::ParentElsewhere);
            }
            Some(_) => {}
        }
    }
    amount(row.allocated.as_deref())
        .err()
        .map(|()| FundLeftOut::BadAmount)
}

/// Moves out of `placed` every fund whose parents loop or lead to a fund left out.
fn settle(
    placed: &mut BTreeMap<u64, Placed>,
    left: &mut BTreeMap<u64, FundLeftOut>,
    parents: &BTreeMap<u64, Option<u64>>,
) {
    let mut moved = Vec::new();
    for id in placed.keys() {
        let mut seen = BTreeSet::from([*id]);
        let mut next = parents.get(id).copied().flatten();
        while let Some(parent) = next {
            if left.contains_key(&parent) {
                moved.push((*id, FundLeftOut::UnderLeftOut(parent)));
                break;
            }
            if !seen.insert(parent) {
                moved.push((*id, FundLeftOut::Loop));
                break;
            }
            next = parents.get(&parent).copied().flatten();
        }
    }
    for (id, why) in moved {
        placed.remove(&id);
        left.insert(id, why);
    }
}

/// A Koha budget as the Elzevir keeps it.
fn budget(row: &KohaBudgetRow, read: &mut BudgetsRead) -> Result<Budget, BudgetLeftOut> {
    let (Some(first_day), Some(last_day)) = (row.first_day, row.last_day) else {
        return Err(BudgetLeftOut::NoDays);
    };
    if last_day < first_day {
        return Err(BudgetLeftOut::LastBeforeFirst);
    }
    let total = match row.total.as_deref().map(|total| amount(Some(total))) {
        None => None,
        Some(Ok(total)) => Some(total),
        Some(Err(())) => {
            read.totals_dropped += 1;
            None
        }
    };
    let days = format!("{first_day} – {last_day}");
    let description = if let Some(description) = row.description.as_deref() {
        let (description, was_cut) = cut(description, MAX_DESCRIPTION);
        read.descriptions_cut += usize::from(was_cut);
        description
    } else {
        read.described_by_days += 1;
        days.clone()
    };
    let budget = Budget {
        description,
        first_day,
        last_day,
        total,
        active: row.active,
        locked: row.locked,
    };
    // A description of control characters only is the one way left to refuse it.
    budget.clone().checked().or_else(|_| {
        read.described_by_days += 1;
        Budget {
            description: days,
            ..budget
        }
        .checked()
        .map_err(|_| BudgetLeftOut::Unreadable)
    })
}

/// A Koha fund as the Elzevir keeps it, without parent and branch.
fn fund(row: &KohaFundRow, read: &mut BudgetsRead) -> Result<Placed, FundLeftOut> {
    let allocated = amount(row.allocated.as_deref()).map_err(|()| FundLeftOut::BadAmount)?;
    let code = if let Some(Ok(code)) = row.code.as_deref().map(FundCode::parse) {
        code
    } else {
        read.coded_by_number += 1;
        FundCode::parse(&row.id.to_string()).map_err(|_| FundLeftOut::Unreadable)?
    };
    let (notes, was_cut) = cut(row.notes.as_deref().unwrap_or_default(), MAX_NOTES);
    read.notes_cut += usize::from(was_cut);
    let warn_percent = row
        .warn_percent
        .as_deref()
        .and_then(|text| percent(text, read));
    let warn_amount = match row.warn_amount.as_deref().map(|text| amount(Some(text))) {
        None => None,
        Some(Ok(amount)) => Some(amount),
        Some(Err(())) => {
            read.thresholds_dropped += 1;
            None
        }
    };
    let fund = Fund {
        name: row.name.clone().unwrap_or_default(),
        code: code.clone(),
        parent: None,
        branch: None,
        allocated,
        warn_percent,
        warn_amount,
        notes,
        access: FundAccess::from_koha(row.permission),
    };
    let fund = fund.clone().checked().or_else(|_| {
        read.named_by_code += 1;
        Fund {
            name: code.as_str().to_owned(),
            ..fund
        }
        .checked()
        .map_err(|_| FundLeftOut::Unreadable)
    })?;
    Ok(Placed {
        budget: row.budget.unwrap_or_default(),
        koha: KohaFund {
            koha_id: row.id,
            parent: row.parent,
            branch: row.branch.clone(),
            fund,
            owner: row.owner.clone(),
            users: row.users.clone(),
        },
    })
}

/// A percentage Koha wrote (`budget_encumb`), rounded to the hundredth; zero is none.
fn percent(text: &str, read: &mut BudgetsRead) -> Option<Percent> {
    let Some(millionths) = millionths(text, i64::MAX).filter(|value| *value >= 0) else {
        read.thresholds_dropped += 1;
        return None;
    };
    if millionths == 0 {
        return None;
    }
    // Millionths of a percent to hundredths: 10,000 to one, halves away from zero.
    let hundredths = (millionths + 5_000) / 10_000;
    read.percents_rounded += usize::from(millionths % 10_000 != 0);
    if hundredths == 0 {
        return None;
    }
    Percent::from_hundredths(hundredths).map_or_else(
        |_| {
            read.thresholds_dropped += 1;
            None
        },
        Some,
    )
}

/// The funds of one budget, each after its parent, siblings by Koha number.
fn tree_order<'a>(funds: impl Iterator<Item = &'a Placed>) -> Vec<KohaFund> {
    let mut children: BTreeMap<Option<u64>, Vec<&KohaFund>> = BTreeMap::new();
    for placed in funds {
        children
            .entry(placed.koha.parent)
            .or_default()
            .push(&placed.koha);
    }
    let mut ordered = Vec::new();
    let mut stack: Vec<&KohaFund> = children
        .get(&None)
        .into_iter()
        .flatten()
        .rev()
        .copied()
        .collect();
    while let Some(fund) = stack.pop() {
        ordered.push(fund.clone());
        stack.extend(
            children
                .get(&Some(fund.koha_id))
                .into_iter()
                .flatten()
                .rev()
                .copied(),
        );
    }
    ordered
}

/// Notes the funds and the budget whose children were given more than they have
/// (item 10), which come as Koha had them.
fn over_given(budget: &KohaBudget, read: &mut BudgetsRead) {
    let given_under = |parent: Option<u64>| {
        Amount::sum(
            budget
                .funds
                .iter()
                .filter(|fund| fund.parent == parent)
                .map(|fund| &fund.fund.allocated),
        )
    };
    for fund in &budget.funds {
        if given_under(Some(fund.koha_id)) > i128::from(fund.fund.allocated.millionths()) {
            read.over_given_funds.push(fund.koha_id);
        }
    }
    if let Some(total) = budget.budget.total
        && given_under(None) > i128::from(total.millionths())
    {
        read.over_given_budgets.push(budget.koha_id);
    }
}

#[cfg(test)]
mod tests;
