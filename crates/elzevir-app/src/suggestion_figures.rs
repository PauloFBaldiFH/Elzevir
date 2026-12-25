// SPDX-License-Identifier: GPL-3.0-or-later
//! The report behind a tab of the worklist of purchase suggestions
//! (docs/specs/acquisitions/suggestions.md, item 16a).

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::civil::Date;
use serde_json::{Value, json};

use crate::reports::compiler::{Access, Filled, compile};
use crate::reports::definition::Definition;
use crate::staff::Permission;

/// What a suggestion is known by. Who suggested is left out: whoever may see patrons adds it in
/// the studio, which records that the report read them.
const SUGGESTION: [&str; 8] = [
    "title",
    "author",
    "branch.name",
    "suggested_on",
    "managed_on",
    "accepted_on",
    "rejected_on",
    "staff_reason",
];

/// Where its order stands, for who may see orders.
const ORDER: [&str; 4] = [
    "order_line.basket.name",
    "order_line.created_on",
    "order_line.status",
    "order_line.received_on",
];

/// The suggestions of the tab `status`, of `branch` or of every one, the archived with them or
/// not; with `orders`, also the order each led to.
#[must_use]
pub fn report(
    status: SuggestionStatus,
    branch: Option<BranchId>,
    archived: bool,
    orders: bool,
) -> Value {
    let order: &[&str] = if orders { &ORDER } else { &[] };
    let columns: Vec<_> = (SUGGESTION.iter().chain(order))
        .map(|name| json!({"field": name}))
        .collect();
    let mut all = vec![json!({"where": {
        "field": "status", "is": {"equal": {"number": status.code()}}
    }})];
    if let Some(branch) = branch {
        all.push(json!({"where": {
            "field": "branch.id", "is": {"equal": {"number": branch.0}}
        }}));
    }
    if !archived {
        all.push(json!({"where": {"field": "archived", "is": "no"}}));
    }
    json!({
        "version": 2, "entity": "suggestion",
        "show": {"rows": {
            "columns": columns,
            "order": [{"by": "suggested_on", "descending": false}],
        }},
        "filter": {"all": all},
    })
}

/// The report of a tab for an account with `permissions`, or `None` when it reads none.
#[must_use]
pub fn opened(
    status: SuggestionStatus,
    branch: Option<BranchId>,
    archived: bool,
    permissions: &BTreeSet<Permission>,
) -> Option<Value> {
    let reads = |report: &Value| {
        let Ok(report) = Definition::read(&report.to_string()) else {
            return false;
        };
        let filled = Filled {
            report: &report,
            answers: &[],
            today: Date::MIN,
            funds: FundValues::default(),
        };
        let access = Access {
            branches: &[],
            permissions,
            funds: &[],
        };
        compile(filled, access).is_ok()
    };
    if !permissions.contains(&Permission::ReportStudio) {
        return None;
    }
    [true, false]
        .into_iter()
        .map(|orders| report(status, branch, archived, orders))
        .find(reads)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_opens_with_the_orders_only_for_who_sees_them() {
        let open = |permissions: &[Permission]| {
            let permissions = permissions.iter().copied().collect();
            let status = SuggestionStatus::Ordered;
            opened(status, Some(BranchId(2)), false, &permissions).map(|report| report.to_string())
        };
        let suggestions = [Permission::ReportStudio, Permission::PurchaseSuggestions];
        let all = [&suggestions[..], &[Permission::Orders]].concat();
        assert!(open(&all).unwrap().contains("order_line.status"));
        assert!(!open(&suggestions).unwrap().contains("order_line"));
        assert_eq!(open(&[Permission::PurchaseSuggestions]), None);
        assert_eq!(open(&[Permission::ReportStudio]), None);
    }

    #[test]
    fn who_suggested_is_never_in_it() {
        for status in SuggestionStatus::ALL {
            let text = report(status, None, true, true).to_string();
            assert!(!text.contains("patron"), "{text}");
        }
    }
}
