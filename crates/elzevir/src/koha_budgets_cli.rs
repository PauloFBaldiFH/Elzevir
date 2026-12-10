// SPDX-License-Identifier: GPL-3.0-or-later
//! The budgets and funds of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/budgets.md, item 22).

use std::fmt::Write as _;

use elzevir_app::budgets::{BudgetCommand, BudgetOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{BudgetLeftOut, BudgetsRead, FundLeftOut, KohaPlan};
use elzevir_store::ElzevirStore;

/// What writing the budgets did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BudgetsDone {
    /// Budgets added.
    pub(crate) budgets: usize,
    /// Budgets an earlier switch brought, left as they are.
    pub(crate) again: usize,
    /// Funds added.
    pub(crate) funds: usize,
    /// Funds whose branch the switch did not bring.
    pub(crate) branches_missing: usize,
    /// Owners and users whose staff account is not here.
    pub(crate) staff_missing: usize,
}

/// The budgets, one command each, after the branches and staff accounts and before the
/// suggestions and acquisitions that name their funds.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(BudgetsDone, BudgetsRead), String> {
    let (batch, read) = plan.budgets_batch();
    let mut done = BudgetsDone::default();
    for budget in batch.budgets {
        let answer = store
            .submit(WriteCommand::Budgets(BudgetCommand::MigrateKoha(Box::new(
                budget,
            ))))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Budgets(BudgetOutput::Switched {
            again,
            funds,
            branches_missing,
            staff_missing,
            ..
        }) = answer
        else {
            return Err("unexpected answer from the store".to_owned());
        };
        if again {
            done.again += 1;
        } else {
            done.budgets += 1;
        }
        done.funds += funds;
        done.branches_missing += branches_missing;
        done.staff_missing += staff_missing;
    }
    Ok((done, read))
}

/// Why a budget did not come, in the report's words.
pub(crate) const fn budget_leftover(why: BudgetLeftOut) -> &'static str {
    match why {
        BudgetLeftOut::NoDays => "without a first or last day",
        BudgetLeftOut::LastBeforeFirst => "ending before it starts",
        BudgetLeftOut::Unreadable => "with a field that cannot be kept",
    }
}

/// Why a fund did not come, in the report's words.
pub(crate) fn fund_leftover(why: FundLeftOut) -> String {
    match why {
        FundLeftOut::NoBudget => "whose budget did not come".to_owned(),
        FundLeftOut::NoParent => "whose parent is not in the dump".to_owned(),
        FundLeftOut::ParentElsewhere => "whose parent is in another budget".to_owned(),
        FundLeftOut::Loop => "whose parents lead back to it".to_owned(),
        FundLeftOut::BadAmount => "with a negative or too large amount".to_owned(),
        FundLeftOut::CodeTwice => "repeating the code of another fund of its budget".to_owned(),
        FundLeftOut::UnderLeftOut(above) => format!("under fund {above}, which did not come"),
        FundLeftOut::Unreadable => "with a field that cannot be kept".to_owned(),
    }
}

/// Koha numbers, joined by commas.
fn numbers(ids: &[u64]) -> String {
    ids.iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The report: counts, and the Koha numbers of what was left out or needs a look, which
/// are the library's settings and not personal data.
pub(crate) fn report(done: &BudgetsDone, read: &BudgetsRead) -> String {
    let mut text = format!(
        "budgets: {} brought with {} funds, {} already here\n",
        done.budgets, done.funds, done.again
    );
    let counts = [
        (
            done.branches_missing,
            "funds whose branch did not come, brought without one",
        ),
        (
            done.staff_missing + read.staff_missing,
            "fund owners and users without a staff account, left off",
        ),
        (
            read.described_by_days,
            "budgets without a description, described by their days",
        ),
        (
            read.descriptions_cut,
            "budget descriptions cut to 200 characters",
        ),
        (
            read.totals_dropped,
            "budget totals negative or too large, brought as none",
        ),
        (
            read.coded_by_number,
            "funds without a code, coded by their Koha number",
        ),
        (
            read.named_by_code,
            "funds without a name, named by their code",
        ),
        (read.notes_cut, "fund notes cut to 10,000 characters"),
        (
            read.thresholds_dropped,
            "fund thresholds negative, unreadable or above 1,000%, brought as none",
        ),
        (
            read.percents_rounded,
            "fund percentages rounded to the hundredth",
        ),
        (
            read.sorted,
            "budgets and funds with statistic categories, not brought",
        ),
        (read.planning, "budget planning rows, not brought"),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    for (id, why) in &read.budgets_left {
        writeln!(text, "budget {id} left out {}", budget_leftover(*why)).unwrap_or_default();
    }
    for (id, why) in &read.funds_left {
        writeln!(text, "fund {id} left out {}", fund_leftover(*why)).unwrap_or_default();
    }
    if !read.over_given_funds.is_empty() {
        writeln!(
            text,
            "funds whose funds were given more than they have, brought as they were: {}",
            numbers(&read.over_given_funds)
        )
        .unwrap_or_default();
    }
    if !read.over_given_budgets.is_empty() {
        writeln!(
            text,
            "budgets whose funds were given more than the total, brought as they were: {}",
            numbers(&read.over_given_budgets)
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_counts_and_names_what_needs_a_look() {
        let done = BudgetsDone {
            budgets: 2,
            again: 1,
            funds: 5,
            branches_missing: 1,
            staff_missing: 0,
        };
        let read = BudgetsRead {
            funds_left: vec![
                (12, FundLeftOut::CodeTwice),
                (13, FundLeftOut::UnderLeftOut(12)),
            ],
            budgets_left: vec![(3, BudgetLeftOut::LastBeforeFirst)],
            staff_missing: 2,
            over_given_funds: vec![10, 20],
            ..BudgetsRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "budgets: 2 brought with 5 funds, 1 already here\n\
             funds whose branch did not come, brought without one: 1\n\
             fund owners and users without a staff account, left off: 2\n\
             budget 3 left out ending before it starts\n\
             fund 12 left out repeating the code of another fund of its budget\n\
             fund 13 left out under fund 12, which did not come\n\
             funds whose funds were given more than they have, brought as they were: 10, 20\n"
        );
    }
}
