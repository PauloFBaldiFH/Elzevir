// SPDX-License-Identifier: GPL-3.0-or-later
//! Serial subscriptions on SQLite (docs/specs/serials/subscriptions.md, items 13 to 19).

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscription_batches::ItemPlace;
use elzevir_app::subscription_search::REINDEX_SUBSCRIPTION;
use elzevir_app::subscriptions::{
    InstanceHeading, Subscription, SubscriptionCommand, SubscriptionDraft, SubscriptionId,
    SubscriptionLanguage, SubscriptionLine, SubscriptionOutput, SubscriptionRefusal, Subscriptions,
    SubscriptionsError,
};
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::history::History;
use elzevir_domain::serial::prediction::{ExpectedIssue, Length};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::record_changed;
use crate::editing::instances_of;
use crate::next_id::next_id;
use crate::subscription_reads::{
    frequency_rule, read_heading, read_lines, read_subscription, read_subscription_counts,
    read_subscriptions_of,
};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

pub(crate) fn refused(refusal: SubscriptionRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Subscriptions(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The class the Work of a subscribed Instance gets (item 17).
const SERIAL_CLASS: &str = "Serial";

/// Applies a subscription command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &SubscriptionCommand) -> Applied {
    let output = match command {
        SubscriptionCommand::Create { draft } => create(tx, draft)?,
        SubscriptionCommand::Edit {
            id,
            row_version,
            draft,
            expected_on,
        } => edit(tx, *id, *row_version, draft, *expected_on)?,
        SubscriptionCommand::Delete { id, row_version } => {
            delete(tx.connection(), *id, *row_version)?;
            reindex(tx, *id)?;
            SubscriptionOutput::Deleted
        }
        SubscriptionCommand::EditHistory { id, form, read } => {
            crate::subscription_history::edit_history(tx.connection(), *id, form, read.as_ref())?
        }
        SubscriptionCommand::MigrateKoha { subscription, at } => {
            crate::koha_subscriptions::migrate(tx, subscription, *at)?
        }
        SubscriptionCommand::Renew {
            id,
            row_version,
            form,
            today,
            suggestion,
        } => {
            crate::subscription_renewal::renew(
                tx,
                *id,
                *row_version,
                form,
                *today,
                suggestion.as_deref(),
            )?
            .0
        }
        SubscriptionCommand::ChangeSeveral(batch) => {
            crate::subscription_batches::change(tx, batch)?
        }
        SubscriptionCommand::UndoSeveral { batch, renewal, at } => {
            crate::subscription_batches::undo(tx, *batch, *renewal, *at)?
        }
        SubscriptionCommand::PlanSeveral { batch, on } => {
            crate::subscription_plans::plan(tx, batch, *on)?
        }
        SubscriptionCommand::CallOffSeveral { batch, renewal, at } => {
            crate::subscription_plans::call_off(tx, *batch, *renewal, *at)?
        }
        SubscriptionCommand::MakePlanned {
            batch,
            renewal,
            today,
            at,
        } => crate::subscription_plans::make(tx, *batch, *renewal, (*today, *at))?,
        SubscriptionCommand::StopPlanned { batch, why, at } => {
            crate::subscription_plans::stop(tx, *batch, *why, *at)?
        }
        SubscriptionCommand::Close { id, row_version } => {
            crate::subscription_renewal::close(tx, *id, *row_version)?
        }
        SubscriptionCommand::Reopen { id, row_version } => {
            crate::subscription_renewal::reopen(tx, *id, *row_version)?
        }
    };
    Ok(WriteOutput::Subscriptions(output))
}

/// What a draft refers to, checked (item 4).
pub(crate) struct Checked {
    pub(crate) work: WorkId,
    pub(crate) end_date: Option<Date>,
}

/// What a subscription already had, which it may keep though it is retired or inactive.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Kept {
    pub(crate) frequency: FrequencyId,
    pub(crate) pattern: PatternId,
    pub(crate) vendor: Option<VendorId>,
}

impl Kept {
    /// Everything `draft` names, kept: the switch brings what Koha had as it was.
    pub(crate) const fn all_of(draft: &SubscriptionDraft) -> Self {
        Self {
            frequency: draft.frequency,
            pattern: draft.pattern,
            vendor: draft.vendor,
        }
    }
}

/// Checks that the draft's records exist and agree; a retired frequency or pattern, or an
/// inactive vendor, is refused unless the subscription already had it (`kept`).
pub(crate) fn check(
    connection: &Connection,
    draft: &SubscriptionDraft,
    kept: Option<Kept>,
) -> Result<Checked, CommandFailed<WriteRefusal>> {
    let work: i64 = connection
        .query_row(
            "SELECT work_id FROM instances WHERE id = ?1",
            [draft.instance.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(SubscriptionRefusal::UnknownInstance))?;
    check_place(
        connection,
        ItemPlace {
            branch: draft.branch,
            sublocation: draft.sublocation,
            collection: draft.collection,
        },
    )?;
    for (policy, refusal) in [
        (draft.item_policy, SubscriptionRefusal::UnknownPolicy),
        (
            draft.previous_policy,
            SubscriptionRefusal::UnknownPreviousPolicy,
        ),
    ] {
        let Some(policy) = policy else { continue };
        if !exists(
            connection,
            "SELECT 1 FROM circulation_policies WHERE id = ?1",
            policy.0,
        )? {
            return Err(refused(refusal));
        }
    }
    check_vendor(connection, draft.vendor, kept.and_then(|kept| kept.vendor))?;
    if !draft.history.counts_fit() {
        return Err(refused(SubscriptionRefusal::BadIssueCount));
    }
    let (rule, frequency_state) = frequency_rule(connection, draft.frequency)
        .map_err(storage)?
        .ok_or_else(|| refused(SubscriptionRefusal::UnknownFrequency))?;
    let pattern_state: String = connection
        .query_row(
            "SELECT state FROM serial_patterns WHERE id = ?1",
            [draft.pattern.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(SubscriptionRefusal::UnknownPattern))?;
    let (kept_frequency, kept_pattern) = kept.map_or((None, None), |kept| {
        (Some(kept.frequency), Some(kept.pattern))
    });
    if frequency_state == "retired" && kept_frequency != Some(draft.frequency) {
        return Err(refused(SubscriptionRefusal::RetiredFrequency));
    }
    if pattern_state == "retired" && kept_pattern != Some(draft.pattern) {
        return Err(refused(SubscriptionRefusal::RetiredPattern));
    }
    if rule == FrequencyRule::Irregular
        && matches!(
            draft.terms.length,
            Some(Length::Weeks(_) | Length::Months(_))
        )
    {
        return Err(refused(SubscriptionRefusal::IrregularNeedsIssues));
    }
    Ok(Checked {
        work: WorkId(work),
        end_date: draft.terms.end_date(rule),
    })
}

/// Refuses an unknown branch, and a shelving place or a collection of another one.
pub(crate) fn check_place(
    connection: &Connection,
    place: ItemPlace,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if !exists(
        connection,
        "SELECT 1 FROM branches WHERE id = ?1",
        place.branch.0,
    )? {
        return Err(refused(SubscriptionRefusal::UnknownBranch));
    }
    let of_branch = |sql: &str, id: Option<i64>| -> Result<bool, CommandFailed<WriteRefusal>> {
        let Some(id) = id else { return Ok(true) };
        connection
            .query_row(sql, params![id, place.branch.0], |_| Ok(()))
            .optional()
            .map(|found| found.is_some())
            .map_err(storage)
    };
    if !of_branch(
        "SELECT 1 FROM sublocations WHERE id = ?1 AND branch_id = ?2",
        place.sublocation.map(|place| place.0),
    )? {
        return Err(refused(SubscriptionRefusal::SublocationOfAnotherBranch));
    }
    if !of_branch(
        "SELECT 1 FROM collections WHERE id = ?1 AND branch_id = ?2",
        place.collection.map(|collection| collection.0),
    )? {
        return Err(refused(SubscriptionRefusal::CollectionOfAnotherBranch));
    }
    Ok(())
}

/// Refuses an unknown vendor, and an inactive one unless the subscription already named
/// it (docs/specs/acquisitions/vendors.md, item 11).
pub(crate) fn check_vendor(
    connection: &Connection,
    vendor: Option<VendorId>,
    kept: Option<VendorId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(vendor) = vendor else { return Ok(()) };
    let active: bool = connection
        .query_row(
            "SELECT active FROM vendors WHERE id = ?1",
            [vendor.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(SubscriptionRefusal::UnknownVendor))?;
    if active || kept == Some(vendor) {
        Ok(())
    } else {
        Err(refused(SubscriptionRefusal::InactiveVendor))
    }
}

fn exists(
    connection: &Connection,
    sql: &str,
    id: i64,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    connection
        .query_row(sql, [id], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
        .map_err(storage)
}

/// The length as stored: its unit and count.
pub(crate) const fn length_columns(length: Option<Length>) -> (Option<&'static str>, Option<u16>) {
    match length {
        None => (None, None),
        Some(Length::Issues(count)) => (Some("issues"), Some(count.get())),
        Some(Length::Weeks(count)) => (Some("weeks"), Some(count.get())),
        Some(Length::Months(count)) => (Some("months"), Some(count.get())),
    }
}

/// Writes the draft's columns into subscription `id`, which exists.
pub(crate) fn write_columns(
    connection: &Connection,
    id: i64,
    draft: &SubscriptionDraft,
    end_date: Option<Date>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let terms = &draft.terms;
    let (length_unit, length) = length_columns(terms.length);
    let [value_x, value_y, value_z] = terms.values;
    let [inner_x, inner_y, inner_z] = terms.inner;
    connection
        .execute(
            "UPDATE subscriptions SET instance_id = ?2, branch_id = ?3, sublocation_id = ?4,
                 collection_id = ?5, call_number = ?6, adds_items = ?7, frequency_id = ?8,
                 pattern_id = ?9, language = ?10, value_x = ?11, value_y = ?12, value_z = ?13,
                 inner_x = ?14, inner_y = ?15, inner_z = ?16, first_issue = ?17,
                 skip_numbers = ?18, start_date = ?19, length_unit = ?20, length = ?21,
                 typed_end = ?22, end_date = ?23, grace_days = ?24, note = ?25,
                 staff_note = ?26
             WHERE id = ?1",
            params![
                id,
                draft.instance.0,
                draft.branch.0,
                draft.sublocation.map(|place| place.0),
                draft.collection.map(|collection| collection.0),
                terms.call_number,
                draft.adds_items,
                draft.frequency.0,
                draft.pattern.0,
                draft.language.map(SubscriptionLanguage::tag),
                value_x,
                value_y,
                value_z,
                inner_x,
                inner_y,
                inner_z,
                terms.first_issue.to_string(),
                terms.skip_numbers,
                terms.start.to_string(),
                length_unit,
                length,
                terms.typed_end.map(|end| end.to_string()),
                end_date.map(|end| end.to_string()),
                terms.grace_days,
                terms.note,
                terms.staff_note,
            ],
        )
        .map_err(storage)?;
    write_policies(connection, id, draft)?;
    write_vendor(connection, id, draft.vendor)?;
    connection
        .execute(
            "DELETE FROM subscription_irregular WHERE subscription_id = ?1",
            [id],
        )
        .map_err(storage)?;
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO subscription_irregular (subscription_id, position) VALUES (?1, ?2)",
        )
        .map_err(storage)?;
    for position in &terms.irregular {
        insert.execute(params![id, position]).map_err(storage)?;
    }
    crate::subscription_history::write_settings(connection, SubscriptionId(id), draft.history)?;
    Ok(())
}

/// Writes the circulation policies of the subscription's Items; a row only when it names
/// one.
fn write_policies(
    connection: &Connection,
    id: i64,
    draft: &SubscriptionDraft,
) -> Result<(), CommandFailed<WriteRefusal>> {
    connection
        .execute(
            "DELETE FROM subscription_policies WHERE subscription_id = ?1",
            [id],
        )
        .map_err(storage)?;
    if draft.item_policy.is_some() || draft.previous_policy.is_some() {
        connection
            .execute(
                "INSERT INTO subscription_policies (subscription_id, new_items, previous_issues)
                 VALUES (?1, ?2, ?3)",
                params![
                    id,
                    draft.item_policy.map(|policy| policy.0),
                    draft.previous_policy.map(|policy| policy.0)
                ],
            )
            .map_err(storage)?;
    }
    Ok(())
}

/// Writes the vendor the subscription names; a row only when it names one.
pub(crate) fn write_vendor(
    connection: &Connection,
    id: i64,
    vendor: Option<VendorId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    connection
        .execute(
            "DELETE FROM subscription_vendors WHERE subscription_id = ?1",
            [id],
        )
        .map_err(storage)?;
    if let Some(vendor) = vendor {
        connection
            .execute(
                "INSERT INTO subscription_vendors (subscription_id, vendor_id) VALUES (?1, ?2)",
                params![id, vendor.0],
            )
            .map_err(storage)?;
    }
    Ok(())
}

/// Replaces the subscription's expected issue by `issue`, and sets the subscription's
/// counters and issue of its unit to it.
fn set_expected(
    connection: &Connection,
    id: i64,
    issue: &ExpectedIssue,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let [value_x, value_y, value_z] = issue.values;
    let [inner_x, inner_y, inner_z] = issue.inner;
    let published = issue.date.published.to_string();
    let in_unit = issue.date.in_unit.get();
    connection
        .execute(
            "DELETE FROM serial_issues WHERE subscription_id = ?1 AND status = 'expected'",
            [id],
        )
        .map_err(storage)?;
    connection
        .execute(
            "INSERT INTO serial_issues
                 (subscription_id, status, planned, published, in_unit, value_x, value_y, value_z)
             VALUES (?1, 'expected', ?2, ?2, ?3, ?4, ?5, ?6)",
            params![id, published, in_unit, value_x, value_y, value_z],
        )
        .map_err(storage)?;
    connection
        .execute(
            "UPDATE subscriptions SET value_x = ?2, value_y = ?3, value_z = ?4, inner_x = ?5,
                 inner_y = ?6, inner_z = ?7, in_unit = ?8
             WHERE id = ?1",
            params![
                id, value_x, value_y, value_z, inner_x, inner_y, inner_z, in_unit
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Gives the Work the `bf:Serial` class when it lacks it (item 17); its Instances get new
/// versions, so the OPAC shows them again.
pub(crate) fn mark_serial(
    tx: &WriteTx<'_>,
    work: WorkId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let subject = EntityRef {
        entity: EntityKind::Work,
        id: work.0,
    };
    if crate::statements::add_class(tx.connection(), subject, SERIAL_CLASS)? {
        tx.connection()
            .execute(
                "UPDATE works SET row_version = row_version + 1 WHERE id = ?1",
                [work.0],
            )
            .map_err(storage)?;
        for instance in instances_of(tx.connection(), work)? {
            record_changed(tx, instance)?;
        }
    }
    Ok(())
}

/// Asks the subscriptions' index for the document of `id` again (item 20.1).
pub(crate) fn reindex(
    tx: &WriteTx<'_>,
    id: SubscriptionId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    tx.emit_effect(
        REINDEX_SUBSCRIPTION,
        &serde_json::json!({ "subscription": id.0 }),
    )?;
    Ok(())
}

/// `NewSubscription`: the subscription, its first expected issue and the `bf:Serial`
/// class (items 13 and 17).
///
/// Koha: `C4::Serials::NewSubscription`
fn create(
    tx: &WriteTx<'_>,
    draft: &SubscriptionDraft,
) -> Result<SubscriptionOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let checked = check(connection, draft, None)?;
    // The row starts with placeholders that `write_columns` replaces at once.
    let id: i64 = connection
        .query_row(
            concat!(
                "INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (",
                next_id!(subscriptions),
                ", ?1, ?2, ?3, ?4, 0, 0, 0, 0, 0, 0, '', '')
             RETURNING id"
            ),
            params![
                draft.instance.0,
                draft.branch.0,
                draft.frequency.0,
                draft.pattern.0
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    write_columns(connection, id, draft, checked.end_date)?;
    set_expected(connection, id, &draft.terms.first_expected())?;
    mark_serial(tx, checked.work)?;
    reindex(tx, SubscriptionId(id))?;
    Ok(SubscriptionOutput::Saved {
        id: SubscriptionId(id),
        row_version: 1,
    })
}

/// The subscription's frequency, pattern and vendor; refuses an unknown or stale one.
fn current(
    connection: &Connection,
    id: SubscriptionId,
    row_version: i64,
) -> Result<Kept, CommandFailed<WriteRefusal>> {
    let (stored, frequency, pattern, vendor): (i64, i64, i64, Option<i64>) = connection
        .query_row(
            "SELECT s.row_version, s.frequency_id, s.pattern_id, v.vendor_id
             FROM subscriptions s
             LEFT JOIN subscription_vendors v ON v.subscription_id = s.id
             WHERE s.id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(SubscriptionRefusal::Unknown))?;
    if stored == row_version {
        Ok(Kept {
            frequency: FrequencyId(frequency),
            pattern: PatternId(pattern),
            vendor: vendor.map(VendorId),
        })
    } else {
        Err(refused(SubscriptionRefusal::Stale))
    }
}

/// How many issues the subscription has besides its expected one.
fn other_issues(
    connection: &Connection,
    id: SubscriptionId,
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM serial_issues WHERE subscription_id = ?1 AND status <> 'expected'",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

/// `ModSubscription` and `ModNextExpected` (item 14): while no issue has arrived, the
/// expected issue is the first one and is made again from the draft (at `expected_on`
/// when given, which becomes the first issue's date); afterwards only its date moves.
///
/// Koha: `C4::Serials::ModSubscription`, `ModNextExpected`
fn edit(
    tx: &WriteTx<'_>,
    id: SubscriptionId,
    row_version: i64,
    draft: &SubscriptionDraft,
    expected_on: Option<Date>,
) -> Result<SubscriptionOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let kept = current(connection, id, row_version)?;
    let first_only = other_issues(connection, id)? == 0;
    let mut draft = draft.clone();
    if first_only && let Some(date) = expected_on {
        draft.terms.first_issue = date;
    }
    let checked = check(connection, &draft, Some(kept))?;
    write_columns(connection, id.0, &draft, checked.end_date)?;
    if first_only {
        set_expected(connection, id.0, &draft.terms.first_expected())?;
    } else if let Some(date) = expected_on {
        connection
            .execute(
                "UPDATE serial_issues SET planned = ?2, published = ?2
                 WHERE subscription_id = ?1 AND status = 'expected'",
                params![id.0, date.to_string()],
            )
            .map_err(storage)?;
    }
    mark_serial(tx, checked.work)?;
    reindex(tx, id)?;
    let row_version: i64 = connection
        .query_row(
            "UPDATE subscriptions SET row_version = row_version + 1 WHERE id = ?1
             RETURNING row_version",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(SubscriptionOutput::Saved { id, row_version })
}

/// `DelSubscription`, refused while issues other than the expected one exist (item 16).
///
/// Koha: `C4::Serials::DelSubscription`
fn delete(
    connection: &Connection,
    id: SubscriptionId,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    current(connection, id, row_version)?;
    let issues = other_issues(connection, id)?;
    if issues > 0 {
        return Err(refused(SubscriptionRefusal::HasIssues { issues }));
    }
    connection
        .execute("DELETE FROM subscriptions WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(())
}

pub(crate) fn unavailable(error: &impl std::fmt::Display) -> SubscriptionsError {
    SubscriptionsError::Unavailable(error.to_string())
}

impl Subscriptions for ElzevirStore {
    fn subscription(&self, id: SubscriptionId) -> Result<Option<Subscription>, SubscriptionsError> {
        self.readers()
            .read(|connection| read_subscription(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn subscriptions_of(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<Subscription>, SubscriptionsError> {
        self.readers()
            .read(|connection| read_subscriptions_of(connection, instance))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn subscription_counts(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, usize>, SubscriptionsError> {
        self.readers()
            .read(|connection| read_subscription_counts(connection, instances))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn lines(&self, ids: &[SubscriptionId]) -> Result<Vec<SubscriptionLine>, SubscriptionsError> {
        self.readers()
            .read(|connection| read_lines(connection, ids))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn subscription_history(
        &self,
        id: SubscriptionId,
    ) -> Result<Option<History>, SubscriptionsError> {
        self.readers()
            .read(|connection| crate::subscription_history::read_history(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn heading(&self, instance: InstanceId) -> Result<Option<InstanceHeading>, SubscriptionsError> {
        self.readers()
            .read(|connection| read_heading(connection, instance))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(
        &self,
        actor: StaffId,
        command: SubscriptionCommand,
    ) -> Result<SubscriptionOutput, SubscriptionsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Subscriptions(command))
            .map_err(|error| match error {
                SubmitError::Busy => SubscriptionsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Subscriptions(output)) => Ok(output),
            Ok(_) => Err(SubscriptionsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Subscriptions(refusal))) => {
                Err(SubscriptionsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
