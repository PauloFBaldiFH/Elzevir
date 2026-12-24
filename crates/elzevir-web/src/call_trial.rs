// SPDX-License-Identifier: GPL-3.0-or-later
//! The number a profile would give a book of the library, before the profile is saved
//! (call-number.md, section 38). It reads and never writes.

use elzevir_app::call_number::{Adjustment, Issue, LeftOut, Profile, Tables};
use elzevir_app::export::RecordSource;
use elzevir_app::item_list::{FoundItem, ItemList, ListKind, ListLine};
use elzevir_app::items::ItemGridSource;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::I18n;

use super::{PreviewRow, refusal, shortened, titled_record};

/// What a trial reads.
pub(crate) struct Tried<'a> {
    pub(crate) t: &'a I18n,
    pub(crate) records: &'a dyn RecordSource,
    pub(crate) items: &'a dyn ItemGridSource,
    pub(crate) tables: &'a Tables,
}

/// The answer about one book.
pub(crate) struct Answer {
    /// What the person reads, one fact a line.
    pub(crate) said: String,
    /// The Item and the number proposed for it, when there is one.
    pub(crate) proposed: Option<(ItemId, String)>,
}

/// What the person reads about the book with `barcode` under `profile`, or `Err` with the
/// reason when no book is read. The outer error is a failed reading.
pub(crate) fn tried(
    from: &Tried<'_>,
    profile: &Profile,
    barcode: &str,
) -> Result<Result<Answer, String>, ()> {
    let t = from.t;
    let typed = barcode.trim();
    if typed.is_empty() {
        return Ok(Err(t.get("call-trial-empty")));
    }
    let Some(found) = find(from.items, typed)? else {
        return Ok(Err(t.get_with(
            "call-trial-unknown",
            "barcode",
            &shortened(typed),
        )));
    };
    let Some(record) = titled_record(from.records, from.items, found.instance)? else {
        return Err(());
    };
    let row = row(from.items, &found)?;
    let mut said = vec![shortened(&found.title)];
    let mut proposed = None;
    let first = Adjustment::default();
    let base = match profile.resolved(&record, from.tables, "", &first) {
        Err(Issue::Choose(numbers)) => {
            let choice = numbers.first().cloned().unwrap_or_default();
            said.push(t.get_texts(
                "call-trial-classes",
                &[("numbers", &numbers.join(", ")), ("used", &choice)],
            ));
            profile.resolved(&record, from.tables, &choice, &first)
        }
        other => other,
    };
    match base.and_then(|base| base.compose_item(&row.parts()).map(|number| (base, number))) {
        Ok((base, number)) => {
            said.insert(1, t.get_with("call-trial-number", "number", &number));
            proposed = Some((found.item, number));
            said.insert(2, today(t, &found));
            said.extend(row.why(t, &base));
            let left = base.left_out(&row.parts());
            for (why, key) in [
                (LeftOut::NoData, "call-trial-no-data"),
                (LeftOut::Rule, "call-trial-rule"),
            ] {
                let names: Vec<String> = left
                    .iter()
                    .filter(|(_, reason)| *reason == why)
                    .map(|(part, _)| t.get(&format!("call-part-{part}")).to_lowercase())
                    .collect();
                if !names.is_empty() {
                    said.push(t.get_with(key, "parts", &names.join(", ")));
                }
            }
        }
        Err(issue) => {
            said.push(refusal(t, &issue));
            said.push(today(t, &found));
        }
    }
    Ok(Ok(Answer {
        said: said.join("\n"),
        proposed,
    }))
}

/// The Item with this barcode, as the item batches find it.
fn find(items: &dyn ItemGridSource, barcode: &str) -> Result<Option<FoundItem>, ()> {
    let list = ItemList {
        kind: ListKind::Barcodes,
        entries: vec![barcode.to_owned()],
        repeated: 0,
    };
    let line = items.listed_items(&list).map_err(drop)?.into_iter().next();
    Ok(line.and_then(|line| match line {
        ListLine::Found { item, .. } => Some(item),
        ListLine::NotFound(_) => None,
    }))
}

/// The number the book has now.
fn today(t: &I18n, found: &FoundItem) -> String {
    match found.call_number.as_deref().map(str::trim) {
        Some(number) if !number.is_empty() => t.get_with("call-trial-today", "number", number),
        _ => t.get("call-trial-none"),
    }
}

/// The Item's own parts, as the grid sends them.
fn row(items: &dyn ItemGridSource, found: &FoundItem) -> Result<PreviewRow, ()> {
    let grid = items.grid_items(found.instance).map_err(drop)?;
    let fields = grid
        .into_iter()
        .find(|item| item.id == found.item)
        .ok_or(())?
        .fields;
    let saved = items
        .volumes(found.instance)
        .map_err(drop)?
        .remove(&found.item)
        .unwrap_or_default();
    Ok(PreviewRow {
        home: String::new(),
        collection: String::new(),
        copy: fields.copy_number.unwrap_or_default(),
        inventory: fields.inventory_number.unwrap_or_default(),
        item: Some(found.item.0),
        recorded: !saved.volume.is_empty(),
        volume: saved.volume,
        chronology: saved.chronology,
    })
}
