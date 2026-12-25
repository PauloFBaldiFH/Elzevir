// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbers of the manager's page (docs/specs/operations/reports.md, "Manager's page"):
//! those the product brings, and which saved reports a library can pin beside them.

use elzevir_domain::acquisitions::totals::FundValues;
use jiff::civil::Date;

use super::compiler::{Access, Filled, compile};
use super::definition::{Checked, open};
use super::ready::written;
use crate::staff::Permission;

/// Reports a library can pin.
pub const MAX_PINS: u8 = 12;

/// A number the product brings: the total of a report by something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Followed {
    /// Items not withdrawn.
    Items,
    /// Instances.
    Titles,
    /// Checkouts since the first day of the month.
    Checkouts,
    /// Loans not returned.
    Loans,
    /// Open loans past due.
    Overdue,
    /// Active holds.
    Holds,
    /// Active holds waiting for their patron.
    Pickups,
    /// Patrons not anonymized.
    Patrons,
    /// What is left to pay of the debits.
    Owed,
}

/// A summary by one group with the total of one measure.
macro_rules! totalled {
    ($entity:literal by $group:literal, $measure:literal of $field:literal as $title:literal $(, $filter:literal)?) => {
        concat!(
            r#"{"version": 2, "entity": ""#, $entity,
            r#"", "show": {"summary": {"groups": [{"field": ""#, $group,
            r#""}], "measures": [{"of": {""#, $measure, r#"": ""#, $field,
            r#""}, "title": ""#, $title, r#""}], "totals": true}}"#,
            $(r#", "filter": "#, $filter,)?
            "}"
        )
    };
}

impl Followed {
    /// Every one, in the order of the page.
    pub const ALL: [Self; 9] = [
        Self::Items,
        Self::Titles,
        Self::Checkouts,
        Self::Loans,
        Self::Overdue,
        Self::Holds,
        Self::Pickups,
        Self::Patrons,
        Self::Owed,
    ];

    /// The key of its title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Items => "report-panel-items",
            Self::Titles => "report-panel-titles",
            Self::Checkouts => "report-panel-checkouts",
            Self::Loans => "report-panel-loans",
            Self::Overdue => "report-panel-overdue",
            Self::Holds => "report-panel-holds",
            Self::Pickups => "report-panel-pickups",
            Self::Patrons => "report-panel-patrons",
            Self::Owed => "report-panel-owed",
        }
    }

    /// Its definition, of version 2, which asks nothing. Each title in it is the key of an
    /// interface text, for [`Self::written`] to replace.
    #[must_use]
    pub const fn definition(self) -> &'static str {
        match self {
            Self::Items => totalled!(
                "item" by "home_branch.name", "count" of "id" as "report-panel-count-items",
                r#"{"where": {"field": "withdrawn", "is": "no"}}"#
            ),
            Self::Titles => {
                totalled!("instance" by "content", "count" of "id" as "report-panel-count-titles")
            }
            // A movement has no number of its own; each has its kind.
            Self::Checkouts => totalled!(
                "movement" by "branch.name", "count" of "kind" as "report-panel-count-checkouts",
                r#"{"all": [
                    {"where": {"field": "kind", "is": {"equal": {"number": 1}}}},
                    {"where": {"field": "happened_on", "is": {"at_least": {"month": 0}}}}
                ]}"#
            ),
            Self::Loans => totalled!(
                "loan" by "branch.name", "count" of "id" as "report-panel-count-loans",
                r#"{"where": {"field": "open", "is": "yes"}}"#
            ),
            Self::Overdue => totalled!(
                "loan" by "branch.name", "count" of "id" as "report-panel-count-loans",
                r#"{"all": [
                    {"where": {"field": "open", "is": "yes"}},
                    {"where": {"field": "overdue", "is": "yes"}}
                ]}"#
            ),
            Self::Holds => totalled!(
                "hold" by "pickup_branch.name", "count" of "id" as "report-panel-count-holds",
                r#"{"where": {"field": "active", "is": "yes"}}"#
            ),
            Self::Pickups => totalled!(
                "hold" by "pickup_branch.name", "count" of "id" as "report-panel-count-holds",
                r#"{"all": [
                    {"where": {"field": "active", "is": "yes"}},
                    {"where": {"field": "standing", "is": {"equal": {"number": 4}}}}
                ]}"#
            ),
            Self::Patrons => totalled!(
                "patron" by "category", "count" of "id" as "report-panel-count-patrons",
                r#"{"where": {"field": "anonymized", "is": "no"}}"#
            ),
            Self::Owed => totalled!(
                "account_line" by "branch.name", "sum" of "owed" as "report-panel-count-owed",
                r#"{"where": {"field": "owed", "is": {"more": {"amount": 0}}}}"#
            ),
        }
    }

    /// Its definition with its titles in the words of an operator.
    ///
    /// # Errors
    /// Returns an error if the definition is not JSON, which a test makes sure of.
    pub fn written(self, word: impl Fn(&str) -> String) -> serde_json::Result<String> {
        written(self.definition(), word)
    }
}

/// Why the page cannot show a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unfit {
    /// It is a statement, or runs only in the form of before.
    #[error("the report is not one of blocks that the report engine runs")]
    NotBlocks,
    /// Nobody is there to answer.
    #[error("the report asks something each time it runs")]
    Asks,
    /// It reads a personal field of a patron.
    #[error("the report reads personal data of a patron")]
    Personal,
}

/// The report of a definition of blocks, when the page can show what it comes to.
///
/// # Errors
/// Returns why it cannot.
pub fn fits(definition: &str) -> Result<Checked, Unfit> {
    let report = open(definition).map_err(|_| Unfit::NotBlocks)?;
    if report.questions().next().is_some() {
        return Err(Unfit::Asks);
    }
    // Which fields it reads depends on neither the day nor the sums of the library, and an
    // account that may see everything is refused nothing.
    let filled = Filled {
        report: &report,
        answers: &[],
        today: Date::constant(2000, 1, 1),
        funds: FundValues::default(),
    };
    let access = Access {
        branches: &[],
        permissions: &Permission::ALL.iter().copied().collect(),
        funds: &[],
    };
    let query = compile(filled, access).map_err(|_| Unfit::NotBlocks)?;
    if !query.personal().is_empty() {
        return Err(Unfit::Personal);
    }
    Ok(report)
}

/// A report pinned to the page, at the revision that was pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinned {
    /// The report.
    pub report_id: i64,
    /// Its title now.
    pub name: String,
    /// The definition of that revision.
    pub definition: String,
    /// Whether that is still the last revision.
    pub last: bool,
}

/// A report of the institution that can be pinned, at its current revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// The report.
    pub report_id: i64,
    /// Its current revision.
    pub revision: i64,
    /// Its title.
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_number_is_a_report_the_page_can_show() {
        for followed in Followed::ALL {
            let written = followed.written(|key| format!("<{key}>")).unwrap();
            assert_eq!(fits(&written).err(), None, "{followed:?}");
            assert_eq!(written.matches("\"title\":\"<").count(), 1);
        }
    }

    #[test]
    fn what_asks_or_reads_a_patron_does_not_fit() {
        let of = |entity: &str, rest: &str| {
            fits(&format!(
                r#"{{"version": 2, "entity": "{entity}", {rest}}}"#
            ))
            .err()
        };
        let rows = r#""show": {"rows": {"columns": [{"field": "id"}]}}"#;
        assert_eq!(of("patron", rows), None);
        let asks = format!(
            r#"{rows}, "questions": [{{"name": "since"}}],
               "filter": {{"where": {{"field": "enrolled_on", "is": {{"less": {{"question": "since"}}}}}}}}"#
        );
        assert_eq!(of("patron", &asks), Some(Unfit::Asks));
        // Shown, only looked at, and by way of a loan.
        let named = r#""show": {"rows": {"columns": [{"field": "name"}]}}"#;
        assert_eq!(of("patron", named), Some(Unfit::Personal));
        let looked =
            format!(r#"{rows}, "filter": {{"where": {{"field": "email", "is": "missing"}}}}"#);
        assert_eq!(of("patron", &looked), Some(Unfit::Personal));
        let by_patron = r#""show": {"summary": {"groups": [{"field": "patron.name"}],
            "measures": [{"of": {"count": "id"}}]}}"#;
        assert_eq!(of("loan", by_patron), Some(Unfit::Personal));
        let across = r#""show": {"summary": {"groups": [{"field": "open"}],
            "across": "patron.surname", "measures": [{"of": {"count": "id"}}]}}"#;
        assert_eq!(of("loan", across), Some(Unfit::Personal));
        assert_eq!(fits("SELECT 1").err(), Some(Unfit::NotBlocks));
    }
}
