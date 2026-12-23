// SPDX-License-Identifier: GPL-3.0-or-later
//! The relation map of a subscription: its Instance, its issues and the Items made from
//! them (docs/specs/interface/relation-map.md, items 9 to 14).

use std::sync::Arc;

use askama::Template as _;
use elzevir_app::cords::ItemName;
use elzevir_app::serial_issues::{Issue, IssueId, SerialIssues};
use elzevir_app::subscription_search::SubscriptionState;
use elzevir_domain::serial::receiving::{IssueState, is_claimable};
use elzevir_web_templates::{Carries, I18n, RelationBlock, RelationColumn, RelationMap, Tie};
use jiff::civil::Date;

use super::issues::{day, issue_number, issues_url, state_label};
use super::subscription_page::Read;
use crate::AppState;
use crate::relation_map::{instance_page, item_block, tie};

/// The most issues the map shows (item 11).
const ISSUES_SHOWN: usize = 12;
/// The most Items of one issue it shows (item 13).
const ITEMS_SHOWN: u32 = 6;

/// The issues of the map, newest first: the `latest` of `all`, the expected one and every
/// one that did not come, at most [`ISSUES_SHOWN`].
fn shown_issues(all: &[Issue], latest: usize, today: Date) -> Vec<&Issue> {
    all.iter()
        .enumerate()
        .filter(|(at, issue)| {
            *at < latest
                || issue.state == IssueState::Expected
                || is_claimable(issue.state, issue.planned, today)
        })
        .map(|(_, issue)| issue)
        .take(ISSUES_SHOWN)
        .collect()
}

/// Why the cord of `issue` is broken: the key of the reason, for an issue staff may claim.
fn broken(issue: &Issue, today: Date) -> Option<&'static str> {
    is_claimable(issue.state, issue.planned, today).then_some(match issue.state {
        IssueState::Late => "relation-broken-late",
        IssueState::Claimed => "relation-broken-claimed",
        IssueState::Expected => "relation-broken-overdue",
        _ => "relation-broken-missing",
    })
}

/// The name of an issue's block and of its line in the list of issues.
fn issue_block(id: IssueId) -> String {
    format!("fasciculo-{}", id.0)
}

/// What the blocks of one map are written with.
struct Map<'a> {
    t: &'a I18n,
    found: &'a Read,
    today: Date,
}

impl Map<'_> {
    fn column(
        &self,
        heading: &str,
        look: &'static str,
        blocks: Vec<RelationBlock>,
    ) -> RelationColumn {
        RelationColumn {
            heading: self.t.get(heading),
            look,
            blocks,
            more: None,
        }
    }

    fn instance(&self, href: Option<String>) -> RelationBlock {
        let line = &self.found.line;
        RelationBlock {
            id: format!("instancia-{}", line.subscription.draft.instance.0),
            kind: self.t.get("staff-column-instance"),
            name: line.title.clone(),
            href,
            current: false,
            details: line.issns.clone(),
            ties: Vec::new(),
        }
    }

    fn subscription(&self, instance: &RelationBlock) -> RelationBlock {
        let (t, subscription) = (self.t, &self.found.line.subscription);
        let state = SubscriptionState::of(subscription.closed, subscription.end_date, self.today);
        let number = u64::try_from(subscription.id.0).unwrap_or(0);
        RelationBlock {
            id: format!("assinatura-{}", subscription.id.0),
            kind: t.get("relation-kind-subscription"),
            name: t.get_numbers("instance-subscriptions-heading", &[("number", number)]),
            href: None,
            current: true,
            details: vec![
                t.get(&format!("subscriptions-state-{}", state.name())),
                self.found
                    .codes
                    .branch(subscription.draft.branch)
                    .to_owned(),
            ],
            ties: vec![tie(
                t,
                instance.id.clone(),
                ("relation-subscribes", "relation-subscribed-by"),
                Carries::Back,
            )],
        }
    }

    fn issue(&self, own: &RelationBlock, list: &str, issue: &Issue) -> RelationBlock {
        let t = self.t;
        let draft = &self.found.line.subscription.draft;
        let left_out = issue.items.saturating_sub(ITEMS_SHOWN);
        let mut details = vec![state_label(t, issue.state), day(t, issue.planned)];
        if left_out > 0 {
            details.push(t.get_numbers("relation-more-items", &[("count", left_out.into())]));
        }
        let words = ("relation-issue-of", "relation-issue");
        RelationBlock {
            id: issue_block(issue.id),
            kind: t.get("relation-kind-issue"),
            name: issue_number(t, self.found.pattern.as_ref(), draft, issue),
            href: Some(format!("{list}#linha-{}", issue.id.0)),
            current: false,
            details,
            ties: vec![Tie {
                broken: broken(issue, self.today).map(|key| t.get(key)),
                ..tie(t, own.id.clone(), words, Carries::Back)
            }],
        }
    }

    /// The columns from the `issues` shown and how many `others` there are.
    fn columns(
        &self,
        (issues, others): (&[&Issue], usize),
        (items, href): (Vec<(IssueId, ItemName)>, Option<String>),
    ) -> Vec<RelationColumn> {
        let t = self.t;
        let list = issues_url(self.found.line.subscription.id);
        let instance = self.instance(href);
        let own = self.subscription(&instance);
        let blocks = issues
            .iter()
            .map(|issue| self.issue(&own, &list, issue))
            .collect();
        let others = u64::try_from(others).unwrap_or(u64::MAX);
        let mut columns = vec![
            self.column("staff-column-instance", "instance", vec![instance]),
            self.column("relation-kind-subscription", "subscription", vec![own]),
            RelationColumn {
                more: (others > 0).then(|| {
                    let words = t.get_numbers("relation-more-issues", &[("count", others)]);
                    (list, words)
                }),
                ..self.column("relation-column-issues", "issue", blocks)
            },
        ];
        if !items.is_empty() {
            let words = ("relation-from-issue", "relation-became-item");
            let blocks = items
                .iter()
                .map(|(issue, item)| {
                    item_block(t, item, tie(t, issue_block(*issue), words, Carries::Onward))
                })
                .collect();
            columns.push(self.column("relation-column-items", "item", blocks));
        }
        columns
    }
}

/// The map of the subscription `found`, already drawn, from `all` its issues and how many
/// of them the page calls its latest.
pub(super) async fn drawn(
    state: &AppState,
    port: &Arc<dyn SerialIssues>,
    found: &Read,
    (all, latest): (&[Issue], usize),
    today: Date,
) -> Result<String, ()> {
    let issues = shown_issues(all, latest, today);
    let ids: Vec<IssueId> = issues.iter().map(|issue| issue.id).collect();
    let (port, cords) = (Arc::clone(port), state.cords.clone());
    let instance = found.line.subscription.draft.instance;
    let read = tokio::task::spawn_blocking(move || {
        let items = port.items_made(&ids, ITEMS_SHOWN).map_err(drop)?;
        Ok((items, instance_page(cords.as_ref(), instance)))
    });
    let read = read.await.map_err(drop)??;
    let t = &state.inner.i18n;
    let others = all.len().saturating_sub(issues.len());
    let map = RelationMap {
        t,
        heading: t.get("subscription-page-relations"),
        columns: Map { t, found, today }.columns((&issues, others), read),
    };
    map.render().map_err(drop)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::serial::frequency::Count;
    use elzevir_domain::serial::receiving::Missing;
    use jiff::civil::date;

    use super::*;

    const TODAY: Date = date(2026, 6, 15);

    fn issue(id: i64, state: IssueState, planned: Date) -> Issue {
        Issue {
            id: IssueId(id),
            state,
            planned: Some(planned),
            published: Some(planned),
            in_unit: Count::ONE,
            values: [id, 0, 0],
            number: None,
            published_on: None,
            note: None,
            row_version: 1,
            items: 0,
        }
    }

    #[test]
    fn an_old_issue_that_did_not_come_is_shown_beside_the_latest() {
        let all = [
            issue(5, IssueState::Expected, date(2026, 7, 1)),
            issue(4, IssueState::Arrived, date(2026, 6, 1)),
            issue(3, IssueState::Arrived, date(2026, 5, 1)),
            issue(2, IssueState::Late, date(2026, 4, 1)),
            issue(1, IssueState::Arrived, date(2026, 3, 1)),
        ];
        let shown: Vec<i64> = shown_issues(&all, 2, TODAY)
            .iter()
            .map(|issue| issue.id.0)
            .collect();
        assert_eq!(shown, [5, 4, 2]);
    }

    #[test]
    fn the_map_is_bounded() {
        let all: Vec<Issue> = (1..=40)
            .rev()
            .map(|id| issue(id, IssueState::Late, date(2026, 1, 1)))
            .collect();
        assert_eq!(shown_issues(&all, 3, TODAY).len(), ISSUES_SHOWN);
    }

    #[test]
    fn a_cord_is_broken_for_the_issues_staff_may_claim() {
        let day = date(2026, 6, 15);
        let of = |state, planned| broken(&issue(1, state, planned), TODAY);
        assert_eq!(of(IssueState::Late, day), Some("relation-broken-late"));
        assert_eq!(
            of(IssueState::Claimed, day),
            Some("relation-broken-claimed")
        );
        assert_eq!(
            of(IssueState::Missing(Missing::SoldOut), day),
            Some("relation-broken-missing")
        );
        assert_eq!(
            of(IssueState::Expected, day),
            Some("relation-broken-overdue")
        );
        assert_eq!(of(IssueState::Expected, date(2026, 6, 16)), None);
        assert_eq!(of(IssueState::Arrived, day), None);
        assert_eq!(of(IssueState::NotIssued, day), None);
        assert_eq!(of(IssueState::Stopped, day), None);
    }
}
