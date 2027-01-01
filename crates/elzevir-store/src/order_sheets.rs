// SPDX-License-Identifier: GPL-3.0-or-later
//! The spreadsheets of baskets on SQLite (docs/specs/acquisitions/order-sheets.md, items 1,
//! 3, 7 and 8): the library's column models, and what a sheet reads of the lines.

use std::collections::BTreeMap;

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_lines::{LineChangeRefusal, LineOutput};
use elzevir_app::order_sheets::{
    ModelColumn, SheetColumn, SheetFormat, SheetLine, SheetModel, SheetModelChange, SheetModelId,
    SheetModelRefusal, SheetRecord, StoredSheetModel,
};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::IdentifierKind;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: SheetModelRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(LineChangeRefusal::SheetModel(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The stored columns: those this version knows (edge case 3).
fn columns(kept: &str) -> Result<Vec<ModelColumn>, serde_json::Error> {
    let listed: Vec<(String, Option<String>)> = serde_json::from_str(kept)?;
    Ok(listed
        .into_iter()
        .filter_map(|(name, heading)| {
            SheetColumn::from_name(&name).map(|column| ModelColumn { column, heading })
        })
        .collect())
}

fn columns_text(model: &SheetModel) -> Checked<String> {
    let listed: Vec<(&str, Option<&str>)> = model
        .columns
        .iter()
        .map(|chosen| (chosen.column.as_str(), chosen.heading.as_deref()))
        .collect();
    serde_json::to_string(&listed)
        .map_err(|error| storage(rusqlite::Error::ToSqlConversionFailure(error.into())))
}

/// The models, by name without regard to case.
pub(crate) fn models(connection: &Connection) -> rusqlite::Result<Vec<StoredSheetModel>> {
    let mut models = connection
        .prepare("SELECT id, name, format, columns, row_version FROM order_sheet_models")?
        .query_map([], |row| {
            let format: String = row.get(2)?;
            Ok(StoredSheetModel {
                id: SheetModelId(row.get(0)?),
                row_version: row.get(4)?,
                model: SheetModel {
                    name: row.get(1)?,
                    format: SheetFormat::from_name(&format).unwrap_or_default(),
                    columns: columns(&row.get::<_, String>(3)?).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(3, Type::Text, error.into())
                    })?,
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    models
        .sort_by_cached_key(|stored| (elzevir_domain::names::plain(&stored.model.name), stored.id));
    Ok(models)
}

/// Refuses an unknown model and one changed since `row_version` was read.
fn current(connection: &Connection, id: SheetModelId, row_version: i64) -> Checked<()> {
    let stored: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM order_sheet_models WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match stored {
        None => Err(refused(SheetModelRefusal::Unknown)),
        Some(stored) if stored != row_version => Err(refused(SheetModelRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// The model checked, with a name no model besides `own` has.
fn checked(
    connection: &Connection,
    model: &SheetModel,
    own: Option<SheetModelId>,
) -> Checked<SheetModel> {
    let model = model.clone().checked().map_err(refused)?;
    let stored = models(connection).map_err(storage)?;
    let (kept, others): (Vec<_>, Vec<_>) = (stored.iter()).partition(|other| Some(other.id) == own);
    let taken = elzevir_domain::names::taken(
        &model.name,
        kept.first().map(|kept| kept.model.name.as_str()),
        others.iter().map(|other| &other.model.name),
    );
    if taken {
        return Err(refused(SheetModelRefusal::NameTaken));
    }
    Ok(model)
}

/// Adds, changes or deletes a model (item 8).
pub(crate) fn change(connection: &Connection, change: &SheetModelChange) -> Checked<LineOutput> {
    match change {
        SheetModelChange::Add(model) => {
            let model = checked(connection, model, None)?;
            connection.execute(
                "INSERT INTO order_sheet_models (name, format, columns) VALUES (?1, ?2, ?3)",
                params![model.name, model.format.as_str(), columns_text(&model)?],
            )
        }
        SheetModelChange::Edit {
            id,
            row_version,
            model,
        } => {
            current(connection, *id, *row_version)?;
            let model = checked(connection, model, Some(*id))?;
            connection.execute(
                "UPDATE order_sheet_models SET name = ?2, format = ?3, columns = ?4,
                     row_version = row_version + 1
                 WHERE id = ?1",
                params![
                    id.0,
                    model.name,
                    model.format.as_str(),
                    columns_text(&model)?
                ],
            )
        }
        SheetModelChange::Delete { id, row_version } => {
            current(connection, *id, *row_version)?;
            connection.execute("DELETE FROM order_sheet_models WHERE id = ?1", [id.0])
        }
    }
    .map_err(storage)?;
    Ok(LineOutput::SheetModelChanged)
}

/// What a sheet reads of each line of a basket besides the line itself.
const FACTS: &str = "SELECT l.id, f.name, bu.description,
        (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
         WHERE c.work_id = i.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
        i.publisher, i.date, i.edition, i.series,
        (SELECT value FROM instance_identifiers
         WHERE instance_id = i.id AND kind = ?2 ORDER BY position LIMIT 1)
     FROM order_lines l
     JOIN funds f ON f.id = l.fund_id
     JOIN budgets bu ON bu.id = f.budget_id
     LEFT JOIN instances i ON i.id = l.instance_id
     WHERE l.basket_id = ?1";

/// The lines of `baskets` that are not cancelled (item 1).
pub(crate) fn lines(
    connection: &Connection,
    baskets: &[BasketId],
) -> rusqlite::Result<Vec<SheetLine>> {
    let mut facts = connection.prepare(FACTS)?;
    let mut sheet = Vec::new();
    for basket in baskets {
        let mut read = facts
            .query_map(
                params![basket.0, i64::from(IdentifierKind::Isbn.code())],
                |row| {
                    let record = SheetRecord {
                        author: row.get(3)?,
                        publisher: row.get(4)?,
                        published: row.get(5)?,
                        edition: row.get(6)?,
                        series: row.get(7)?,
                        isbn: row.get(8)?,
                    };
                    Ok((
                        row.get::<_, i64>(0)?,
                        (row.get::<_, String>(1)?, row.get::<_, String>(2)?, record),
                    ))
                },
            )?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        for line in crate::order_lines::read_lines(connection, *basket)? {
            if line.status == LineStatus::Cancelled {
                continue;
            }
            // A line always has its fund, so the join always finds it.
            if let Some((fund_name, budget, record)) = read.remove(&line.id.0) {
                sheet.push(SheetLine {
                    line,
                    record,
                    fund_name,
                    budget,
                });
            }
        }
    }
    Ok(sheet)
}
