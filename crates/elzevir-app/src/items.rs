// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of an Instance as a grid saved in one batch
//! (docs/specs/catalog/items.md): the batch, its refusals by cell, and the
//! validation that runs before the command.

use std::collections::{HashMap, HashSet};

use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
};
use elzevir_domain::course_rule::CourseRule;
use elzevir_domain::temporary_place::TemporaryPlace;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::{CatalogReadError, ItemStatus};
use crate::marc_mapping::items::cents;
use crate::temporary_places::{PlacesPage, PlacesWanted};

/// Most rows one batch may carry (item 11).
pub const MAX_ROWS: usize = 500;

/// The columns of one Item that the grid edits (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFields {
    /// Barcode, unique when present.
    pub barcode: Option<String>,
    /// Inventory number (tombo).
    pub inventory_number: Option<String>,
    /// Home branch.
    pub home_branch: BranchId,
    /// Holding branch.
    pub holding_branch: BranchId,
    /// Circulation policy.
    pub policy: PolicyId,
    /// Call number.
    pub call_number: Option<String>,
    /// Shelving place, in the home branch.
    pub location: Option<SublocationId>,
    /// Collection, of the home branch.
    pub collection: Option<CollectionId>,
    /// Copy number.
    pub copy_number: Option<String>,
    /// Purchase price.
    pub price: Option<Money>,
}

/// What a row says of the replacement price of its Item, which a loss charges
/// (docs/specs/circulation/lost-items.md, item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplacementPrice {
    /// The row does not say it: the Item keeps the one it has (item 2).
    #[default]
    Kept,
    /// As the grid has it; nothing in an empty cell.
    Is(Option<Money>),
}

/// One row of the batch: an existing Item (`id`) or a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRow {
    /// The Item, or `None` for a new one.
    pub id: Option<ItemId>,
    /// Its columns.
    pub fields: ItemFields,
    /// Its replacement price. A batch saved before the grid had the column keeps it.
    #[serde(default)]
    pub replacement_price: ReplacementPrice,
}

/// The rows of one Instance's grid, read at `row_version` (items 3 and 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemsUpdate {
    /// The Instance.
    pub instance: InstanceId,
    /// The record's version when the grid opened.
    pub row_version: i64,
    /// The rows that changed or are new, in the grid's order.
    pub rows: Vec<ItemRow>,
    /// How new rows left without a barcode are numbered; `None`, as in a batch saved
    /// before automatic barcodes, gives them none.
    #[serde(default)]
    pub automatic: Option<AutomaticBarcodes>,
}

/// The automatic barcode format in force when a batch is saved, and the library's date
/// it counts by (docs/specs/catalog/automatic-barcodes.md, item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomaticBarcodes {
    /// The format.
    pub format: AutoBarcode,
    /// Today, in the library's time zone.
    pub today: Date,
}

/// A column of the grid, as refusals name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemColumn {
    /// The row itself (an unknown Item).
    Row,
    /// Barcode.
    Barcode,
    /// Inventory number.
    InventoryNumber,
    /// Home branch.
    HomeBranch,
    /// Holding branch.
    HoldingBranch,
    /// Circulation policy.
    Policy,
    /// Shelving place.
    Location,
    /// Collection.
    Collection,
    /// Price.
    Price,
    /// Replacement price.
    ReplacementPrice,
}

/// Why one cell was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowProblem {
    /// The column cannot be empty.
    Required,
    /// The price is not a number of money.
    Price,
    /// No branch has this id.
    UnknownBranch,
    /// The home branch has no shelving place or collection with this id.
    NotInBranch,
    /// No circulation policy has this id.
    UnknownPolicy,
    /// Another Item, in the catalog or in the batch, has this barcode.
    BarcodeTaken,
    /// Another Item has this inventory number, and the library gives each to one Item alone
    /// (docs/specs/catalog/quality-rules.md, item 34).
    InventoryNumberTaken,
    /// The number would go to more than one Item of what was sent (item 35 of the same).
    InventoryNumberShared,
    /// No Item of this Instance has this id.
    UnknownItem,
    /// The Item is of a branch where the account does not work, and the library keeps the
    /// Items of each branch to who works there (staff-profiles.md, item 42e).
    OtherBranch,
    /// The Item would leave its home branch while a course keeps it in a location or a
    /// collection of that branch (course-reserves.md, item 24).
    InCourse,
    /// The Item would leave its home branch while it is in another place of that branch for
    /// some days (temporary-places.md, item 6).
    TakenSomewhere,
    /// The barcode is empty, the format is the branch one and the row's home branch has
    /// no barcode prefix (automatic-barcodes.md, item 6).
    NoBarcodePrefix,
    /// The barcode is empty and the format has no free barcode left: EAN-13 past its
    /// last one, or every barcode tried taken (automatic-barcodes.md, items 7 and 9).
    NoAutomaticBarcode,
}

impl ItemColumn {
    /// The column's name in the grid and in the JSON the screen sends.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::Barcode => "barcode",
            Self::InventoryNumber => "inventory_number",
            Self::HomeBranch => "home_branch",
            Self::HoldingBranch => "holding_branch",
            Self::Policy => "policy",
            Self::Location => "location",
            Self::Collection => "collection",
            Self::Price => "price",
            Self::ReplacementPrice => "replacement_price",
        }
    }
}

impl RowProblem {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Required => "items-error-required",
            Self::Price => "items-error-price",
            Self::UnknownBranch => "items-error-branch",
            Self::NotInBranch => "items-error-not-in-branch",
            Self::UnknownPolicy => "items-error-policy",
            Self::BarcodeTaken => "items-error-barcode-taken",
            Self::InventoryNumberTaken => "items-error-inventory-number-taken",
            Self::InventoryNumberShared => "items-error-inventory-number-shared",
            Self::UnknownItem => "items-error-unknown-item",
            Self::OtherBranch => "items-error-other-branch",
            Self::InCourse => "items-error-in-course",
            Self::TakenSomewhere => "items-error-taken",
            Self::NoBarcodePrefix => "items-error-no-barcode-prefix",
            Self::NoAutomaticBarcode => "items-error-no-automatic-barcode",
        }
    }
}

/// One refused cell: the row's position in the batch, the column and why (item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowRefusal {
    /// Zero-based position of the row in the batch.
    pub row: usize,
    /// The column.
    pub column: ItemColumn,
    /// Why.
    pub problem: RowProblem,
}

/// One row as the screen sends it: every column as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedRow {
    /// The Item, or `None` for a new one.
    #[serde(default)]
    pub id: Option<i64>,
    /// Barcode.
    #[serde(default)]
    pub barcode: String,
    /// Inventory number.
    #[serde(default)]
    pub inventory_number: String,
    /// Home branch id.
    #[serde(default)]
    pub home_branch: String,
    /// Holding branch id; empty takes the home branch.
    #[serde(default)]
    pub holding_branch: String,
    /// Circulation policy id.
    #[serde(default)]
    pub policy: String,
    /// Call number.
    #[serde(default)]
    pub call_number: String,
    /// Shelving place id.
    #[serde(default)]
    pub location: String,
    /// Collection id.
    #[serde(default)]
    pub collection: String,
    /// Copy number.
    #[serde(default)]
    pub copy_number: String,
    /// Price as typed: `12,50`, `12.50` or `12`.
    #[serde(default)]
    pub price: String,
    /// Replacement price, typed as the price; absent keeps the one the Item has.
    #[serde(default)]
    pub replacement_price: Option<String>,
}

/// An amount as people type it: `12,50`, `12.50` or `12` (item 10).
#[must_use]
pub fn typed_money(typed: &str) -> Option<Money> {
    cents(typed)
}

/// Turns the typed rows into the batch's rows (item 10). Every refused cell is reported
/// at once; nothing is stored when there is one.
///
/// # Errors
///
/// The cells that cannot be stored as typed.
pub fn item_rows(typed: Vec<TypedRow>) -> Result<Vec<ItemRow>, Vec<RowRefusal>> {
    let mut refusals = Vec::new();
    let mut rows = Vec::with_capacity(typed.len());
    for (position, row) in typed.into_iter().enumerate() {
        let mut refuse = |column, problem| {
            refusals.push(RowRefusal {
                row: position,
                column,
                problem,
            });
        };
        let home_branch = match id_of(&row.home_branch) {
            Ok(Some(id)) => BranchId(id),
            Ok(None) => {
                refuse(ItemColumn::HomeBranch, RowProblem::Required);
                BranchId(0)
            }
            Err(()) => {
                refuse(ItemColumn::HomeBranch, RowProblem::UnknownBranch);
                BranchId(0)
            }
        };
        let policy = match id_of(&row.policy) {
            Ok(Some(id)) => PolicyId(id),
            Ok(None) => {
                refuse(ItemColumn::Policy, RowProblem::Required);
                PolicyId(0)
            }
            Err(()) => {
                refuse(ItemColumn::Policy, RowProblem::UnknownPolicy);
                PolicyId(0)
            }
        };
        let mut money = |typed: &str, column| match optional(typed).as_deref().map(cents) {
            None => None,
            Some(Some(money)) => Some(money),
            Some(None) => {
                refuse(column, RowProblem::Price);
                None
            }
        };
        let price = money(&row.price, ItemColumn::Price);
        let replacement_price = match &row.replacement_price {
            None => ReplacementPrice::Kept,
            Some(typed) => ReplacementPrice::Is(money(typed, ItemColumn::ReplacementPrice)),
        };
        let holding_branch = id_of(&row.holding_branch).unwrap_or_else(|()| {
            refuse(ItemColumn::HoldingBranch, RowProblem::UnknownBranch);
            None
        });
        let location = id_of(&row.location).unwrap_or_else(|()| {
            refuse(ItemColumn::Location, RowProblem::NotInBranch);
            None
        });
        let collection = id_of(&row.collection).unwrap_or_else(|()| {
            refuse(ItemColumn::Collection, RowProblem::NotInBranch);
            None
        });
        rows.push(ItemRow {
            id: row.id.map(ItemId),
            fields: ItemFields {
                barcode: optional(&row.barcode),
                inventory_number: optional(&row.inventory_number),
                home_branch,
                holding_branch: holding_branch.map_or(home_branch, BranchId),
                policy,
                call_number: optional(&row.call_number),
                location: location.map(SublocationId),
                collection: collection.map(CollectionId),
                copy_number: optional(&row.copy_number),
                price,
            },
            replacement_price,
        });
    }
    refusals.extend(repeated_barcodes(&rows));
    refusals.sort_by_key(|refusal| refusal.row);
    if refusals.is_empty() {
        Ok(rows)
    } else {
        Err(refusals)
    }
}

/// Every row whose barcode another row of the batch also has (item 10).
#[must_use]
pub fn repeated_barcodes(rows: &[ItemRow]) -> Vec<RowRefusal> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for row in rows {
        if let Some(barcode) = &row.fields.barcode {
            *seen.entry(barcode.as_str()).or_default() += 1;
        }
    }
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            row.fields
                .barcode
                .as_deref()
                .is_some_and(|barcode| seen.get(barcode).is_some_and(|count| *count > 1))
        })
        .map(|(row, _)| RowRefusal {
            row,
            column: ItemColumn::Barcode,
            problem: RowProblem::BarcodeTaken,
        })
        .collect()
}

/// One stored Item as the grid shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridItem {
    /// The Item.
    pub id: ItemId,
    /// Its editable columns.
    pub fields: ItemFields,
    /// What a loss charges for it, when it has a price of its own for that.
    pub replacement_price: Option<Money>,
    /// Its circulation status, shown as a signal and not edited (item 1).
    pub status: ItemStatus,
    /// The offerings it is set aside for, the first to begin first (course-reserves.md, item
    /// 23).
    pub courses: Vec<ItemCourse>,
    /// Where the staff took it, each on its days (temporary-places.md, item 12).
    pub taken: Vec<TemporaryPlace>,
}

/// An offering an Item is set aside for, as the grid says it under the Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemCourse {
    /// The course and its term, in one line.
    pub course: String,
    /// The offering, its days and what it changes.
    pub rule: CourseRule,
}

/// Port: what the grid reads.
pub trait ItemGridSource: Send + Sync {
    /// Check distinct numbers on a read snapshot, preserving request order.
    ///
    /// # Errors
    /// When the comparison cannot be completed.
    fn shelf_matches(
        &self,
        instance: InstanceId,
        probes: &[crate::call_number::ShelfProbe],
    ) -> Result<Vec<Vec<crate::call_number::ShelfMatch>>, CatalogReadError>;

    /// Where a call number stands among the saved Items of its area, on a read snapshot.
    ///
    /// # Errors
    /// When the shelf cannot be read.
    fn shelf_place(
        &self,
        query: &crate::call_number::ShelfQuery,
    ) -> Result<crate::call_number::ShelfPlace, CatalogReadError>;

    /// The call numbers the main author of the Instance's Work already has in an area, from
    /// every Item there that is not withdrawn. The number of `area` does not matter.
    ///
    /// # Errors
    /// When the shelf cannot be read.
    fn author_numbers(
        &self,
        instance: InstanceId,
        area: &crate::call_number::ShelfProbe,
    ) -> Result<Vec<String>, CatalogReadError>;

    /// The Items of an area whose call number has `class` in it, of any Work but the
    /// Instance's own. The number of `area` does not matter.
    ///
    /// # Errors
    /// When the shelf cannot be read.
    fn class_entries(
        &self,
        instance: InstanceId,
        area: &crate::call_number::ShelfProbe,
        class: &str,
    ) -> Result<Vec<crate::call_number::ClassEntry>, CatalogReadError>;

    /// The uniform title of a Hub, or `None` when no Hub has this id.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hub_title(
        &self,
        hub: elzevir_domain::catalog::HubId,
    ) -> Result<Option<String>, CatalogReadError>;

    /// The Items of `instance`, in creation order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn grid_items(&self, instance: InstanceId) -> Result<Vec<GridItem>, CatalogReadError>;

    /// The Instance of `item`, or `None` when no Item has this id.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn instance_of(&self, item: ItemId) -> Result<Option<InstanceId>, CatalogReadError>;

    /// The volume and the chronology saved with the Items of `instance` that have any
    /// (call-number.md, sections 31 and 32).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn volumes(
        &self,
        instance: InstanceId,
    ) -> Result<HashMap<ItemId, crate::call_number::SavedVolume>, CatalogReadError>;

    /// The Items of `instance` whose call number the library keeps as it is
    /// (call-number.md, section 44).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn kept_numbers(&self, instance: InstanceId) -> Result<HashSet<ItemId>, CatalogReadError>;

    /// Each line of `list` with the Item it names, in the list's order
    /// (docs/specs/catalog/item-batches.md, items 5 and 6). A barcode is matched as typed,
    /// then without regard to case, as Koha does.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn listed_items(
        &self,
        list: &crate::item_list::ItemList,
    ) -> Result<Vec<crate::item_list::ListLine>, CatalogReadError>;

    /// A page of the Items the staff took elsewhere, from `offset`
    /// (docs/specs/catalog/temporary-places.md, items 9 to 11). Empty where the source keeps
    /// none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn temporary_places(
        &self,
        _wanted: &PlacesWanted,
        _offset: usize,
    ) -> Result<PlacesPage, CatalogReadError> {
        Ok(PlacesPage::default())
    }

    /// The numbers of every such place, at most one more than a command takes.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn temporary_place_numbers(
        &self,
        _wanted: &PlacesWanted,
    ) -> Result<Vec<i64>, CatalogReadError> {
        Ok(Vec::new())
    }

    /// The stored barcodes that start with `head`, regardless of case; it may give more
    /// (docs/specs/catalog/item-batches.md, item 36).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn barcodes_starting(&self, head: &str) -> Result<Vec<String>, CatalogReadError>;
}

/// A cell that names a registry row by its id: empty is `None`, anything but a positive
/// number is refused.
fn id_of(text: &str) -> Result<Option<i64>, ()> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match trimmed.parse::<i64>() {
        Ok(id) if id > 0 => Ok(Some(id)),
        _ => Err(()),
    }
}

fn optional(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(barcode: &str) -> TypedRow {
        TypedRow {
            barcode: barcode.to_owned(),
            home_branch: " 3 ".to_owned(),
            policy: "1".to_owned(),
            ..TypedRow::default()
        }
    }

    #[test]
    fn rows_are_trimmed_and_the_holding_branch_defaults_to_the_home_one() {
        let rows = item_rows(vec![TypedRow {
            id: Some(7),
            price: "12,5".to_owned(),
            location: "  ".to_owned(),
            ..typed(" 0001 ")
        }])
        .unwrap();
        let [row] = rows.as_slice() else {
            panic!("one row in, one row out")
        };
        assert_eq!(row.id, Some(ItemId(7)));
        assert_eq!(row.fields.barcode.as_deref(), Some("0001"));
        assert_eq!(row.fields.home_branch, BranchId(3));
        assert_eq!(row.fields.holding_branch, BranchId(3));
        assert_eq!(row.fields.location, None);
        assert_eq!(row.fields.price, Some(Money(1250)));
    }

    /// Items 1 and 2: a batch that does not say the replacement price keeps it.
    #[test]
    fn a_replacement_price_is_kept_typed_or_emptied() {
        let read = |replacement_price: Option<&str>| {
            let row = TypedRow {
                replacement_price: replacement_price.map(str::to_owned),
                ..typed("0001")
            };
            item_rows(vec![row]).map(|rows| rows[0].replacement_price)
        };
        assert_eq!(read(None), Ok(ReplacementPrice::Kept));
        assert_eq!(read(Some(" ")), Ok(ReplacementPrice::Is(None)));
        let typed = ReplacementPrice::Is(Some(Money(8050)));
        assert_eq!(read(Some("80,50")), Ok(typed));
        let refused = read(Some("oitenta")).unwrap_err();
        assert_eq!(refused[0].column, ItemColumn::ReplacementPrice);
        assert_eq!(refused[0].problem, RowProblem::Price);
    }

    #[test]
    fn every_bad_cell_is_reported_with_its_row() {
        let refusals = item_rows(vec![
            typed("0001"),
            TypedRow {
                home_branch: String::new(),
                price: "doação".to_owned(),
                location: "estante".to_owned(),
                ..typed("0002")
            },
            typed("0001"),
        ])
        .unwrap_err();
        let at = |row, column, problem| RowRefusal {
            row,
            column,
            problem,
        };
        assert_eq!(
            refusals,
            [
                at(0, ItemColumn::Barcode, RowProblem::BarcodeTaken),
                at(1, ItemColumn::HomeBranch, RowProblem::Required),
                at(1, ItemColumn::Price, RowProblem::Price),
                at(1, ItemColumn::Location, RowProblem::NotInBranch),
                at(2, ItemColumn::Barcode, RowProblem::BarcodeTaken),
            ]
        );
    }
}
