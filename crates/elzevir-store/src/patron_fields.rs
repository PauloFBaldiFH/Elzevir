// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.*_field`: the additional patron fields
//! (docs/specs/circulation/patron-attributes.md, items 1 to 15 and 21 to 26).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_fields::{
    ExtraLine, ExtraProblem, ExtraValue, FieldChange, FieldKind, FieldOption, MAX_VALUES_PER_FIELD,
    PatronExtra, PatronFieldLine, PatronFieldSpec, checked_field, checked_value,
};
use elzevir_app::patrons::{PatronFields, PatronOutput, PatronRefusal, PatronUpdate};
use elzevir_domain::patron::{Cpf, PatronCategoryId, PatronFieldId, PatronFieldOptionId};
use elzevir_domain::patron_field_format::{DateRange, TextFormat, TextLength};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

type Changed = Result<PatronOutput, CommandFailed<WriteRefusal>>;

const TEXT: i64 = 1;
const DATE: i64 = 2;
const LIST: i64 = 3;

/// Applies one change to the fields inside the writer's transaction.
pub(crate) fn change(connection: &Connection, change: &FieldChange) -> Changed {
    match change {
        FieldChange::Create(spec) => {
            name_free(connection, &spec.name, None)?;
            create(connection, spec)
        }
        FieldChange::Update {
            field,
            spec,
            uncover,
        } => {
            let spec = checked_field(spec.clone()).map_err(refused)?;
            name_free(connection, &spec.name, Some(*field))?;
            update(connection, *field, &spec, *uncover)?;
            Ok(PatronOutput::FieldChanged(Some(*field)))
        }
        FieldChange::Delete(field) => {
            if count(
                connection,
                "SELECT count(*) FROM patron_field_values WHERE field_id = ?1",
                field.0,
            )? > 0
            {
                return Err(refused(PatronRefusal::FieldInUse));
            }
            refuse_printed(connection, *field)?;
            connection
                .execute(
                    "DELETE FROM patron_field_options WHERE field_id = ?1",
                    [field.0],
                )
                .map_err(StoreError::from)?;
            let deleted = connection
                .execute("DELETE FROM patron_fields WHERE id = ?1", [field.0])
                .map_err(StoreError::from)?;
            if deleted == 0 {
                return Err(refused(PatronRefusal::UnknownField));
            }
            Ok(PatronOutput::FieldChanged(None))
        }
    }
}

/// Writes a new field. The switch from Koha comes straight here, so two types whose names differ
/// only in accents come as the two they are (names.md, item 4).
pub(crate) fn create(connection: &Connection, spec: &PatronFieldSpec) -> Changed {
    let spec = checked_field(spec.clone()).map_err(refused)?;
    check_shared(connection, &spec, 0)?;
    connection
        .execute(
            "INSERT INTO patron_fields (name, kind, repeatable, is_unique, required,
                 opac_shown, searchable)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                spec.name,
                kind_number(&spec.kind),
                spec.repeatable,
                spec.unique,
                spec.required,
                spec.opac_shown,
                spec.searchable
            ],
        )
        .map_err(StoreError::from)?;
    let field = PatronFieldId(connection.last_insert_rowid());
    write_categories(connection, field, &spec.categories)?;
    write_options(connection, field, &spec.kind)?;
    write_printed(connection, field, spec.printed_on_cards)?;
    write_format(connection, field, &spec.kind).map_err(StoreError::from)?;
    write_purpose(connection, field, spec.purpose.as_deref()).map_err(StoreError::from)?;
    Ok(PatronOutput::FieldChanged(Some(field)))
}

/// Refuses a name another field than `own` has to who reads it.
fn name_free(
    connection: &Connection,
    name: &str,
    own: Option<PatronFieldId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let register = "SELECT id, name FROM patron_fields";
    let own = own.map(|field| field.0);
    if crate::names::taken(connection, register, [], name, own).map_err(StoreError::from)? {
        return Err(refused(PatronRefusal::FieldNameTaken));
    }
    Ok(())
}

/// Refuses a name another field has, or a category that does not exist.
fn check_shared(
    connection: &Connection,
    spec: &PatronFieldSpec,
    field: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let taken = connection
        .query_row(
            "SELECT 1 FROM patron_fields WHERE name = ?1 AND id <> ?2",
            params![spec.name, field],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?
        .is_some();
    if taken {
        return Err(refused(PatronRefusal::FieldNameTaken));
    }
    for category in &spec.categories {
        if count(
            connection,
            "SELECT count(*) FROM patron_categories WHERE id = ?1",
            category.0,
        )? == 0
        {
            return Err(refused(PatronRefusal::UnknownCategory));
        }
    }
    Ok(())
}

/// The columns of the format of a field (spec, item 21).
pub(crate) fn add_format_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "patron_fields",
        &[
            (
                "format",
                "ALTER TABLE patron_fields ADD COLUMN format TEXT NOT NULL DEFAULT 'text'
                     CHECK (format IN ('text', 'digits', 'letters-digits', 'email', 'cpf',
                                       'postal-code', 'phone'))",
            ),
            (
                "shortest",
                "ALTER TABLE patron_fields ADD COLUMN shortest INTEGER NOT NULL DEFAULT 1
                     CHECK (shortest BETWEEN 1 AND 255)",
            ),
            (
                "longest",
                "ALTER TABLE patron_fields ADD COLUMN longest INTEGER NOT NULL DEFAULT 255
                     CHECK (longest BETWEEN 1 AND 255)",
            ),
            (
                "earliest",
                "ALTER TABLE patron_fields ADD COLUMN earliest TEXT",
            ),
            ("latest", "ALTER TABLE patron_fields ADD COLUMN latest TEXT"),
        ],
    )
}

/// The column of what a sensitive field is for (spec, item 27); none for any other field.
pub(crate) fn add_purpose_column(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "patron_fields",
        &[(
            "purpose",
            "ALTER TABLE patron_fields ADD COLUMN purpose TEXT CHECK (purpose <> '')",
        )],
    )
}

/// Keeps what `field` is needed for, when it is sensitive.
fn write_purpose(
    connection: &Connection,
    field: PatronFieldId,
    purpose: Option<&str>,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE patron_fields SET purpose = ?2 WHERE id = ?1",
        params![field.0, purpose],
    )?;
    Ok(())
}

/// Keeps what the values of `field` have to be.
fn write_format(
    connection: &Connection,
    field: PatronFieldId,
    kind: &FieldKind,
) -> rusqlite::Result<()> {
    let format = match kind {
        FieldKind::Text(format) => *format,
        FieldKind::Date(_) | FieldKind::List(_) => TextFormat::default(),
    };
    let (shortest, longest) = format.length().unwrap_or(TextLength::ANY).range();
    let (earliest, latest) = match kind {
        FieldKind::Date(range) => range.ends(),
        FieldKind::Text(_) | FieldKind::List(_) => (None, None),
    };
    connection.execute(
        "UPDATE patron_fields
         SET format = ?2, shortest = ?3, longest = ?4, earliest = ?5, latest = ?6
         WHERE id = ?1",
        params![
            field.0,
            format.name(),
            shortest,
            longest,
            earliest.map(|day| day.to_string()),
            latest.map(|day| day.to_string())
        ],
    )?;
    Ok(())
}

/// The columns that [`kind_of`] reads, from the table `patron_fields`.
const KIND: &str = "kind, format, shortest, longest, earliest, latest";

/// The kind of a field with its format, from the columns of [`KIND`] that start at `first`.
/// The options of a list are not read.
fn kind_of(row: &Row<'_>, first: usize) -> rusqlite::Result<FieldKind> {
    let day = |column: usize| -> rusqlite::Result<Option<Date>> {
        let text: Option<String> = row.get(column)?;
        Ok(text.and_then(|text| text.parse().ok()))
    };
    Ok(match row.get::<_, i64>(first)? {
        DATE => {
            let range = DateRange::new(day(first + 4)?, day(first + 5)?);
            FieldKind::Date(range.unwrap_or_default())
        }
        LIST => FieldKind::List(Vec::new()),
        _ => {
            let length = TextLength::new(row.get(first + 2)?, row.get(first + 3)?);
            let name: String = row.get(first + 1)?;
            let format = TextFormat::from_name(&name, length.unwrap_or(TextLength::ANY));
            FieldKind::Text(format.unwrap_or_default())
        }
    })
}

/// Limits `field` to the patrons of `categories`; none leaves it to every patron (spec,
/// item 1).
fn write_categories(
    connection: &Connection,
    field: PatronFieldId,
    categories: &[PatronCategoryId],
) -> Result<(), CommandFailed<WriteRefusal>> {
    connection
        .execute(
            "DELETE FROM patron_field_categories WHERE field_id = ?1",
            [field.0],
        )
        .map_err(StoreError::from)?;
    for category in categories {
        connection
            .execute(
                "INSERT INTO patron_field_categories (field_id, category_id) VALUES (?1, ?2)",
                [field.0, category.0],
            )
            .map_err(StoreError::from)?;
    }
    Ok(())
}

fn update(
    connection: &Connection,
    field: PatronFieldId,
    spec: &PatronFieldSpec,
    uncover: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(stored) = read_field(connection, field)? else {
        return Err(refused(PatronRefusal::UnknownField));
    };
    if stored.sensitive() && !spec.sensitive() && !uncover {
        return Err(refused(PatronRefusal::FieldStaysSensitive));
    }
    check_shared(connection, spec, field.0)?;
    let held = count(
        connection,
        "SELECT count(*) FROM patron_field_values WHERE field_id = ?1",
        field.0,
    )?;
    if held > 0 && !stored.kind.same_sort(&spec.kind) {
        return Err(refused(PatronRefusal::FieldKindInUse));
    }
    // Koha: Koha::Patron::Attribute::Type::check_repeatables.
    if !spec.repeatable
        && count(
            connection,
            "SELECT count(*) FROM (SELECT 1 FROM patron_field_values WHERE field_id = ?1
             GROUP BY patron_id HAVING count(*) > 1)",
            field.0,
        )? > 0
    {
        return Err(refused(PatronRefusal::FieldHasRepeats));
    }
    // Koha: Koha::Patron::Attribute::Type::check_unique_ids.
    if spec.unique
        && count(
            connection,
            "SELECT count(*) FROM (SELECT 1 FROM patron_field_values WHERE field_id = ?1
             GROUP BY option_id, text HAVING count(DISTINCT patron_id) > 1)",
            field.0,
        )? > 0
    {
        return Err(refused(PatronRefusal::FieldHasShared));
    }
    connection
        .execute(
            "UPDATE patron_fields SET name = ?2, kind = ?3, repeatable = ?4, is_unique = ?5,
                 required = ?6, opac_shown = ?7, searchable = ?8,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                field.0,
                spec.name,
                kind_number(&spec.kind),
                spec.repeatable,
                spec.unique,
                spec.required,
                spec.opac_shown,
                spec.searchable
            ],
        )
        .map_err(StoreError::from)?;
    write_categories(connection, field, &spec.categories)?;
    write_options(connection, field, &spec.kind)?;
    if stored.printed_on_cards && !spec.printed_on_cards {
        refuse_printed(connection, field)?;
    }
    write_format(connection, field, &spec.kind).map_err(StoreError::from)?;
    write_purpose(connection, field, spec.purpose.as_deref()).map_err(StoreError::from)?;
    write_printed(connection, field, spec.printed_on_cards)
}

/// Marks `field` printed on cards, or not (patron-cards.md, item 15).
fn write_printed(
    connection: &Connection,
    field: PatronFieldId,
    printed: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let sql = if printed {
        "INSERT OR IGNORE INTO card_printed_fields (field_id) VALUES (?1)"
    } else {
        "DELETE FROM card_printed_fields WHERE field_id = ?1"
    };
    connection
        .execute(sql, [field.0])
        .map_err(StoreError::from)?;
    Ok(())
}

/// Refuses to stop printing, or to delete, a field card designs print, read from their
/// documents (patron-cards.md, item 15). A part is a JSON string (`"FullName"`) or an
/// object (`{"AdditionalField": 3}`), and only an object is read as JSON.
fn refuse_printed(
    connection: &Connection,
    field: PatronFieldId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let designs = count(
        connection,
        "SELECT count(*) FROM card_designs d
         WHERE EXISTS (SELECT 1 FROM json_each(d.design, '$.elements') e,
                           json_each(e.value, '$.Text.parts') p
                       WHERE CASE WHEN p.type = 'object'
                             THEN json_extract(p.value, '$.AdditionalField') END = ?1)",
        field.0,
    )?;
    if designs > 0 {
        return Err(refused(PatronRefusal::FieldPrintedOnCards {
            designs: u32::try_from(designs).unwrap_or(u32::MAX),
        }));
    }
    Ok(())
}

/// Makes the stored options those of `kind`: kept ones renamed and moved, new ones added,
/// the rest removed unless a patron holds them.
fn write_options(
    connection: &Connection,
    field: PatronFieldId,
    kind: &FieldKind,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let options: &[FieldOption] = match kind {
        FieldKind::List(options) => options,
        FieldKind::Text(_) | FieldKind::Date(_) => &[],
    };
    let kept: Vec<i64> = options
        .iter()
        .filter_map(|option| option.id.map(|id| id.0))
        .collect();
    let stored = option_ids(connection, field)?;
    if kept.iter().any(|id| !stored.contains(id)) {
        return Err(refused(PatronRefusal::UnknownField));
    }
    for gone in stored.iter().filter(|id| !kept.contains(id)) {
        if count(
            connection,
            "SELECT count(*) FROM patron_field_values WHERE option_id = ?1",
            *gone,
        )? > 0
        {
            return Err(refused(PatronRefusal::FieldOptionInUse));
        }
        connection
            .execute("DELETE FROM patron_field_options WHERE id = ?1", [gone])
            .map_err(StoreError::from)?;
    }
    // Labels move out of the way first, so a swap of two labels does not hit UNIQUE.
    connection
        .execute(
            "UPDATE patron_field_options SET label = char(1) || id WHERE field_id = ?1",
            [field.0],
        )
        .map_err(StoreError::from)?;
    for (position, option) in options.iter().enumerate() {
        let position = i64::try_from(position).unwrap_or(i64::MAX);
        match option.id {
            Some(id) => connection.execute(
                "UPDATE patron_field_options SET label = ?2, position = ?3 WHERE id = ?1",
                params![id.0, option.label, position],
            ),
            None => connection.execute(
                "INSERT INTO patron_field_options (field_id, label, position) VALUES (?1, ?2, ?3)",
                params![field.0, option.label, position],
            ),
        }
        .map_err(StoreError::from)?;
    }
    Ok(())
}

/// The options of `field`, in the library's order.
pub(crate) fn option_ids(
    connection: &Connection,
    field: PatronFieldId,
) -> Result<Vec<i64>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT id FROM patron_field_options WHERE field_id = ?1 ORDER BY position, id",
    )?;
    let ids = statement.query_map([field.0], |row| row.get(0))?;
    Ok(ids.collect::<rusqlite::Result<Vec<i64>>>()?)
}

fn count(connection: &Connection, sql: &str, id: i64) -> Result<i64, StoreError> {
    Ok(connection.query_row(sql, [id], |row| row.get(0))?)
}

const fn kind_number(kind: &FieldKind) -> i64 {
    match kind {
        FieldKind::Text(_) => TEXT,
        FieldKind::Date(_) => DATE,
        FieldKind::List(_) => LIST,
    }
}

/// One stored field, with its options in order.
fn read_field(
    connection: &Connection,
    field: PatronFieldId,
) -> Result<Option<PatronFieldSpec>, StoreError> {
    Ok(fields(connection)?
        .into_iter()
        .find(|line| line.id == field)
        .map(|line| line.spec))
}

/// Every field, by name, with its options and how many patrons hold a value.
pub(crate) fn fields(connection: &Connection) -> Result<Vec<PatronFieldLine>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT f.id, f.name, f.repeatable, f.is_unique, f.required,
                f.opac_shown, f.searchable,
                (SELECT count(DISTINCT v.patron_id) FROM patron_field_values v
                 WHERE v.field_id = f.id),
                EXISTS (SELECT 1 FROM card_printed_fields c WHERE c.field_id = f.id),
                f.kind, f.format, f.shortest, f.longest, f.earliest, f.latest, f.purpose
         FROM patron_fields f ORDER BY f.name COLLATE NAMES, f.id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            PatronFieldId(row.get(0)?),
            row.get::<_, String>(1)?,
            kind_of(row, 9)?,
            [
                row.get::<_, bool>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ],
            u64::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
            row.get::<_, bool>(8)?,
            row.get::<_, Option<String>>(15)?,
        ))
    })?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut options = connection.prepare_cached(
        "SELECT id, label FROM patron_field_options WHERE field_id = ?1 ORDER BY position, id",
    )?;
    let mut categories = connection.prepare_cached(
        "SELECT category_id FROM patron_field_categories WHERE field_id = ?1 ORDER BY category_id",
    )?;
    let mut lines = Vec::with_capacity(rows.len());
    for (
        id,
        name,
        kind,
        [repeatable, unique, required, opac_shown, searchable],
        patrons,
        printed_on_cards,
        purpose,
    ) in rows
    {
        let kind = match kind {
            FieldKind::List(_) => FieldKind::List(
                options
                    .query_map([id.0], |row| {
                        Ok(FieldOption {
                            id: Some(PatronFieldOptionId(row.get(0)?)),
                            label: row.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?,
            ),
            other => other,
        };
        lines.push(PatronFieldLine {
            id,
            spec: PatronFieldSpec {
                name,
                kind,
                repeatable,
                unique,
                required,
                categories: categories
                    .query_map([id.0], |row| row.get(0).map(PatronCategoryId))?
                    .collect::<rusqlite::Result<_>>()?,
                opac_shown,
                searchable,
                printed_on_cards,
                purpose,
            },
            patrons,
        });
    }
    Ok(lines)
}

/// A field that applies to a patron: id, kind, repeatable, unique, required.
type Applying = (i64, FieldKind, bool, bool, bool);

fn applying_of(row: &Row<'_>) -> rusqlite::Result<Applying> {
    Ok((
        row.get(0)?,
        kind_of(row, 4)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
    ))
}

/// The fields that apply to a patron of `category`.
fn applying(
    connection: &Connection,
    category: PatronCategoryId,
) -> Result<Vec<Applying>, StoreError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT id, repeatable, is_unique, required, {KIND} FROM patron_fields
         WHERE NOT EXISTS (SELECT 1 FROM patron_field_categories c
                           WHERE c.field_id = patron_fields.id)
            OR EXISTS (SELECT 1 FROM patron_field_categories c
                       WHERE c.field_id = patron_fields.id AND c.category_id = ?1)"
    ))?;
    let rows = statement.query_map([category.0], applying_of)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn bad(field: i64, problem: ExtraProblem) -> CommandFailed<WriteRefusal> {
    refused(PatronRefusal::BadExtra(PatronFieldId(field), problem))
}

/// Whether a field of this kind holds a text such as this: any text, or a date.
pub(crate) fn holds_text(kind: i64, text: &str) -> bool {
    match kind {
        TEXT => true,
        DATE => text.parse::<Date>().is_ok(),
        _ => false,
    }
}

/// Refuses a patron without a value for a required field of their category (spec,
/// items 5 and 10); only the staff form asks, so the Koha migration does not. What stays
/// covered in an `edit` is a value too (item 29).
pub(crate) fn check_required(
    connection: &Connection,
    fields: &PatronFields,
    edit: Option<&PatronUpdate>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let covered = match edit {
        Some(edit) => covered_but(connection, edit.patron.0, &edit.sensitive.shown)?,
        None => Vec::new(),
    };
    for (field, _, _, _, required) in applying(connection, fields.category)? {
        let held = fields.extra.iter().any(|extra| {
            extra.field.0 == field && matches!(checked_value(extra.value.clone()), Ok(Some(_)))
        });
        if required && !held && !covered.contains(&field) {
            return Err(bad(field, ExtraProblem::Missing));
        }
    }
    Ok(())
}

/// The fields `patron` holds a value for and that are for other categories than `category`.
fn of_other_category(
    connection: &Connection,
    patron: i64,
    category: PatronCategoryId,
) -> Result<Vec<Applying>, StoreError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT id, repeatable, is_unique, required, {KIND} FROM patron_fields
         WHERE EXISTS (SELECT 1 FROM patron_field_categories c
                       WHERE c.field_id = patron_fields.id)
           AND NOT EXISTS (SELECT 1 FROM patron_field_categories c
                           WHERE c.field_id = patron_fields.id AND c.category_id = ?1)
           AND id IN (SELECT field_id FROM patron_field_values WHERE patron_id = ?2)"
    ))?;
    let rows = statement.query_map(params![category.0, patron], applying_of)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// The sensitive fields that `patron` holds a value for, by id.
pub(crate) fn covered_of(
    connection: &Connection,
    patron: i64,
) -> rusqlite::Result<Vec<PatronFieldId>> {
    let mut statement = connection.prepare_cached(
        "SELECT id FROM patron_fields
         WHERE purpose IS NOT NULL
           AND id IN (SELECT field_id FROM patron_field_values WHERE patron_id = ?1)
         ORDER BY id",
    )?;
    let rows = statement.query_map([patron], |row| row.get(0).map(PatronFieldId))?;
    rows.collect()
}

/// The sensitive fields of `patron` with a value that nobody asked to see: none of the ones
/// in `shown` (spec, item 29).
fn covered_but(
    connection: &Connection,
    patron: i64,
    shown: &[PatronFieldId],
) -> Result<Vec<i64>, StoreError> {
    let covered = covered_of(connection, patron)?;
    let covered = covered.iter().filter(|field| !shown.contains(field));
    Ok(covered.map(|field| field.0).collect())
}

/// A value as its table keeps it: field, option and text.
type ValueRow = (i64, Option<i64>, Option<String>);

/// The row of a value of a field of `kind`, or the refusal of one that does not fit it. A
/// value outside the format that the patron has already, in a row of `held`, stays as it is
/// (spec, item 23).
fn value_row(
    connection: &Connection,
    (field, kind): (i64, &FieldKind),
    held: &[ValueRow],
    value: ExtraValue,
) -> Result<ValueRow, CommandFailed<WriteRefusal>> {
    let text = match &value {
        ExtraValue::Text(text) => Some(text.clone()),
        ExtraValue::Date(day) => Some(day.to_string()),
        ExtraValue::Option(_) => None,
    };
    let as_held = (field, None, text);
    let value = match kind.written(value) {
        Ok(Some(_)) | Err(ExtraProblem::Format) if held.contains(&as_held) => return Ok(as_held),
        Ok(Some(value)) => value,
        Err(problem) => return Err(bad(field, problem)),
        Ok(None) => return Err(bad(field, ExtraProblem::Invalid)),
    };
    match value {
        ExtraValue::Text(text) => Ok((field, None, Some(text))),
        ExtraValue::Date(day) => Ok((field, None, Some(day.to_string()))),
        ExtraValue::Option(option) => {
            let owned: i64 = connection
                .query_row(
                    "SELECT count(*) FROM patron_field_options WHERE id = ?1 AND field_id = ?2",
                    params![option.0, field],
                    |row| row.get(0),
                )
                .map_err(StoreError::from)?;
            if owned == 0 {
                return Err(bad(field, ExtraProblem::Invalid));
            }
            Ok((field, Some(option.0), None))
        }
    }
}

/// The values `patron` holds, as their rows.
fn held_rows(connection: &Connection, patron: i64) -> rusqlite::Result<Vec<ValueRow>> {
    let mut statement = connection.prepare_cached(
        "SELECT field_id, option_id, text FROM patron_field_values WHERE patron_id = ?1",
    )?;
    let rows = statement.query_map([patron], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    rows.collect()
}

/// Whether another patron than `patron` holds the value of `row`.
///
/// Koha: `Koha::Patron::Attribute::unique_ok`.
fn taken(
    connection: &Connection,
    patron: i64,
    (field, option, text): &ValueRow,
) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM patron_field_values
             WHERE field_id = ?1 AND patron_id <> ?2 AND option_id IS ?3 AND text IS ?4",
            params![field, patron, option, text],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Replaces the values of `patron` with those of `fields` (spec, items 9 to 11a), each
/// checked against its field and, for a unique field, against the other patrons. A field of
/// another category than the patron's takes no new patron: who holds a value of it keeps it,
/// or gets the one in `fields`, and only a field of `erase` loses it. A sensitive field with a
/// value keeps it whatever `fields` and `erase` say, unless it is one of `shown` (item 29).
///
/// Koha: `members/memberentry.pl`, which posts the hidden fields of another category too.
pub(crate) fn write_values(
    connection: &Connection,
    patron: i64,
    fields: &PatronFields,
    (erase, shown): (&[PatronFieldId], &[PatronFieldId]),
) -> Result<(), CommandFailed<WriteRefusal>> {
    let covered = covered_but(connection, patron, shown)?;
    let mut known = applying(connection, fields.category)?;
    let mut kept = of_other_category(connection, patron, fields.category)?;
    kept.retain(|(id, ..)| !erase.contains(&PatronFieldId(*id)));
    known.extend(kept.iter().cloned());
    known.retain(|(id, ..)| !covered.contains(id));
    let before = held_rows(connection, patron).map_err(StoreError::from)?;
    let mut rows: Vec<ValueRow> = Vec::new();
    for extra in &fields.extra {
        let field = extra.field.0;
        let Some((_, kind, repeatable, unique, _)) = known.iter().find(|(id, ..)| *id == field)
        else {
            continue;
        };
        let Some(value) =
            checked_value(extra.value.clone()).map_err(|problem| bad(field, problem))?
        else {
            continue;
        };
        let row = value_row(connection, (field, kind), &before, value)?;
        if rows.contains(&row) {
            continue;
        }
        let held = rows.iter().filter(|(id, ..)| *id == field).count();
        if (!*repeatable && held >= 1) || held >= MAX_VALUES_PER_FIELD {
            return Err(bad(field, ExtraProblem::Repeated));
        }
        if *unique && taken(connection, patron, &row)? {
            return Err(bad(field, ExtraProblem::Taken));
        }
        rows.push(row);
    }
    kept.retain(|(id, ..)| rows.iter().all(|(field, ..)| field != id));
    let kept = kept.iter().map(|(id, ..)| *id);
    let untouched: Vec<i64> = kept.chain(covered).collect();
    let untouched = serde_json::to_string(&untouched).map_err(StoreError::from)?;
    connection
        .execute(
            "DELETE FROM patron_field_values
             WHERE patron_id = ?1 AND field_id NOT IN (SELECT value FROM json_each(?2))",
            params![patron, untouched],
        )
        .map_err(StoreError::from)?;
    for (field, option, text) in rows {
        connection
            .execute(
                "INSERT INTO patron_field_values (patron_id, field_id, option_id, text)
                 VALUES (?1, ?2, ?3, ?4)",
                params![patron, field, option, text],
            )
            .map_err(StoreError::from)?;
    }
    Ok(())
}

/// The values `patron` holds, by field name and in the order they were saved, without the
/// ones of the sensitive fields ([`covered_of`]).
pub(crate) fn values_of(
    connection: &Connection,
    patron: i64,
) -> rusqlite::Result<Vec<PatronExtra>> {
    values(connection, patron, false)
}

/// The values `patron` holds for the sensitive fields, for who asked to see them (spec,
/// item 28).
pub(crate) fn sensitive_of(
    connection: &Connection,
    patron: i64,
) -> rusqlite::Result<Vec<PatronExtra>> {
    values(connection, patron, true)
}

fn values(
    connection: &Connection,
    patron: i64,
    sensitive: bool,
) -> rusqlite::Result<Vec<PatronExtra>> {
    let mut statement = connection.prepare_cached(
        "SELECT v.field_id, f.kind, v.option_id, v.text FROM patron_field_values v
         JOIN patron_fields f ON f.id = v.field_id
         WHERE v.patron_id = ?1 AND (f.purpose IS NOT NULL) = ?2 ORDER BY f.name COLLATE NAMES, v.id",
    )?;
    let rows = statement.query_map(params![patron, sensitive], |row| {
        let value = match (
            row.get::<_, Option<i64>>(2)?,
            row.get::<_, Option<String>>(3)?,
        ) {
            (Some(option), _) => ExtraValue::Option(PatronFieldOptionId(option)),
            (None, Some(text)) if row.get::<_, i64>(1)? == DATE => {
                ExtraValue::Date(text.parse().map_err(|error: jiff::Error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        error.into(),
                    )
                })?)
            }
            (None, text) => ExtraValue::Text(text.unwrap_or_default()),
        };
        Ok(PatronExtra {
            field: PatronFieldId(row.get(0)?),
            value,
        })
    })?;
    rows.collect()
}

/// The values `patron` holds as the record shows them; with `opac`, only the fields shown
/// on the OPAC (spec, items 12 and 13). A sensitive field has one line, without the value
/// (item 28).
pub(crate) fn lines_of(
    connection: &Connection,
    patron: i64,
    opac: bool,
) -> rusqlite::Result<Vec<ExtraLine>> {
    let mut statement = connection.prepare_cached(
        "SELECT f.name, coalesce(o.label, v.text), f.format = 'cpf',
                CASE WHEN NOT EXISTS (SELECT 1 FROM patron_field_categories own
                                      WHERE own.field_id = f.id
                                        AND own.category_id = p.category_id)
                THEN (SELECT group_concat(c.name, ', ' ORDER BY c.name COLLATE NAMES)
                      FROM patron_field_categories l
                      JOIN patron_categories c ON c.id = l.category_id
                      WHERE l.field_id = f.id) END,
                f.purpose IS NOT NULL
         FROM patron_field_values v
         JOIN patron_fields f ON f.id = v.field_id
         JOIN patrons p ON p.id = v.patron_id
         LEFT JOIN patron_field_options o ON o.id = v.option_id
         WHERE v.patron_id = ?1 AND (?2 = 0 OR f.opac_shown = 1)
           AND (f.purpose IS NULL
                OR v.id = (SELECT min(w.id) FROM patron_field_values w
                           WHERE w.patron_id = v.patron_id AND w.field_id = v.field_id))
         ORDER BY f.name COLLATE NAMES, v.id",
    )?;
    let rows = statement.query_map(params![patron, opac], |row| {
        let covered = row.get(4)?;
        Ok(ExtraLine {
            name: row.get(0)?,
            covered,
            value: match (row.get::<_, String>(1)?, row.get(2)?) {
                // As the CPF of the record (spec, item 25).
                _ if covered => String::new(),
                (value, true) => Cpf::parse(&value).map_or(value, |cpf| cpf.masked()),
                (value, false) => value,
            },
            other_category: row.get(3)?,
        })
    })?;
    rows.collect()
}

/// How many patrons hold a value outside the format of each field that has one; a field
/// without any is left out (spec, item 23).
pub(crate) fn outside_format(
    connection: &Connection,
) -> Result<Vec<(PatronFieldId, u64)>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT patron_id, text FROM patron_field_values
         WHERE field_id = ?1 AND text IS NOT NULL ORDER BY patron_id",
    )?;
    let mut outside = Vec::new();
    for line in fields(connection)? {
        let free = [FieldKind::TEXT, FieldKind::DATE].contains(&line.spec.kind);
        if free || matches!(line.spec.kind, FieldKind::List(_)) {
            continue;
        }
        let fits = |text: &str| match &line.spec.kind {
            FieldKind::Text(format) => format.written(text).is_some(),
            FieldKind::Date(range) => text.parse().is_ok_and(|day| range.takes(day)),
            FieldKind::List(_) => true,
        };
        let mut rows = statement.query([line.id.0])?;
        let (mut patrons, mut last) = (0_u64, None);
        while let Some(row) = rows.next()? {
            let patron: i64 = row.get(0)?;
            if last != Some(patron) && !fits(row.get_ref(1)?.as_str().unwrap_or_default()) {
                patrons += 1;
                last = Some(patron);
            }
        }
        if patrons > 0 {
            outside.push((line.id, patrons));
        }
    }
    Ok(outside)
}
