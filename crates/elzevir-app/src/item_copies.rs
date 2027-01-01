// SPDX-License-Identifier: GPL-3.0-or-later
//! The barcodes of several new copies at once: "+N rows" in the Item grid with a starting
//! barcode (docs/specs/catalog/item-batches.md, items 34 to 38), counted by the library's
//! barcode format (docs/specs/catalog/automatic-barcodes.md, items 12 to 15).

use std::collections::HashSet;

use elzevir_domain::barcode::{AutoBarcode, BarcodeRun, BarcodeRunRefusal, barcode_run_by};
use elzevir_domain::barcode_format::{BarcodePrefix, next_in_format};
use jiff::civil::Date;

use crate::catalog::CatalogReadError;
use crate::items::ItemGridSource;
use crate::loans::MAX_BARCODE_LENGTH;

/// The most copies at once, the grid's batch limit (item 38). Koha caps at 1,000.
pub const MAX_COPIES: usize = 500;

/// Why the barcodes of a run are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CopiesRefusal {
    /// No starting barcode, or one longer than a barcode may be.
    #[error("the starting barcode is empty or too long")]
    BadStart,
    /// No copy, or more than [`MAX_COPIES`].
    #[error("between 1 and {MAX_COPIES} copies")]
    BadCount,
    /// Several copies in the branch format for a home branch without a barcode prefix
    /// (automatic-barcodes.md, items 6 and 12).
    #[error("the new copies' home branch has no barcode prefix")]
    NoPrefix,
    /// The run itself cannot be made.
    #[error("the barcodes cannot be counted on: {0:?}")]
    Run(BarcodeRunRefusal),
}

/// What [`free_barcodes`] fails with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FreeBarcodesError {
    /// The request is refused.
    #[error(transparent)]
    Refused(#[from] CopiesRefusal),
    /// The stored barcodes could not be read.
    #[error(transparent)]
    Read(#[from] CatalogReadError),
}

/// How the copies after the first are counted: the library's format on the day, and the
/// new copies' home branch prefix for the branch format (automatic-barcodes.md, item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiesFormat {
    /// The format in force.
    pub format: AutoBarcode,
    /// The day the copies are made.
    pub today: Date,
    /// The new copies' home branch prefix, none when the branch has none.
    pub prefix: Option<BarcodePrefix>,
}

impl CopiesFormat {
    /// The barcode after `barcode` by the format.
    #[must_use]
    pub fn next(&self, barcode: &str) -> Option<String> {
        next_in_format(self.format, barcode, self.today, self.prefix.as_ref())
    }

    /// Whether `count` copies need a prefix the home branch lacks: the branch format puts
    /// it before every copy after the first (item 12).
    #[must_use]
    pub fn lacks_prefix(&self, count: usize) -> bool {
        self.format == AutoBarcode::BranchYearMonth && self.prefix.is_none() && count > 1
    }
}

/// `count` free barcodes from `start` on (items 35 and 36), each after the first counted
/// on by `rule` (automatic-barcodes.md, item 12). A barcode is taken when an Item has it,
/// regardless of case, as Koha's database finds it.
///
/// Koha: `cataloguing/additem.pl`, "Add multiple copies".
///
/// # Errors
///
/// [`FreeBarcodesError::Refused`] for a bad start or count, a start the format cannot
/// count on from, a branch without prefix, or too many taken barcodes;
/// [`FreeBarcodesError::Read`] when storage fails.
pub fn free_barcodes(
    source: &dyn ItemGridSource,
    start: &str,
    count: usize,
    rule: &CopiesFormat,
) -> Result<BarcodeRun, FreeBarcodesError> {
    let start = start.trim();
    if start.is_empty()
        || start.chars().count() > MAX_BARCODE_LENGTH
        || start.chars().any(char::is_control)
    {
        return Err(CopiesRefusal::BadStart.into());
    }
    if count == 0 || count > MAX_COPIES {
        return Err(CopiesRefusal::BadCount.into());
    }
    free_run(source, start, count, rule)
}

/// `count` free barcodes from `start` on, as [`free_barcodes`] gives them, for a count
/// already checked.
pub(crate) fn free_run(
    source: &dyn ItemGridSource,
    start: &str,
    count: usize,
    rule: &CopiesFormat,
) -> Result<BarcodeRun, FreeBarcodesError> {
    if rule.lacks_prefix(count) {
        return Err(CopiesRefusal::NoPrefix.into());
    }
    // Each format keeps what stands before the final digits from the second barcode on
    // (the annual format drops what stood before the year, the branch format puts the
    // prefix there), so every barcode the run can reach starts with one of these heads.
    let mut heads = vec![head(start).to_owned()];
    if let Some(second) = rule.next(start) {
        heads.push(head(&second).to_owned());
    }
    heads.dedup();
    let mut taken = HashSet::new();
    for head in &heads {
        taken.extend(
            source
                .barcodes_starting(head)?
                .into_iter()
                .map(|barcode| barcode.to_lowercase()),
        );
    }
    barcode_run_by(
        start,
        count,
        |barcode| rule.next(barcode),
        |barcode| taken.contains(&barcode.to_lowercase()),
    )
    .map_err(|refusal| CopiesRefusal::Run(refusal).into())
}

/// What comes before `barcode`'s final digits.
fn head(barcode: &str) -> &str {
    barcode.trim_end_matches(|c: char| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_list::{ItemList, ListLine};
    use crate::items::GridItem;
    use elzevir_domain::catalog::{InstanceId, ItemId};
    use jiff::civil::date;
    use std::collections::{HashMap, HashSet};

    /// A catalog that holds `barcodes`.
    struct Stored(&'static [&'static str]);

    impl ItemGridSource for Stored {
        fn shelf_matches(
            &self,
            _: InstanceId,
            probes: &[crate::call_number::ShelfProbe],
        ) -> Result<Vec<Vec<crate::call_number::ShelfMatch>>, CatalogReadError> {
            Ok(vec![Vec::new(); probes.len()])
        }

        fn shelf_place(
            &self,
            _: &crate::call_number::ShelfQuery,
        ) -> Result<crate::call_number::ShelfPlace, CatalogReadError> {
            Ok(crate::call_number::ShelfPlace::Unknown)
        }

        fn author_numbers(
            &self,
            _: InstanceId,
            _: &crate::call_number::ShelfProbe,
        ) -> Result<Vec<String>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn class_entries(
            &self,
            _: InstanceId,
            _: &crate::call_number::ShelfProbe,
            _: &str,
        ) -> Result<Vec<crate::call_number::ClassEntry>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn hub_title(
            &self,
            _: elzevir_domain::catalog::HubId,
        ) -> Result<Option<String>, CatalogReadError> {
            Ok(None)
        }

        fn instance_of(&self, _: ItemId) -> Result<Option<InstanceId>, CatalogReadError> {
            Ok(None)
        }

        fn kept_numbers(&self, _: InstanceId) -> Result<HashSet<ItemId>, CatalogReadError> {
            Ok(HashSet::new())
        }

        fn grid_items(&self, _: InstanceId) -> Result<Vec<GridItem>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn volumes(
            &self,
            _: InstanceId,
        ) -> Result<HashMap<ItemId, crate::call_number::SavedVolume>, CatalogReadError> {
            Ok(HashMap::new())
        }

        fn listed_items(&self, _: &ItemList) -> Result<Vec<ListLine>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn barcodes_starting(&self, head: &str) -> Result<Vec<String>, CatalogReadError> {
            let head = head.to_lowercase();
            Ok(self
                .0
                .iter()
                .filter(|barcode| barcode.to_lowercase().starts_with(&head))
                .map(|barcode| (*barcode).to_owned())
                .collect())
        }
    }

    fn rule(format: AutoBarcode, prefix: Option<&str>) -> CopiesFormat {
        CopiesFormat {
            format,
            today: date(2026, 12, 12),
            prefix: prefix.map(|text| BarcodePrefix::parse(text).unwrap()),
        }
    }

    fn incremental() -> CopiesFormat {
        rule(AutoBarcode::Incremental, None)
    }

    #[test]
    fn taken_barcodes_are_passed_over_regardless_of_case() {
        let stored = Stored(&["ABC0100", "abc0102"]);
        let run = free_barcodes(&stored, " abc0099 ", 3, &incremental()).unwrap();
        assert_eq!(run.barcodes, ["abc0099", "abc0101", "abc0103"]);
        assert_eq!(run.skipped, 2);
    }

    #[test]
    fn copies_count_on_by_the_library_format() {
        // Automatic-barcodes.md, item 12: the annual format drops what stood before the
        // year, and a taken barcode with the new head is passed over.
        let stored = Stored(&["2026-0010", "X2026-0009"]);
        let annual = rule(AutoBarcode::Annual, None);
        let run = free_barcodes(&stored, "X2026-0008", 3, &annual).unwrap();
        assert_eq!(run.barcodes, ["X2026-0008", "2026-0009", "2026-0011"]);
        assert_eq!(run.skipped, 1);
        // The branch format puts the home branch prefix before the second copy on.
        let branch = rule(AutoBarcode::BranchYearMonth, Some("CENTRO"));
        let stored = Stored(&["centro26120002"]);
        let run = free_barcodes(&stored, "X26120001", 3, &branch).unwrap();
        assert_eq!(
            run.barcodes,
            ["X26120001", "CENTRO26120003", "CENTRO26120004"]
        );
        // Koha reads "0" as no barcode: the next copy is the format's first.
        let run = free_barcodes(&Stored(&[]), "0", 2, &annual).unwrap();
        assert_eq!(run.barcodes, ["0", "2026-0001"]);
        // EAN-13 counts on its first twelve digits with a new check digit.
        let ean = rule(AutoBarcode::Ean13, None);
        let run = free_barcodes(&Stored(&[]), "9780000000002", 2, &ean).unwrap();
        assert_eq!(run.barcodes, ["9780000000002", "9780000000019"]);
    }

    #[test]
    fn a_barcode_the_format_cannot_continue_is_refused() {
        // Edge case 11.
        let annual = rule(AutoBarcode::Annual, None);
        assert_eq!(
            free_barcodes(&Stored(&[]), "ABC0099", 2, &annual),
            Err(FreeBarcodesError::Refused(CopiesRefusal::Run(
                BarcodeRunRefusal::NoNumber
            )))
        );
        // The branch format needs the home branch prefix for a second copy only.
        let branch = rule(AutoBarcode::BranchYearMonth, None);
        assert_eq!(
            free_barcodes(&Stored(&[]), "CENTRO26120001", 2, &branch),
            Err(FreeBarcodesError::Refused(CopiesRefusal::NoPrefix))
        );
        assert_eq!(
            free_barcodes(&Stored(&[]), "CENTRO26120001", 1, &branch)
                .unwrap()
                .barcodes,
            ["CENTRO26120001"]
        );
    }

    #[test]
    fn bad_requests_are_refused() {
        let stored = Stored(&[]);
        let refused =
            |start: &str, count| match free_barcodes(&stored, start, count, &incremental()) {
                Err(FreeBarcodesError::Refused(refusal)) => refusal,
                other => panic!("expected a refusal, got {other:?}"),
            };
        assert_eq!(refused("  ", 1), CopiesRefusal::BadStart);
        assert_eq!(
            refused(&"9".repeat(MAX_BARCODE_LENGTH + 1), 1),
            CopiesRefusal::BadStart
        );
        assert_eq!(refused("abc1", 0), CopiesRefusal::BadCount);
        assert_eq!(refused("abc1", MAX_COPIES + 1), CopiesRefusal::BadCount);
        assert_eq!(
            refused("abc", 1),
            CopiesRefusal::Run(BarcodeRunRefusal::NoNumber)
        );
        assert_eq!(
            free_barcodes(&stored, "abc1", MAX_COPIES, &incremental())
                .unwrap()
                .barcodes
                .len(),
            MAX_COPIES
        );
    }
}
