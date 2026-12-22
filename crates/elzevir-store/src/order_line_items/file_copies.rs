// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies a MARC file gives an order line (docs/specs/acquisitions/orders.md, items
//! 15 and 18): each with its own fields, its places named by the codes records carry.

use elzevir_app::codes::CodeTable;
use elzevir_app::item_list::MAX_FIELD_CHARS;
use elzevir_app::order_line_items::{FileCopies, FileCopy, ItemsRefusal, ON_ORDER};
use elzevir_app::order_lines::LineId;
use elzevir_app::serial_items::{ItemsProblem, ItemsText};
use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_domain::catalog::{BranchId, InstanceId};
use rusqlite::Connection;

use super::{Checked, OnOrder, item_data, link, refused, storage, taken};
use crate::automatic_barcodes::AutomaticRun;
use crate::catalog::{Places, insert_item};
use crate::places::{self, Coded};
use crate::registries::{barcode_prefix, with_first_place};

/// Makes the first `needed` of the file's copies, in order.
///
/// Koha: `Koha::MarcOrder::create_items_and_generate_order_hash`, one `Koha::Item` per
/// entry of `MarcItemFieldsToOrder`. A branch or policy code the library lacks refuses
/// the line; a shelving location or collection code is created in the home branch, as
/// an import does.
pub(super) fn make(
    connection: &Connection,
    line: LineId,
    instance: InstanceId,
    copies: &FileCopies,
    needed: u16,
) -> Checked<()> {
    let wanted = copies.copies.get(..usize::from(needed));
    let Some(wanted) = wanted else {
        return Err(refused(ItemsRefusal::Missing));
    };
    if let Some(problem) = wanted.iter().find_map(too_long) {
        return Err(refused(ItemsRefusal::Copies(problem)));
    }
    let mut run = AutomaticRun::new(copies.auto_barcode, copies.acquired_on);
    for copy in wanted {
        let places = with_first_place(connection, places_of(connection, copy)?).map_err(storage)?;
        let barcode = match text(copy.barcode.as_deref()) {
            Some(barcode) => Some(barcode.to_owned()),
            None => automatic(connection, &mut run, places.home)?,
        };
        if let Some(code) = barcode.as_deref()
            && taken(connection, code).map_err(storage)?
        {
            return Err(refused(ItemsRefusal::BarcodeTaken));
        }
        let item = item_data(OnOrder {
            barcode,
            inventory_number: None,
            call_number: text(copy.call_number.as_deref()).map(str::to_owned),
            copy_number: text(copy.copy_number.as_deref()).map(str::to_owned),
            price: copy.price,
            acquired_on: copies.acquired_on,
            status: ON_ORDER,
        });
        let item = insert_item(connection, instance, &item, &places)?;
        link(connection, item, line)?;
    }
    Ok(())
}

/// The first text of `copy` longer than an Item column holds.
fn too_long(copy: &FileCopy) -> Option<ItemsProblem> {
    [
        (ItemsText::Barcode, copy.barcode.as_deref()),
        (ItemsText::CallNumber, copy.call_number.as_deref()),
        (ItemsText::CopyNumber, copy.copy_number.as_deref()),
    ]
    .into_iter()
    .find(|(_, text)| text.is_some_and(|text| text.chars().count() > MAX_FIELD_CHARS))
    .map(|(text, _)| ItemsProblem::TooLong(text))
}

/// The places `copy` names, the holding branch the home one when it names none.
fn places_of(connection: &Connection, copy: &FileCopy) -> Checked<Places> {
    let coded = |coded: Coded, table: CodeTable, code: &str| {
        places::by_code(connection, coded, code.trim())
            .map_err(storage)?
            .ok_or_else(|| refused(ItemsRefusal::UnknownCode(table)))
    };
    let home = coded(Coded::Branch, CodeTable::Branch, &copy.home_branch)?;
    let holding = match text(copy.holding_branch.as_deref()) {
        Some(code) => coded(Coded::Branch, CodeTable::Branch, code)?,
        None => home,
    };
    let policy = coded(Coded::Policy, CodeTable::ItemType, &copy.policy)?;
    let place = |list: &places::List, code: Option<&str>| {
        text(code)
            .map(|code| places::place(connection, list, home, code, None))
            .transpose()
            .map_err(storage)
    };
    Ok(Places {
        home,
        holding,
        policy,
        location: place(&places::SUBLOCATIONS, copy.location.as_deref())?,
        collection: place(&places::COLLECTIONS, copy.collection.as_deref())?,
    })
}

/// The format's next barcode for a copy of branch `home` (automatic-barcodes.md,
/// items 10 and 12); none when the library numbers no barcodes.
fn automatic(
    connection: &Connection,
    run: &mut AutomaticRun,
    home: i64,
) -> Checked<Option<String>> {
    let prefix = barcode_prefix(connection, BranchId(home)).map_err(storage)?;
    match run.next(connection, prefix.as_ref()).map_err(storage)? {
        Ok(barcode) => Ok(barcode),
        Err(AutomaticRefusal::NoPrefix) => {
            Err(refused(ItemsRefusal::Copies(ItemsProblem::NoBarcodePrefix)))
        }
        Err(AutomaticRefusal::Exhausted | AutomaticRefusal::AllTaken) => Err(refused(
            ItemsRefusal::Copies(ItemsProblem::NoAutomaticBarcode),
        )),
    }
}

/// `value` trimmed, none when empty.
fn text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}
