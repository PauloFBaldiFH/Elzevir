// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's issues on SQLite: changing and adding them, and the received and
//! missing lists (docs/specs/serials/receiving.md, items 4 to 12).

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::serial_issues::{
    Issue, IssueChange, IssueCommand, IssueId, IssueOutput, IssueReasons, IssueRefusal,
    IssuesError, SerialIssues,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::serial::frequency::{Count, FrequencyRule};
use elzevir_domain::serial::numbering::NumberingPattern;
use elzevir_domain::serial::prediction::Schedule;
use elzevir_domain::serial::receiving::{
    HistoryLists, IssueEdit, IssueState, MAX_SKIPPED, Standing, makes_next, next_expected,
};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::serial_settings::numbering_pattern;
use crate::subscription_reads::{frequency_rule, read_subscription};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: IssueRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Issues(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn invalid(column: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, "serial_issues".to_owned(), Type::Text)
}

/// Applies an issue command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &IssueCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        IssueCommand::Change {
            subscription,
            changes,
            skipped,
            carry_notes,
        } => {
            let receiving = Receiving::open(connection, *subscription)?;
            let next = receiving.change(changes, *skipped, *carry_notes)?;
            IssueOutput::Changed { next }
        }
        IssueCommand::Add { subscription, edit } => {
            let receiving = Receiving::open(connection, *subscription)?;
            IssueOutput::Added {
                id: receiving.add(edit)?,
            }
        }
    };
    Ok(WriteOutput::Issues(output))
}

/// What receiving reads of a subscription: its prediction and numbering pattern.
struct Receiving<'c> {
    connection: &'c Connection,
    id: SubscriptionId,
    schedule: Schedule,
    pattern: NumberingPattern,
}

/// An issue's state and version as stored.
struct Current {
    state: IssueState,
    row_version: i64,
}

impl<'c> Receiving<'c> {
    /// The subscription `id`, refused when unknown or closed (item 17).
    fn open(connection: &'c Connection, id: SubscriptionId) -> Result<Self, Failed> {
        let subscription = read_subscription(connection, id)
            .map_err(storage)?
            .ok_or_else(|| refused(IssueRefusal::UnknownSubscription))?;
        if subscription.closed {
            return Err(refused(IssueRefusal::Closed));
        }
        let draft = &subscription.draft;
        // The subscription's foreign keys keep its frequency and pattern.
        let (rule, _) = frequency_rule(connection, draft.frequency)
            .map_err(storage)?
            .ok_or_else(|| storage(rusqlite::Error::QueryReturnedNoRows))?;
        let pattern = numbering_pattern(connection, draft.pattern)
            .map_err(storage)?
            .ok_or_else(|| storage(rusqlite::Error::QueryReturnedNoRows))?;
        Ok(Self {
            connection,
            id,
            schedule: draft.terms.schedule(rule),
            pattern,
        })
    }

    /// Whether the frequency predicts dates (item 5.3).
    fn dated(&self) -> bool {
        self.schedule.rule != FrequencyRule::Irregular
    }

    fn expected_exists(&self) -> Result<bool, Failed> {
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM serial_issues
                     WHERE subscription_id = ?1 AND status = 'expected')",
                [self.id.0],
                |row| row.get(0),
            )
            .map_err(storage)
    }

    /// The state and version of `issue`, refused when it is not one of the subscription's.
    fn current(&self, issue: IssueId) -> Result<Current, Failed> {
        let row: Option<(String, i64)> = self
            .connection
            .query_row(
                "SELECT status, row_version FROM serial_issues
                 WHERE id = ?1 AND subscription_id = ?2",
                params![issue.0, self.id.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(storage)?;
        let (status, row_version) =
            row.ok_or_else(|| refused(IssueRefusal::UnknownIssue(issue)))?;
        let state = IssueState::from_name(&status).ok_or_else(|| storage(invalid(0)))?;
        Ok(Current { state, row_version })
    }

    /// Checks the whole change before any of it is written (items 5 and 6): every issue
    /// is the subscription's, unchanged and listed once, one issue at most is expected,
    /// and every edit the domain refuses is reported at once.
    fn check(&self, changes: &[IssueChange], skipped: u8) -> Result<Vec<Current>, Failed> {
        if changes.is_empty() {
            return Err(refused(IssueRefusal::Empty));
        }
        if skipped > MAX_SKIPPED {
            return Err(refused(IssueRefusal::TooManySkipped));
        }
        let mut seen = BTreeSet::new();
        let mut currents = Vec::with_capacity(changes.len());
        for change in changes {
            if !seen.insert(change.issue) {
                return Err(refused(IssueRefusal::Repeated(change.issue)));
            }
            let current = self.current(change.issue)?;
            if current.row_version != change.row_version {
                return Err(refused(IssueRefusal::Stale(change.issue)));
            }
            currents.push(current);
        }
        // An expected issue that leaves that state is always replaced by the next one,
        // so once one exists, another issue may not become expected later in the change.
        let mut expected = self.expected_exists()?;
        let mut invalid = Vec::new();
        for (change, current) in changes.iter().zip(&currents) {
            let becomes_expected = change.edit.state == IssueState::Expected;
            if current.state != IssueState::Expected && becomes_expected {
                if expected {
                    return Err(refused(IssueRefusal::AnotherExpected(Some(change.issue))));
                }
                expected = true;
            }
            let reasons = change.edit.refusals(current.state, self.dated());
            if !reasons.is_empty() {
                invalid.push(IssueReasons {
                    issue: Some(change.issue),
                    reasons,
                });
            }
        }
        if invalid.is_empty() {
            Ok(currents)
        } else {
            Err(refused(IssueRefusal::Invalid(invalid)))
        }
    }

    /// `ModSerialStatus` for each issue in order (items 6 to 11); returns the expected
    /// issue the change created, if any.
    ///
    /// Koha: `C4::Serials::ModSerialStatus`
    fn change(
        &self,
        changes: &[IssueChange],
        skipped: u8,
        carry_notes: bool,
    ) -> Result<Option<IssueId>, Failed> {
        let currents = self.check(changes, skipped)?;
        let mut lists = self.lists()?;
        let mut next = None;
        for (change, current) in changes.iter().zip(currents) {
            let edit = &change.edit;
            self.write_issue(change.issue, edit)?;
            lists = lists.after_change(&edit.number, current.state, edit.state);
            // The expected issue is the only one (the unique index), so no other is.
            if makes_next(current.state, edit.state, false) {
                let note = if carry_notes {
                    edit.note.as_deref()
                } else {
                    None
                };
                next = Some(self.add_next(edit.published, skipped, note)?);
            }
        }
        self.write_lists(&lists)?;
        Ok(next)
    }

    /// `NewIssue` for an issue the subscription did not expect (item 12): it takes the
    /// counters' values where the subscription stands.
    ///
    /// Koha: `C4::Serials::NewIssue`
    fn add(&self, edit: &IssueEdit) -> Result<IssueId, Failed> {
        if edit.state == IssueState::Expected && self.expected_exists()? {
            return Err(refused(IssueRefusal::AnotherExpected(None)));
        }
        // A new issue is not the expected one: every state is offered and no published
        // date is needed to predict from it.
        let reasons = edit.refusals(IssueState::Arrived, self.dated());
        if !reasons.is_empty() {
            return Err(refused(IssueRefusal::Invalid(vec![IssueReasons {
                issue: None,
                reasons,
            }])));
        }
        let standing = self.standing()?;
        let id = self
            .connection
            .query_row(
                "INSERT INTO serial_issues (subscription_id, status, planned, published,
                     in_unit, value_x, value_y, value_z, number, published_on, note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 RETURNING id",
                params![
                    self.id.0,
                    edit.state.as_str(),
                    edit.planned.map(|date| date.to_string()),
                    edit.published.map(|date| date.to_string()),
                    standing.in_unit.get(),
                    standing.values[0],
                    standing.values[1],
                    standing.values[2],
                    edit.number,
                    edit.published_on,
                    edit.note,
                ],
                |row| row.get(0),
            )
            .map_err(storage)?;
        let lists = self.lists()?.after_new_issue(&edit.number, edit.state);
        self.write_lists(&lists)?;
        Ok(IssueId(id))
    }

    /// Writes what staff sent for `issue` (item 7), its number as typed.
    fn write_issue(&self, issue: IssueId, edit: &IssueEdit) -> Result<(), Failed> {
        self.connection
            .execute(
                "UPDATE serial_issues SET number = ?2, planned = ?3, published = ?4,
                     published_on = ?5, status = ?6, note = ?7, row_version = row_version + 1
                 WHERE id = ?1",
                params![
                    issue.0,
                    edit.number,
                    edit.planned.map(|date| date.to_string()),
                    edit.published.map(|date| date.to_string()),
                    edit.published_on,
                    edit.state.as_str(),
                    edit.note,
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// Where the subscription stands now, with no published date.
    fn standing(&self) -> Result<Standing, Failed> {
        self.connection
            .query_row(
                "SELECT in_unit, value_x, value_y, value_z, inner_x, inner_y, inner_z
                 FROM subscriptions WHERE id = ?1",
                [self.id.0],
                |row| {
                    Ok(Standing {
                        published: None,
                        in_unit: Count::new(row.get(0)?).ok_or_else(|| invalid(0))?,
                        values: [row.get(1)?, row.get(2)?, row.get(3)?],
                        inner: [row.get(4)?, row.get(5)?, row.get(6)?],
                    })
                },
            )
            .map_err(storage)
    }

    /// The next expected issue after an expected issue published on `published` (item
    /// 8): the subscription keeps the counters' new values, and its version moves so that
    /// an edit form read before cannot put the old ones back.
    fn add_next(
        &self,
        published: Option<Date>,
        skipped: u8,
        note: Option<&str>,
    ) -> Result<IssueId, Failed> {
        let standing = Standing {
            published,
            ..self.standing()?
        };
        let next = next_expected(&self.schedule, &self.pattern, standing, skipped);
        let [value_x, value_y, value_z] = next.values;
        let [inner_x, inner_y, inner_z] = next.inner;
        let in_unit = next.in_unit.get();
        self.connection
            .execute(
                "UPDATE subscriptions SET value_x = ?2, value_y = ?3, value_z = ?4,
                     inner_x = ?5, inner_y = ?6, inner_z = ?7, in_unit = ?8,
                     row_version = row_version + 1
                 WHERE id = ?1",
                params![
                    self.id.0, value_x, value_y, value_z, inner_x, inner_y, inner_z, in_unit
                ],
            )
            .map_err(storage)?;
        let date = next.published.map(|date| date.to_string());
        let id = self
            .connection
            .query_row(
                "INSERT INTO serial_issues (subscription_id, status, planned, published,
                     in_unit, value_x, value_y, value_z, note)
                 VALUES (?1, 'expected', ?2, ?2, ?3, ?4, ?5, ?6, ?7)
                 RETURNING id",
                params![self.id.0, date, in_unit, value_x, value_y, value_z, note],
                |row| row.get(0),
            )
            .map_err(storage)?;
        Ok(IssueId(id))
    }

    fn lists(&self) -> Result<HistoryLists, Failed> {
        read_lists(self.connection, self.id).map_err(storage)
    }

    fn write_lists(&self, lists: &HistoryLists) -> Result<(), Failed> {
        self.connection
            .execute(
                "INSERT INTO subscription_history (subscription_id, received, missing)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT (subscription_id) DO UPDATE
                     SET received = excluded.received, missing = excluded.missing",
                params![self.id.0, lists.received, lists.missing],
            )
            .map_err(storage)?;
        Ok(())
    }
}

/// The received and missing lists of `subscription`, empty when none was kept.
fn read_lists(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<HistoryLists> {
    Ok(connection
        .query_row(
            "SELECT received, missing FROM subscription_history WHERE subscription_id = ?1",
            [subscription.0],
            |row| {
                Ok(HistoryLists {
                    received: row.get(0)?,
                    missing: row.get(1)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn optional_date(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Date>> {
    row.get::<_, Option<String>>(column)?
        .map(|text| text.parse().map_err(|_| invalid(column)))
        .transpose()
}

fn issue(row: &Row<'_>) -> rusqlite::Result<Issue> {
    Ok(Issue {
        id: IssueId(row.get(0)?),
        state: IssueState::from_name(&row.get::<_, String>(1)?).ok_or_else(|| invalid(1))?,
        planned: optional_date(row, 2)?,
        published: optional_date(row, 3)?,
        in_unit: Count::new(row.get(4)?).ok_or_else(|| invalid(4))?,
        values: [row.get(5)?, row.get(6)?, row.get(7)?],
        number: row.get(8)?,
        published_on: row.get(9)?,
        note: row.get(10)?,
        row_version: row.get(11)?,
    })
}

/// The issues of `subscription`, newest first.
fn read_issues(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Vec<Issue>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, status, planned, published, in_unit, value_x, value_y, value_z, number,
                published_on, note, row_version
         FROM serial_issues WHERE subscription_id = ?1
         ORDER BY coalesce(published, planned) IS NOT NULL, coalesce(published, planned) DESC,
                  id DESC",
    )?;
    statement.query_map([subscription.0], issue)?.collect()
}

fn unavailable(error: &impl std::fmt::Display) -> IssuesError {
    IssuesError::Unavailable(error.to_string())
}

impl SerialIssues for ElzevirStore {
    fn issues(&self, subscription: SubscriptionId) -> Result<Vec<Issue>, IssuesError> {
        self.readers()
            .read(|connection| read_issues(connection, subscription))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn history(&self, subscription: SubscriptionId) -> Result<HistoryLists, IssuesError> {
        self.readers()
            .read(|connection| read_lists(connection, subscription))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(&self, actor: StaffId, command: IssueCommand) -> Result<IssueOutput, IssuesError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Issues(command))
            .map_err(|error| match error {
                SubmitError::Busy => IssuesError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Issues(output)) => Ok(output),
            Ok(_) => Err(IssuesError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Issues(refusal))) => {
                Err(IssuesError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
