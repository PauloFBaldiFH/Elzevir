// SPDX-License-Identifier: GPL-3.0-or-later
//! Which issues the record views show, and in which order
//! (docs/specs/serials/history-and-alerts.md, items 6 and 11).

use elzevir_domain::serial::history::IssueCount;
use elzevir_domain::serial::receiving::IssueState;
use jiff::civil::Date;

use crate::serial_issues::Issue;
use crate::subscriptions::SubscriptionId;

/// Whether `issue` counts among the latest issues: it arrived or is missing for any
/// reason (Koha: `ARRIVED` and `MISSING_STATUSES`).
const fn is_latest_kind(issue: &Issue) -> bool {
    matches!(issue.state, IssueState::Arrived | IssueState::Missing(_))
}

/// The latest issues of a subscription: those that arrived or are missing, newest
/// published date first and those without one last, up to `count` (item 6). Issues with
/// the same date keep the order they came in.
///
/// Koha: `C4::Serials::GetLatestSerials`
#[must_use]
pub fn latest_issues(issues: &[Issue], count: IssueCount) -> Vec<&Issue> {
    let mut latest: Vec<&Issue> = issues
        .iter()
        .filter(|issue| is_latest_kind(issue))
        .collect();
    // `Reverse` of an `Option` would put `None` first; MySQL's `DESC` puts `NULL` last.
    latest.sort_by(|left, right| match (left.published, right.published) {
        (Some(left), Some(right)) => right.cmp(&left),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    latest.truncate(usize::from(count.get()));
    latest
}

/// One year of the OPAC's full view: its issues with their subscription (item 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueYear<'a> {
    /// The year of the issues' dates.
    pub year: i16,
    /// Its issues, newest date first.
    pub issues: Vec<(SubscriptionId, &'a Issue)>,
}

/// The date an issue is filed under: its published date, or its planned date without one.
const fn filed_on(issue: &Issue) -> Option<Date> {
    match issue.published {
        Some(day) => Some(day),
        None => issue.planned,
    }
}

/// Every issue of a title's subscriptions by year, newest year first; within a year by
/// date descending, then by subscription. Issues without a published or a planned date
/// are left out, as Koha drops its `manage` group (item 11).
///
/// Koha: `C4::Serials::GetFullSubscriptionsFromBiblionumber` and `PrepareSerialsData`
#[must_use]
pub fn issues_by_year<'a>(subscriptions: &[(SubscriptionId, &'a [Issue])]) -> Vec<IssueYear<'a>> {
    let mut dated: Vec<(Date, SubscriptionId, &'a Issue)> = subscriptions
        .iter()
        .flat_map(|(subscription, issues)| {
            issues
                .iter()
                .filter_map(move |issue| filed_on(issue).map(|day| (day, *subscription, issue)))
        })
        .collect();
    dated.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    let mut years: Vec<IssueYear<'a>> = Vec::new();
    for (day, subscription, issue) in dated {
        match years.last_mut() {
            Some(last) if last.year == day.year() => last.issues.push((subscription, issue)),
            _ => years.push(IssueYear {
                year: day.year(),
                issues: vec![(subscription, issue)],
            }),
        }
    }
    years
}

#[cfg(test)]
mod tests {
    use elzevir_domain::serial::frequency::Count;
    use elzevir_domain::serial::receiving::Missing;
    use jiff::civil::date;

    use super::*;
    use crate::serial_issues::IssueId;

    fn issue(id: i64, state: IssueState, planned: Option<Date>, published: Option<Date>) -> Issue {
        Issue {
            id: IssueId(id),
            state,
            planned,
            published,
            in_unit: Count::ONE,
            values: [id, 0, 0],
            number: None,
            published_on: None,
            note: None,
            row_version: 1,
            items: 0,
        }
    }

    fn ids(issues: &[&Issue]) -> Vec<i64> {
        issues.iter().map(|issue| issue.id.0).collect()
    }

    #[test]
    fn the_latest_are_arrived_or_missing_newest_first_with_undated_last() {
        let day = |d| Some(date(2025, 1, d));
        let issues = [
            issue(1, IssueState::Arrived, day(1), day(1)),
            issue(2, IssueState::Expected, day(20), day(20)),
            issue(3, IssueState::Missing(Missing::Lost), day(10), day(10)),
            issue(4, IssueState::Arrived, day(5), None),
            issue(5, IssueState::Late, day(15), day(15)),
            issue(6, IssueState::Missing(Missing::Plain), day(12), day(12)),
            issue(7, IssueState::NotIssued, day(13), day(13)),
        ];
        assert_eq!(ids(&latest_issues(&issues, IssueCount::DEFAULT)), [6, 3, 1]);
        let all = IssueCount::new(10).unwrap();
        assert_eq!(ids(&latest_issues(&issues, all)), [6, 3, 1, 4]);
        assert!(latest_issues(&[], all).is_empty());
    }

    #[test]
    fn the_full_view_groups_by_year_and_leaves_out_undated_issues() {
        let first = [
            issue(
                1,
                IssueState::Arrived,
                Some(date(2024, 12, 1)),
                Some(date(2024, 12, 1)),
            ),
            issue(2, IssueState::Expected, Some(date(2025, 2, 1)), None),
            issue(3, IssueState::Arrived, None, None),
        ];
        let second = [
            issue(
                10,
                IssueState::Arrived,
                Some(date(2025, 1, 1)),
                Some(date(2025, 2, 1)),
            ),
            issue(
                11,
                IssueState::Missing(Missing::Plain),
                None,
                Some(date(2024, 6, 1)),
            ),
        ];
        let years = issues_by_year(&[
            (SubscriptionId(1), &first[..]),
            (SubscriptionId(2), &second[..]),
        ]);
        let shown: Vec<(i16, Vec<(i64, i64)>)> = years
            .iter()
            .map(|year| {
                (
                    year.year,
                    year.issues
                        .iter()
                        .map(|(subscription, issue)| (subscription.0, issue.id.0))
                        .collect(),
                )
            })
            .collect();
        // Same date in 2025: the planned date of issue 2 files it beside issue 10, and the
        // lower subscription comes first.
        assert_eq!(
            shown,
            [(2025, vec![(1, 2), (2, 10)]), (2024, vec![(1, 1), (2, 11)])]
        );
    }
}
