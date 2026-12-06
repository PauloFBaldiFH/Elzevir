// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's local covers for the switch: `cover_images` (docs/specs/catalog/covers.md,
//! items 14 to 17).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::covers::{CoverImageError, PreparedCover, prepare};

/// A row of `cover_images` as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaCoverRow {
    /// `imagenumber`, Koha's key and order.
    pub imagenumber: u64,
    /// `biblionumber`; `None` for a cover of an Item only.
    pub biblionumber: Option<u64>,
    /// `itemnumber`; Koha's upload tool fills both numbers for an Item's cover.
    pub itemnumber: Option<u64>,
    /// `imagefile`, the image Koha kept at 600 × 800 at most.
    pub image: Vec<u8>,
}

/// Whether Koha showed its local covers (item 17).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaCoversShown {
    /// `LocalCoverImages`, the staff interface; Koha's default is off.
    pub staff: bool,
    /// `OPACLocalCoverImages`, the OPAC; Koha's default is off.
    pub opac: bool,
}

/// Why a Koha cover does not come, found while reading (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CoverLeftover {
    /// A cover of neither a record nor an Item, which Koha shows nowhere.
    Unlinked,
    /// A cover of an Item without a record: Elzevir has no Item covers.
    ItemOnly,
    /// The image is larger than a cover may be.
    TooBig,
    /// The image is not PNG, JPEG, GIF or WebP.
    NotAnImage,
    /// The image cannot be read.
    Damaged,
    /// The image has more pixels than a cover may have.
    TooManyPixels,
}

impl From<CoverImageError> for CoverLeftover {
    fn from(error: CoverImageError) -> Self {
        match error {
            CoverImageError::TooBig => Self::TooBig,
            CoverImageError::NotAnImage => Self::NotAnImage,
            CoverImageError::Damaged => Self::Damaged,
            CoverImageError::TooManyPixels { .. } => Self::TooManyPixels,
        }
    }
}

/// A Koha cover, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCover {
    /// Koha's `imagenumber`, kept at the edge (item 16).
    pub koha_id: u64,
    /// The record whose Instance takes it.
    pub biblionumber: u64,
    /// Its two sizes.
    pub cover: PreparedCover,
}

/// The covers of a switch, written in one command (item 16).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCoversBatch {
    /// The covers, by record and then in Koha's order of `imagenumber`.
    pub covers: Vec<KohaCover>,
}

/// What the writer did with the covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaCoversMigrated {
    /// Covers written.
    pub added: usize,
    /// Instances that took at least one.
    pub instances: usize,
    /// Covers an earlier switch brought, replaced.
    pub replaced: usize,
    /// Covers whose record did not become an Instance.
    pub no_record: usize,
    /// Covers past the most an Instance keeps.
    pub too_many: usize,
}

/// What reading the covers left out, for the report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoversRead {
    /// Rows left out, by why.
    pub left: BTreeMap<CoverLeftover, usize>,
    /// Covers of an Item that come as covers of its record, as Koha shows them there.
    pub item_covers: usize,
    /// Whether Koha showed them.
    pub shown: KohaCoversShown,
}

/// Reads `cover_images` and the two preferences into the plan (item 14).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let on = |name| preference(tables, name).is_some_and(|value| value == "1");
    plan.covers_shown = KohaCoversShown {
        staff: on("LocalCoverImages"),
        opac: on("OPACLocalCoverImages"),
    };
    let rows = tables
        .get(&Table::CoverImages)
        .map_or(&[][..], Vec::as_slice);
    for row in rows {
        let Some(imagenumber) = number(text(row, "imagenumber").as_deref()) else {
            continue;
        };
        let image = row
            .iter()
            .find(|(column, _)| *column == "imagefile")
            .and_then(|(_, value)| value.clone())
            .unwrap_or_default();
        plan.covers.push(KohaCoverRow {
            imagenumber,
            biblionumber: number(text(row, "biblionumber").as_deref()),
            itemnumber: number(text(row, "itemnumber").as_deref()),
            image,
        });
    }
}

impl KohaPlan {
    /// The covers that come, prepared as an upload is, and what was left out.
    ///
    /// Koha: `Koha::Biblio::cover_images`, whose rows come in `imagenumber` order and
    /// include the covers of the record's Items; the OPAC shows the first.
    #[must_use]
    pub fn covers_batch(&self) -> (KohaCoversBatch, CoversRead) {
        let mut read = CoversRead {
            shown: self.covers_shown,
            ..CoversRead::default()
        };
        let mut rows: Vec<&KohaCoverRow> = self.covers.iter().collect();
        rows.sort_by_key(|row| (row.biblionumber, row.imagenumber));
        let mut covers = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(biblionumber) = row.biblionumber else {
                let why = if row.itemnumber.is_some() {
                    CoverLeftover::ItemOnly
                } else {
                    CoverLeftover::Unlinked
                };
                *read.left.entry(why).or_default() += 1;
                continue;
            };
            match prepare(&row.image) {
                Ok(cover) => {
                    read.item_covers += usize::from(row.itemnumber.is_some());
                    covers.push(KohaCover {
                        koha_id: row.imagenumber,
                        biblionumber,
                        cover,
                    });
                }
                Err(error) => *read.left.entry(error.into()).or_default() += 1,
            }
        }
        (KohaCoversBatch { covers }, read)
    }
}

#[cfg(test)]
mod tests;
