// SPDX-License-Identifier: GPL-3.0-or-later
//! What the "Bin" screen lists: the deletions that still have something in the bin, and the
//! blocks of one of them (docs/specs/catalog/record-bin.md, items 35 to 38).

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::civil::Date;

use crate::listing::sort_key;
use crate::record_bin::Needed;
use crate::staff::Permission;

/// How many deletions a page lists.
pub const DELETIONS_PER_PAGE: usize = 50;

/// What the list is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BinQuery {
    /// Words of a title, a barcode, an accession number or the number of a block; empty for
    /// everything.
    pub text: String,
    /// Deleted on this day or later, in UTC as the list shows it.
    pub from: Option<Date>,
    /// Deleted on this day or before.
    pub to: Option<Date>,
    /// The page, from 1.
    pub page: usize,
}

/// The text a search looks for, ready to be compared with many blocks.
#[derive(Debug)]
pub struct Sought {
    whole: String,
    words: Vec<String>,
}

impl Sought {
    /// `None` when `text` has nothing to look for.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let whole = text.trim().to_lowercase();
        (!whole.is_empty()).then(|| Self {
            words: sort_key(text).split(' ').map(str::to_owned).collect(),
            whole,
        })
    }

    /// Whether a block with this number, title and codes is one of those sought: the text is
    /// one of the codes or the number, or each of its words starts a word of the title.
    #[must_use]
    pub fn finds(&self, id: i64, title: &str, codes: [Option<&str>; 2]) -> bool {
        if self.whole == id.to_string()
            || codes
                .into_iter()
                .flatten()
                .any(|code| code.to_lowercase() == self.whole)
        {
            return true;
        }
        let title = sort_key(title);
        self.words.iter().all(|word| {
            !word.is_empty() && title.split(' ').any(|own| own.starts_with(word.as_str()))
        })
    }
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinLine {
    /// The entry of the audit log of a deletion with images: it can be restored.
    Deletion(i64),
    /// A block deleted before images were kept, alone: only its description is there
    /// (item 10).
    DescriptionOnly(EntityRef),
}

/// How many blocks of each kind there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BinCounts([usize; 4]);

impl BinCounts {
    const fn at(kind: EntityKind) -> usize {
        match kind {
            EntityKind::Hub => 0,
            EntityKind::Work => 1,
            EntityKind::Instance => 2,
            EntityKind::Item => 3,
        }
    }

    /// One more of `kind`.
    pub fn add(&mut self, kind: EntityKind) {
        if let Some(count) = self.0.get_mut(Self::at(kind)) {
            *count = count.saturating_add(1);
        }
    }

    /// How many of `kind`.
    #[must_use]
    pub fn of(&self, kind: EntityKind) -> usize {
        self.0.get(Self::at(kind)).copied().unwrap_or_default()
    }

    /// The permission restoring all of them needs (item 39).
    #[must_use]
    pub fn permission(&self) -> Permission {
        if self.records() {
            Permission::DeleteRecords
        } else {
            Permission::DeleteItems
        }
    }

    /// Whether there is a Hub, a Work or an Instance among them.
    #[must_use]
    pub fn records(&self) -> bool {
        self.0.iter().take(3).any(|count| *count > 0)
    }
}

/// One deletion, or one block without an image, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinRow {
    /// What it is.
    pub line: BinLine,
    /// The title of the first of the blocks nearest the Hub.
    pub title: String,
    /// The kind of that block.
    pub kind: EntityKind,
    /// What is still in the bin.
    pub counts: BinCounts,
    /// When it was deleted, in UTC.
    pub at: String,
    /// The login of who deleted it, when the account is there.
    pub by: Option<String>,
}

/// A page of the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BinPage {
    /// Its rows, the newest deletion first.
    pub rows: Vec<BinRow>,
    /// How many rows there are in all.
    pub total: usize,
    /// Which page it is: the one asked for, or the last that has rows.
    pub page: usize,
}

/// A block of a deletion that is still in the bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinBlock {
    /// The block.
    pub entity: EntityRef,
    /// Its title; for an Item, the title of its record.
    pub title: String,
    /// The block it was under.
    pub parent: Option<EntityRef>,
    /// The barcode of an Item, else its accession number.
    pub code: Option<String>,
    /// The call number of an Item.
    pub call_number: Option<String>,
    /// The branch an Item belonged to, by the name it has now.
    pub branch: Option<String>,
}

/// A block deleted before images were kept, with what was kept of it (item 61).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribedBlock {
    /// The block: an Instance or an Item.
    pub block: BinBlock,
    /// When it was deleted, in UTC.
    pub at: String,
    /// The login of who did it, when the account is there.
    pub by: Option<String>,
    /// Every Item of an Instance that is in the bin (item 64).
    pub items: Vec<DescribedItem>,
    /// Where the record of an Item is; `None` for an Instance.
    pub record: Option<RecordPlace>,
}

/// Where the record of an Item of the bin is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordPlace {
    /// In the catalog: the Item can come back.
    Catalog,
    /// In the bin with its image, taken by this deletion.
    Deletion(i64),
    /// In the bin with only its description, on a page like the Item's.
    Described,
    /// Deleted for good.
    Gone,
}

/// An Item in the bin whose record was deleted before images were kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribedItem {
    /// The Item.
    pub block: BinBlock,
    /// When it was deleted, in UTC.
    pub at: String,
    /// Whether it went with the record: the same person deleted it up to a minute before.
    pub with_record: bool,
}

/// A deletion, with what is left of it in the bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinDeletion {
    /// Its entry in the audit log.
    pub deletion: i64,
    /// When it was, in UTC.
    pub at: String,
    /// The login of who did it, when the account is there.
    pub by: Option<String>,
    /// Its blocks, from the Hubs to the Items.
    pub blocks: Vec<BinBlock>,
    /// The records of its Items that are in the catalog.
    pub records: Vec<InstanceId>,
    /// What other deletions need of it: while there is any, it is not deleted for good
    /// (item 43).
    pub needed: Vec<Needed>,
}

impl BinDeletion {
    /// How many blocks of each kind it still has.
    #[must_use]
    pub fn counts(&self) -> BinCounts {
        let mut counts = BinCounts::default();
        for block in &self.blocks {
            counts.add(block.entity.entity);
        }
        counts
    }

    /// Its blocks as the family they were, each followed by what was under it, with how far
    /// down it is among them.
    #[must_use]
    pub fn family(&self) -> Vec<(usize, &BinBlock)> {
        let mut under: std::collections::HashMap<EntityRef, Vec<&BinBlock>> =
            std::collections::HashMap::new();
        let here: std::collections::HashSet<EntityRef> =
            self.blocks.iter().map(|block| block.entity).collect();
        let mut next: Vec<(usize, &BinBlock)> = Vec::new();
        for block in &self.blocks {
            match block.parent.filter(|parent| here.contains(parent)) {
                Some(parent) => under.entry(parent).or_default().push(block),
                None => next.push((0, block)),
            }
        }
        next.reverse();
        let mut family = Vec::with_capacity(self.blocks.len());
        while let Some((depth, block)) = next.pop() {
            family.push((depth, block));
            let children = under.remove(&block.entity).unwrap_or_default();
            next.extend(children.into_iter().rev().map(|child| (depth + 1, child)));
        }
        family
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_takes_words_codes_and_numbers() {
        let sought = |text: &str| Sought::new(text).unwrap();
        let codes = [Some("FICT-01"), None];
        for text in ["memorias postumas", "Póst", "fict-01", "12", " 12 "] {
            assert!(
                sought(text).finds(12, "Memórias póstumas de Brás Cubas", codes),
                "{text}"
            );
        }
        for text in ["memorias casmurro", "ostumas", "fict", "1", "?"] {
            assert!(
                !sought(text).finds(12, "Memórias póstumas de Brás Cubas", codes),
                "{text}"
            );
        }
        assert!(Sought::new("  ").is_none());
    }

    #[test]
    fn the_blocks_are_told_as_the_family_they_were() {
        let block = |entity, id, parent| BinBlock {
            entity: EntityRef { entity, id },
            title: String::new(),
            parent,
            code: None,
            call_number: None,
            branch: None,
        };
        let of = |entity, id| Some(EntityRef { entity, id });
        let deletion = BinDeletion {
            deletion: 7,
            at: String::new(),
            by: None,
            blocks: vec![
                block(EntityKind::Hub, 1, None),
                block(EntityKind::Work, 2, of(EntityKind::Hub, 1)),
                block(EntityKind::Work, 3, of(EntityKind::Hub, 1)),
                // Its Work is not of this deletion.
                block(EntityKind::Instance, 4, of(EntityKind::Work, 90)),
                block(EntityKind::Instance, 5, of(EntityKind::Work, 2)),
                block(EntityKind::Item, 6, of(EntityKind::Instance, 5)),
            ],
            records: Vec::new(),
            needed: Vec::new(),
        };
        assert_eq!(
            deletion
                .family()
                .into_iter()
                .map(|(depth, block)| (depth, block.entity.id))
                .collect::<Vec<_>>(),
            [(0, 1), (1, 2), (2, 5), (3, 6), (1, 3), (0, 4)]
        );
        assert_eq!(deletion.counts().permission(), Permission::DeleteRecords);
        let mut items = BinCounts::default();
        items.add(EntityKind::Item);
        assert_eq!(items.permission(), Permission::DeleteItems);
    }
}
