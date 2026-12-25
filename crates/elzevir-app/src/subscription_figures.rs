// SPDX-License-Identifier: GPL-3.0-or-later
//! The report behind each number of a subscription's page
//! (docs/specs/serials/subscriptions.md, item 24.10): what the page counts, asked of the
//! report engine with the same rules, so that the rows are those of the number.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::serial::receiving::{IssueState, is_claimable};
use jiff::civil::Date;
use serde_json::{Value, json};

use crate::reports::compiler::{Access, Filled, compile};
use crate::reports::definition::Definition;
use crate::staff::Permission;
use crate::subscription_panel::came;
use crate::subscriptions::SubscriptionId;

/// A number of a subscription's page that is made of rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    /// The issues that came.
    Came,
    /// The issues that did not come.
    Absent,
    /// What the order lines created in a year cost.
    Cost {
        /// The year.
        year: i16,
    },
}

/// The rows `figure` of `subscription` is made of, as a report.
#[must_use]
pub fn report(figure: Figure, subscription: SubscriptionId) -> Value {
    let of = json!({"where": {
        "field": "subscription.id", "is": {"equal": {"number": subscription.0}}
    }});
    let columns = |names: &[&str]| -> Vec<Value> {
        names.iter().map(|name| json!({"field": name})).collect()
    };
    match figure {
        Figure::Came => issues(&columns(&ISSUE), &of, &in_states(came)),
        Figure::Absent => {
            // Without its date, only an issue that is late whatever the day counts.
            let absent = |state| is_claimable(state, None, Date::MIN);
            let by_today = |state| is_claimable(state, Some(Date::MIN), Date::MIN);
            let due = json!({"all": [
                in_states(|state| by_today(state) && !absent(state)),
                {"where": {"field": "planned_on", "is": {"at_most": {"today": 0}}}},
            ]});
            issues(
                &columns(&ISSUE),
                &of,
                &json!({"any": [in_states(absent), due]}),
            )
        }
        Figure::Cost { year } => {
            let day = |month: i8, day: i8| Date::new(year, month, day).unwrap_or(Date::MIN);
            json!({
                "version": 2, "entity": "order_line",
                "show": {"rows": {
                    "columns": columns(&LINE),
                    "order": [{"by": "created_on", "descending": true}],
                    "totals": [LINE.len()],
                }},
                "filter": {"all": [
                    of,
                    {"where": {"field": "created_on", "is": {"at_least": {"day": day(1, 1)}}}},
                    {"where": {"field": "created_on", "is": {"at_most": {"day": day(12, 31)}}}},
                    {"where": {"field": "status", "is": {
                        "not_equal": {"number": LineStatus::Cancelled.code()}
                    }}},
                ]},
            })
        }
    }
}

/// What an issue is known by.
const ISSUE: [&str; 6] = [
    "published_on",
    "written_number",
    "state",
    "planned_on",
    "claims",
    "claimed_on",
];

/// What an order line is known by, its cost last. Its fund is left out: an account that reads the
/// lines but not the fund would read fewer of them.
const LINE: [&str; 6] = [
    "id",
    "basket.name",
    "created_on",
    "status",
    "quantity",
    "cost_with_tax",
];

fn issues(columns: &[Value], of: &Value, which: &Value) -> Value {
    json!({
        "version": 2, "entity": "serial_issue",
        "show": {"rows": {
            "columns": columns,
            "order": [{"by": "published_on", "descending": true}],
        }},
        "filter": {"all": [of, which]},
    })
}

/// The issues in a state `of` lets in.
fn in_states(of: impl Fn(IssueState) -> bool) -> Value {
    let states: Vec<_> = (IssueState::ALL.into_iter())
        .filter(|state| of(*state))
        .map(|state| json!({"number": state.code()}))
        .collect();
    json!({"where": {"field": "state", "is": {"one_of": states}}})
}

/// Whether an account with `permissions` and the reports of `branches` reads every row of
/// `figure` in a subscription of `branch`. Otherwise the report would say less than the page.
#[must_use]
pub fn opens(
    figure: Figure,
    branch: BranchId,
    permissions: &BTreeSet<Permission>,
    branches: &[BranchId],
) -> bool {
    let text = report(figure, SubscriptionId(0)).to_string();
    let Ok(report) = Definition::read(&text) else {
        return false;
    };
    let filled = Filled {
        report: &report,
        answers: &[],
        today: Date::MIN,
        funds: FundValues::default(),
    };
    let access = Access {
        branches,
        permissions,
        funds: &[],
    };
    permissions.contains(&Permission::ReportStudio)
        && branches.contains(&branch)
        && compile(filled, access).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [Figure; 3] = [Figure::Came, Figure::Absent, Figure::Cost { year: 2026 }];

    #[test]
    fn every_figure_is_a_report_the_studio_reads() {
        for figure in EVERY {
            let text = report(figure, SubscriptionId(7)).to_string();
            assert!(Definition::read(&text).is_ok(), "{figure:?}: {text}");
        }
    }

    #[test]
    fn only_who_reads_all_its_rows_opens_it() {
        let here = BranchId(1);
        let all = BTreeSet::from([
            Permission::ReportStudio,
            Permission::ReceiveIssues,
            Permission::Orders,
        ]);
        for figure in EVERY {
            assert!(opens(figure, here, &all, &[here]), "{figure:?}");
            assert!(!opens(figure, here, &all, &[BranchId(2)]), "{figure:?}");
            for missing in [Permission::ReportStudio, Permission::ReceiveIssues] {
                let mut fewer = all.clone();
                fewer.remove(&missing);
                assert!(!opens(figure, here, &fewer, &[here]), "{figure:?}");
            }
        }
        let serials = BTreeSet::from([Permission::ReportStudio, Permission::ReceiveIssues]);
        assert!(opens(Figure::Came, here, &serials, &[here]));
        assert!(!opens(Figure::Cost { year: 2026 }, here, &serials, &[here]));
    }
}
