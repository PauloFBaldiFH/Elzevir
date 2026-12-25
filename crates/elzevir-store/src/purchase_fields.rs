// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own fields on baskets and invoices on SQLite
//! (docs/specs/acquisitions/purchase-fields.md).

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::invoices::{InvoiceChangeRefusal, InvoiceId};
use elzevir_app::patron_fields::{MAX_OPTIONS, MAX_VALUES_PER_FIELD};
use elzevir_app::purchase_fields::{
    BroughtCounts, BroughtField, FieldPlace, FieldValue, HeldValue, MAX_PURCHASE_FIELDS,
    PurchaseField, PurchaseFieldCommand, PurchaseFieldId, PurchaseFieldKind, PurchaseFieldOutput,
    PurchaseFieldRefusal, PurchaseFields, PurchaseFieldsError, PurchaseOption, PurchaseOptionId,
    StoredPurchaseField, checked_values, searched_texts,
};
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_app::staff::StaffId;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::baskets::Manager;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: PurchaseFieldRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PurchaseFields(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The basket and the invoice of `owner`, as the table's two columns.
const fn columns(owner: PurchaseOwner) -> (Option<i64>, Option<i64>) {
    match owner {
        PurchaseOwner::Basket(id) => (Some(id.0), None),
        PurchaseOwner::Invoice(id) => (None, Some(id.0)),
    }
}

/// The rows of one owner; `?1` is a basket and `?2` an invoice, one of them NULL, which
/// equals nothing.
const OF_OWNER: &str = "(v.basket_id = ?1 OR v.invoice_id = ?2)";

/// Applies a change to the fields or to what fills them.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PurchaseFieldCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let output = match command {
        PurchaseFieldCommand::Add(field) => {
            add(connection, &field.clone().checked().map_err(refused)?)?;
            PurchaseFieldOutput::Changed
        }
        PurchaseFieldCommand::Edit {
            id,
            row_version,
            field,
        } => {
            edit(connection, *id, *row_version, field)?;
            PurchaseFieldOutput::Changed
        }
        PurchaseFieldCommand::Delete {
            id,
            place,
            row_version,
        } => {
            delete(connection, *id, *place, *row_version)?;
            PurchaseFieldOutput::Changed
        }
        PurchaseFieldCommand::Fill {
            owner,
            row_version,
            values,
        } => {
            fill(connection, tx.actor(), *owner, *row_version, values)?;
            PurchaseFieldOutput::Changed
        }
        PurchaseFieldCommand::BringKoha(brought) => {
            PurchaseFieldOutput::Brought(bring(connection, brought)?)
        }
    };
    Ok(WriteOutput::PurchaseFields(output))
}

/// Refuses a name that another field of `place` has.
fn free_name(
    connection: &Connection,
    place: FieldPlace,
    name: &str,
    id: Option<PurchaseFieldId>,
) -> Checked<()> {
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM purchase_fields
                            WHERE place = ?1 AND name = ?2 AND id IS NOT ?3)",
            params![place.as_str(), name, id.map(|id| id.0)],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if taken {
        return Err(refused(PurchaseFieldRefusal::NameTaken));
    }
    Ok(())
}

fn add(connection: &Connection, field: &PurchaseField) -> Checked<PurchaseFieldId> {
    free_name(connection, field.place, &field.name, None)?;
    let fields: u32 = connection
        .query_row(
            "SELECT count(*) FROM purchase_fields WHERE place = ?1",
            [field.place.as_str()],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usize::try_from(fields).is_ok_and(|fields| fields >= MAX_PURCHASE_FIELDS) {
        return Err(refused(PurchaseFieldRefusal::TooManyFields));
    }
    connection
        .execute(
            "INSERT INTO purchase_fields (place, name, kind, repeatable, searchable)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                field.place.as_str(),
                field.name,
                field.kind.as_str(),
                field.repeatable,
                field.searchable
            ],
        )
        .map_err(storage)?;
    let id = PurchaseFieldId(connection.last_insert_rowid());
    write_options(connection, id, &[], &field.kind)?;
    Ok(id)
}

/// Field `id` of `place`, which never changes (item 1), at the version read.
fn current(
    connection: &Connection,
    id: PurchaseFieldId,
    place: FieldPlace,
    row_version: i64,
) -> Checked<StoredPurchaseField> {
    let stored = read_fields(connection)
        .map_err(storage)?
        .into_iter()
        .find(|stored| stored.id == id && stored.field.place == place)
        .ok_or_else(|| refused(PurchaseFieldRefusal::Unknown))?;
    if stored.row_version != row_version {
        return Err(refused(PurchaseFieldRefusal::Stale));
    }
    Ok(stored)
}

fn edit(
    connection: &Connection,
    id: PurchaseFieldId,
    row_version: i64,
    field: &PurchaseField,
) -> Checked<()> {
    let stored = current(connection, id, field.place, row_version)?;
    let field = field.clone().checked().map_err(refused)?;
    free_name(connection, field.place, &field.name, Some(id))?;
    if stored.used > 0 && stored.field.kind.as_str() != field.kind.as_str() {
        return Err(refused(PurchaseFieldRefusal::KindInUse));
    }
    if stored.field.repeatable && !field.repeatable && has_repeats(connection, id)? {
        return Err(refused(PurchaseFieldRefusal::HasRepeats));
    }
    connection
        .execute(
            "UPDATE purchase_fields SET name = ?2, kind = ?3, repeatable = ?4, searchable = ?5,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                field.name,
                field.kind.as_str(),
                field.repeatable,
                field.searchable
            ],
        )
        .map_err(storage)?;
    let kept: &[PurchaseOption] = match &stored.field.kind {
        PurchaseFieldKind::List(options) => options,
        PurchaseFieldKind::Text | PurchaseFieldKind::Date => &[],
    };
    write_options(connection, id, kept, &field.kind)
}

/// Whether a purchase has two values of field `id`.
fn has_repeats(connection: &Connection, id: PurchaseFieldId) -> Checked<bool> {
    connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM purchase_field_values WHERE field_id = ?1
                            GROUP BY basket_id, invoice_id HAVING count(*) > 1)",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// Makes the options of field `id`, which were `stored`, those of `kind`: kept ones renamed
/// and moved, new ones added, the rest deleted unless a purchase has them (item 4).
fn write_options(
    connection: &Connection,
    id: PurchaseFieldId,
    stored: &[PurchaseOption],
    kind: &PurchaseFieldKind,
) -> Checked<()> {
    let options: &[PurchaseOption] = match kind {
        PurchaseFieldKind::List(options) => options,
        PurchaseFieldKind::Text | PurchaseFieldKind::Date => &[],
    };
    let stored: BTreeSet<_> = stored.iter().filter_map(|option| option.id).collect();
    let wanted: Vec<_> = options.iter().filter_map(|option| option.id).collect();
    let kept: BTreeSet<_> = wanted.iter().copied().collect();
    if kept.len() != wanted.len() || !kept.is_subset(&stored) {
        return Err(refused(PurchaseFieldRefusal::BadOptions));
    }
    for gone in stored.difference(&kept) {
        let used: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM purchase_field_values WHERE option_id = ?1)",
                [gone.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if used {
            return Err(refused(PurchaseFieldRefusal::OptionInUse));
        }
        connection
            .execute("DELETE FROM purchase_field_options WHERE id = ?1", [gone.0])
            .map_err(storage)?;
    }
    // Labels move out of the way first, so that two options may exchange theirs.
    connection
        .execute(
            "UPDATE purchase_field_options SET label = char(1) || id WHERE field_id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    for (position, option) in options.iter().enumerate() {
        let position = i64::try_from(position).unwrap_or(i64::MAX);
        match option.id {
            Some(option_id) => connection.execute(
                "UPDATE purchase_field_options SET label = ?2, position = ?3 WHERE id = ?1",
                params![option_id.0, option.label, position],
            ),
            None => connection.execute(
                "INSERT INTO purchase_field_options (field_id, label, position)
                 VALUES (?1, ?2, ?3)",
                params![id.0, option.label, position],
            ),
        }
        .map_err(storage)?;
    }
    Ok(())
}

fn delete(
    connection: &Connection,
    id: PurchaseFieldId,
    place: FieldPlace,
    row_version: i64,
) -> Checked<()> {
    let stored = current(connection, id, place, row_version)?;
    if stored.used > 0 {
        return Err(refused(PurchaseFieldRefusal::InUse(stored.used)));
    }
    connection
        .execute(
            "DELETE FROM purchase_field_options WHERE field_id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    connection
        .execute("DELETE FROM purchase_fields WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(())
}

/// Refuses an unknown owner, one changed since `row_version`, or a basket that `actor` may
/// not manage. An invoice has no managers of its own: the permission of the command is
/// enough.
fn may_fill(
    connection: &Connection,
    actor: Option<i64>,
    owner: PurchaseOwner,
    row_version: i64,
) -> Checked<()> {
    let version = match owner {
        PurchaseOwner::Basket(id) => {
            let found: Option<(i64, Option<i64>)> = connection
                .query_row(
                    "SELECT row_version, creator_id FROM baskets WHERE id = ?1",
                    [id.0],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(storage)?;
            if let Some((_, creator)) = found
                && let Some(manager) = Manager::read(connection, actor)?
                && !manager.manages(connection, id, creator.map(StaffId))?
            {
                return Err(refused(PurchaseFieldRefusal::NotYours));
            }
            found.map(|(version, _)| version)
        }
        PurchaseOwner::Invoice(id) => connection
            .query_row(
                "SELECT row_version FROM invoices WHERE id = ?1",
                [id.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?,
    };
    match version {
        None => Err(refused(PurchaseFieldRefusal::UnknownOwner)),
        Some(version) if version != row_version => Err(refused(PurchaseFieldRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

fn fill(
    connection: &Connection,
    actor: Option<i64>,
    owner: PurchaseOwner,
    row_version: i64,
    values: &[FieldValue],
) -> Checked<()> {
    may_fill(connection, actor, owner, row_version)?;
    let fields = read_fields(connection).map_err(storage)?;
    let values =
        checked_values(&fields, FieldPlace::of(owner), values.to_vec()).map_err(refused)?;
    let (basket, invoice) = columns(owner);
    connection
        .execute(
            &format!("DELETE FROM purchase_field_values AS v WHERE {OF_OWNER}"),
            params![basket, invoice],
        )
        .map_err(storage)?;
    for value in &values {
        insert(connection, owner, value).map_err(storage)?;
    }
    connection
        .execute(
            match owner {
                PurchaseOwner::Basket(_) => {
                    "UPDATE baskets SET row_version = row_version + 1 WHERE id = ?1"
                }
                PurchaseOwner::Invoice(_) => {
                    "UPDATE invoices SET row_version = row_version + 1 WHERE id = ?1"
                }
            },
            [basket.or(invoice)],
        )
        .map_err(storage)?;
    Ok(())
}

fn insert(
    connection: &Connection,
    owner: PurchaseOwner,
    value: &FieldValue,
) -> rusqlite::Result<()> {
    let (basket, invoice) = columns(owner);
    let (option, text) = match &value.value {
        HeldValue::Text(text) => (None, Some(text.clone())),
        HeldValue::Date(day) => (None, Some(day.to_string())),
        HeldValue::Option(option) => (Some(option.0), None),
    };
    connection
        .prepare_cached(
            "INSERT INTO purchase_field_values (field_id, basket_id, invoice_id, option_id, text)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![value.field.0, basket, invoice, option, text])?;
    Ok(())
}

/// Gives invoice `to` the values of `from`, which is merged into it (item 11).
pub(crate) fn join_invoice(connection: &Connection, from: InvoiceId, to: InvoiceId) -> Checked<()> {
    let (from, to) = (PurchaseOwner::Invoice(from), PurchaseOwner::Invoice(to));
    let coming = read_values(connection, from).map_err(storage)?;
    if coming.is_empty() {
        return Ok(());
    }
    let kept = read_values(connection, to).map_err(storage)?;
    let fields = read_fields(connection).map_err(storage)?;
    let joined = kept.iter().chain(&coming).cloned().collect();
    let joined = checked_values(&fields, FieldPlace::Invoice, joined).map_err(|_| {
        CommandFailed::Rejected(WriteRefusal::Invoices(InvoiceChangeRefusal::FieldsDiffer))
    })?;
    for value in joined.iter().filter(|value| !kept.contains(value)) {
        insert(connection, to, value).map_err(storage)?;
    }
    Ok(())
}

/// Brings a field of Koha's with its values (items 16 and 17). A field of the same name in
/// the same place is used, and a purchase that has a value in it keeps its own.
fn bring(connection: &Connection, brought: &BroughtField) -> Checked<BroughtCounts> {
    let field = brought.field.clone().checked().map_err(refused)?;
    let same = |stored: &StoredPurchaseField| {
        stored.field.place == field.place && stored.field.name == field.name
    };
    let mut done = BroughtCounts::default();
    if !read_fields(connection).map_err(storage)?.iter().any(same) {
        add(connection, &field)?;
        done.created = true;
    }
    let Some(stored) = read_fields(connection)
        .map_err(storage)?
        .into_iter()
        .find(|stored| same(stored))
    else {
        return Err(refused(PurchaseFieldRefusal::Unknown));
    };
    for (owner, texts) in &brought.values {
        let held = read_values(connection, *owner).map_err(storage)?;
        if held.iter().any(|value| value.field == stored.id) {
            done.kept += texts.len();
            continue;
        }
        let limit = if stored.field.repeatable {
            MAX_VALUES_PER_FIELD
        } else {
            1
        };
        for (at, text) in texts.iter().enumerate() {
            let value = held_value(&stored.field.kind, text).filter(|_| at < limit);
            let Some(value) = value else {
                done.unfit += 1;
                continue;
            };
            let value = FieldValue {
                field: stored.id,
                value,
            };
            insert(connection, *owner, &value).map_err(storage)?;
            done.values += 1;
        }
    }
    Ok(done)
}

/// `text` as a value of `kind`: an option by its label, a day by its ISO form.
fn held_value(kind: &PurchaseFieldKind, text: &str) -> Option<HeldValue> {
    match kind {
        PurchaseFieldKind::Text => Some(HeldValue::Text(text.to_owned())),
        PurchaseFieldKind::Date => text.parse().ok().map(HeldValue::Date),
        PurchaseFieldKind::List(options) => options
            .iter()
            .find(|option| option.label == text)
            .and_then(|option| option.id)
            .map(HeldValue::Option),
    }
}

/// The words the index finds `owner` by: its searchable values (items 13 and 14).
pub(crate) fn searched(
    connection: &Connection,
    owner: PurchaseOwner,
) -> rusqlite::Result<Vec<String>> {
    let (basket, invoice) = columns(owner);
    let values = connection
        .prepare_cached(&format!(
            "SELECT coalesce(o.label, v.text) FROM purchase_field_values v
             JOIN purchase_fields f ON f.id = v.field_id AND f.searchable = 1
             LEFT JOIN purchase_field_options o ON o.id = v.option_id
             WHERE {OF_OWNER} ORDER BY v.id"
        ))?
        .query_map(params![basket, invoice], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(values
        .iter()
        .flat_map(|value| searched_texts(value))
        .collect())
}

fn invalid(column: usize, kind: Type, what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, kind, what.into())
}

fn read_fields(connection: &Connection) -> rusqlite::Result<Vec<StoredPurchaseField>> {
    let mut fields = connection
        .prepare_cached(
            "SELECT f.id, f.place, f.name, f.kind, f.repeatable, f.searchable, f.row_version,
                    (SELECT count(DISTINCT coalesce(v.basket_id, v.invoice_id))
                     FROM purchase_field_values v WHERE v.field_id = f.id)
             FROM purchase_fields f ORDER BY f.place, f.name COLLATE NOCASE, f.id",
        )?
        .query_map([], field_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut options = connection.prepare_cached(
        "SELECT id, label FROM purchase_field_options WHERE field_id = ?1 ORDER BY position, id",
    )?;
    for stored in &mut fields {
        if let PurchaseFieldKind::List(list) = &mut stored.field.kind {
            *list = options
                .query_map([stored.id.0], |row| {
                    Ok(PurchaseOption {
                        id: Some(PurchaseOptionId(row.get(0)?)),
                        label: row.get(1)?,
                    })
                })?
                .take(MAX_OPTIONS)
                .collect::<rusqlite::Result<_>>()?;
        }
    }
    Ok(fields)
}

/// A field without the options of its list.
fn field_row(row: &Row<'_>) -> rusqlite::Result<StoredPurchaseField> {
    let place: String = row.get(1)?;
    let kind: String = row.get(3)?;
    Ok(StoredPurchaseField {
        id: PurchaseFieldId(row.get(0)?),
        field: PurchaseField {
            place: FieldPlace::from_name(&place)
                .ok_or_else(|| invalid(1, Type::Text, "place of a field"))?,
            name: row.get(2)?,
            kind: match kind.as_str() {
                "text" => PurchaseFieldKind::Text,
                "date" => PurchaseFieldKind::Date,
                "list" => PurchaseFieldKind::List(Vec::new()),
                _ => return Err(invalid(3, Type::Text, "kind of a field")),
            },
            repeatable: row.get(4)?,
            searchable: row.get(5)?,
        },
        row_version: row.get(6)?,
        used: row.get(7)?,
    })
}

fn read_values(connection: &Connection, owner: PurchaseOwner) -> rusqlite::Result<Vec<FieldValue>> {
    let (basket, invoice) = columns(owner);
    connection
        .prepare_cached(&format!(
            "SELECT v.field_id, f.kind, v.option_id, v.text FROM purchase_field_values v
             JOIN purchase_fields f ON f.id = v.field_id WHERE {OF_OWNER} ORDER BY v.id"
        ))?
        .query_map(params![basket, invoice], |row| {
            let kind: String = row.get(1)?;
            let value = match row.get::<_, Option<i64>>(2)? {
                Some(option) => HeldValue::Option(PurchaseOptionId(option)),
                None if kind == "date" => HeldValue::Date(
                    row.get::<_, String>(3)?
                        .parse()
                        .map_err(|_| invalid(3, Type::Text, "day of a field"))?,
                ),
                None => HeldValue::Text(row.get(3)?),
            };
            Ok(FieldValue {
                field: PurchaseFieldId(row.get(0)?),
                value,
            })
        })?
        .collect()
}

fn unavailable(error: &impl std::fmt::Display) -> PurchaseFieldsError {
    PurchaseFieldsError::Unavailable(error.to_string())
}

impl PurchaseFields for ElzevirStore {
    fn purchase_fields(&self) -> Result<Vec<StoredPurchaseField>, PurchaseFieldsError> {
        self.readers()
            .read(read_fields)
            .map_err(|error| unavailable(&error))
    }

    fn field_values(&self, owner: PurchaseOwner) -> Result<Vec<FieldValue>, PurchaseFieldsError> {
        self.readers()
            .read(|connection| read_values(connection, owner))
            .map_err(|error| unavailable(&error))
    }

    fn change_fields(
        &self,
        actor: Option<StaffId>,
        command: PurchaseFieldCommand,
    ) -> Result<PurchaseFieldOutput, PurchaseFieldsError> {
        let command = WriteCommand::PurchaseFields(command);
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy | SubmitError::Closed => unavailable(&error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::PurchaseFields(output)) => Ok(output),
            Ok(_) => Err(PurchaseFieldsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::PurchaseFields(refusal))) => {
                Err(refusal.into())
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
