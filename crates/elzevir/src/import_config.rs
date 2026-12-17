// SPDX-License-Identifier: GPL-3.0-or-later
//! `[import]` of `elzevir.toml`: how long staged import batches wait without activity
//! before the daily run removes them (docs/specs/catalog/import-recipe.md, Keeping
//! preserved cells and lineage, point 10).

use serde::Deserialize;

/// Days a batch waits when `elzevir.toml` names none.
const DEFAULT_DAYS: u16 = 30;
/// The longest wait `elzevir.toml` may name.
const MAX_DAYS: u16 = 365;

/// `[import]` as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportSection {
    /// Days a catalog or table batch is kept after its last activity.
    batch_retention_days: Option<u16>,
    /// Days a source set is kept after its last activity.
    source_set_retention_days: Option<u16>,
}

/// How long staged batches are kept after their last activity, in whole days from 1 to
/// 365.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImportRetention {
    /// Catalog and table batches.
    pub(crate) batches: u16,
    /// Source sets.
    pub(crate) source_sets: u16,
}

impl Default for ImportRetention {
    fn default() -> Self {
        Self {
            batches: DEFAULT_DAYS,
            source_sets: DEFAULT_DAYS,
        }
    }
}

impl ImportSection {
    /// The retention, 30 days for each value left out, or which value is not 1 to 365.
    pub(crate) fn retention(&self) -> Result<ImportRetention, String> {
        let days = |value: Option<u16>, name: &str| match value {
            None => Ok(DEFAULT_DAYS),
            Some(days) if (1..=MAX_DAYS).contains(&days) => Ok(days),
            Some(days) => Err(format!("[import]: {name} must be 1 to 365: {days}")),
        };
        Ok(ImportRetention {
            batches: days(self.batch_retention_days, "batch_retention_days")?,
            source_sets: days(self.source_set_retention_days, "source_set_retention_days")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ImportRetention, ImportSection};

    fn read(text: &str) -> Result<ImportRetention, String> {
        toml::from_str::<ImportSection>(text)
            .map_err(|error| error.to_string())?
            .retention()
    }

    #[test]
    fn each_value_defaults_to_30_days_and_must_be_1_to_365() {
        assert_eq!(read(""), Ok(ImportRetention::default()));
        assert_eq!(
            read("batch_retention_days = 1\nsource_set_retention_days = 365"),
            Ok(ImportRetention {
                batches: 1,
                source_sets: 365
            })
        );
        assert!(
            read("batch_retention_days = 0")
                .unwrap_err()
                .contains("1 to 365")
        );
        assert!(
            read("source_set_retention_days = 366")
                .unwrap_err()
                .contains("source_set_retention_days")
        );
        assert!(read("batch_retention_days = -1").is_err());
        assert!(read("retention_days = 3").is_err());
    }
}
