// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's printer profiles, label and card templates, label layouts, images and card layouts
//! written by the switch (docs/specs/catalog/labels.md, items 27 to 30 and 50;
//! docs/specs/circulation/patron-cards.md, items 28 and 29). Koha's numbers stay in
//! `koha_keys`, kind 16 for a sheet, 17 for an adjustment, 18 for a label design, 22 for a
//! library image and 23 for a card design, never in the rows.
//!
//! The plan already fitted each row to the rules of sheets and adjustments; switching again
//! leaves a row already as Koha has it untouched (its version stays), updates in place a
//! row Koha changed since, and writes again a row the library deleted, whose Koha number
//! went with it.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{
    KohaAdjustment, KohaCardDesign, KohaDesign, KohaImage, KohaPrintBatch, KohaSheet,
};
use elzevir_app::print_settings::{
    FactorySheet, MAX_LIBRARY_IMAGES, MAX_NAME, PrintSettingsOutput, PrintSwitched, SwitchCounts,
    SwitchRenamed, SwitchedRow,
};
use elzevir_domain::card_design::CardElement;
use elzevir_domain::print_sheet::SheetKind;
use rusqlite::types::ToSql;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a sheet, by `creator_templates.template_id`.
pub(crate) const SHEET_KEY: i64 = 16;

/// `koha_keys.kind` of an adjustment, by `printers_profile.profile_id`.
pub(crate) const ADJUSTMENT_KEY: i64 = 17;

/// `koha_keys.kind` of a label design, by `creator_layouts.layout_id`.
pub(crate) const DESIGN_KEY: i64 = 18;

/// `koha_keys.kind` of a library image, by `creator_images.image_id`.
pub(crate) const IMAGE_KEY: i64 = 22;

/// `koha_keys.kind` of a card design, by `creator_layouts.layout_id`.
pub(crate) const CARD_DESIGN_KEY: i64 = 23;

/// The most " (n)" suffixes tried before a name is given up as taken.
const MAX_SUFFIX: u32 = 999;

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The tables, whose names are fixed here and never come from outside.
#[derive(Clone, Copy)]
enum Table {
    Sheets,
    Adjustments,
    Designs,
    Images,
    CardDesigns,
}

impl Table {
    const fn key(self) -> i64 {
        match self {
            Self::Sheets => SHEET_KEY,
            Self::Adjustments => ADJUSTMENT_KEY,
            Self::Designs => DESIGN_KEY,
            Self::Images => IMAGE_KEY,
            Self::CardDesigns => CARD_DESIGN_KEY,
        }
    }
}

/// The row an earlier switch brought, if it is still here. Deleting a row forgets its Koha
/// number, so a row the library deleted comes again as new.
fn earlier(connection: &Connection, table: Table, koha_id: u64) -> Checked<Option<i64>> {
    let sql = match table {
        Table::Sheets => {
            "SELECT s.id FROM koha_keys k JOIN print_sheets s ON s.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2"
        }
        Table::Adjustments => {
            "SELECT a.id FROM koha_keys k JOIN printer_adjustments a ON a.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2"
        }
        Table::Designs => {
            "SELECT d.id FROM koha_keys k JOIN label_designs d ON d.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2"
        }
        Table::Images => {
            "SELECT i.id FROM koha_keys k JOIN print_images i ON i.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2"
        }
        Table::CardDesigns => {
            "SELECT c.id FROM koha_keys k JOIN card_designs c ON c.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2"
        }
    };
    connection
        .query_row(sql, params![table.key(), koha_id.to_string()], |row| {
            row.get(0)
        })
        .optional()
        .map_err(storage)
}

/// Whether another row than `except` has `name`, ignoring case; sheets only within `kind`.
fn taken(
    connection: &Connection,
    table: Table,
    kind: SheetKind,
    name: &str,
    except: Option<i64>,
) -> Checked<bool> {
    let sql = match table {
        Table::Sheets => {
            "SELECT EXISTS (SELECT 1 FROM print_sheets
                 WHERE kind = ?1 AND name = ?2 AND id IS NOT ?3)"
        }
        Table::Adjustments => {
            "SELECT EXISTS (SELECT 1 FROM printer_adjustments
                 WHERE ?1 IS NOT NULL AND name = ?2 AND id IS NOT ?3)"
        }
        Table::Designs => {
            "SELECT EXISTS (SELECT 1 FROM label_designs
                 WHERE ?1 IS NOT NULL AND name = ?2 AND id IS NOT ?3)"
        }
        Table::Images => {
            let sql = "SELECT name FROM print_images WHERE id IS NOT ?1";
            return folded_taken(connection, sql, name, except);
        }
        Table::CardDesigns => {
            let sql = "SELECT name FROM card_designs WHERE name IS NOT NULL AND id IS NOT ?1";
            return folded_taken(connection, sql, name, except);
        }
    };
    connection
        .query_row(
            sql,
            params![crate::print_settings::kind_code(kind), name, except],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// Whether another row than `except` has `name`, with every letter folded, as the image
/// and card design commands compare names (`NOCASE` folds only ASCII). `sql` reads the
/// other rows' names and is fixed here, never from outside.
fn folded_taken(
    connection: &Connection,
    sql: &'static str,
    name: &str,
    except: Option<i64>,
) -> Checked<bool> {
    let folded = name.to_lowercase();
    let mut statement = connection.prepare(sql).map_err(storage)?;
    let names = statement
        .query_map([except], |row| row.get::<_, String>(0))
        .map_err(storage)?;
    for other in names {
        if other.map_err(storage)?.to_lowercase() == folded {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Koha's name, or the first "name (n)" no other row has, cut to fit (item 29).
fn free_name(
    connection: &Connection,
    table: Table,
    kind: SheetKind,
    name: &str,
    except: Option<i64>,
) -> Checked<String> {
    if !taken(connection, table, kind, name, except)? {
        return Ok(name.to_owned());
    }
    for n in 2..=MAX_SUFFIX {
        let suffix = format!(" ({n})");
        let room = MAX_NAME.saturating_sub(suffix.chars().count());
        let stem: String = name.chars().take(room).collect();
        let candidate = format!("{}{suffix}", stem.trim_end());
        if !taken(connection, table, kind, &candidate, except)? {
            return Ok(candidate);
        }
    }
    Err(CommandFailed::Rejected(WriteRefusal::PrintSettings(
        elzevir_app::print_settings::PrintSettingsRefusal::NameTaken,
    )))
}

fn remember(connection: &Connection, table: Table, koha_id: u64, id: i64) -> Checked<()> {
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![table.key(), koha_id.to_string(), id],
        )
        .map_err(storage)?;
    Ok(())
}

/// What happened to one row, to count it.
enum Outcome {
    Added,
    Updated,
    Unchanged,
}

fn count(counts: &mut SwitchCounts, outcome: &Outcome) {
    match outcome {
        Outcome::Added => counts.added += 1,
        Outcome::Updated => counts.updated += 1,
        Outcome::Unchanged => counts.unchanged += 1,
    }
}

/// Writes `values` (`?2` on) as the row an earlier switch left, or as a new row. `same` asks
/// whether the row `?1` already holds them; `update` and `insert` write them.
struct Statements {
    same: &'static str,
    update: &'static str,
    insert: &'static str,
}

const ADJUSTMENT_SQL: Statements = Statements {
    same: "SELECT EXISTS (SELECT 1 FROM printer_adjustments WHERE id = ?1
               AND name IS ?2 COLLATE BINARY AND tray IS ?3 AND unit IS ?4
               AND offset_across IS ?5 AND offset_down IS ?6 AND creep_across IS ?7
               AND creep_down IS ?8)",
    update: "UPDATE printer_adjustments SET name = ?2, tray = ?3, unit = ?4, offset_across = ?5,
                 offset_down = ?6, creep_across = ?7, creep_down = ?8,
                 row_version = row_version + 1
             WHERE id = ?1",
    insert: "INSERT INTO printer_adjustments (name, tray, unit, offset_across, offset_down,
                 creep_across, creep_down)
             VALUES (?2, ?3, ?4, ?5, ?6, ?7, ?8)",
};

const SHEET_SQL: Statements = Statements {
    same: "SELECT EXISTS (SELECT 1 FROM print_sheets WHERE id = ?1 AND kind IS ?2
               AND name IS ?3 COLLATE BINARY AND description IS ?4 AND unit IS ?5
               AND page_width IS ?6 AND page_height IS ?7 AND label_width IS ?8
               AND label_height IS ?9 AND top_margin IS ?10 AND left_margin IS ?11
               AND top_padding IS ?12 AND left_padding IS ?13 AND columns IS ?14
               AND rows IS ?15 AND column_gap IS ?16 AND row_gap IS ?17
               AND adjustment_id IS ?18)",
    update: "UPDATE print_sheets SET kind = ?2, name = ?3, description = ?4, unit = ?5,
                 page_width = ?6, page_height = ?7, label_width = ?8, label_height = ?9,
                 top_margin = ?10, left_margin = ?11, top_padding = ?12, left_padding = ?13,
                 columns = ?14, rows = ?15, column_gap = ?16, row_gap = ?17,
                 adjustment_id = ?18, row_version = row_version + 1
             WHERE id = ?1",
    insert: "INSERT INTO print_sheets (kind, name, description, unit, page_width, page_height,
                 label_width, label_height, top_margin, left_margin, top_padding, left_padding,
                 columns, rows, column_gap, row_gap, adjustment_id)
             VALUES (?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18)",
};

/// Writes one row by `sql`; `values` starts with the earlier row's id, or none.
fn write(
    connection: &Connection,
    sql: &Statements,
    here: Option<i64>,
    values: &[&dyn ToSql],
) -> Checked<(i64, Outcome)> {
    if let Some(id) = here {
        let same: bool = connection
            .query_row(sql.same, values, |row| row.get(0))
            .map_err(storage)?;
        if same {
            return Ok((id, Outcome::Unchanged));
        }
        connection.execute(sql.update, values).map_err(storage)?;
        return Ok((id, Outcome::Updated));
    }
    connection.execute(sql.insert, values).map_err(storage)?;
    Ok((connection.last_insert_rowid(), Outcome::Added))
}

fn adjustment(
    connection: &Connection,
    koha: &KohaAdjustment,
    done: &mut PrintSwitched,
) -> Checked<i64> {
    use elzevir_domain::print_sheet::AdjustmentLength as L;
    let here = earlier(connection, Table::Adjustments, koha.koha_id)?;
    let name = free_name(
        connection,
        Table::Adjustments,
        SheetKind::Labels,
        &koha.name,
        here,
    )?;
    let length = |which| koha.adjustment.length(which).micrometres();
    let (id, outcome) = write(
        connection,
        &ADJUSTMENT_SQL,
        here,
        params![
            here,
            name,
            koha.tray,
            koha.unit.code(),
            length(L::OffsetAcross),
            length(L::OffsetDown),
            length(L::CreepAcross),
            length(L::CreepDown),
        ],
    )?;
    if !matches!(outcome, Outcome::Unchanged) && name != koha.name {
        done.renamed.push(SwitchRenamed {
            row: SwitchedRow::Adjustment,
            koha_id: koha.koha_id,
            name,
        });
    }
    count(&mut done.adjustments, &outcome);
    remember(connection, Table::Adjustments, koha.koha_id, id)?;
    Ok(id)
}

fn sheet(
    connection: &Connection,
    koha: &KohaSheet,
    adjustments: &BTreeMap<u64, i64>,
    done: &mut PrintSwitched,
) -> Checked<i64> {
    let here = earlier(connection, Table::Sheets, koha.koha_id)?;
    let name = free_name(connection, Table::Sheets, koha.kind, &koha.name, here)?;
    let g = koha.sheet.geometry();
    let adjustment = koha
        .profile
        .and_then(|profile| adjustments.get(&profile).copied());
    let (id, outcome) = write(
        connection,
        &SHEET_SQL,
        here,
        params![
            here,
            crate::print_settings::kind_code(koha.kind),
            name,
            koha.description,
            koha.unit.code(),
            g.page_width.micrometres(),
            g.page_height.micrometres(),
            g.label_width.micrometres(),
            g.label_height.micrometres(),
            g.top_margin.micrometres(),
            g.left_margin.micrometres(),
            g.top_padding.micrometres(),
            g.left_padding.micrometres(),
            g.columns,
            g.rows,
            g.column_gap.micrometres(),
            g.row_gap.micrometres(),
            adjustment,
        ],
    )?;
    if !matches!(outcome, Outcome::Unchanged) && name != koha.name {
        done.renamed.push(SwitchRenamed {
            row: SwitchedRow::Sheet,
            koha_id: koha.koha_id,
            name,
        });
    }
    count(&mut done.sheets, &outcome);
    remember(connection, Table::Sheets, koha.koha_id, id)?;
    Ok(id)
}

/// The SQL of a label design: the name and the design. A preferred sheet or description the
/// library gave is kept, since Koha's layouts have neither.
const DESIGN_SQL: Statements = Statements {
    same: "SELECT EXISTS (SELECT 1 FROM label_designs WHERE id = ?1
               AND name IS ?2 COLLATE BINARY AND design IS ?3)",
    update: "UPDATE label_designs SET name = ?2, design = ?3, row_version = row_version + 1
             WHERE id = ?1",
    insert: "INSERT INTO label_designs (name, design) VALUES (?2, ?3)",
};

fn design(connection: &Connection, koha: &KohaDesign, done: &mut PrintSwitched) -> Checked<()> {
    let here = earlier(connection, Table::Designs, koha.koha_id)?;
    let name = free_name(
        connection,
        Table::Designs,
        SheetKind::Labels,
        &koha.name,
        here,
    )?;
    let document = crate::label_designs::document(&koha.design)?;
    let (id, outcome) = write(connection, &DESIGN_SQL, here, params![here, name, document])?;
    if !matches!(outcome, Outcome::Unchanged) && name != koha.name {
        done.renamed.push(SwitchRenamed {
            row: SwitchedRow::Design,
            koha_id: koha.koha_id,
            name,
        });
    }
    count(&mut done.designs, &outcome);
    remember(connection, Table::Designs, koha.koha_id, id)
}

/// The SQL of a library image: the name and the file. The state the library gave is kept.
const IMAGE_SQL: Statements = Statements {
    same: "SELECT EXISTS (SELECT 1 FROM print_images WHERE id = ?1
               AND name IS ?2 COLLATE BINARY AND media_type IS ?3 AND bytes IS ?4
               AND sha256 IS ?5 AND width IS ?6 AND height IS ?7)",
    update: "UPDATE print_images SET name = ?2, media_type = ?3, bytes = ?4, sha256 = ?5,
                 width = ?6, height = ?7, row_version = row_version + 1
             WHERE id = ?1",
    insert: "INSERT INTO print_images (name, media_type, bytes, sha256, width, height)
             VALUES (?2, ?3, ?4, ?5, ?6, ?7)",
};

/// Writes one Koha image; `None` when it is new and the library keeps
/// [`MAX_LIBRARY_IMAGES`] already (patron-cards.md, item 28).
fn image(
    connection: &Connection,
    koha: &KohaImage,
    done: &mut PrintSwitched,
) -> Checked<Option<i64>> {
    let here = earlier(connection, Table::Images, koha.koha_id)?;
    if here.is_none() {
        let kept: i64 = connection
            .query_row("SELECT count(*) FROM print_images", [], |row| row.get(0))
            .map_err(storage)?;
        if usize::try_from(kept).unwrap_or(usize::MAX) >= MAX_LIBRARY_IMAGES {
            done.images_past_limit.push(koha.koha_id);
            return Ok(None);
        }
    }
    let name = free_name(
        connection,
        Table::Images,
        SheetKind::Cards,
        &koha.name,
        here,
    )?;
    let file = &koha.file;
    let (id, outcome) = write(
        connection,
        &IMAGE_SQL,
        here,
        params![
            here,
            name,
            file.kind().media_type(),
            file.bytes(),
            file.sha256(),
            file.width(),
            file.height(),
        ],
    )?;
    if !matches!(outcome, Outcome::Unchanged) && name != koha.name {
        done.renamed.push(SwitchRenamed {
            row: SwitchedRow::Image,
            koha_id: koha.koha_id,
            name,
        });
    }
    count(&mut done.images, &outcome);
    remember(connection, Table::Images, koha.koha_id, id)?;
    Ok(Some(id))
}

/// The SQL of a card design: the name and the design. The preferred sheet is set when the
/// design is first written; a sheet or description the library gave is kept.
const CARD_DESIGN_SQL: Statements = Statements {
    same: "SELECT EXISTS (SELECT 1 FROM card_designs WHERE id = ?1
               AND name IS ?2 COLLATE BINARY AND design IS ?3)",
    update: "UPDATE card_designs SET name = ?2, design = ?3, row_version = row_version + 1
             WHERE id = ?1",
    insert: "INSERT INTO card_designs (name, design) VALUES (?2, ?3)",
};

/// The preferred sheet of a card layout: the Koha card template it names, or the factory
/// cards sheet (patron-cards.md, item 29).
fn card_sheet(
    connection: &Connection,
    koha: &KohaCardDesign,
    sheets: &BTreeMap<u64, i64>,
) -> Checked<Option<i64>> {
    if let Some(sheet) = koha.sheet.and_then(|sheet| sheets.get(&sheet)) {
        return Ok(Some(*sheet));
    }
    connection
        .query_row(
            "SELECT id FROM print_sheets WHERE factory = ?1",
            [FactorySheet::A4Cards10.code()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

fn card_design(
    connection: &Connection,
    koha: &KohaCardDesign,
    sheets: &BTreeMap<u64, i64>,
    images: &BTreeMap<u64, i64>,
    done: &mut PrintSwitched,
) -> Checked<()> {
    // Image elements hold Koha's image numbers until here.
    let mut design = koha.design.clone();
    design.elements.retain_mut(|element| {
        let CardElement::Image(placed) = element else {
            return true;
        };
        let koha_image = u64::try_from(placed.image).unwrap_or_default();
        if let Some(id) = images.get(&koha_image) {
            placed.image = *id;
            true
        } else {
            done.images_not_placed.push((koha.koha_id, koha_image));
            false
        }
    });
    if !design.refusals().is_empty() {
        done.card_designs_emptied.push(koha.koha_id);
        return Ok(());
    }
    let here = earlier(connection, Table::CardDesigns, koha.koha_id)?;
    let name = free_name(
        connection,
        Table::CardDesigns,
        SheetKind::Cards,
        &koha.name,
        here,
    )?;
    let document = serde_json::to_string(&design)
        .map_err(|error| storage(rusqlite::Error::ToSqlConversionFailure(Box::new(error))))?;
    let (id, outcome) = write(
        connection,
        &CARD_DESIGN_SQL,
        here,
        params![here, name, document],
    )?;
    if matches!(outcome, Outcome::Added) {
        let sheet = card_sheet(connection, koha, sheets)?;
        connection
            .execute(
                "UPDATE card_designs SET sheet_id = ?2 WHERE id = ?1",
                params![id, sheet],
            )
            .map_err(storage)?;
    }
    if !matches!(outcome, Outcome::Unchanged) && name != koha.name {
        done.renamed.push(SwitchRenamed {
            row: SwitchedRow::CardDesign,
            koha_id: koha.koha_id,
            name,
        });
    }
    count(&mut done.card_designs, &outcome);
    remember(connection, Table::CardDesigns, koha.koha_id, id)
}

/// Writes Koha's profiles, then its templates, so a sheet finds its adjustment, then its
/// label layouts, its images and its card layouts, which find their sheet and images.
pub(crate) fn migrate(
    connection: &Connection,
    batch: &KohaPrintBatch,
) -> Checked<PrintSettingsOutput> {
    let mut done = PrintSwitched::default();
    let mut adjustments = BTreeMap::new();
    for koha in &batch.adjustments {
        let id = adjustment(connection, koha, &mut done)?;
        adjustments.insert(koha.koha_id, id);
    }
    let mut sheets = BTreeMap::new();
    for koha in &batch.sheets {
        let id = sheet(connection, koha, &adjustments, &mut done)?;
        sheets.insert(koha.koha_id, id);
    }
    for koha in &batch.designs {
        design(connection, koha, &mut done)?;
    }
    let mut images = BTreeMap::new();
    for koha in &batch.images {
        if let Some(id) = image(connection, koha, &mut done)? {
            images.insert(koha.koha_id, id);
        }
    }
    for koha in &batch.card_designs {
        card_design(connection, koha, &sheets, &images, &mut done)?;
    }
    Ok(PrintSettingsOutput::Switched(done))
}

/// Forgets the Koha number of a deleted row, so a row that later takes the same id is not
/// taken for Koha's, and switching again writes Koha's row anew (item 30).
/// `kind` is one of [`SHEET_KEY`], [`ADJUSTMENT_KEY`], [`DESIGN_KEY`], [`IMAGE_KEY`] and
/// [`CARD_DESIGN_KEY`].
pub(crate) fn forget(connection: &Connection, kind: i64, id: i64) -> Result<(), rusqlite::Error> {
    connection.execute(
        "DELETE FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
        params![kind, id],
    )?;
    Ok(())
}
