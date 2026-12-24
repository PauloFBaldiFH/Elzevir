// SPDX-License-Identifier: GPL-3.0-or-later
//! The call numbers the library chose to keep as they are
//! (docs/specs/catalog/call-number.md, section 44; CN-17).
//!
//! The mark is of the number and not of the Item: it holds while the Item has that very number,
//! so whoever changes the number later does not have to know about it.

use elzevir_domain::catalog::{InstanceId, ItemId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::call_batches::CallBatchRefusal;
use crate::item_list::MAX_LIST;

/// Marks the numbers of some Items as chosen by the library, or takes the marks away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepNumbers {
    /// The Items, each once, with the number the person saw.
    pub items: Vec<(ItemId, String)>,
    /// Whether the numbers are kept from now on, or no longer.
    pub keep: bool,
    /// When.
    pub at: Timestamp,
}

impl KeepNumbers {
    /// Checks the list before anything is written.
    ///
    /// # Errors
    /// [`CallBatchRefusal::Size`] for no Item or more than [`MAX_LIST`], and
    /// [`CallBatchRefusal::Repeated`] for one that comes twice.
    pub fn check(&self) -> Result<(), CallBatchRefusal> {
        if self.items.is_empty() || self.items.len() > MAX_LIST {
            return Err(CallBatchRefusal::Size {
                asked: self.items.len(),
                max: MAX_LIST,
            });
        }
        let mut seen = std::collections::BTreeSet::new();
        match self.items.iter().find(|(item, _)| !seen.insert(*item)) {
            Some((item, _)) => Err(CallBatchRefusal::Repeated(*item)),
            None => Ok(()),
        }
    }
}

/// What a [`KeepNumbers`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NumbersKept {
    /// The Items whose mark was made or taken away, with their records.
    pub changed: Vec<(ItemId, InstanceId)>,
    /// How many already stood as asked.
    pub right: usize,
    /// The Items that were deleted, or have another number than the one the person saw.
    pub other: Vec<ItemId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_for_a_list_of_items_each_once() {
        let asked = |items: Vec<i64>| {
            KeepNumbers {
                items: items
                    .into_iter()
                    .map(|item| (ItemId(item), "340 A".to_owned()))
                    .collect(),
                keep: true,
                at: Timestamp::UNIX_EPOCH,
            }
            .check()
        };
        let size = |asked| {
            Err(CallBatchRefusal::Size {
                asked,
                max: MAX_LIST,
            })
        };
        assert_eq!(asked(vec![1, 2]), Ok(()));
        assert_eq!(asked(Vec::new()), size(0));
        assert_eq!(asked((0..1001).collect()), size(1001));
        assert_eq!(
            asked(vec![1, 2, 1]),
            Err(CallBatchRefusal::Repeated(ItemId(1)))
        );
    }
}
