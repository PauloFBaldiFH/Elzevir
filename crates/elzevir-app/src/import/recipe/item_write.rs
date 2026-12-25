// SPDX-License-Identifier: GPL-3.0-or-later
//! What writing a recipe would do to each Item row, decided from what the
//! catalog showed (spec `import-recipe.md`, Writing items, points 1 to 3;
//! ADR 0018). As for title rows, the store gathers what it saw and the
//! decision is here, with no I/O, so preview and writer decide alike.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::project::ProjectedItem;
use super::write::{OnMatch, Outcome, SAMPLE, Short, short};
use crate::catalog::CodeLists;
use crate::import::sheet::resolve_item;
use crate::items::ItemFields;

/// A stored Item and the Instance it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Holder {
    /// The stored Item.
    pub item: i64,
    /// Its Instance.
    pub instance: i64,
}

/// What the catalog showed for one Item row, read by the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SeenItem {
    /// The row's identity is already bound to this stored Item.
    Bound {
        /// The Item and its Instance.
        holder: Holder,
        /// Its stored fields.
        stored: Box<ItemFields>,
    },
    /// The identity is unknown.
    Unbound {
        /// The stored Item that has the row's barcode, if any.
        barcode: Option<Holder>,
    },
}

/// The Instance an Item row's title row leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Title {
    /// The title row creates a new Instance.
    Creates,
    /// The title row keeps, or is bound to, this stored Instance.
    Stored(i64),
    /// The title row is refused.
    Refused,
}

/// Why an Item row cannot be written.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ItemRefusal {
    /// Its title row is refused.
    Title,
    /// Another row of the batch has the same identity.
    RepeatedIdentity,
    /// A field cannot be stored, as the sheet form refuses it.
    Field {
        /// The sheet form's reason.
        detail: String,
    },
    /// The row has no barcode and staff did not accept Items without one.
    MissingBarcode,
    /// An earlier row of the batch has the same barcode.
    RepeatedBarcode,
    /// An Item of another Instance has the barcode.
    BarcodeTaken,
    /// The identity is stored on an Item of another Instance; an Item never
    /// moves.
    OtherInstance,
}

/// What writing would do to one Item row.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ItemOutcome {
    /// A new Item on its title's Instance.
    New {
        /// The Item as it will be written.
        fields: Box<ItemFields>,
    },
    /// Already imported with the same values; nothing is written.
    Imported {
        /// The stored Item.
        item: i64,
    },
    /// Already imported, but these mapped fields now differ; nothing is
    /// written.
    Differs {
        /// The stored Item.
        item: i64,
        /// Mapped fields whose values differ, in form order.
        fields: Vec<&'static str>,
    },
    /// No identity, and its barcode is on an Item of the same Instance; only
    /// the identity is written.
    Matched {
        /// The stored Item.
        item: i64,
    },
    /// The row cannot be written.
    Refused(ItemRefusal),
}

/// The Item rows of one batch, decided in source order: a barcode or
/// identity met earlier in the batch refuses a later row.
#[derive(Debug, Clone)]
pub struct ItemBatch {
    /// Item fields the recipe maps, in form order.
    mapped: Vec<&'static str>,
    allow_missing_barcode: bool,
    /// By digest, since the review of a whole source holds every copy of it.
    identities: HashSet<Short>,
    barcodes: HashSet<Short>,
}

impl ItemBatch {
    /// A batch whose recipe maps `mapped` fields; `allow_missing_barcode` is
    /// the staff choice the stamp covers.
    #[must_use]
    pub fn new(mapped: &[&'static str], allow_missing_barcode: bool) -> Self {
        let mut mapped = mapped.to_vec();
        mapped.sort_by_key(|field| {
            crate::import::table::ITEM_CATALOG_COLUMNS
                .iter()
                .position(|known| known == field)
        });
        mapped.dedup();
        Self {
            mapped,
            allow_missing_barcode,
            identities: HashSet::new(),
            barcodes: HashSet::new(),
        }
    }

    /// Decides one Item row from its title and what the catalog showed.
    pub fn classify(
        &mut self,
        item: &ProjectedItem,
        codes: &CodeLists,
        seen: &SeenItem,
        title: Title,
    ) -> ItemOutcome {
        let refused = ItemOutcome::Refused;
        if !self.identities.insert(short(&item.external_id)) {
            return refused(ItemRefusal::RepeatedIdentity);
        }
        if title == Title::Refused {
            return refused(ItemRefusal::Title);
        }
        let fields = match resolve_item(&item.fields, codes) {
            Ok(fields) => fields,
            Err(reason) => {
                return refused(ItemRefusal::Field {
                    detail: reason.to_string(),
                });
            }
        };
        if let Some(barcode) = &fields.barcode
            && !self.barcodes.insert(short(barcode))
        {
            return refused(ItemRefusal::RepeatedBarcode);
        }
        match seen {
            SeenItem::Bound { holder, stored } => {
                if title != Title::Stored(holder.instance) {
                    return refused(ItemRefusal::OtherInstance);
                }
                let changed: Vec<&'static str> = self
                    .mapped
                    .iter()
                    .copied()
                    .filter(|field| differs(field, &fields, stored))
                    .collect();
                if changed.is_empty() {
                    ItemOutcome::Imported { item: holder.item }
                } else {
                    ItemOutcome::Differs {
                        item: holder.item,
                        fields: changed,
                    }
                }
            }
            SeenItem::Unbound {
                barcode: Some(holder),
            } => {
                if title == Title::Stored(holder.instance) {
                    ItemOutcome::Matched { item: holder.item }
                } else {
                    refused(ItemRefusal::BarcodeTaken)
                }
            }
            SeenItem::Unbound { barcode: None } => {
                if fields.barcode.is_none() && !self.allow_missing_barcode {
                    refused(ItemRefusal::MissingBarcode)
                } else {
                    ItemOutcome::New {
                        fields: Box::new(fields),
                    }
                }
            }
        }
    }
}

/// The barcode an Item row gives, as the sheet form reads it: trimmed, and
/// none when blank. The store looks it up before deciding the row.
#[must_use]
pub fn barcode(item: &ProjectedItem) -> Option<&str> {
    item.fields
        .get("barcode")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

/// Whether one Item field has another value on the two sides.
fn differs(field: &str, read: &ItemFields, stored: &ItemFields) -> bool {
    match field {
        "barcode" => read.barcode != stored.barcode,
        "inventory_number" => read.inventory_number != stored.inventory_number,
        "home_branch" => read.home_branch != stored.home_branch,
        "holding_branch" => read.holding_branch != stored.holding_branch,
        "policy" => read.policy != stored.policy,
        "call_number" => read.call_number != stored.call_number,
        "location" => read.location != stored.location,
        "collection" => read.collection != stored.collection,
        "copy_number" => read.copy_number != stored.copy_number,
        "price" => read.price != stored.price,
        // Every mapped field is one of the ten above.
        _ => false,
    }
}

/// Item outcome counts for a preview.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemCounts {
    /// Item rows that create an Item.
    pub new: u64,
    /// Item rows already imported with the same values.
    pub imported: u64,
    /// Item rows already imported whose values differ.
    pub differs: u64,
    /// Item rows whose barcode matched an Item of the same Instance.
    pub matched: u64,
    /// Item rows that cannot be written.
    pub refused: u64,
}

impl ItemCounts {
    /// Adds one Item row's outcome.
    pub fn add(&mut self, outcome: &ItemOutcome) {
        let count = match outcome {
            ItemOutcome::New { .. } => &mut self.new,
            ItemOutcome::Imported { .. } => &mut self.imported,
            ItemOutcome::Differs { .. } => &mut self.differs,
            ItemOutcome::Matched { .. } => &mut self.matched,
            ItemOutcome::Refused(_) => &mut self.refused,
        };
        *count += 1;
    }

    /// Adds another page.
    pub(super) const fn absorb(&mut self, next: &Self) {
        self.new += next.new;
        self.imported += next.imported;
        self.differs += next.differs;
        self.matched += next.matched;
        self.refused += next.refused;
    }
}

impl Title {
    /// The Instance a title row's outcome leads to, under `on_match`.
    #[must_use]
    pub fn of(outcome: &Outcome, on_match: OnMatch) -> Self {
        match (outcome, on_match) {
            // The record of an earlier row of the page is not stored yet either.
            (Outcome::New | Outcome::Repeats { .. }, _)
            | (Outcome::Matched { .. }, OnMatch::Create) => Self::Creates,
            (
                Outcome::Imported { instance }
                | Outcome::Differs { instance, .. }
                | Outcome::Matched { instance },
                _,
            ) => Self::Stored(*instance),
            (Outcome::Refused { .. }, _) => Self::Refused,
        }
    }
}

/// What the stamp covers about a page's Items besides the catalog evidence:
/// the mapped fields and the staff choice on barcodes.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ItemChoice {
    /// Item fields the recipe maps, as [`super::project::Projector::item_fields`]
    /// lists them.
    pub mapped: Vec<&'static str>,
    /// Whether staff accept Items without a barcode.
    pub allow_missing_barcode: bool,
    /// Digest of the item member, when the Items are on a member of their
    /// own: the copies a page reads come from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_sha256: Option<String>,
}

impl ItemChoice {
    /// A fresh batch for this choice.
    #[must_use]
    pub fn batch(&self) -> ItemBatch {
        ItemBatch::new(&self.mapped, self.allow_missing_barcode)
    }
}

/// An Item row the preview lists by number, with no cell values.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ItemListed {
    /// Logical row of the member that describes it, counting the header
    /// as 1.
    pub row: u64,
    /// For `differs`, the mapped fields whose values differ.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    /// For `refused`, why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<ItemRefusal>,
}

/// What confirming one page would do to its Items.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemReview {
    /// Outcome counts.
    pub counts: ItemCounts,
    /// Item rows already imported whose values differ.
    pub differs: Vec<ItemListed>,
    /// Item rows that cannot be written; while any is listed, the page
    /// cannot be confirmed.
    pub refused: Vec<ItemListed>,
    /// The first Items the page creates, as they will be written.
    pub sample: Vec<ItemFields>,
    /// Item rows of the whole member left out for a confirmed orphan
    /// reference (ADR 0022); never written and never refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<super::project::LeftOutItems>,
}

impl ItemReview {
    /// Lists one decided Item row.
    pub fn add(&mut self, item: &ProjectedItem, outcome: &ItemOutcome) {
        self.counts.add(outcome);
        match outcome {
            ItemOutcome::Differs { fields, .. } => self.differs.push(ItemListed {
                row: item.row,
                fields: fields.iter().map(ToString::to_string).collect(),
                refusal: None,
            }),
            ItemOutcome::Refused(refusal) => self.refused.push(ItemListed {
                row: item.row,
                fields: Vec::new(),
                refusal: Some(refusal.clone()),
            }),
            ItemOutcome::New { fields } if self.sample.len() < SAMPLE => {
                self.sample.push((**fields).clone());
            }
            _ => {}
        }
    }
}
