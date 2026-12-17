// SPDX-License-Identifier: GPL-3.0-or-later
//! Projection of a complete recipe's subject rows into native records.
//!
//! Step 4l writes one Work and one Instance per subject row (spec
//! `import-recipe.md`, Writing a recipe; ADR 0016). Each row goes through
//! the same description mapping as the rehearsal, so a row that rehearsed
//! as valid builds the record that is written, and carries the identity
//! its primary key gives it. Step 4m adds what the import keeps about the
//! row (spec `import-recipe.md`, Keeping preserved cells and lineage,
//! point 2): the digest of the row as read and its `preserve` cells.
//! Nothing here reads or writes the catalog.
use sha2::{Digest, Sha256};

use super::rehearse::{present, values};
use super::{Column, IGNORE, Member, PRESERVE, Recipe, RecipeError, Status};
use crate::catalog::NewRecord;
use crate::import::sheet::DescriptionMapping;

/// The identity system of a row read through a recipe's primary key.
pub const SYSTEM: &str = "tabular.key";

/// Most data rows one page writes (ADR 0016).
pub const PAGE_ROWS: usize = 1024;

/// Why a recipe or one of its rows cannot be projected.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProjectionError {
    /// The recipe itself is not valid.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// A draft recipe is never written.
    #[error("the recipe is a draft")]
    Draft,
    /// The recipe maps Items, which this build does not write yet
    /// (step 4n, increment 1, writes them with their titles).
    #[error("the recipe maps Items, which are not written yet")]
    Items,
    /// The subject member declares no primary key, so rows have no identity.
    #[error("the subject member has no primary key")]
    NoPrimaryKey,
    /// The decoded header differs from the recipe's columns.
    #[error("the header of the subject member differs from the recipe")]
    Header,
    /// A row has another width than the header.
    #[error("row {row} has another number of columns")]
    Width {
        /// Logical row, counting the header as 1.
        row: u64,
    },
    /// A row's key has a missing component.
    #[error("row {row} has a blank key")]
    BlankKey {
        /// Logical row, counting the header as 1.
        row: u64,
    },
    /// The native description checks refuse the row.
    #[error("row {row} is not a valid description")]
    Invalid {
        /// Logical row, counting the header as 1.
        row: u64,
    },
    /// The subject member could not be decoded at this row.
    #[error("row {row} could not be read")]
    Read {
        /// Logical row, counting the header as 1.
        row: u64,
    },
    /// The member has no data rows, or the cursor lies past its end.
    #[error("the page lies outside the subject member")]
    Range,
}

/// One window of the subject member, ready to review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// Data rows before the window.
    pub committed: usize,
    /// Exclusive end of the window, in data rows.
    pub end: usize,
    /// Data rows in the member.
    pub total: usize,
    /// Rows of the window that write something, in source order.
    pub rows: Vec<ProjectedRow>,
    /// Rows of the window whose cells are all missing.
    pub blank: usize,
}

/// One subject row as it will be written.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectedRow {
    /// Logical row, counting the header as 1.
    pub row: u64,
    /// Canonical JSON array of `[header, value]` pairs of the key columns.
    pub external_id: String,
    /// The Work and Instance the row describes.
    pub record: NewRecord,
    /// SHA-256 of the row as read: the JSON array of every cell, in column
    /// order, before transformations. A re-import compares it to tell a
    /// changed source from a local edit.
    pub row_sha256: String,
    /// The non-blank cells of `preserve` columns, as read, as
    /// `[header, value]` pairs in column order.
    pub preserved: Vec<[String; 2]>,
}

/// A complete recipe compiled once for its subject member.
pub struct Projector<'r> {
    recipe_sha256: String,
    members: usize,
    subject: &'r Member,
    key: &'r [usize],
    mapping: DescriptionMapping,
    targets: Vec<String>,
    /// Zero-based positions of the `preserve` columns, in column order.
    preserved: Vec<usize>,
}

impl<'r> Projector<'r> {
    /// Compiles `recipe` for writing.
    /// # Errors
    /// Refuses an invalid or draft recipe and a subject member without a
    /// primary key.
    pub fn new(recipe: &'r Recipe) -> Result<Self, ProjectionError> {
        recipe.validate()?;
        if recipe.status() != Status::Complete {
            return Err(ProjectionError::Draft);
        }
        // Writing titles without their Items would leave copies behind.
        if recipe.has_items() {
            return Err(ProjectionError::Items);
        }
        let subject = recipe
            .mapping
            .subject
            .checked_sub(1)
            .and_then(|index| recipe.source.members.get(index))
            .ok_or(RecipeError::Mapping(super::MappingProblem::Coverage))?;
        let key = subject
            .primary_key
            .as_deref()
            .ok_or(ProjectionError::NoPrimaryKey)?;
        let mut decisions: Vec<_> = recipe.mapping.columns.iter().collect();
        decisions.sort_by_key(|decision| decision.position);
        let mapping = DescriptionMapping::compile(&super::description_names(&decisions))
            .ok_or(RecipeError::Mapping(super::MappingProblem::Coverage))?;
        Ok(Self {
            recipe_sha256: recipe.recipe_sha256()?,
            members: recipe.source.members.len(),
            subject,
            key,
            mapping,
            preserved: decisions
                .iter()
                .filter(|decision| decision.target == PRESERVE)
                .filter_map(|decision| decision.position.checked_sub(1))
                .collect(),
            targets: decisions
                .iter()
                .map(|decision| decision.target.as_str())
                .filter(|name| !matches!(*name, PRESERVE | IGNORE))
                .map(str::to_owned)
                .collect(),
        })
    }

    /// Digest of the canonical recipe this projector was compiled from.
    #[must_use]
    pub fn recipe_sha256(&self) -> &str {
        &self.recipe_sha256
    }

    /// Targets the recipe writes, in column order.
    #[must_use]
    pub fn targets(&self) -> &[String] {
        &self.targets
    }

    /// Subject columns marked `preserve`, kept with the record, not written
    /// into its description.
    #[must_use]
    pub fn preserved_columns(&self) -> usize {
        self.preserved.len()
    }

    /// Headers of the `preserve` columns, in column order.
    #[must_use]
    pub fn preserved_headers(&self) -> Vec<String> {
        self.preserved
            .iter()
            .filter_map(|&index| self.subject.columns.get(index))
            .map(|column| column.header.clone())
            .collect()
    }

    /// Members other than the subject, which version 1 does not write.
    #[must_use]
    pub fn other_members(&self) -> usize {
        self.members.saturating_sub(1)
    }

    /// The member whose rows are written.
    #[must_use]
    pub fn subject(&self) -> &Member {
        self.subject
    }

    /// Reads the subject member, header first, and projects the data rows
    /// from `committed` up to [`PAGE_ROWS`] of them. Rows outside the
    /// window are only counted, so the total is known on every page.
    /// # Errors
    /// Refuses a header that differs from the recipe, a row that cannot be
    /// decoded, a cursor past the end and any refusal of [`Self::project`].
    pub fn window<E>(
        &self,
        rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
        committed: usize,
    ) -> Result<Window, ProjectionError> {
        let mut rows = rows.into_iter();
        let header = rows
            .next()
            .and_then(Result::ok)
            .ok_or(ProjectionError::Read { row: 1 })?;
        self.check_header(&header)?;
        let end_limit = committed.saturating_add(PAGE_ROWS);
        let mut window = Window {
            committed,
            end: committed,
            total: 0,
            rows: Vec::new(),
            blank: 0,
        };
        let mut row = 1_u64;
        for cells in rows {
            row = row.saturating_add(1);
            let cells = cells.map_err(|_| ProjectionError::Read { row })?;
            let index = window.total;
            window.total = window.total.saturating_add(1);
            if index < committed || index >= end_limit {
                continue;
            }
            window.end = window.total;
            match self.project(row, &cells)? {
                Some(projected) => window.rows.push(projected),
                None => window.blank = window.blank.saturating_add(1),
            }
        }
        if window.total == 0 || committed >= window.total {
            return Err(ProjectionError::Range);
        }
        Ok(window)
    }

    /// Checks the decoded header of the subject member.
    /// # Errors
    /// Refuses a header that differs from the recipe's columns.
    pub fn check_header(&self, header: &[String]) -> Result<(), ProjectionError> {
        let columns = &self.subject.columns;
        if header.len() == columns.len()
            && header
                .iter()
                .zip(columns)
                .all(|(text, column)| *text == column.header)
        {
            Ok(())
        } else {
            Err(ProjectionError::Header)
        }
    }

    /// Projects one data row; `None` for a row whose cells are all missing,
    /// which the rehearsal counts as blank and nothing writes.
    /// # Errors
    /// Refuses a row of another width, a blank key and a row the native
    /// description checks refuse.
    pub fn project(
        &self,
        row: u64,
        cells: &[String],
    ) -> Result<Option<ProjectedRow>, ProjectionError> {
        let columns = &self.subject.columns;
        if cells.len() != columns.len() {
            return Err(ProjectionError::Width { row });
        }
        let lists: Vec<Vec<String>> = columns
            .iter()
            .zip(cells)
            .map(|(column, cell)| values(column, cell))
            .collect();
        if lists.iter().all(Vec::is_empty) {
            return Ok(None);
        }
        let external_id = self
            .identity(cells)
            .ok_or(ProjectionError::BlankKey { row })?;
        let record = self
            .mapping
            .record(lists.iter().map(Vec::as_slice))
            .ok_or(ProjectionError::Invalid { row })?;
        Ok(Some(ProjectedRow {
            row,
            external_id,
            record,
            row_sha256: row_sha256(cells),
            preserved: self.preserved_cells(cells),
        }))
    }

    /// The non-blank cells of the `preserve` columns, untouched.
    fn preserved_cells(&self, cells: &[String]) -> Vec<[String; 2]> {
        let columns = &self.subject.columns;
        self.preserved
            .iter()
            .filter_map(|&index| {
                let cell = cells.get(index)?;
                let column = columns.get(index)?;
                (!cell.trim().is_empty()).then(|| [column.header.clone(), cell.clone()])
            })
            .collect()
    }

    /// The key's `[header, value]` pairs in key order, each value read as
    /// the rehearsal reads it, or `None` when a component is missing.
    fn identity(&self, cells: &[String]) -> Option<String> {
        let columns = &self.subject.columns;
        let pairs = self
            .key
            .iter()
            .map(|&position| {
                let index = position.checked_sub(1)?;
                let column: &Column = columns.get(index)?;
                let value = present(column, cells.get(index)?)?;
                Some([column.header.as_str(), value])
            })
            .collect::<Option<Vec<_>>>()?;
        // An array of string pairs serializes the same way every time.
        serde_json::to_string(&pairs).ok()
    }
}

/// SHA-256 of a row as read, over the JSON array of its cells.
fn row_sha256(cells: &[String]) -> String {
    // A list of strings always serializes; the fallback is never reached
    // and would still give a fixed digest.
    let canonical = serde_json::to_vec(cells).unwrap_or_default();
    format!("{:x}", Sha256::digest(canonical))
}
