// SPDX-License-Identifier: GPL-3.0-or-later
//! Purchase suggestions on SQLite: the writes of `suggestions.*` and the reads of the OPAC
//! and staff pages (docs/specs/acquisitions/suggestions.md, items 1 to 14).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::purchase_suggestions::{
    CardHolder, NewSuggestion, PurchaseSuggestions, ReaderStanding, Reason, ReasonChange, ReasonId,
    ReasonList, Suggestion, SuggestionCommand, SuggestionFields, SuggestionId, SuggestionOutput,
    SuggestionRefusal, SuggestionsUnavailable, TITLES_ASKED_PER_PAGE, VISITOR_SUGGESTIONS_PER_DAY,
    checked_fields, identical,
};
use elzevir_app::staff::StaffId;
use elzevir_app::suggestion_cost::SuggestionCost;
use elzevir_app::suggestion_record::{ManagerChoice, SuggestionRecord, SuggestionUpdate};
use elzevir_app::suggestion_worklist::{SuggestionBatch, Worklist, WorklistQuery};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::suggestion::{OwnSuggestion, SuggestionStatus, check_limits};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

pub(crate) fn refused(refusal: SuggestionRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PurchaseSuggestions(refusal))
}

pub(crate) fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

fn conversion(
    index: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
}

/// The columns [`suggestion_of`] reads, in its order.
pub(crate) const COLUMNS: &str =
    "id, patron_id, title, author, publisher, place, series, isbn, year,
    quantity, format, reader_reason, note, branch_id, instance_id, status, suggested_on,
    staff_reason, archived FROM suggestions";

pub(crate) fn suggestion_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Suggestion> {
    let status: String = row.get(15)?;
    let status = SuggestionStatus::from_name(&status)
        .ok_or_else(|| rusqlite::Error::FromSqlConversionFailure(15, Type::Text, status.into()))?;
    let suggested_on = row
        .get::<_, String>(16)?
        .parse::<Date>()
        .map_err(|error| conversion(16, error))?;
    Ok(Suggestion {
        id: SuggestionId(row.get(0)?),
        patron: row.get::<_, Option<i64>>(1)?.map(PatronId),
        fields: SuggestionFields {
            title: row.get(2)?,
            author: row.get(3)?,
            publisher: row.get(4)?,
            place: row.get(5)?,
            series: row.get(6)?,
            isbn: row.get(7)?,
            year: row.get(8)?,
            quantity: row.get(9)?,
            format: row.get(10)?,
            reason: row.get(11)?,
            note: row.get(12)?,
            branch: row.get::<_, Option<i64>>(13)?.map(BranchId),
        },
        instance: row.get::<_, Option<i64>>(14)?.map(InstanceId),
        status,
        suggested_on,
        staff_reason: row.get(17)?,
        archived: row.get(18)?,
    })
}

/// The suggestions of `patron`, or of the library itself when `None`, newest first.
fn suggestions_of(
    connection: &Connection,
    patron: Option<PatronId>,
) -> rusqlite::Result<Vec<Suggestion>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} WHERE patron_id IS ?1 ORDER BY suggested_on DESC, id DESC"
    ))?;
    statement
        .query_map([patron.map(|patron| patron.0)], suggestion_of)?
        .collect()
}

fn of_instance(connection: &Connection, instance: InstanceId) -> rusqlite::Result<Vec<Suggestion>> {
    connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} WHERE instance_id = ?1 ORDER BY suggested_on DESC, id DESC"
        ))?
        .query_map([instance.0], suggestion_of)?
        .collect()
}

/// Applies a `suggestions.*` command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &SuggestionCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        SuggestionCommand::Create(new) => {
            SuggestionOutput::Created(create(connection, tx.actor(), new)?)
        }
        SuggestionCommand::Delete { id, reader } => {
            delete(connection, *id, *reader)?;
            SuggestionOutput::Deleted(*id)
        }
        SuggestionCommand::ChangeReason(change) => {
            change_reason(connection, change)?;
            SuggestionOutput::ReasonChanged
        }
        SuggestionCommand::Batch(batch) => {
            return crate::suggestion_worklist::apply_batch(tx, batch);
        }
        SuggestionCommand::Update(update) => {
            crate::suggestion_record::update(connection, tx.actor(), update)?;
            SuggestionOutput::Updated(update.id)
        }
        SuggestionCommand::Told(id) => {
            crate::suggestion_mails::told(connection, *id).map_err(storage)?;
            SuggestionOutput::Told(*id)
        }
        SuggestionCommand::MigrateKoha(batch) => {
            SuggestionOutput::KohaMigrated(crate::koha_suggestions::migrate(connection, batch)?)
        }
    };
    Ok(WriteOutput::PurchaseSuggestions(output))
}

fn exists(connection: &Connection, sql: &str, id: i64) -> rusqlite::Result<bool> {
    connection
        .query_row(sql, [id], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

/// Checks the references of a new suggestion: a patron who is still a patron, a branch and
/// an Instance that exist.
fn check_references(
    connection: &Connection,
    new: &NewSuggestion,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if let Some(patron) = new.patron
        && !exists(
            connection,
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            patron.0,
        )
        .map_err(storage)?
    {
        return Err(refused(SuggestionRefusal::UnknownPatron));
    }
    if let Some(branch) = new.fields.branch
        && !exists(connection, "SELECT 1 FROM branches WHERE id = ?1", branch.0).map_err(storage)?
    {
        return Err(refused(SuggestionRefusal::UnknownBranch));
    }
    if let Some(instance) = new.instance
        && !exists(
            connection,
            "SELECT 1 FROM instances WHERE id = ?1",
            instance.0,
        )
        .map_err(storage)?
    {
        return Err(refused(SuggestionRefusal::UnknownInstance));
    }
    Ok(())
}

/// Stores a pending suggestion after the checks of item 9 that need the database: the
/// limits, for a reader, and the identical suggestion; then the fund and price staff gave
/// it (budgets.md, item 21).
///
/// Koha: `opac/opac-suggestions.pl` (`cud-add_confirm`), `Koha::Suggestion::store`.
fn create(
    connection: &Connection,
    actor: Option<i64>,
    new: &NewSuggestion,
) -> Result<SuggestionId, CommandFailed<WriteRefusal>> {
    let fields = checked_fields(new.fields.clone()).map_err(refused)?;
    check_references(connection, new)?;
    let existing = suggestions_of(connection, new.patron).map_err(storage)?;
    if let (Some(limits), Some(_)) = (new.limits, new.patron) {
        let own: Vec<OwnSuggestion> = existing
            .iter()
            .map(|suggestion| OwnSuggestion {
                suggested_on: suggestion.suggested_on,
                status: suggestion.status,
            })
            .collect();
        check_limits(limits, new.today, &own)
            .map_err(|refusal| refused(SuggestionRefusal::Limit(refusal)))?;
    }
    // Only the OPAC sends limits, and only who has no account sends no patron with them.
    if new.limits.is_some() && new.patron.is_none() {
        let today: u32 = connection
            .query_row(
                "SELECT count(*) FROM suggestions
                 WHERE patron_id IS NULL AND created_by IS NULL AND suggested_on = ?1",
                [new.today.to_string()],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if today >= VISITOR_SUGGESTIONS_PER_DAY {
            let limit = VISITOR_SUGGESTIONS_PER_DAY;
            return Err(refused(SuggestionRefusal::VisitorsReachedLimit { limit }));
        }
    }
    if let Some(same) = existing
        .iter()
        .find(|suggestion| identical(&fields, &suggestion.fields))
    {
        return Err(refused(SuggestionRefusal::Identical(same.id)));
    }
    insert(connection, actor, new, &fields)
}

/// Stores the suggestion of a subscription's renewal for the library itself: no patron,
/// no limits and, as Koha's renewal checks none, no identical suggestion refused
/// (docs/specs/serials/renewal-and-expiry.md, item 10).
///
/// Koha: `C4::Serials::ReNewSubscription` (`RenewSerialAddsSuggestion`).
pub(crate) fn add_for_renewal(
    connection: &Connection,
    actor: Option<i64>,
    new: &NewSuggestion,
) -> Result<SuggestionId, CommandFailed<WriteRefusal>> {
    let fields = checked_fields(new.fields.clone()).map_err(refused)?;
    check_references(connection, new)?;
    insert(connection, actor, new, &fields)
}

/// Writes a pending suggestion whose fields passed their checks, with the fund and price
/// staff gave it.
fn insert(
    connection: &Connection,
    actor: Option<i64>,
    new: &NewSuggestion,
    fields: &SuggestionFields,
) -> Result<SuggestionId, CommandFailed<WriteRefusal>> {
    connection
        .execute(
            "INSERT INTO suggestions (patron_id, title, author, publisher, place, series, isbn,
                 year, quantity, format, reader_reason, note, branch_id, instance_id,
                 suggested_on, created_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                new.patron.map(|patron| patron.0),
                fields.title,
                fields.author,
                fields.publisher,
                fields.place,
                fields.series,
                fields.isbn,
                fields.year,
                fields.quantity,
                fields.format,
                fields.reason,
                fields.note,
                fields.branch.map(|branch| branch.0),
                new.instance.map(|instance| instance.0),
                new.today.to_string(),
                actor,
            ],
        )
        .map_err(storage)?;
    let id = SuggestionId(connection.last_insert_rowid());
    crate::suggestion_mails::queue(connection, id).map_err(storage)?;
    // Only staff give a cost: without an actor, `suggestion_costs::write` would check no
    // more than that the fund exists, as it does for the switch, so a reader's cost is
    // not written. The reader's form has no cost fields.
    if let Some(staff) = actor
        && new.cost != SuggestionCost::default()
    {
        crate::suggestion_costs::write(connection, Some(staff), id, &new.cost, fields.quantity)?;
    }
    Ok(id)
}

/// Deletes a suggestion: a reader only their own pending one (item 11); staff any but one
/// that an order made or a receipt made available (item 20). An order line's suggestion
/// stays whatever its status, since staff may move it back to pending; an ordered or
/// available one without a line (the switch brings those from Koha) stays too.
///
/// Koha: `C4::Suggestions::DelSuggestion`.
fn delete(
    connection: &Connection,
    id: SuggestionId,
    reader: Option<PatronId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let found: Option<(Option<i64>, String)> = connection
        .query_row(
            "SELECT patron_id, status FROM suggestions WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((patron, status)) = found else {
        return Err(refused(SuggestionRefusal::UnknownSuggestion));
    };
    let status = SuggestionStatus::from_name(&status)
        .ok_or_else(|| storage(rusqlite::Error::InvalidColumnType(1, status, Type::Text)))?;
    match reader {
        Some(reader) if patron != Some(reader.0) => {
            return Err(refused(SuggestionRefusal::UnknownSuggestion));
        }
        Some(_) if !status.deletable_by_reader() => {
            return Err(refused(SuggestionRefusal::NotDeletable));
        }
        None if matches!(
            status,
            SuggestionStatus::Ordered | SuggestionStatus::Available
        ) =>
        {
            return Err(refused(SuggestionRefusal::HasOrder));
        }
        _ => {}
    }
    if crate::order_line_suggestions::has_line(connection, id).map_err(storage)? {
        return Err(refused(if reader.is_some() {
            SuggestionRefusal::NotDeletable
        } else {
            SuggestionRefusal::HasOrder
        }));
    }
    connection
        .execute("DELETE FROM suggestions WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(())
}

/// Deletes a suggestion a renewal added, while nobody decided about it
/// (docs/specs/serials/subscription-batches.md, item 15).
pub(crate) fn drop_pending(connection: &Connection, id: SuggestionId) -> rusqlite::Result<()> {
    if !crate::order_line_suggestions::has_line(connection, id)? {
        connection.execute(
            "DELETE FROM suggestions WHERE id = ?1 AND status = 'pending' AND archived = 0",
            [id.0],
        )?;
    }
    Ok(())
}

/// Whether another reason of `list` than `id` has `name`, ignoring case.
fn taken(
    connection: &Connection,
    list: ReasonList,
    name: &str,
    id: Option<i64>,
) -> rusqlite::Result<bool> {
    connection
        .query_row(
            "SELECT 1 FROM suggestion_reasons WHERE list = ?1 AND name = ?2 AND id IS NOT ?3",
            params![list.as_str(), name, id],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
}

fn list_of(connection: &Connection, id: ReasonId) -> rusqlite::Result<Option<ReasonList>> {
    let list: Option<String> = connection
        .query_row(
            "SELECT list FROM suggestion_reasons WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()?;
    Ok(list.as_deref().and_then(ReasonList::from_name))
}

/// Adds, renames or removes a reason (item 13), as the hold cancellation reasons.
fn change_reason(
    connection: &Connection,
    change: &ReasonChange,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let change = change.clone().checked().map_err(refused)?;
    match &change {
        ReasonChange::Add { list, name } => {
            if taken(connection, *list, name, None).map_err(storage)? {
                return Err(refused(SuggestionRefusal::ReasonTaken));
            }
            connection
                .execute(
                    "INSERT INTO suggestion_reasons (list, name) VALUES (?1, ?2)",
                    params![list.as_str(), name],
                )
                .map_err(storage)?;
        }
        ReasonChange::Rename { id, name } => {
            let Some(list) = list_of(connection, *id).map_err(storage)? else {
                return Err(refused(SuggestionRefusal::UnknownReason));
            };
            if taken(connection, list, name, Some(id.0)).map_err(storage)? {
                return Err(refused(SuggestionRefusal::ReasonTaken));
            }
            connection
                .execute(
                    "UPDATE suggestion_reasons SET name = ?2 WHERE id = ?1",
                    params![id.0, name],
                )
                .map_err(storage)?;
        }
        ReasonChange::Remove { id } => {
            let removed = connection
                .execute("DELETE FROM suggestion_reasons WHERE id = ?1", [id.0])
                .map_err(storage)?;
            if removed == 0 {
                return Err(refused(SuggestionRefusal::UnknownReason));
            }
        }
    }
    Ok(())
}

fn reason_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Reason> {
    let list: String = row.get(1)?;
    let list = ReasonList::from_name(&list)
        .ok_or_else(|| rusqlite::Error::FromSqlConversionFailure(1, Type::Text, list.into()))?;
    Ok(Reason {
        id: ReasonId(row.get(0)?),
        list,
        name: row.get(2)?,
    })
}

impl ElzevirStore {
    /// Sends a suggestion command, as `staff` or, with `None`, as the reader.
    fn send_suggestion(
        &self,
        staff: Option<StaffId>,
        command: SuggestionCommand,
    ) -> Result<Result<SuggestionOutput, SuggestionRefusal>, SuggestionsUnavailable> {
        let command = WriteCommand::PurchaseSuggestions(command);
        let pending = match staff {
            Some(staff) => self.submit_as(staff.0, command),
            None => self.submit(command),
        }
        .map_err(|error| SuggestionsUnavailable(error.to_string()))?;
        match pending.wait() {
            Ok(WriteOutput::PurchaseSuggestions(output)) => Ok(Ok(output)),
            Ok(_) => Err(SuggestionsUnavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::PurchaseSuggestions(refusal))) => {
                Ok(Err(refusal))
            }
            Err(failure) => Err(SuggestionsUnavailable(failure.to_string())),
        }
    }
}

/// Migration 452: whether patrons of each category suggest purchases, unmarked at first, when
/// the server's file decides (docs/specs/acquisitions/suggestions.md, item 5).
pub(crate) fn add_category_mark(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_categories')
                        WHERE name = 'may_suggest')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE patron_categories ADD COLUMN may_suggest INTEGER
             CHECK (may_suggest IN (0, 1));",
    )
}

/// Applies [`elzevir_app::patrons::CategoryChange::SetSuggests`].
pub(crate) fn mark_category(
    connection: &Connection,
    category: PatronCategoryId,
    allowed: bool,
) -> Result<elzevir_app::patrons::PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patron_categories SET may_suggest = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, allowed],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(crate::patrons::refused(
            elzevir_app::patrons::PatronRefusal::UnknownCategory,
        ));
    }
    Ok(elzevir_app::patrons::PatronOutput::CategoryChanged(Some(
        category,
    )))
}

impl PurchaseSuggestions for ElzevirStore {
    fn own(&self, patron: PatronId) -> Result<Vec<Suggestion>, SuggestionsUnavailable> {
        self.readers()
            .read(|c| suggestions_of(c, Some(patron)))
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn all(&self, page: u32) -> Result<(u64, Vec<Suggestion>), SuggestionsUnavailable> {
        self.readers()
            .read(|c| {
                let total: i64 =
                    c.query_row("SELECT count(*) FROM suggestions", [], |row| row.get(0))?;
                let before = i64::from(page.saturating_sub(1)) * i64::from(TITLES_ASKED_PER_PAGE);
                let rows = c
                    .prepare_cached(&format!(
                        "SELECT {COLUMNS} ORDER BY suggested_on DESC, id DESC LIMIT ?1 OFFSET ?2"
                    ))?
                    .query_map([i64::from(TITLES_ASKED_PER_PAGE), before], suggestion_of)?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((total.unsigned_abs(), rows))
            })
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn of_instance(&self, instance: InstanceId) -> Result<Vec<Suggestion>, SuggestionsUnavailable> {
        self.readers()
            .read(|c| of_instance(c, instance))
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn standing(&self, patron: PatronId) -> Result<Option<ReaderStanding>, SuggestionsUnavailable> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT p.category_id, p.branch_id, c.may_suggest
                     FROM patrons p JOIN patron_categories c ON c.id = p.category_id
                     WHERE p.id = ?1 AND p.anonymized_at IS NULL",
                    [patron.0],
                    |row| {
                        Ok(ReaderStanding {
                            category: PatronCategoryId(row.get(0)?),
                            branch: BranchId(row.get(1)?),
                            may_suggest: row.get(2)?,
                        })
                    },
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn card_holder(
        &self,
        actor: StaffId,
        card: &str,
    ) -> Result<Option<CardHolder>, SuggestionsUnavailable> {
        let card = card.trim();
        if card.is_empty() {
            return Ok(None);
        }
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                Ok(c.query_row(
                    "SELECT id, surname, coalesce(preferred_name, first_name), branch_id FROM patrons
                     WHERE cardnumber = ?1 AND anonymized_at IS NULL
                       AND (?2 IS NULL OR branch_id IN (SELECT value FROM json_each(?2)))",
                    params![card, sight],
                    |row| {
                        Ok(CardHolder {
                            patron: PatronId(row.get(0)?),
                            surname: row.get(1)?,
                            first_name: row.get(2)?,
                            branch: BranchId(row.get(3)?),
                        })
                    },
                )
                .optional()?)
            })
            .map_err(|error: StoreError| SuggestionsUnavailable(error.to_string()))
    }

    fn create(
        &self,
        staff: Option<StaffId>,
        suggestion: NewSuggestion,
    ) -> Result<Result<SuggestionId, SuggestionRefusal>, SuggestionsUnavailable> {
        let sent = self.send_suggestion(staff, SuggestionCommand::Create(Box::new(suggestion)))?;
        Ok(sent.and_then(|output| match output {
            SuggestionOutput::Created(id) => Ok(id),
            // Create answers only with Created; anything else means the suggestion is gone.
            _ => Err(SuggestionRefusal::UnknownSuggestion),
        }))
    }

    fn delete(
        &self,
        staff: Option<StaffId>,
        id: SuggestionId,
        reader: Option<PatronId>,
    ) -> Result<Result<(), SuggestionRefusal>, SuggestionsUnavailable> {
        Ok(self
            .send_suggestion(staff, SuggestionCommand::Delete { id, reader })?
            .map(|_| ()))
    }

    fn reasons(&self) -> Result<Vec<Reason>, SuggestionsUnavailable> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT id, list, name FROM suggestion_reasons
                     ORDER BY list, name COLLATE NOCASE, id",
                )?;
                statement.query_map([], reason_of)?.collect()
            })
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn worklist(&self, query: WorklistQuery) -> Result<Worklist, SuggestionsUnavailable> {
        self.readers()
            .read(|c| crate::suggestion_worklist::worklist(c, &query))
            .map_err(|error: StoreError| SuggestionsUnavailable(error.to_string()))
    }

    fn change_many(
        &self,
        staff: StaffId,
        batch: SuggestionBatch,
    ) -> Result<Result<usize, SuggestionRefusal>, SuggestionsUnavailable> {
        Ok(self
            .send_suggestion(Some(staff), SuggestionCommand::Batch(batch))?
            .map(|output| match output {
                SuggestionOutput::Changed(count) => count,
                _ => 0,
            }))
    }

    fn record(&self, id: SuggestionId) -> Result<Option<SuggestionRecord>, SuggestionsUnavailable> {
        self.readers()
            .read(|c| crate::suggestion_record::record(c, id))
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn managers(&self) -> Result<Vec<ManagerChoice>, SuggestionsUnavailable> {
        self.readers()
            .read(crate::suggestion_record::managers)
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn cost_choices(
        &self,
        staff: StaffId,
        kept: SuggestionCost,
    ) -> Result<elzevir_app::suggestion_cost::CostChoices, SuggestionsUnavailable> {
        self.readers()
            .read(|c| crate::suggestion_costs::choices(c, staff, &kept))
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }

    fn update(
        &self,
        staff: StaffId,
        update: SuggestionUpdate,
    ) -> Result<Result<(), SuggestionRefusal>, SuggestionsUnavailable> {
        Ok(self
            .send_suggestion(Some(staff), SuggestionCommand::Update(Box::new(update)))?
            .map(|_| ()))
    }

    fn change_reason(
        &self,
        staff: StaffId,
        change: ReasonChange,
    ) -> Result<Result<(), SuggestionRefusal>, SuggestionsUnavailable> {
        Ok(self
            .send_suggestion(Some(staff), SuggestionCommand::ChangeReason(change))?
            .map(|_| ()))
    }
}
