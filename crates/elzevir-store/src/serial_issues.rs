// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's issues on SQLite: changing and adding them, and the received and
//! missing lists (docs/specs/serials/receiving.md, items 4 to 12).

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::cords::ItemName;
use elzevir_app::serial_issues::{
    Issue, IssueAction, IssueChange, IssueCommand, IssueId, IssueOutput, IssueRead, IssueReasons,
    IssueRefusal, IssuesError, SerialIssues,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::{InstanceId, ItemId, PolicyId};
use elzevir_domain::serial::frequency::{Count, FrequencyRule};
use elzevir_domain::serial::numbering::NumberingPattern;
use elzevir_domain::serial::prediction::Schedule;
use elzevir_domain::serial::receiving::{
    ChangeRefusal, HistoryLists, IssueEdit, IssueState, MAX_SKIPPED, Standing, makes_next,
    next_expected,
};
use elzevir_domain::serial::subscription::MAX_NOTE_CHARS;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::catalog::record_changed;
use crate::item_deletion;
use crate::serial_alert_queue::{self, ArrivedIssue};
use crate::serial_item_making;
use crate::serial_settings::numbering_pattern;
use crate::subscription_reads::{frequency_rule, read_subscription};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

pub(crate) fn refused(refusal: IssueRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Issues(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn storage_error(error: StoreError) -> Failed {
    error.into()
}

fn invalid(column: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, "serial_issues".to_owned(), Type::Text)
}

/// The Items of `issues` of `subscription`, issue by issue in the order listed, each
/// issue's in the order they were made.
fn issue_items(
    connection: &Connection,
    subscription: SubscriptionId,
    issues: &[IssueRead],
) -> rusqlite::Result<Vec<ItemId>> {
    let mut statement = connection.prepare_cached(
        "SELECT l.item_id FROM serial_items l
         JOIN serial_issues i ON i.id = l.issue_id
         WHERE l.issue_id = ?1 AND i.subscription_id = ?2
         ORDER BY l.item_id",
    )?;
    let mut items = Vec::new();
    for read in issues {
        let rows = statement.query_map(params![read.issue.0, subscription.0], |row| {
            row.get(0).map(ItemId)
        })?;
        for item in rows {
            items.push(item?);
        }
    }
    Ok(items)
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
            added,
            items,
            at,
        } => {
            let receiving = Receiving::open(connection, *subscription)?;
            let run = ChangeRun {
                changes,
                skipped: *skipped,
                carry_notes: *carry_notes,
                added: added.as_ref(),
                previous_loanable: items.previous_loanable,
                at: at.as_ref(),
            };
            let (next, touched) = receiving.change(&run)?;
            let arriving =
                serial_item_making::arriving(connection, items, changes, added.as_ref())?;
            // Koha's form creates its new issue after the listed ones (`serials-edit.pl`).
            let added = added.as_ref().map(|edit| receiving.add(edit)).transpose()?;
            for instance in touched {
                record_changed(tx, instance).map_err(storage_error)?;
            }
            // Koha makes the Items once every issue is written.
            let items = serial_item_making::make(
                tx,
                receiving.instance,
                &arriving,
                added,
                items.auto_barcode,
            )?;
            IssueOutput::Changed { next, added, items }
        }
        IssueCommand::Add { subscription, edit } => {
            let receiving = Receiving::open(connection, *subscription)?;
            IssueOutput::Added {
                id: receiving.add(edit)?,
            }
        }
        IssueCommand::Delete {
            subscription,
            issues,
            numbering,
            with_items,
        } => {
            let receiving = Receiving::open(connection, *subscription)?;
            // Koha deletes the Items before the issues (`serials-collection.pl`); an
            // Item kept loses its link when its issue goes (item 14).
            let items = if *with_items {
                let listed = issue_items(connection, *subscription, issues).map_err(storage)?;
                item_deletion::delete_each(tx, &listed)?
            } else {
                Vec::new()
            };
            IssueOutput::Deleted {
                next: receiving.delete(issues, numbering)?,
                items,
            }
        }
        IssueCommand::Generate {
            subscription,
            generate,
            skipped,
            carry_notes,
            today,
            planned_today,
            numbering,
            at,
        } => {
            let receiving = Receiving::open(connection, *subscription)?;
            let run = GenerateRun {
                generate: *generate,
                skipped: *skipped,
                carry_notes: *carry_notes,
                today: *today,
                planned_today: *planned_today,
                numbering,
                at: at.as_ref(),
            };
            IssueOutput::Generated {
                next: receiving.generate(&run)?,
            }
        }
        IssueCommand::MarkLate {
            today,
            carry_notes,
            numbering,
        } => IssueOutput::MarkedLate(late::mark_late(
            connection,
            (*today, *carry_notes),
            numbering,
        )?),
        IssueCommand::Claim(record) => IssueOutput::Claimed(claims::record(connection, record)?),
        IssueCommand::MigrateKoha(issues) => {
            IssueOutput::Switched(koha::migrate(connection, issues)?)
        }
    };
    Ok(WriteOutput::Issues(output))
}

/// What one change of issues asks (items 4 to 12 and 23).
struct ChangeRun<'a> {
    changes: &'a [IssueChange],
    skipped: u8,
    carry_notes: bool,
    added: Option<&'a IssueEdit>,
    previous_loanable: bool,
    /// When the change is made; without it no alert is queued.
    at: Option<&'a Zoned>,
}

/// What receiving reads of a subscription: its prediction and numbering pattern.
struct Receiving<'c> {
    connection: &'c Connection,
    id: SubscriptionId,
    instance: InstanceId,
    previous_policy: Option<PolicyId>,
    schedule: Schedule,
    pattern: NumberingPattern,
    end_date: Option<Date>,
    /// Whether staff keep the lists by hand (history-and-alerts.md, item 3).
    manual_history: bool,
}

/// An issue's state and version as stored.
struct Current {
    state: IssueState,
    row_version: i64,
    number: Option<String>,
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
            instance: draft.instance,
            previous_policy: draft.previous_policy,
            schedule: draft.terms.schedule(rule),
            pattern,
            end_date: subscription.end_date,
            manual_history: draft.history.manual,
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
        let row: Option<(String, i64, Option<String>)> = self
            .connection
            .query_row(
                "SELECT status, row_version, number FROM serial_issues
                 WHERE id = ?1 AND subscription_id = ?2",
                params![issue.0, self.id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(storage)?;
        let (status, row_version, number) =
            row.ok_or_else(|| refused(IssueRefusal::UnknownIssue(issue)))?;
        let state = IssueState::from_name(&status).ok_or_else(|| storage(invalid(0)))?;
        Ok(Current {
            state,
            row_version,
            number,
        })
    }

    /// Checks the whole change before any of it is written (items 5 and 6): every issue
    /// is the subscription's, unchanged and listed once, one issue at most is expected,
    /// and every edit the domain refuses is reported at once.
    fn check(
        &self,
        changes: &[IssueChange],
        skipped: u8,
        added: Option<&IssueEdit>,
    ) -> Result<Vec<Current>, Failed> {
        if skipped > MAX_SKIPPED {
            return Err(refused(IssueRefusal::TooManySkipped));
        }
        let read = changes.iter().map(|change| IssueRead {
            issue: change.issue,
            row_version: change.row_version,
        });
        let currents = if changes.is_empty() && added.is_some() {
            Vec::new()
        } else {
            self.currents(read)?
        };
        // An expected issue that leaves that state is always replaced by the next one,
        // so once one exists, another issue may not become expected later in the change.
        let mut expected = self.expected_exists()?;
        let mut invalid = Vec::new();
        for (change, current) in changes.iter().zip(&currents) {
            let becomes_expected = matches!(
                &change.action,
                IssueAction::Edit(edit) if edit.state == IssueState::Expected
            );
            if current.state != IssueState::Expected && becomes_expected {
                if expected {
                    return Err(refused(IssueRefusal::AnotherExpected(Some(change.issue))));
                }
                expected = true;
            }
            let reasons = self.refusals(&change.action, current.state);
            if !reasons.is_empty() {
                invalid.push(IssueReasons {
                    issue: Some(change.issue),
                    reasons,
                });
            }
        }
        // The added issue's own reasons join the others, so that the form shows them all
        // at once; whether another issue is expected is known once the changes are made.
        if let Some(reasons) = added.map(|edit| self.added_refusals(edit))
            && !reasons.is_empty()
        {
            invalid.push(IssueReasons {
                issue: None,
                reasons,
            });
        }
        if invalid.is_empty() {
            Ok(currents)
        } else {
            Err(refused(IssueRefusal::Invalid(invalid)))
        }
    }

    /// The issues listed, refused when one is not the subscription's, changed since it
    /// was read or listed twice, or when none is listed.
    fn currents(&self, read: impl Iterator<Item = IssueRead>) -> Result<Vec<Current>, Failed> {
        let mut seen = BTreeSet::new();
        let mut currents = Vec::new();
        for IssueRead { issue, row_version } in read {
            if !seen.insert(issue) {
                return Err(refused(IssueRefusal::Repeated(issue)));
            }
            let current = self.current(issue)?;
            if current.row_version != row_version {
                return Err(refused(IssueRefusal::Stale(issue)));
            }
            currents.push(current);
        }
        if currents.is_empty() {
            return Err(refused(IssueRefusal::Empty));
        }
        Ok(currents)
    }

    /// Why the domain refuses `action` on an issue now in `current` (item 5): a deleted
    /// expected issue needs its published date as much as a changed one, and a note it
    /// hands on keeps the note's limit.
    fn refusals(&self, action: &IssueAction, current: IssueState) -> Vec<ChangeRefusal> {
        match action {
            IssueAction::Edit(edit) => edit.refusals(current, self.dated()),
            IssueAction::Delete {
                published, note, ..
            } => {
                let long = note
                    .as_deref()
                    .is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS);
                let undated =
                    self.dated() && current == IssueState::Expected && published.is_none();
                [
                    long.then_some(ChangeRefusal::NoteTooLong),
                    undated.then_some(ChangeRefusal::NoPublishedDate),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
        }
    }

    /// `ModSerialStatus` for each issue in order (items 6 to 11); returns the expected
    /// issue the change created, if any.
    ///
    /// Koha: `C4::Serials::ModSerialStatus`
    fn change(
        &self,
        run: &ChangeRun<'_>,
    ) -> Result<(Option<IssueId>, BTreeSet<InstanceId>), Failed> {
        let currents = self.check(run.changes, run.skipped, run.added)?;
        let mut lists = self.lists()?;
        let mut next = None;
        let mut touched = BTreeSet::new();
        for (change, current) in run.changes.iter().zip(currents) {
            let mut arrived = None;
            let carried = match &change.action {
                IssueAction::Edit(edit) => {
                    self.write_issue(change.issue, edit)?;
                    if let Some(old) = self.corrected(&current, edit)? {
                        lists = lists.renumbered(old, &edit.number);
                    }
                    lists = lists.after_change(&edit.number, current.state, edit.state);
                    // The expected issue is the only one (the unique index), so no
                    // other is.
                    let next = makes_next(current.state, edit.state, false);
                    // Koha sends the alerts only where it makes the next issue, and only
                    // for an arrival (history-and-alerts.md, item 26).
                    if next && edit.state == IssueState::Arrived {
                        arrived = Some(ArrivedIssue {
                            number: &edit.number,
                            published: edit.published,
                        });
                    }
                    next.then_some((edit.published, edit.note.as_deref()))
                }
                IssueAction::Delete {
                    number,
                    published,
                    note,
                } => {
                    self.remove(change.issue)?;
                    lists = lists.after_delete(number);
                    (current.state == IssueState::Expected).then_some((*published, note.as_deref()))
                }
            };
            if let Some((published, note)) = carried {
                let note = note.filter(|_| run.carry_notes);
                next = Some(self.add_next(published, run.skipped, note)?);
            }
            if let (Some(issue), Some(at)) = (arrived, run.at) {
                serial_alert_queue::queue(self.connection, self.id, &issue, at).map_err(storage)?;
            }
            // Koha applies `makePreviousSerialAvailable` after each listed issue is
            // written, before any Item is made (item 23).
            if run.previous_loanable
                && let Some(instance) = serial_item_making::make_previous_loanable(
                    self.connection,
                    self.id.0,
                    self.previous_policy,
                )?
            {
                touched.insert(instance);
            }
        }
        self.write_lists(&lists)?;
        Ok((next, touched))
    }

    /// `NewIssue` for an issue the subscription did not expect (item 12): it takes the
    /// counters' values where the subscription stands.
    ///
    /// Koha: `C4::Serials::NewIssue`
    fn add(&self, edit: &IssueEdit) -> Result<IssueId, Failed> {
        if edit.state == IssueState::Expected && self.expected_exists()? {
            return Err(refused(IssueRefusal::AnotherExpected(None)));
        }
        let reasons = self.added_refusals(edit);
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
        // Koha's `NewIssue` updates the lists whatever `manualhistory` says
        // (history-and-alerts.md, item 3).
        self.store_lists(&lists)?;
        Ok(IssueId(id))
    }

    /// Why the domain refuses an added issue (item 12): it is not the expected one, so
    /// every state is offered and no published date is needed to predict from it.
    fn added_refusals(&self, edit: &IssueEdit) -> Vec<ChangeRefusal> {
        edit.refusals(IssueState::Arrived, self.dated())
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
        self.add_expected(next, next.published, note)
    }

    /// Makes `next` the expected issue, planned on `planned`, and moves the subscription's
    /// counters and version to it.
    fn add_expected(
        &self,
        next: Standing,
        planned: Option<Date>,
        note: Option<&str>,
    ) -> Result<IssueId, Failed> {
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
        let published = next.published.map(|date| date.to_string());
        let planned = planned.map(|date| date.to_string());
        let id = self
            .connection
            .query_row(
                "INSERT INTO serial_issues (subscription_id, status, planned, published,
                     in_unit, value_x, value_y, value_z, note)
                 VALUES (?1, 'expected', ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 RETURNING id",
                params![
                    self.id.0, planned, published, in_unit, value_x, value_y, value_z, note
                ],
                |row| row.get(0),
            )
            .map_err(storage)?;
        Ok(IssueId(id))
    }

    /// The old number of an issue the library has whose number `edit` corrects, unless another
    /// of its issues has that number too (item 9.7).
    fn corrected<'n>(
        &self,
        current: &'n Current,
        edit: &IssueEdit,
    ) -> Result<Option<&'n str>, Failed> {
        let old = current.number.as_deref().filter(|old| *old != edit.number);
        let Some(old) = old.filter(|_| current.state.is_held()) else {
            return Ok(None);
        };
        let shared: bool = self
            .connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM serial_issues
                 WHERE subscription_id = ?1 AND number = ?2)",
                params![self.id.0, old],
                |row| row.get(0),
            )
            .map_err(storage)?;
        Ok((!shared).then_some(old))
    }

    /// Deletes `issue`.
    fn remove(&self, issue: IssueId) -> Result<(), Failed> {
        self.connection
            .execute("DELETE FROM serial_issues WHERE id = ?1", [issue.0])
            .map_err(storage)?;
        Ok(())
    }

    fn lists(&self) -> Result<HistoryLists, Failed> {
        read_lists(self.connection, self.id).map_err(storage)
    }

    /// Writes the lists a change or a deletion leaves, unless staff keep them by hand
    /// (history-and-alerts.md, item 3; Koha: `ModSerialStatus` and `DelIssue` skip them
    /// under `manualhistory`).
    fn write_lists(&self, lists: &HistoryLists) -> Result<(), Failed> {
        if self.manual_history {
            return Ok(());
        }
        self.store_lists(lists)
    }

    fn store_lists(&self, lists: &HistoryLists) -> Result<(), Failed> {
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

#[path = "serial_claim_store.rs"]
mod claims;
#[path = "koha_serial_issues.rs"]
mod koha;
#[path = "serial_late_run.rs"]
mod late;
#[path = "serial_issue_runs.rs"]
mod runs;

use runs::GenerateRun;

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

/// The columns [`issue`] reads.
const ISSUE_COLUMNS: &str = "SELECT id, status, planned, published, in_unit, value_x, value_y,
         value_z, number, published_on, note, row_version,
         (SELECT count(*) FROM serial_items WHERE serial_items.issue_id = serial_issues.id)
     FROM serial_issues";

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
        items: row.get(12)?,
    })
}

/// The issues of `subscription`, newest first.
pub(crate) fn read_issues(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Vec<Issue>> {
    let mut statement = connection.prepare_cached(&format!(
        "{ISSUE_COLUMNS} WHERE subscription_id = ?1
         ORDER BY coalesce(published, planned) IS NOT NULL, coalesce(published, planned) DESC,
                  id DESC"
    ))?;
    statement.query_map([subscription.0], issue)?.collect()
}

/// The Item of a row of its number, barcode, inventory number and call number.
pub(crate) fn item_name(row: &Row<'_>) -> rusqlite::Result<ItemName> {
    Ok(ItemName {
        id: ItemId(row.get(0)?),
        barcode: row.get(1)?,
        inventory_number: row.get(2)?,
        call_number: row.get(3)?,
    })
}

fn read_items(
    connection: &Connection,
    issues: &[IssueId],
    each: u32,
) -> rusqlite::Result<Vec<(IssueId, ItemName)>> {
    let mut statement = connection.prepare_cached(
        "SELECT items.id, items.barcode, items.inventory_number, items.call_number
         FROM serial_items JOIN items ON items.id = serial_items.item_id
         WHERE serial_items.issue_id = ?1
         ORDER BY items.id LIMIT ?2",
    )?;
    let mut made = Vec::new();
    for issue in issues {
        for item in statement.query_map((issue.0, each), item_name)? {
            made.push((*issue, item?));
        }
    }
    Ok(made)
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

    fn items_made(
        &self,
        issues: &[IssueId],
        each: u32,
    ) -> Result<Vec<(IssueId, ItemName)>, IssuesError> {
        self.readers()
            .read(|connection| read_items(connection, issues, each))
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
