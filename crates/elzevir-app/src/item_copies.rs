// SPDX-License-Identifier: GPL-3.0-or-later
//! The barcodes of several new copies at once: "+N rows" in the Item grid with a starting
//! barcode (docs/specs/catalog/item-batches.md, items 34 to 38).

use std::collections::HashSet;

use elzevir_domain::barcode::{BarcodeRun, BarcodeRunRefusal, barcode_run};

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

/// `count` free barcodes from `start` on (items 35 and 36). A barcode is taken when an
/// Item has it, regardless of case, as Koha's database finds it.
///
/// Koha: `cataloguing/additem.pl`, "Add multiple copies".
///
/// # Errors
///
/// [`FreeBarcodesError::Refused`] for a bad start or count, a start without a final
/// number, or too many taken barcodes; [`FreeBarcodesError::Read`] when storage fails.
pub fn free_barcodes(
    source: &dyn ItemGridSource,
    start: &str,
    count: usize,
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
    // The run only changes the final digits, so every barcode it can reach starts with
    // what comes before them.
    let head = start.trim_end_matches(|c: char| c.is_ascii_digit());
    let taken: HashSet<String> = source
        .barcodes_starting(head)?
        .into_iter()
        .map(|barcode| barcode.to_lowercase())
        .collect();
    barcode_run(start, count, |barcode| {
        taken.contains(&barcode.to_lowercase())
    })
    .map_err(|refusal| CopiesRefusal::Run(refusal).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_list::{ItemList, ListLine};
    use crate::items::GridItem;
    use elzevir_domain::catalog::InstanceId;

    /// A catalog that holds `barcodes`.
    struct Stored(&'static [&'static str]);

    impl ItemGridSource for Stored {
        fn grid_items(&self, _: InstanceId) -> Result<Vec<GridItem>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn listed_items(&self, _: &ItemList) -> Result<Vec<ListLine>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn barcodes_starting(&self, head: &str) -> Result<Vec<String>, CatalogReadError> {
            assert_eq!(head, "abc");
            Ok(self.0.iter().map(|barcode| (*barcode).to_owned()).collect())
        }
    }

    #[test]
    fn taken_barcodes_are_passed_over_regardless_of_case() {
        let run = free_barcodes(&Stored(&["ABC0100", "abc0102"]), " abc0099 ", 3).unwrap();
        assert_eq!(run.barcodes, ["abc0099", "abc0101", "abc0103"]);
        assert_eq!(run.skipped, 2);
    }

    #[test]
    fn bad_requests_are_refused() {
        let stored = Stored(&[]);
        let refused = |start: &str, count| match free_barcodes(&stored, start, count) {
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
            free_barcodes(&stored, "abc1", MAX_COPIES)
                .unwrap()
                .barcodes
                .len(),
            MAX_COPIES
        );
    }
}
