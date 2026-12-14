// SPDX-License-Identifier: GPL-3.0-or-later
//! Items of arrived issues (docs/specs/serials/receiving.md, items 22 and 23): the Item
//! blocks a change carries, their refusals and the barcodes of their copies.

use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::ItemId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::item_copies::CopiesFormat;
use crate::item_list::MAX_FIELD_CHARS;
use crate::items::{ItemColumn, ItemFields, RowProblem};
use crate::serial_issues::IssueId;

/// Most copies one block makes (item 22.2; Koha caps `number_of_copies` at 1,000).
pub const MAX_COPIES: u16 = 1_000;

/// The issue a block makes Items for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemsFor {
    /// An issue the change lists.
    Listed(IssueId),
    /// The issue the change adds (the unexpected line).
    Added,
}

/// One Item block of the receiving form (item 22.2): what each copy takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueItems {
    /// The issue.
    pub issue: ItemsFor,
    /// The Item's columns, as the Items grid takes them; the barcode is the first copy's.
    pub fields: ItemFields,
    /// The Item's enumeration, prefilled with the issue's number (Koha: `enumchron`).
    pub enumeration: Option<String>,
    /// How many copies, 1 to [`MAX_COPIES`].
    pub copies: u16,
    /// The date the Items are acquired: today in the library's time zone.
    pub acquired_on: Date,
}

/// The Items a change makes and the settings that shape them (items 22 and 23).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedItems {
    /// The Item blocks, one per issue at most.
    pub blocks: Vec<IssueItems>,
    /// How a copy without a barcode is numbered: the format in force, from the catalog
    /// settings or `[catalog] auto_barcode` (automatic-barcodes.md, item 10).
    pub auto_barcode: AutoBarcode,
    /// Whether each changed issue makes the one before it loanable (`[serials]
    /// previous_issue_loanable`).
    pub previous_loanable: bool,
}

/// A text of a block that has a length limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemsText {
    /// The barcode.
    Barcode,
    /// The inventory number.
    InventoryNumber,
    /// The call number.
    CallNumber,
    /// The copy number.
    CopyNumber,
    /// The enumeration.
    Enumeration,
}

/// Why a block is refused (item 22.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemsProblem {
    /// A branch, policy, shelving place or collection the Items grid refuses.
    Place {
        /// The column.
        column: ItemColumn,
        /// Why.
        problem: RowProblem,
    },
    /// The text is longer than [`MAX_FIELD_CHARS`] characters.
    TooLong(ItemsText),
    /// No copy, or more than [`MAX_COPIES`].
    Copies,
    /// Several copies from a barcode the library's format cannot count on from
    /// (automatic-barcodes.md, item 12; Koha: `C4::Barcodes::next_value` has no next).
    CopiesNeedDigits,
    /// The block's issue is not in the change.
    NotListed,
    /// Another block is for the same issue.
    Twice,
    /// The format is the branch one and the block's home branch has no barcode prefix,
    /// while no barcode was typed or several copies count on from the typed one
    /// (automatic-barcodes.md, items 6, 10 and 12).
    NoBarcodePrefix,
    /// No barcode was typed and the automatic format has no free barcode left
    /// (automatic-barcodes.md, items 7, 9 and 10).
    NoAutomaticBarcode,
}

impl ItemsProblem {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Place { problem, .. } => problem.message_key(),
            Self::TooLong(_) => "issue-items-too-long",
            Self::Copies => "issue-items-copies",
            Self::CopiesNeedDigits => "issue-items-copies-need-digits",
            Self::NotListed => "issue-items-not-listed",
            Self::Twice => "issue-items-twice",
            Self::NoBarcodePrefix => "issue-items-no-barcode-prefix",
            Self::NoAutomaticBarcode => "issue-items-no-automatic-barcode",
        }
    }
}

/// Every reason to refuse one block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemsReasons {
    /// The block's issue.
    pub issue: ItemsFor,
    /// Why.
    pub problems: Vec<ItemsProblem>,
}

/// A copy not made because its barcode is in use (item 22.6; Koha:
/// `barcode_not_unique`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenBarcode {
    /// The issue the copy was for.
    pub issue: IssueId,
    /// The barcode.
    pub barcode: String,
}

/// The Items a change made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MadeItems {
    /// The Items, in the order made.
    pub items: Vec<ItemId>,
    /// The copies not made, with their barcodes.
    pub taken: Vec<TakenBarcode>,
}

impl IssueItems {
    /// What the block itself refuses, before the store checks its places (item 22.3);
    /// `rule` counts its copies on from a typed barcode.
    #[must_use]
    pub fn problems(&self, rule: &CopiesFormat) -> Vec<ItemsProblem> {
        let fields = &self.fields;
        let texts = [
            (ItemsText::Barcode, fields.barcode.as_deref()),
            (
                ItemsText::InventoryNumber,
                fields.inventory_number.as_deref(),
            ),
            (ItemsText::CallNumber, fields.call_number.as_deref()),
            (ItemsText::CopyNumber, fields.copy_number.as_deref()),
            (ItemsText::Enumeration, self.enumeration.as_deref()),
        ];
        let mut problems: Vec<ItemsProblem> = texts
            .into_iter()
            .filter(|(_, text)| text.is_some_and(|text| text.chars().count() > MAX_FIELD_CHARS))
            .map(|(text, _)| ItemsProblem::TooLong(text))
            .collect();
        if self.copies == 0 || self.copies > MAX_COPIES {
            problems.push(ItemsProblem::Copies);
        }
        if self.copies > 1
            && let Some(barcode) = self.barcode()
        {
            if rule.lacks_prefix(usize::from(self.copies)) {
                problems.push(ItemsProblem::NoBarcodePrefix);
            } else if rule.next(barcode).is_none() {
                problems.push(ItemsProblem::CopiesNeedDigits);
            }
        }
        problems
    }

    /// The barcode typed, none when empty.
    #[must_use]
    pub fn barcode(&self) -> Option<&str> {
        self.fields
            .barcode
            .as_deref()
            .map(str::trim)
            .filter(|barcode| !barcode.is_empty())
    }
}

/// The barcodes of `copies` copies from `first`: each next copy takes the one before
/// counted on by `next`, the library's format (item 22.5; automatic-barcodes.md,
/// item 12; Koha: `serials-edit.pl` with `C4::Barcodes::next_value`); no barcode stays
/// none.
#[must_use]
pub fn copy_barcodes(
    first: Option<String>,
    copies: u16,
    next: impl Fn(&str) -> Option<String>,
) -> Vec<Option<String>> {
    let mut barcodes = Vec::with_capacity(usize::from(copies));
    let mut current = first;
    for _ in 0..copies {
        let following = current.as_deref().and_then(&next);
        barcodes.push(current);
        current = following;
    }
    barcodes
}

#[cfg(test)]
mod tests {
    use elzevir_domain::barcode::next_barcode;
    use elzevir_domain::barcode_format::BarcodePrefix;
    use elzevir_domain::catalog::{BranchId, PolicyId};
    use jiff::civil::date;

    use super::*;

    fn rule(format: AutoBarcode, prefix: Option<&str>) -> CopiesFormat {
        CopiesFormat {
            format,
            today: date(2026, 12, 10),
            prefix: prefix.map(|text| BarcodePrefix::parse(text).unwrap()),
        }
    }

    fn incremental() -> CopiesFormat {
        rule(AutoBarcode::Incremental, None)
    }

    fn block(barcode: Option<&str>, copies: u16) -> IssueItems {
        IssueItems {
            issue: ItemsFor::Added,
            fields: ItemFields {
                barcode: barcode.map(str::to_owned),
                inventory_number: None,
                home_branch: BranchId(1),
                holding_branch: BranchId(1),
                policy: PolicyId(1),
                call_number: None,
                location: None,
                collection: None,
                copy_number: None,
                price: None,
            },
            enumeration: Some("No. 1".to_owned()),
            copies,
            acquired_on: date(2026, 12, 10),
        }
    }

    #[test]
    fn copies_count_on_from_the_first_barcode() {
        assert_eq!(
            copy_barcodes(Some("ab0099".to_owned()), 3, next_barcode),
            vec![
                Some("ab0099".to_owned()),
                Some("ab0100".to_owned()),
                Some("ab0101".to_owned())
            ]
        );
        assert_eq!(copy_barcodes(None, 2, next_barcode), vec![None, None]);
        assert!(copy_barcodes(Some("1".to_owned()), 0, next_barcode).is_empty());
        let annual = rule(AutoBarcode::Annual, None);
        assert_eq!(
            copy_barcodes(Some("X2026-0009".to_owned()), 2, |barcode| annual
                .next(barcode)),
            vec![Some("X2026-0009".to_owned()), Some("2026-0010".to_owned())]
        );
    }

    #[test]
    fn copies_from_a_typed_barcode_follow_the_library_format() {
        let annual = rule(AutoBarcode::Annual, None);
        assert!(block(Some("2026-0009"), 2).problems(&annual).is_empty());
        assert_eq!(
            block(Some("ABC0099"), 2).problems(&annual),
            vec![ItemsProblem::CopiesNeedDigits]
        );
        let branch = rule(AutoBarcode::BranchYearMonth, None);
        assert_eq!(
            block(Some("CENTRO26120001"), 2).problems(&branch),
            vec![ItemsProblem::NoBarcodePrefix]
        );
        assert!(
            block(Some("CENTRO26120001"), 1)
                .problems(&branch)
                .is_empty()
        );
        let centro = rule(AutoBarcode::BranchYearMonth, Some("CENTRO"));
        assert!(block(Some("X26120001"), 2).problems(&centro).is_empty());
    }

    #[test]
    fn a_block_is_refused_for_each_reason() {
        assert!(block(Some("12"), 3).problems(&incremental()).is_empty());
        assert!(block(Some("abc"), 1).problems(&incremental()).is_empty());
        assert!(block(None, MAX_COPIES).problems(&incremental()).is_empty());
        assert_eq!(
            block(Some("abc"), 2).problems(&incremental()),
            vec![ItemsProblem::CopiesNeedDigits]
        );
        assert_eq!(
            block(None, 0).problems(&incremental()),
            vec![ItemsProblem::Copies]
        );
        assert_eq!(
            block(None, MAX_COPIES + 1).problems(&incremental()),
            vec![ItemsProblem::Copies]
        );
        let mut long = block(Some(&"1".repeat(MAX_FIELD_CHARS + 1)), 1);
        long.enumeration = Some("x".repeat(MAX_FIELD_CHARS + 1));
        long.fields.call_number = Some("é".repeat(MAX_FIELD_CHARS));
        assert_eq!(
            long.problems(&incremental()),
            vec![
                ItemsProblem::TooLong(ItemsText::Barcode),
                ItemsProblem::TooLong(ItemsText::Enumeration)
            ]
        );
    }

    #[test]
    fn an_empty_barcode_is_none() {
        assert_eq!(block(Some("  "), 2).barcode(), None);
        assert!(block(Some(" "), 2).problems(&incremental()).is_empty());
        assert_eq!(block(Some(" 7 "), 1).barcode(), Some("7"));
    }
}
