// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a list of barcodes or Item numbers, and the change of their catalog
//! fields (docs/specs/catalog/item-batches.md, part a1).
//!
//! Koha: `tools/batchMod.pl` reads the list; `Koha::Items::batch_update` changes each
//! Item, counting it as modified only when a value differs.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
};
use elzevir_domain::item_note::{ItemNotes, NoteEdit};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::{CatalogReadError, ItemStatus, ItemView};
use crate::item_status::{ItemStatusChanged, MAX_STATUS_NUMBER};
use crate::items::{ItemColumn, RowProblem};
use crate::listing::{CatalogListing, FamilyHead};
use crate::staff::Permission;

/// Most distinct barcodes or numbers one list holds (item 4; Koha's
/// `MaxItemsToProcessForBatchMod` default).
pub const MAX_LIST: usize = 1_000;

/// Largest uploaded list, in bytes (item 2).
pub const MAX_LIST_BYTES: usize = 1 << 20;

/// Longest text a field of the change takes, in characters.
pub const MAX_FIELD_CHARS: usize = 250;

/// Longest text a change of a note takes, in characters (item 21).
pub const MAX_NOTE_CHARS: usize = 2_000;

/// Whether an account holding `granted` changes the Items of a list: all their fields with
/// cataloguing, or the ones the library chose (item 40).
#[must_use]
pub fn may_change_lists(granted: &BTreeSet<Permission>) -> bool {
    granted.contains(&Permission::Cataloguing) || granted.contains(&Permission::ChangeItemFields)
}

/// What the lines of a list are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    /// Barcodes, split on spaces, tabs and line breaks (Koha: `barcode_file`).
    Barcodes,
    /// Item numbers, one per line (Koha: `itemid_file`).
    ItemNumbers,
}

/// A list as typed, each entry once, in the order first met (items 2 and 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemList {
    /// What the entries are.
    pub kind: ListKind,
    /// The distinct entries, trimmed.
    pub entries: Vec<String>,
    /// How many lines repeated an entry met before.
    pub repeated: usize,
}

/// Why a list or a change is refused whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum ListRefusal {
    /// The list names nothing.
    #[error("the list is empty")]
    Empty,
    /// The list names more than [`MAX_LIST`] distinct entries.
    #[error("the list has {count} entries, more than {max}")]
    TooMany {
        /// Distinct entries in the list.
        count: usize,
        /// The limit.
        max: usize,
    },
    /// The change sets no field.
    #[error("the change sets no field")]
    NothingToChange,
    /// The change sets one field twice.
    #[error("the change sets the field {0:?} twice")]
    FieldTwice(ListColumn),
    /// A text is longer than [`MAX_FIELD_CHARS`].
    #[error("the field {0:?} is longer than the limit")]
    TooLong(ListColumn),
    /// "Add to the end" with no text (item 21).
    #[error("the field {0:?} has nothing to add")]
    NothingToAdd(ListColumn),
    /// A status number below 0 or above the highest one (item 15).
    #[error("the field {0:?} is not a status number")]
    BadNumber(ListColumn),
    /// The account changes only some fields of Items, and this is not one of them
    /// (item 42).
    #[error("the account may not change the field {0:?}")]
    NotForAccount(ListColumn),
    /// The change marks loans returned but carries no moment, which only a command made
    /// by hand lacks (item 18).
    #[error("the change marks loans returned with no moment")]
    NoMoment,
}

impl ItemList {
    /// Reads a list (items 2 to 4). Koha splits barcodes on its `BarcodeSeparators`
    /// (`\s\r\n` by default) and Item numbers on line breaks; both drop empty pieces and
    /// keep each entry once (`uniq`).
    ///
    /// # Errors
    /// [`ListRefusal::Empty`] or [`ListRefusal::TooMany`].
    pub fn read(kind: ListKind, text: &str) -> Result<Self, ListRefusal> {
        let pieces: Box<dyn Iterator<Item = &str>> = match kind {
            ListKind::Barcodes => Box::new(text.split_whitespace()),
            ListKind::ItemNumbers => Box::new(text.lines().map(str::trim)),
        };
        let mut entries: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut repeated = 0_usize;
        for piece in pieces.filter(|piece| !piece.is_empty()) {
            if seen.insert(piece) {
                entries.push(piece.to_owned());
            } else {
                repeated = repeated.saturating_add(1);
            }
        }
        if entries.is_empty() {
            return Err(ListRefusal::Empty);
        }
        if entries.len() > MAX_LIST {
            return Err(ListRefusal::TooMany {
                count: entries.len(),
                max: MAX_LIST,
            });
        }
        Ok(Self {
            kind,
            entries,
            repeated,
        })
    }
}

/// The list of the Items of the families selected in the listing, as "Open as a batch"
/// fills the box (item 1): their barcodes in listing order, or their Item numbers when
/// one of them has a barcode the box cannot carry, so no Item is left out.
///
/// # Errors
/// When storage fails.
pub fn selection_list<L: CatalogListing + ?Sized>(
    listing: &L,
    heads: &[FamilyHead],
) -> Result<(ListKind, String), CatalogReadError> {
    let families = listing.families(heads)?;
    let items: Vec<&ItemView> = families
        .iter()
        .flat_map(|family| &family.works)
        .flat_map(|work| &work.instances)
        .flat_map(|instance| &instance.items)
        .collect();
    Ok(listed(&items))
}

/// The box's text for `items`. A barcode that is empty or holds a space would not read
/// back as itself (item 2), so then the whole list is of Item numbers.
pub(crate) fn listed(items: &[&ItemView]) -> (ListKind, String) {
    let barcodes: Option<Vec<&str>> = items
        .iter()
        .map(|item| {
            item.barcode
                .as_deref()
                .filter(|barcode| !barcode.is_empty() && !barcode.contains(char::is_whitespace))
        })
        .collect();
    match barcodes {
        Some(barcodes) => (ListKind::Barcodes, barcodes.join("\n")),
        None => (
            ListKind::ItemNumbers,
            items
                .iter()
                .map(|item| item.id.0.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    }
}

/// A field the list change sets (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListColumn {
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
    /// Call number.
    CallNumber,
    /// Copy number.
    CopyNumber,
    /// Accession number.
    InventoryNumber,
    /// Purchase price.
    Price,
    /// Replacement price.
    ReplacementPrice,
    /// Acquisition date.
    AcquiredOn,
    /// Who it came from (items.md, item 49).
    CameFrom,
    /// The day of the replacement price (items.md, item 52).
    ReplacementPriceOn,
    /// Lost status (part a2).
    Lost,
    /// Damaged status.
    Damaged,
    /// Withdrawn status.
    Withdrawn,
    /// Not-for-loan status.
    NotForLoan,
    /// Restricted status.
    Restricted,
    /// Public note (part a3).
    PublicNote,
    /// Staff note.
    StaffNote,
}

/// One field set on every Item of a list; `None` clears it (item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListSet {
    /// The home branch.
    HomeBranch(BranchId),
    /// The holding branch.
    HoldingBranch(BranchId),
    /// The circulation policy.
    Policy(PolicyId),
    /// The shelving place, or none.
    Location(Option<SublocationId>),
    /// The collection, or none.
    Collection(Option<CollectionId>),
    /// The call number, or none.
    CallNumber(Option<String>),
    /// The copy number, or none.
    CopyNumber(Option<String>),
    /// The accession number, or none.
    InventoryNumber(Option<String>),
    /// The purchase price, or none.
    Price(Option<Money>),
    /// The replacement price, or none.
    ReplacementPrice(Option<Money>),
    /// The acquisition date, or none.
    AcquiredOn(Option<Date>),
    /// Who it came from, or nobody.
    CameFrom(Option<String>),
    /// The day of the replacement price, or none.
    ReplacementPriceOn(Option<Date>),
    /// The lost status: 0 or a status number (items 15 and 16).
    Lost(i64),
    /// The damaged status.
    Damaged(i64),
    /// The withdrawn status.
    Withdrawn(i64),
    /// The not-for-loan status.
    NotForLoan(i64),
    /// The restricted status.
    Restricted(i64),
    /// The public note (item 21).
    PublicNote(NoteEdit),
    /// The staff note.
    StaffNote(NoteEdit),
}

impl ListColumn {
    /// Every field, in the form's order.
    pub const ALL: [Self; 13] = [
        Self::HomeBranch,
        Self::HoldingBranch,
        Self::Policy,
        Self::Location,
        Self::Collection,
        Self::CallNumber,
        Self::CopyNumber,
        Self::InventoryNumber,
        Self::Price,
        Self::ReplacementPrice,
        Self::ReplacementPriceOn,
        Self::AcquiredOn,
        Self::CameFrom,
    ];

    /// The statuses, in the form's order (item 15). They change by the circulation rules
    /// and need the circulation permission as well (items 16 and 17).
    pub const STATUSES: [Self; 5] = [
        Self::Lost,
        Self::Damaged,
        Self::Withdrawn,
        Self::NotForLoan,
        Self::Restricted,
    ];

    /// The notes, in the form's order (item 21).
    pub const NOTES: [Self; 2] = [Self::PublicNote, Self::StaffNote];

    /// Whether this is one of [`Self::NOTES`], which take "Add to the end".
    #[must_use]
    pub const fn is_note(self) -> bool {
        matches!(self, Self::PublicNote | Self::StaffNote)
    }

    /// Whether this is one of [`Self::STATUSES`].
    #[must_use]
    pub const fn is_status(self) -> bool {
        matches!(
            self,
            Self::Lost | Self::Damaged | Self::Withdrawn | Self::NotForLoan | Self::Restricted
        )
    }

    /// The field's name in the form and in the JSON of a result.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HomeBranch => "home_branch",
            Self::HoldingBranch => "holding_branch",
            Self::Policy => "policy",
            Self::Location => "location",
            Self::Collection => "collection",
            Self::CallNumber => "call_number",
            Self::CopyNumber => "copy_number",
            Self::InventoryNumber => "inventory_number",
            Self::Price => "price",
            Self::ReplacementPrice => "replacement_price",
            Self::AcquiredOn => "acquired_on",
            Self::CameFrom => "came_from",
            Self::ReplacementPriceOn => "replacement_price_on",
            Self::Lost => "lost",
            Self::Damaged => "damaged",
            Self::Withdrawn => "withdrawn",
            Self::NotForLoan => "not_for_loan",
            Self::Restricted => "restricted",
            Self::PublicNote => "public_note",
            Self::StaffNote => "staff_note",
        }
    }

    /// Whether "Clear" empties the field: every Item keeps a branch and a policy, and a
    /// status goes back to 0 rather than empty.
    #[must_use]
    pub const fn clears(self) -> bool {
        !matches!(self, Self::HomeBranch | Self::HoldingBranch | Self::Policy) && !self.is_status()
    }

    /// The change a form asks of this field (item 7): `None` for "No change".
    ///
    /// # Errors
    /// This column, when the value is not one the field takes (a price that is not
    /// money, a date that is not `YYYY-MM-DD`, an id that is not a number) or "Clear"
    /// is asked of a field that cannot be empty, or "Add to the end" of a field that is
    /// not a note or with no text.
    pub fn posted(self, choice: FormChoice<'_>) -> Result<Option<ListSet>, Self> {
        if self.is_note() {
            return self.posted_note(choice);
        }
        let value = match choice {
            FormChoice::Keep => return Ok(None),
            FormChoice::Append(_) => return Err(self),
            FormChoice::Clear if !self.clears() => return Err(self),
            FormChoice::Clear => None,
            FormChoice::Set(value) => Some(value.trim()),
        };
        let id = |value: Option<&str>| -> Result<Option<i64>, Self> {
            value
                .map(|value| value.parse::<i64>().map_err(|_| self))
                .transpose()
        };
        let text = |value: Option<&str>| value.map(str::to_owned);
        let money = |value: Option<&str>| -> Result<Option<Money>, Self> {
            value
                .map(|value| crate::marc_mapping::items::cents(value).ok_or(self))
                .transpose()
        };
        let day = |value: Option<&str>| -> Result<Option<Date>, Self> {
            value
                .map(|value| value.parse::<Date>().map_err(|_| self))
                .transpose()
        };
        let set = match self {
            Self::HomeBranch => ListSet::HomeBranch(BranchId(id(value)?.ok_or(self)?)),
            Self::HoldingBranch => ListSet::HoldingBranch(BranchId(id(value)?.ok_or(self)?)),
            Self::Policy => ListSet::Policy(PolicyId(id(value)?.ok_or(self)?)),
            Self::Location => ListSet::Location(id(value)?.map(SublocationId)),
            Self::Collection => ListSet::Collection(id(value)?.map(CollectionId)),
            Self::CallNumber => ListSet::CallNumber(text(value)),
            Self::CopyNumber => ListSet::CopyNumber(text(value)),
            Self::InventoryNumber => ListSet::InventoryNumber(text(value)),
            Self::Price => ListSet::Price(money(value)?),
            Self::ReplacementPrice => ListSet::ReplacementPrice(money(value)?),
            Self::AcquiredOn => ListSet::AcquiredOn(day(value)?),
            Self::CameFrom => ListSet::CameFrom(text(value)),
            Self::ReplacementPriceOn => ListSet::ReplacementPriceOn(day(value)?),
            Self::Lost => ListSet::Lost(id(value)?.ok_or(self)?),
            Self::Damaged => ListSet::Damaged(id(value)?.ok_or(self)?),
            Self::Withdrawn => ListSet::Withdrawn(id(value)?.ok_or(self)?),
            Self::NotForLoan => ListSet::NotForLoan(id(value)?.ok_or(self)?),
            Self::Restricted => ListSet::Restricted(id(value)?.ok_or(self)?),
            Self::PublicNote | Self::StaffNote => return self.posted_note(choice),
        };
        Ok(Some(set))
    }

    /// The change a form asks of a note: a blank text clears it, as for the other texts.
    fn posted_note(self, choice: FormChoice<'_>) -> Result<Option<ListSet>, Self> {
        let edit = match choice {
            FormChoice::Keep => return Ok(None),
            FormChoice::Set(text) if text.trim().is_empty() => NoteEdit::Clear,
            FormChoice::Set(text) => NoteEdit::Set(text.trim().to_owned()),
            FormChoice::Clear => NoteEdit::Clear,
            FormChoice::Append(text) if text.trim().is_empty() => return Err(self),
            FormChoice::Append(text) => NoteEdit::Append(text.trim().to_owned()),
        };
        Ok(Some(match self {
            Self::StaffNote => ListSet::StaffNote(edit),
            _ => ListSet::PublicNote(edit),
        }))
    }
}

/// What a form asks of one field (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormChoice<'a> {
    /// "No change".
    Keep,
    /// This value.
    Set(&'a str),
    /// "Clear".
    Clear,
    /// "Add to the end", for the notes (item 21).
    Append(&'a str),
}

impl ListSet {
    /// The field this change sets.
    #[must_use]
    pub const fn column(&self) -> ListColumn {
        match self {
            Self::HomeBranch(_) => ListColumn::HomeBranch,
            Self::HoldingBranch(_) => ListColumn::HoldingBranch,
            Self::Policy(_) => ListColumn::Policy,
            Self::Location(_) => ListColumn::Location,
            Self::Collection(_) => ListColumn::Collection,
            Self::CallNumber(_) => ListColumn::CallNumber,
            Self::CopyNumber(_) => ListColumn::CopyNumber,
            Self::InventoryNumber(_) => ListColumn::InventoryNumber,
            Self::Price(_) => ListColumn::Price,
            Self::ReplacementPrice(_) => ListColumn::ReplacementPrice,
            Self::AcquiredOn(_) => ListColumn::AcquiredOn,
            Self::CameFrom(_) => ListColumn::CameFrom,
            Self::ReplacementPriceOn(_) => ListColumn::ReplacementPriceOn,
            Self::Lost(_) => ListColumn::Lost,
            Self::Damaged(_) => ListColumn::Damaged,
            Self::Withdrawn(_) => ListColumn::Withdrawn,
            Self::NotForLoan(_) => ListColumn::NotForLoan,
            Self::Restricted(_) => ListColumn::Restricted,
            Self::PublicNote(_) => ListColumn::PublicNote,
            Self::StaffNote(_) => ListColumn::StaffNote,
        }
    }

    /// The status number this change sets, for the statuses.
    const fn status(&self) -> Option<i64> {
        match self {
            Self::Lost(number)
            | Self::Damaged(number)
            | Self::Withdrawn(number)
            | Self::NotForLoan(number)
            | Self::Restricted(number) => Some(*number),
            _ => None,
        }
    }

    /// The text this change sets, for the text fields.
    fn text(&self) -> Option<&str> {
        match self {
            Self::CallNumber(text)
            | Self::CopyNumber(text)
            | Self::InventoryNumber(text)
            | Self::CameFrom(text) => text.as_deref(),
            _ => None,
        }
    }

    /// The text this change sets or adds, for the notes.
    const fn note_text(&self) -> Option<&String> {
        match self {
            Self::PublicNote(NoteEdit::Set(text) | NoteEdit::Append(text))
            | Self::StaffNote(NoteEdit::Set(text) | NoteEdit::Append(text)) => Some(text),
            _ => None,
        }
    }

    /// `fields` with this change made.
    pub fn apply(&self, fields: &mut ListedFields) {
        match self {
            Self::HomeBranch(branch) => fields.home_branch = *branch,
            Self::HoldingBranch(branch) => fields.holding_branch = *branch,
            Self::Policy(policy) => fields.policy = *policy,
            Self::Location(location) => fields.location = *location,
            Self::Collection(collection) => fields.collection = *collection,
            Self::CallNumber(text) => fields.call_number.clone_from(text),
            Self::CopyNumber(text) => fields.copy_number.clone_from(text),
            Self::InventoryNumber(text) => fields.inventory_number.clone_from(text),
            Self::Price(price) => fields.price = *price,
            Self::ReplacementPrice(price) => fields.replacement_price = *price,
            Self::AcquiredOn(day) => fields.acquired_on = day.map(|day| day.to_string()),
            Self::CameFrom(text) => fields.came_from.clone_from(text),
            Self::ReplacementPriceOn(day) => {
                fields.replacement_price_on = day.map(|day| day.to_string());
            }
            Self::Lost(number) => fields.status.lost = *number,
            Self::Damaged(number) => fields.status.damaged = *number,
            Self::Withdrawn(number) => fields.status.withdrawn = *number,
            Self::NotForLoan(number) => fields.status.not_for_loan = *number,
            Self::Restricted(number) => fields.status.restricted = *number,
            Self::PublicNote(edit) => {
                fields.notes.public = edit.applied(fields.notes.public.as_deref());
            }
            Self::StaffNote(edit) => {
                fields.notes.staff = edit.applied(fields.notes.staff.as_deref());
            }
        }
    }
}

/// The fields of an Item a list change reads and writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFields {
    /// Home branch.
    pub home_branch: BranchId,
    /// Holding branch.
    pub holding_branch: BranchId,
    /// Circulation policy.
    pub policy: PolicyId,
    /// Shelving place.
    pub location: Option<SublocationId>,
    /// Collection.
    pub collection: Option<CollectionId>,
    /// Call number.
    pub call_number: Option<String>,
    /// Copy number.
    pub copy_number: Option<String>,
    /// Accession number.
    pub inventory_number: Option<String>,
    /// Purchase price.
    pub price: Option<Money>,
    /// Replacement price.
    pub replacement_price: Option<Money>,
    /// Acquisition date, as stored: `YYYY-MM-DD` when Elzevir wrote it, as the source
    /// had it when a switch brought it.
    pub acquired_on: Option<String>,
    /// Who it came from, in the library's words.
    pub came_from: Option<String>,
    /// The day of the replacement price, as stored.
    pub replacement_price_on: Option<String>,
    /// The status numbers (part a2).
    pub status: ItemStatus,
    /// The public and the staff note (part a3).
    pub notes: ItemNotes,
}

impl ListedFields {
    /// The fields whose values differ between `self` and `after`, in [`ListColumn`]
    /// order. Koha: `batch_update` counts an Item modified only when a value differs.
    #[must_use]
    pub fn changed(&self, after: &Self) -> Vec<ListColumn> {
        let pairs = [
            (
                ListColumn::HomeBranch,
                self.home_branch != after.home_branch,
            ),
            (
                ListColumn::HoldingBranch,
                self.holding_branch != after.holding_branch,
            ),
            (ListColumn::Policy, self.policy != after.policy),
            (ListColumn::Location, self.location != after.location),
            (ListColumn::Collection, self.collection != after.collection),
            (
                ListColumn::CallNumber,
                self.call_number != after.call_number,
            ),
            (
                ListColumn::CopyNumber,
                self.copy_number != after.copy_number,
            ),
            (
                ListColumn::InventoryNumber,
                self.inventory_number != after.inventory_number,
            ),
            (ListColumn::Price, self.price != after.price),
            (
                ListColumn::ReplacementPrice,
                self.replacement_price != after.replacement_price,
            ),
            (
                ListColumn::AcquiredOn,
                self.acquired_on != after.acquired_on,
            ),
            (ListColumn::CameFrom, self.came_from != after.came_from),
            (
                ListColumn::ReplacementPriceOn,
                self.replacement_price_on != after.replacement_price_on,
            ),
            (ListColumn::Lost, self.status.lost != after.status.lost),
            (
                ListColumn::Damaged,
                self.status.damaged != after.status.damaged,
            ),
            (
                ListColumn::Withdrawn,
                self.status.withdrawn != after.status.withdrawn,
            ),
            (
                ListColumn::NotForLoan,
                self.status.not_for_loan != after.status.not_for_loan,
            ),
            (
                ListColumn::Restricted,
                self.status.restricted != after.status.restricted,
            ),
            (
                ListColumn::PublicNote,
                self.notes.public != after.notes.public,
            ),
            (ListColumn::StaffNote, self.notes.staff != after.notes.staff),
        ];
        pairs
            .into_iter()
            .filter_map(|(column, differs)| differs.then_some(column))
            .collect()
    }
}

/// What a list change does to the loans of its Items (item 18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListLoans {
    /// The loans stay as they are.
    #[default]
    Kept,
    /// Each loan of a listed Item ends, returned at the Item's branch with no check-in:
    /// no fine is calculated and no hold is filled. Koha: `mark_items_returned`.
    MarkedReturned,
}

/// A change of the catalog fields of the Items of a list (item 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemListChange {
    /// The Items, as the report read them, each once.
    pub items: Vec<ItemId>,
    /// What changes, each field once; may be empty when the loans are marked returned.
    pub set: Vec<ListSet>,
    /// What happens to the loans (part a2). Older commands leave them.
    #[serde(default)]
    pub loans: ListLoans,
    /// When, in the library's time zone: the moment a status takes, and of any charge
    /// a loss makes (part a2). Older commands have none and change no status.
    #[serde(default)]
    pub at: Option<Zoned>,
    /// The branch of who changes it, whose rules charge or give back where the network chose
    /// so (docs/specs/circulation/branch-rules.md, item 9). `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<BranchId>,
}

impl ItemListChange {
    /// This change, made by somebody at `desk`.
    #[must_use]
    pub fn made_at(self, desk: Option<BranchId>) -> Self {
        Self { desk, ..self }
    }

    /// A change of `items`, with its rules checked: some Items, at most [`MAX_LIST`],
    /// each once; some fields, each once; texts not empty (an empty text clears) and up
    /// to [`MAX_FIELD_CHARS`]; status numbers from 0 to [`MAX_STATUS_NUMBER`].
    ///
    /// # Errors
    /// The [`ListRefusal`] that applies.
    pub fn new(items: Vec<ItemId>, set: Vec<ListSet>, at: Zoned) -> Result<Self, ListRefusal> {
        Self::checked(items, set, ListLoans::Kept, Some(at))
    }

    /// A change of `items` that also does `loans` to their loans: with
    /// [`ListLoans::MarkedReturned`], `set` may be empty (item 18).
    ///
    /// # Errors
    /// As [`ItemListChange::new`].
    pub fn with_loans(
        items: Vec<ItemId>,
        set: Vec<ListSet>,
        loans: ListLoans,
        at: Zoned,
    ) -> Result<Self, ListRefusal> {
        Self::checked(items, set, loans, Some(at))
    }

    /// This change with its rules checked again, as the writer does for a command that
    /// may come from anywhere that serializes one.
    ///
    /// # Errors
    /// The [`ListRefusal`] that applies; a status with no moment, which only a command
    /// made by hand carries, is refused as not a status number, and returns with no
    /// moment as [`ListRefusal::NoMoment`].
    pub fn rechecked(&self) -> Result<Self, ListRefusal> {
        if self.at.is_none() {
            if let Some(status) = self.set.iter().find(|change| change.column().is_status()) {
                return Err(ListRefusal::BadNumber(status.column()));
            }
            if self.loans == ListLoans::MarkedReturned {
                return Err(ListRefusal::NoMoment);
            }
        }
        Self::checked(
            self.items.clone(),
            self.set.clone(),
            self.loans,
            self.at.clone(),
        )
        .map(|change| change.made_at(self.desk))
    }

    fn checked(
        items: Vec<ItemId>,
        set: Vec<ListSet>,
        loans: ListLoans,
        at: Option<Zoned>,
    ) -> Result<Self, ListRefusal> {
        let mut distinct: Vec<ItemId> = Vec::with_capacity(items.len());
        let mut seen = std::collections::HashSet::new();
        for item in items {
            if seen.insert(item) {
                distinct.push(item);
            }
        }
        if distinct.is_empty() {
            return Err(ListRefusal::Empty);
        }
        if distinct.len() > MAX_LIST {
            return Err(ListRefusal::TooMany {
                count: distinct.len(),
                max: MAX_LIST,
            });
        }
        if set.is_empty() && loans == ListLoans::Kept {
            return Err(ListRefusal::NothingToChange);
        }
        let mut columns = std::collections::HashSet::new();
        let mut checked = Vec::with_capacity(set.len());
        for change in set {
            if !columns.insert(change.column()) {
                return Err(ListRefusal::FieldTwice(change.column()));
            }
            if change
                .text()
                .is_some_and(|text| text.chars().count() > MAX_FIELD_CHARS)
            {
                return Err(ListRefusal::TooLong(change.column()));
            }
            if let Some(text) = change.note_text() {
                if text.chars().count() > MAX_NOTE_CHARS {
                    return Err(ListRefusal::TooLong(change.column()));
                }
                if matches!(
                    change,
                    ListSet::PublicNote(NoteEdit::Append(_))
                        | ListSet::StaffNote(NoteEdit::Append(_))
                ) && text.trim().is_empty()
                {
                    return Err(ListRefusal::NothingToAdd(change.column()));
                }
            }
            if change
                .status()
                .is_some_and(|number| !(0..=MAX_STATUS_NUMBER).contains(&number))
            {
                return Err(ListRefusal::BadNumber(change.column()));
            }
            checked.push(cleared_if_blank(change));
        }
        Ok(Self {
            items: distinct,
            set: checked,
            loans,
            at,
            desk: None,
        })
    }

    /// Whether this change needs the circulation permission as well as cataloguing:
    /// it changes a status (item 17) or marks loans returned (item 18).
    #[must_use]
    pub fn needs_circulation(&self) -> bool {
        self.loans == ListLoans::MarkedReturned
            || self.set.iter().any(|change| change.column().is_status())
    }
}

/// A text change whose text is blank clears the field.
fn cleared_if_blank(change: ListSet) -> ListSet {
    let blank = |text: &Option<String>| text.as_deref().is_some_and(|text| text.trim().is_empty());
    match change {
        ListSet::CallNumber(text) if blank(&text) => ListSet::CallNumber(None),
        ListSet::CopyNumber(text) if blank(&text) => ListSet::CopyNumber(None),
        ListSet::InventoryNumber(text) if blank(&text) => ListSet::InventoryNumber(None),
        ListSet::CallNumber(Some(text)) => ListSet::CallNumber(Some(text.trim().to_owned())),
        ListSet::CopyNumber(Some(text)) => ListSet::CopyNumber(Some(text.trim().to_owned())),
        ListSet::InventoryNumber(Some(text)) => {
            ListSet::InventoryNumber(Some(text.trim().to_owned()))
        }
        ListSet::PublicNote(edit) => ListSet::PublicNote(trimmed(edit)),
        ListSet::StaffNote(edit) => ListSet::StaffNote(trimmed(edit)),
        other => other,
    }
}

/// A note's edit with its text trimmed; a blank text to set clears the note.
fn trimmed(edit: NoteEdit) -> NoteEdit {
    match edit {
        NoteEdit::Set(text) if text.trim().is_empty() => NoteEdit::Clear,
        NoteEdit::Set(text) => NoteEdit::Set(text.trim().to_owned()),
        NoteEdit::Append(text) => NoteEdit::Append(text.trim().to_owned()),
        NoteEdit::Clear => NoteEdit::Clear,
    }
}

/// What a list change did to one Item (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum ItemResult {
    /// These fields changed, or the loan was marked returned.
    Changed {
        /// The fields, in [`ListColumn`] order; empty when only the loan was returned.
        columns: Vec<ListColumn>,
        /// What a change of the lost status did by the circulation rules (item 16).
        #[serde(default)]
        circulation: ItemStatusChanged,
        /// Whether the Item's loan was marked returned (item 18).
        #[serde(default)]
        returned: bool,
    },
    /// The new values were the ones it had.
    Unchanged,
    /// The Item was refused, for these fields.
    Refused {
        /// Each field and why.
        problems: Vec<(ItemColumn, RowProblem)>,
    },
    /// The library chose not to withdraw an Item in this situation (item 16a); nothing of
    /// the Item changed.
    NotWithdrawn {
        /// The situation.
        because: elzevir_domain::withdrawal::WithdrawalBlock,
    },
    /// The Item no longer exists (item 10).
    Gone,
}

/// One Item of a list change, with what happened to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedOutcome {
    /// The Item.
    pub item: ItemId,
    /// Its Instance; `None` when it is gone.
    pub instance: Option<InstanceId>,
    /// How a person finds it: its barcode, else its accession number, else its number.
    pub label: String,
    /// What happened.
    pub result: ItemResult,
}

/// An Item a line of the list found, as the report shows it (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundItem {
    /// The Item.
    pub item: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// Its barcode, as stored.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// Its home branch.
    pub home_branch: BranchId,
    /// Its status numbers.
    pub status: ItemStatus,
    /// Whether it is on loan.
    pub on_loan: bool,
}

/// One line of the list, read against the catalog (items 5 and 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListLine {
    /// The line names this Item.
    Found {
        /// The line, as typed.
        entry: String,
        /// The Item.
        item: FoundItem,
    },
    /// No Item has this barcode or number.
    NotFound(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Zoned {
        "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap()
    }

    #[test]
    fn a_barcode_list_splits_on_spaces_and_lines_and_keeps_each_once() {
        let list =
            ItemList::read(ListKind::Barcodes, " 000123\n000123 \t ABC\r\n\n000123").unwrap();
        assert_eq!(list.entries, ["000123", "ABC"]);
        assert_eq!(list.repeated, 2);
        // Case is kept: the store matches without regard to it.
        let list = ItemList::read(ListKind::Barcodes, "abc ABC").unwrap();
        assert_eq!(list.entries, ["abc", "ABC"]);
    }

    fn view(id: i64, barcode: Option<&str>) -> ItemView {
        ItemView {
            holding_branch: BranchId(1),
            id: ItemId(id),
            barcode: barcode.map(str::to_owned),
            inventory_number: None,
            home_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            status: ItemStatus::default(),
            due: None,
            movement: crate::catalog::Movement::default(),
            acquired_on: None,
            source: None,
            opac_hidden: false,
            courses: Vec::new(),
            taken: Vec::new(),
        }
    }

    #[test]
    fn a_selection_opens_as_barcodes_or_as_numbers_when_one_cannot_be_typed() {
        let (a, b) = (view(4, Some("LV01")), view(9, Some("lv02")));
        assert_eq!(
            listed(&[&a, &b]),
            (ListKind::Barcodes, "LV01\nlv02".to_owned())
        );
        for odd in [None, Some(""), Some("LV 03")] {
            let c = view(12, odd);
            assert_eq!(
                listed(&[&a, &b, &c]),
                (ListKind::ItemNumbers, "4\n9\n12".to_owned())
            );
        }
        // An empty selection reads as an empty list, which the reading refuses.
        let (kind, text) = listed(&[]);
        assert_eq!(ItemList::read(kind, &text), Err(ListRefusal::Empty));
    }

    #[test]
    fn a_number_list_reads_whole_lines() {
        let list = ItemList::read(ListKind::ItemNumbers, "12\n 13 \n\n12\nx y").unwrap();
        assert_eq!(list.entries, ["12", "13", "x y"]);
        assert_eq!(list.repeated, 1);
    }

    #[test]
    fn a_list_is_refused_empty_or_past_its_limit() {
        assert_eq!(
            ItemList::read(ListKind::Barcodes, " \n\t"),
            Err(ListRefusal::Empty)
        );
        let full = (0..MAX_LIST)
            .map(|n| format!("B{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            ItemList::read(ListKind::Barcodes, &full)
                .unwrap()
                .entries
                .len(),
            MAX_LIST
        );
        let over = format!("{full} B{MAX_LIST} B0");
        assert_eq!(
            ItemList::read(ListKind::Barcodes, &over),
            Err(ListRefusal::TooMany {
                count: MAX_LIST + 1,
                max: MAX_LIST
            })
        );
    }

    #[test]
    fn a_change_keeps_each_item_once_and_each_field_once() {
        let change = ItemListChange::new(
            vec![ItemId(3), ItemId(1), ItemId(3)],
            vec![ListSet::CallNumber(Some("  869.3 A1  ".to_owned()))],
            now(),
        )
        .unwrap();
        assert_eq!(change.items, [ItemId(3), ItemId(1)]);
        assert_eq!(
            change.set,
            [ListSet::CallNumber(Some("869.3 A1".to_owned()))]
        );
        assert_eq!(
            ItemListChange::new(vec![ItemId(1)], vec![], now()),
            Err(ListRefusal::NothingToChange)
        );
        assert_eq!(
            ItemListChange::new(vec![], vec![ListSet::Price(None)], now()),
            Err(ListRefusal::Empty)
        );
        assert_eq!(
            ItemListChange::new(
                vec![ItemId(1)],
                vec![ListSet::Price(None), ListSet::Price(Some(Money(100)))],
                now()
            ),
            Err(ListRefusal::FieldTwice(ListColumn::Price))
        );
        assert_eq!(
            ItemListChange::new(
                vec![ItemId(1)],
                vec![ListSet::CopyNumber(Some("x".repeat(MAX_FIELD_CHARS + 1)))],
                now()
            ),
            Err(ListRefusal::TooLong(ListColumn::CopyNumber))
        );
    }

    #[test]
    fn a_status_takes_0_to_99_and_needs_the_circulation_permission() {
        let catalog =
            ItemListChange::new(vec![ItemId(1)], vec![ListSet::Price(None)], now()).unwrap();
        assert!(!catalog.needs_circulation());
        assert_eq!(catalog.at, Some(now()));
        for number in [0, 1, MAX_STATUS_NUMBER] {
            let change =
                ItemListChange::new(vec![ItemId(1)], vec![ListSet::Lost(number)], now()).unwrap();
            assert!(change.needs_circulation());
        }
        for (set, column) in [
            (ListSet::Withdrawn(-1), ListColumn::Withdrawn),
            (
                ListSet::Restricted(MAX_STATUS_NUMBER + 1),
                ListColumn::Restricted,
            ),
        ] {
            assert_eq!(
                ItemListChange::new(vec![ItemId(1)], vec![set], now()),
                Err(ListRefusal::BadNumber(column))
            );
        }
        assert_eq!(
            ListColumn::Damaged.posted(FormChoice::Set("3")),
            Ok(Some(ListSet::Damaged(3)))
        );
        assert_eq!(
            ListColumn::Damaged.posted(FormChoice::Clear),
            Err(ListColumn::Damaged)
        );
        assert!(ListColumn::STATUSES.iter().all(|column| column.is_status()));
        assert!(!ListColumn::ALL.iter().any(|column| column.is_status()));
    }

    #[test]
    fn marking_loans_returned_is_a_change_of_its_own_for_the_desk() {
        let returns =
            ItemListChange::with_loans(vec![ItemId(1)], vec![], ListLoans::MarkedReturned, now())
                .unwrap();
        assert!(returns.needs_circulation());
        assert_eq!(returns.rechecked(), Ok(returns.clone()));
        assert_eq!(
            ItemListChange::with_loans(vec![ItemId(1)], vec![], ListLoans::Kept, now()),
            Err(ListRefusal::NothingToChange)
        );
        let by_hand = ItemListChange {
            at: None,
            ..returns.clone()
        };
        assert_eq!(by_hand.rechecked(), Err(ListRefusal::NoMoment));
        // A command logged before part a2 reads back with its loans kept.
        let logged = serde_json::json!({ "items": [1], "set": [{ "price": null }] });
        let older: ItemListChange = serde_json::from_value(logged).unwrap();
        assert_eq!(older.loans, ListLoans::Kept);
        assert!(!older.needs_circulation());
    }

    #[test]
    fn a_blank_text_clears_its_field() {
        let change = ItemListChange::new(
            vec![ItemId(1)],
            vec![ListSet::CopyNumber(Some("  ".to_owned()))],
            now(),
        )
        .unwrap();
        assert_eq!(change.set, [ListSet::CopyNumber(None)]);
    }

    #[test]
    fn a_form_choice_becomes_a_change_or_names_its_field() {
        assert_eq!(ListColumn::Price.posted(FormChoice::Keep), Ok(None));
        assert_eq!(
            ListColumn::Price.posted(FormChoice::Set(" 12,50 ")),
            Ok(Some(ListSet::Price(Some(Money(1250)))))
        );
        assert_eq!(
            ListColumn::Price.posted(FormChoice::Set("doze")),
            Err(ListColumn::Price)
        );
        assert_eq!(
            ListColumn::AcquiredOn.posted(FormChoice::Set("2026-03-09")),
            Ok(Some(ListSet::AcquiredOn(Some(jiff::civil::date(
                2026, 3, 9
            )))))
        );
        assert_eq!(
            ListColumn::AcquiredOn.posted(FormChoice::Set("9/3/2026")),
            Err(ListColumn::AcquiredOn)
        );
        assert_eq!(
            ListColumn::Location.posted(FormChoice::Clear),
            Ok(Some(ListSet::Location(None)))
        );
        assert_eq!(
            ListColumn::Policy.posted(FormChoice::Clear),
            Err(ListColumn::Policy)
        );
        assert_eq!(
            ListColumn::HomeBranch.posted(FormChoice::Set("3")),
            Ok(Some(ListSet::HomeBranch(BranchId(3))))
        );
        assert_eq!(
            ListColumn::HomeBranch.posted(FormChoice::Set("x")),
            Err(ListColumn::HomeBranch)
        );
        assert_eq!(
            ListColumn::CallNumber.posted(FormChoice::Clear),
            Ok(Some(ListSet::CallNumber(None)))
        );
    }

    #[test]
    fn only_the_fields_that_differ_are_changed() {
        let before = ListedFields {
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            location: None,
            collection: None,
            call_number: Some("869.3".to_owned()),
            copy_number: None,
            inventory_number: None,
            price: Some(Money(1250)),
            replacement_price: None,
            acquired_on: None,
            came_from: None,
            replacement_price_on: None,
            status: ItemStatus::default(),
            notes: ItemNotes {
                public: Some("Autografado".to_owned()),
                staff: None,
                parts: None,
            },
        };
        let mut after = before.clone();
        for change in [
            ListSet::CallNumber(Some("869.3".to_owned())),
            ListSet::CopyNumber(None),
            ListSet::Price(Some(Money(990))),
            ListSet::HoldingBranch(BranchId(2)),
            ListSet::Damaged(0),
            ListSet::Lost(2),
            ListSet::PublicNote(NoteEdit::Set("Autografado".to_owned())),
            ListSet::StaffNote(NoteEdit::Append("conferir".to_owned())),
        ] {
            change.apply(&mut after);
        }
        assert_eq!(
            before.changed(&after),
            [
                ListColumn::HoldingBranch,
                ListColumn::Price,
                ListColumn::Lost
            ]
        );
        assert!(before.changed(&before).is_empty());
    }

    #[test]
    fn a_note_is_set_cleared_or_added_to() {
        let mut fields = ListedFields {
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            location: None,
            collection: None,
            call_number: None,
            copy_number: None,
            inventory_number: None,
            price: None,
            replacement_price: None,
            acquired_on: None,
            came_from: None,
            replacement_price_on: None,
            status: ItemStatus::default(),
            notes: ItemNotes {
                public: Some("Autografado".to_owned()),
                staff: Some("Doação".to_owned()),
                parts: None,
            },
        };
        let before = fields.clone();
        ListSet::PublicNote(NoteEdit::Append("pelo autor".to_owned())).apply(&mut fields);
        ListSet::StaffNote(NoteEdit::Clear).apply(&mut fields);
        assert_eq!(
            fields.notes.public.as_deref(),
            Some("Autografado pelo autor")
        );
        assert_eq!(fields.notes.staff, None);
        assert_eq!(
            before.changed(&fields),
            [ListColumn::PublicNote, ListColumn::StaffNote]
        );
    }

    #[test]
    fn a_note_change_is_read_from_the_form_and_checked() {
        assert_eq!(
            ListColumn::PublicNote.posted(FormChoice::Append(" revisado ")),
            Ok(Some(ListSet::PublicNote(NoteEdit::Append(
                "revisado".to_owned()
            ))))
        );
        assert_eq!(
            ListColumn::StaffNote.posted(FormChoice::Set("  ")),
            Ok(Some(ListSet::StaffNote(NoteEdit::Clear)))
        );
        assert_eq!(
            ListColumn::StaffNote.posted(FormChoice::Append(" ")),
            Err(ListColumn::StaffNote)
        );
        assert_eq!(
            ListColumn::CallNumber.posted(FormChoice::Append("x")),
            Err(ListColumn::CallNumber)
        );
        let note = |text: String| ListSet::PublicNote(NoteEdit::Set(text));
        assert!(
            ItemListChange::new(
                vec![ItemId(1)],
                vec![note("é".repeat(MAX_NOTE_CHARS))],
                now()
            )
            .is_ok()
        );
        assert_eq!(
            ItemListChange::new(
                vec![ItemId(1)],
                vec![note("é".repeat(MAX_NOTE_CHARS + 1))],
                now()
            ),
            Err(ListRefusal::TooLong(ListColumn::PublicNote))
        );
        assert_eq!(
            ItemListChange::new(
                vec![ItemId(1)],
                vec![ListSet::StaffNote(NoteEdit::Append("  ".to_owned()))],
                now()
            ),
            Err(ListRefusal::NothingToAdd(ListColumn::StaffNote))
        );
        let change =
            ItemListChange::new(vec![ItemId(1)], vec![note("  ".to_owned())], now()).unwrap();
        assert_eq!(change.set, [ListSet::PublicNote(NoteEdit::Clear)]);
        assert!(!change.needs_circulation());
    }
}
