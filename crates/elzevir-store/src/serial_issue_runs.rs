// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting issues from the list of issues and "generate next"
//! (docs/specs/serials/receiving.md, items 13, 15 and 16).

use elzevir_app::serial_issues::{Generate, Issue, IssueId, IssueRead, IssueRefusal};
use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::names::Numbering;
use elzevir_domain::serial::numbering::NumberingPattern;
use elzevir_domain::serial::prediction::has_expired;
use elzevir_domain::serial::receiving::{
    HistoryLists, IssueState, MAX_SKIPPED, Standing, next_expected,
};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{OptionalExtension, params};

use crate::serial_alert_queue::{self, ArrivedIssue};

use super::{Failed, ISSUE_COLUMNS, Receiving, issue, refused, storage};

/// What a "generate next" asks for.
pub(super) struct GenerateRun<'a> {
    pub(super) generate: Generate,
    pub(super) skipped: u8,
    pub(super) carry_notes: bool,
    pub(super) today: Date,
    pub(super) planned_today: bool,
    pub(super) numbering: &'a Numbering,
    /// When the run is made; without it no alert is queued.
    pub(super) at: Option<&'a Zoned>,
}

impl Receiving<'_> {
    /// Issue `id` of the subscription, if it exists.
    pub(super) fn stored(&self, id: IssueId) -> Result<Issue, Failed> {
        self.connection
            .query_row(
                &format!("{ISSUE_COLUMNS} WHERE id = ?1 AND subscription_id = ?2"),
                params![id.0, self.id.0],
                issue,
            )
            .optional()
            .map_err(storage)?
            .ok_or_else(|| refused(IssueRefusal::UnknownIssue(id)))
    }

    /// The expected issue, if any.
    pub(super) fn expected(&self) -> Result<Option<Issue>, Failed> {
        self.connection
            .query_row(
                &format!("{ISSUE_COLUMNS} WHERE subscription_id = ?1 AND status = 'expected'"),
                [self.id.0],
                issue,
            )
            .optional()
            .map_err(storage)
    }

    /// The issue with the latest published date, one without a date last, as `MySQL` sorts
    /// Koha's `ORDER BY publisheddate DESC`.
    ///
    /// Koha: `C4::Serials::GetNextExpected` (with no expected issue)
    fn latest(&self) -> Result<Option<Issue>, Failed> {
        self.connection
            .query_row(
                &format!(
                    "{ISSUE_COLUMNS} WHERE subscription_id = ?1
                     ORDER BY published IS NULL, published DESC, id LIMIT 1"
                ),
                [self.id.0],
                issue,
            )
            .optional()
            .map_err(storage)
    }

    /// The number of `issue` as the list of issues shows it: as typed, or the pattern's
    /// for its values on its date (the first issue's date for an issue without one).
    pub(super) fn number_of(
        &self,
        issue: &Issue,
        shown: &NumberingPattern,
        numbering: &Numbering,
    ) -> String {
        issue.number.clone().unwrap_or_else(|| {
            let on = issue
                .published
                .or(issue.planned)
                .unwrap_or(self.schedule.first_issue);
            shown.render(issue.values, on, &numbering.names)
        })
    }

    /// Deletes `issues` from the list of issues, each as Koha's state 6 with its stored
    /// fields and no note (item 13); returns the expected issue that replaced a deleted
    /// one.
    ///
    /// Koha: `serials/serials-collection.pl` (`cud-delete_confirmed`), `ModSerialStatus`,
    /// `DelIssue`
    pub(super) fn delete(
        &self,
        issues: &[IssueRead],
        numbering: &Numbering,
    ) -> Result<Option<IssueId>, Failed> {
        self.currents(issues.iter().copied())?;
        let shown = numbering.pattern(&self.pattern);
        let mut lists = self.lists()?;
        let mut next = None;
        for read in issues {
            let stored = self.stored(read.issue)?;
            self.remove(stored.id)?;
            lists = lists.after_delete(&self.number_of(&stored, &shown, numbering));
            if stored.state == IssueState::Expected {
                next = Some(self.add_next(stored.published, 0, None)?);
            }
        }
        self.write_lists(&lists)?;
        Ok(next)
    }

    /// "Generate next" (items 15 and 16); returns the expected issue it leaves.
    ///
    /// Koha: `serials/serials-collection.pl` (`cud-gennext`)
    pub(super) fn generate(&self, run: &GenerateRun<'_>) -> Result<IssueId, Failed> {
        if run.skipped > MAX_SKIPPED {
            return Err(refused(IssueRefusal::TooManySkipped));
        }
        let (state, count) = match run.generate {
            Generate::Late => (IssueState::Late, 1),
            Generate::Arrived(count) if (1..=MAX_SKIPPED).contains(&count) => {
                (IssueState::Arrived, count)
            }
            Generate::Arrived(_) => return Err(refused(IssueRefusal::BadCount)),
        };
        let shown = run.numbering.pattern(&self.pattern);
        let mut lists = self.lists()?;
        let mut next = self.step(state, &shown, run, &mut lists)?;
        for _ in 1..count {
            if self.expired()? {
                break;
            }
            next = self.step(state, &shown, run, &mut lists)?;
        }
        self.write_lists(&lists)?;
        Ok(next)
    }

    /// One turn of "generate next": the expected issue takes `state`, or, with none, the
    /// next one is made after the latest issue.
    fn step(
        &self,
        state: IssueState,
        shown: &NumberingPattern,
        run: &GenerateRun<'_>,
        lists: &mut HistoryLists,
    ) -> Result<IssueId, Failed> {
        let Some(expected) = self.expected()? else {
            return self.after_latest(run);
        };
        let number = self.number_of(&expected, shown, run.numbering);
        *lists = std::mem::take(lists).after_change(&number, IssueState::Expected, state);
        let next = self.mark(&expected, state, run)?;
        // `cud-gennext` calls `ModSerialStatus`, which sends the alerts of an arrival
        // (history-and-alerts.md, item 26).
        if state == IssueState::Arrived
            && let Some(at) = run.at
        {
            let issue = ArrivedIssue {
                number: &number,
                published: expected.published,
            };
            serial_alert_queue::queue(self.connection, self.id, &issue, at).map_err(storage)?;
        }
        Ok(next)
    }

    /// Gives the expected issue `state`, planned today when asked, and makes the next one
    /// with its note when notes are carried (item 15).
    ///
    /// Koha: `C4::Serials::ModSerialStatus`, called by `cud-gennext`
    pub(super) fn mark(
        &self,
        expected: &Issue,
        state: IssueState,
        run: &GenerateRun<'_>,
    ) -> Result<IssueId, Failed> {
        let planned = if run.planned_today {
            Some(run.today)
        } else {
            expected.planned
        };
        self.connection
            .execute(
                "UPDATE serial_issues SET status = ?2, planned = ?3,
                     row_version = row_version + 1
                 WHERE id = ?1",
                params![
                    expected.id.0,
                    state.as_str(),
                    planned.map(|date| date.to_string())
                ],
            )
            .map_err(storage)?;
        let note = expected.note.as_deref().filter(|_| run.carry_notes);
        self.add_next(expected.published, run.skipped, note)
    }

    /// With no expected issue, the next one after the latest issue, from where the
    /// counters stand and without changing any issue; with no issue at all, the first
    /// expected issue (item 16).
    fn after_latest(&self, run: &GenerateRun<'_>) -> Result<IssueId, Failed> {
        let standing = self.standing()?;
        let Some(latest) = self.latest()? else {
            // The first issue, numbered where the counters stand (subscriptions.md, item
            // 13); Koha would count from today instead.
            let first = Standing {
                published: Some(self.schedule.first_issue),
                in_unit: Count::ONE,
                ..standing
            };
            return self.add_expected(first, first.published, None);
        };
        // Koha: `GetNextExpected` dates an issue without a date today.
        let from = Standing {
            published: Some(latest.published.unwrap_or(run.today)),
            ..standing
        };
        let next = next_expected(&self.schedule, &self.pattern, from, run.skipped);
        let planned = if run.planned_today {
            Some(run.today)
        } else {
            next.published
        };
        self.add_expected(next, planned, None)
    }

    /// Whether "generate next" stops (item 15): the latest planned date has reached the
    /// end date, or, as Koha's check fails without one, the subscription has no end date;
    /// never for an irregular frequency or before any issue is planned.
    ///
    /// Koha: `C4::Serials::HasSubscriptionExpired`
    fn expired(&self) -> Result<bool, Failed> {
        if !self.dated() {
            return Ok(false);
        }
        let latest: Option<String> = self
            .connection
            .query_row(
                "SELECT max(planned) FROM serial_issues WHERE subscription_id = ?1",
                [self.id.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        let Some(latest) = latest.and_then(|text| text.parse::<Date>().ok()) else {
            return Ok(false);
        };
        Ok(self
            .end_date
            .is_none_or(|end| has_expired(Some(latest), end)))
    }
}
