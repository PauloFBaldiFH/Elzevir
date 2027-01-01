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
//! Step 4n reads the Items of a version 2 recipe (spec `import-recipe.md`,
//! Writing items, point 2): on the subject each row carries its copy, and an
//! item member is read by [`ItemProjector`]. Registry names are resolved by
//! the write preview, which reads the catalog. Step 4n, increment 2, adds
//! the links of a version 3 recipe (spec `import-recipe.md`, Writing links,
//! points 3 to 5 and 7); those of the N:1 and N:N shapes are read from a
//! link index, whose keys [`super::link_keys`] gives.
//! Nothing here reads or writes the catalog.
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use sha2::{Digest, Sha256};

use super::clean::marked_start;
use super::link_values::{
    self, HeadingRow, HeadingRows, Link, LinkPart, LinkRefusal, LinkRows, MAX_TITLE_LINKS,
};
use super::links::{LinkMapping, LinkRole, LinkShape, leaves_out_orphans, shape as link_shape};
use super::rehearse::{RefusedLink, filled, item_values_fit, present, values};
use super::untitled::{TitleCheck, Untitled, UntitledRow};
use super::{
    Clean, Column, IGNORE, Member, PRESERVE, Recipe, RecipeError, Status, TITLE, is_item_target,
    item_field, leaves_out,
};
use crate::catalog::NewRecord;
use crate::import::sheet::DescriptionMapping;

/// The identity system of a row read through a recipe's primary key.
pub const SYSTEM: &str = "tabular.key";

/// Most data rows one page writes (ADR 0016).
pub const PAGE_ROWS: usize = 1024;

/// Most Items one page writes (spec `import-recipe.md`, Writing items,
/// point 4).
pub const PAGE_ITEMS: usize = 8192;

/// Most links one page writes (spec `import-recipe.md`, Writing links,
/// point 7).
pub const PAGE_LINKS: usize = 16_384;

/// The identity system of an item row read through the item member's own
/// primary key, as `import_source_rows` keeps it (spec `import-recipe.md`,
/// Writing items, point 6).
pub const ITEM_SYSTEM: &str = "tabular.item-key";

/// Why a recipe or one of its rows cannot be projected.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProjectionError {
    /// The recipe itself is not valid.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// A draft recipe is never written.
    #[error("the recipe is a draft")]
    Draft,
    /// The decoded header of a member that a link mapping reads differs
    /// from the recipe, or its keys are not in place.
    #[error("the header of member {member} differs from the recipe")]
    LinkHeader {
        /// 1-based member.
        member: usize,
    },
    /// The link index did not read the links of a title the page needs, so
    /// it no longer matches the members.
    #[error("the links of row {row} were not read from the link index")]
    LinkIndex {
        /// Logical row of the subject, counting the header as 1.
        row: u64,
    },
    /// The decoded header of the item member differs from the recipe.
    #[error("the header of the item member differs from the recipe")]
    ItemHeader,
    /// The copies read for a title row belong to another title, so the
    /// index of copies no longer matches the members.
    #[error("the copies of row {row} belong to another title")]
    ItemIndex {
        /// Logical row of the subject, counting the header as 1.
        row: u64,
    },
    /// A row that describes an Item cannot be projected.
    #[error("item row {row} cannot be projected: {problem}")]
    Item {
        /// Logical row of the member that describes Items, counting the
        /// header as 1.
        row: u64,
        /// What is wrong with it.
        problem: ItemRowProblem,
    },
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

/// Why one row that describes an Item cannot be projected.
#[derive(Debug, Clone, Copy, thiserror::Error, PartialEq, Eq)]
pub enum ItemRowProblem {
    /// The row has another width than the header.
    #[error("another number of columns")]
    Width,
    /// The row could not be decoded.
    #[error("unreadable")]
    Read,
    /// A component of the item member's primary key is missing.
    #[error("blank key")]
    BlankKey,
    /// A component of the foreign key to the subject is missing.
    #[error("blank reference to its title")]
    BlankTitle,
    /// A field has more than one value, or a price is not an amount.
    #[error("invalid field")]
    Invalid,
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
    /// Rows of the window with a value in a `leave_out` column, and those
    /// of `untitled`.
    pub left_out: usize,
    /// Rows of the window the recipe leaves out for having no usable title.
    pub untitled: Vec<UntitledRow>,
    /// Item rows of the whole member left out for a confirmed orphan
    /// reference; `None` when none was.
    pub left_out_items: Option<LeftOutItems>,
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
    /// The row's copies, in source order: when the recipe maps Items on the
    /// subject and one of their cells is present, its one copy or one for
    /// each number of the column that numbers them; or the rows of the item
    /// member that refer to it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ProjectedItem>,
    /// Set when the item member has more than [`PAGE_ITEMS`] copies of
    /// this title, which refuses the row; `items` is then empty.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub too_many_items: bool,
    /// The first refused link row of the title, which refuses it; the
    /// record then carries none of its links.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_refusal: Option<RefusedLink>,
    /// Links the record carries, counted against [`PAGE_LINKS`].
    #[serde(skip)]
    pub links: usize,
    /// Links each link mapping gives the title, in mapping order; all zero
    /// when a link row is refused.
    #[serde(skip)]
    pub mapping_links: Vec<u64>,
    /// Link rows left out because their reference reaches no row and the
    /// recipe confirms it (ADR 0022); none when a link row is refused.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out_links: Vec<LeftOutTitleLink>,
    /// Where the headings of the record's links were read, which the write
    /// preview names when the catalog would refuse one.
    #[serde(skip)]
    pub heading_rows: HeadingRows,
}

/// A link row left out of a title (spec `import-recipe.md`, "References
/// with orphans", point 4). No cell value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LeftOutTitleLink {
    /// 1-based place of the mapping in `mapping.links`.
    pub link: usize,
    /// 1-based member of the row whose reference reaches no row.
    pub member: usize,
    /// Its logical row, counting the header as 1.
    pub row: u64,
}

/// One Item as read from its row, before registry names are resolved.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectedItem {
    /// Logical row of the member that describes it, counting the header
    /// as 1.
    pub row: u64,
    /// Canonical JSON array of `[header, value]` pairs of its key columns,
    /// stored in `item_origins`.
    pub external_id: String,
    /// The value of each mapped Item field present in the row, by field
    /// name (`ITEM_CATALOG_COLUMNS`).
    pub fields: BTreeMap<&'static str, String>,
    /// What the import keeps about a row of the item member; `None` on the
    /// subject, whose title row keeps its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineage: Option<ItemLineage>,
}

/// What `import_source_rows` keeps about one row of the item member (spec
/// `import-recipe.md`, Writing items, point 6).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ItemLineage {
    /// SHA-256 of the item row as read, as for a title row.
    pub row_sha256: String,
    /// The non-blank cells of the member's `preserve` columns, as read.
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
    /// Zero-based columns of the Work's and the Instance's title.
    titles: [Option<usize>; 2],
    /// Zero-based positions of the `preserve` columns, in column order.
    preserved: Vec<usize>,
    /// Zero-based subject columns mapped to an Item field.
    item_fields: Vec<(usize, &'static str)>,
    /// Item fields with the same value in every copy.
    fixed: Vec<(&'static str, &'r str)>,
    /// 1-based subject columns that leave a row out.
    leave_out: &'r [usize],
    /// Looks at each title, when the recipe leaves out the rows without one.
    title: Option<TitleCheck>,
    /// The member that describes Items, when it is not the subject.
    item_member: Option<ItemProjector<'r>>,
    /// 1-based subject member.
    subject_number: usize,
    /// The link mappings, in recipe order.
    links: &'r [LinkMapping],
    /// Every member, for the columns of the links' other members.
    sources: &'r [Member],
}

impl<'r> Projector<'r> {
    /// Compiles `recipe`, Items included, for writing its rows.
    /// # Errors
    /// Refuses an invalid or draft recipe and a subject member without a
    /// primary key. A recipe with N:1 or N:N link mappings needs a caller
    /// that gives each title their rows through [`Self::window_linked`].
    pub fn new(recipe: &'r Recipe) -> Result<Self, ProjectionError> {
        recipe.validate()?;
        if recipe.status() != Status::Complete {
            return Err(ProjectionError::Draft);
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
            titles: [TITLE, "Instance.title"].map(|title| {
                let decision = decisions.iter().find(|decision| decision.target == title)?;
                decision.position.checked_sub(1)
            }),
            targets: decisions
                .iter()
                .map(|decision| decision.target.as_str())
                .filter(|name| {
                    !matches!(*name, PRESERVE | IGNORE | super::LINK) && !is_item_target(name)
                })
                .map(str::to_owned)
                .chain(link_targets(recipe.links()))
                .collect(),
            item_fields: item_fields(&recipe.mapping.columns),
            fixed: fixed(recipe),
            leave_out: &recipe.mapping.leave_out,
            title: recipe
                .mapping
                .untitled
                .and_then(|Untitled::LeaveOut| TitleCheck::of(&recipe.mapping.columns)),
            item_member: ItemProjector::of(recipe, subject, key),
            subject_number: recipe.mapping.subject,
            links: recipe.links(),
            sources: &recipe.source.members,
        })
    }

    /// Whether a link mapping reads another member (N:1 or N:N), so each
    /// title needs its rows from a link index.
    #[must_use]
    pub fn reads_other_members(&self) -> bool {
        self.links
            .iter()
            .any(|link| !matches!(link_shape(self.subject_number, link), LinkShape::Subject))
    }

    /// The 1-based subject member.
    #[must_use]
    pub fn subject_number(&self) -> usize {
        self.subject_number
    }

    /// Every member of the recipe's source.
    pub(super) fn sources(&self) -> &'r [Member] {
        self.sources
    }

    /// The link mappings, in recipe order.
    pub(super) fn link_mappings(&self) -> &'r [LinkMapping] {
        self.links
    }

    /// The member that describes Items, when the recipe maps them on a
    /// member other than the subject.
    #[must_use]
    pub fn item_member(&self) -> Option<&ItemProjector<'r>> {
        self.item_member.as_ref()
    }

    /// The Item fields the recipe maps, on the subject or on the item
    /// member, in column order; empty for a recipe without Items.
    #[must_use]
    pub fn item_fields(&self) -> Vec<&'static str> {
        self.item_member
            .as_ref()
            .map_or(&self.item_fields, |member| &member.fields)
            .iter()
            .map(|&(_, field)| field)
            .chain(self.fixed.iter().map(|&(field, _)| field))
            .collect()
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

    /// Members other than the subject, the item member and those a link
    /// mapping reads, which are not written.
    #[must_use]
    pub fn other_members(&self) -> usize {
        let mut read: std::collections::BTreeSet<usize> = self
            .links
            .iter()
            .flat_map(|link| [Some(link.member), link.via])
            .flatten()
            .collect();
        read.insert(self.subject_number);
        read.extend(self.item_member.as_ref().map(ItemProjector::number));
        self.members.saturating_sub(read.len())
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
        self.window_with(rows, committed, |_, _| Ok(Copies::Rows(Vec::new())))
    }

    /// As [`Self::window`], with the copies of each title row read from the
    /// item member: `copies` gives, for a 0-based data row of the subject
    /// and its logical row, the rows of the item member that refer to it, in
    /// member order. It is asked only for the rows of the window, in order.
    /// The window ends before the title row whose copies would pass
    /// [`PAGE_ITEMS`]; a title row with more copies than that is kept
    /// without them and refused.
    /// # Errors
    /// As [`Self::window`], any refusal of `copies`, and a copy that refers
    /// to another title.
    pub fn window_with<E>(
        &self,
        rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
        committed: usize,
        copies: impl FnMut(usize, u64) -> Result<Copies, ProjectionError>,
    ) -> Result<Window, ProjectionError> {
        self.window_linked(rows, committed, copies, |_, _| {
            Ok(LinkRows::Rows(Vec::new()))
        })
    }

    /// As [`Self::window_with`], with the rows of other members that give
    /// each title its N:1 and N:N links: `link_rows` gives them for a 0-based
    /// data row of the subject and its logical row, asked only for the rows
    /// of the window, in order. The window also ends before the title whose
    /// links would pass [`PAGE_LINKS`], and before a title for which
    /// `link_rows` answers [`LinkRows::Later`].
    /// # Errors
    /// As [`Self::window_with`], any refusal of `link_rows`, and
    /// [`LinkRows::Later`] for the first title of the window.
    pub fn window_linked<E>(
        &self,
        rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
        committed: usize,
        copies: impl FnMut(usize, u64) -> Result<Copies, ProjectionError>,
        link_rows: impl FnMut(usize, u64) -> Result<LinkRows, ProjectionError>,
    ) -> Result<Window, ProjectionError> {
        let mut rows = rows.into_iter();
        let header = rows
            .next()
            .and_then(Result::ok)
            .ok_or(ProjectionError::Read { row: 1 })?;
        self.check_header(&header)?;
        let window = self.window_from(0, rows, committed, copies, link_rows)?;
        if window.total == 0 || committed >= window.total {
            return Err(ProjectionError::Range);
        }
        Ok(window)
    }

    /// As [`Self::window_linked`], over the rows of a page alone: `rows` has
    /// no header and starts at the 0-based data row `first`, at or before
    /// `committed`. The window's `total` counts up to the last of `rows`, so
    /// the caller, who knows how many the member has, replaces it.
    /// # Errors
    /// As [`Self::window_linked`], without the refusals of the header and of
    /// a page after the last row.
    pub fn window_from<E>(
        &self,
        first: usize,
        rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
        committed: usize,
        mut copies: impl FnMut(usize, u64) -> Result<Copies, ProjectionError>,
        mut link_rows: impl FnMut(usize, u64) -> Result<LinkRows, ProjectionError>,
    ) -> Result<Window, ProjectionError> {
        let end_limit = committed.saturating_add(PAGE_ROWS);
        let mut window = Window {
            committed,
            end: committed,
            total: first,
            rows: Vec::new(),
            blank: 0,
            left_out: 0,
            untitled: Vec::new(),
            left_out_items: None,
        };
        let (mut items, mut links, mut ended) = (0_usize, 0_usize, false);
        // Row 1 is the header.
        let mut row = u64::try_from(first).unwrap_or(u64::MAX).saturating_add(1);
        for cells in rows {
            row = row.saturating_add(1);
            let cells = cells.map_err(|_| ProjectionError::Read { row })?;
            let index = window.total;
            window.total = window.total.saturating_add(1);
            if ended || index < committed || index >= end_limit {
                continue;
            }
            if cells.len() == self.subject.columns.len()
                && leaves_out(&self.subject.columns, self.leave_out, &cells)
            {
                window.end = window.total;
                window.left_out = window.left_out.saturating_add(1);
                continue;
            }
            if let Some(title) = &self.title
                && cells.len() == self.subject.columns.len()
                && let Some(reason) = title.missing(&self.subject.columns, &cells)
            {
                window.end = window.total;
                window.left_out = window.left_out.saturating_add(1);
                window.untitled.push(UntitledRow { row, reason });
                continue;
            }
            let outside = if self.reads_other_members() {
                link_rows(index, row)?
            } else {
                LinkRows::Rows(Vec::new())
            };
            if outside == LinkRows::Later {
                if window.rows.is_empty() {
                    return Err(ProjectionError::LinkIndex { row });
                }
                // The next page starts with this title and its links.
                ended = true;
                continue;
            }
            let Some(mut projected) = self.project_linked(row, &cells, outside)? else {
                window.end = window.total;
                window.blank = window.blank.saturating_add(1);
                continue;
            };
            if links.saturating_add(projected.links) > PAGE_LINKS && !window.rows.is_empty() {
                // The next page starts with this title and its links.
                ended = true;
                continue;
            }
            if self.item_member.is_some() {
                let found = match copies(index, row)? {
                    Copies::Rows(found) if found.len() <= PAGE_ITEMS => found,
                    Copies::Rows(_) | Copies::TooMany => {
                        projected.too_many_items = true;
                        window.end = window.total;
                        window.rows.push(projected);
                        continue;
                    }
                };
                if items.saturating_add(found.len()) > PAGE_ITEMS && !window.rows.is_empty() {
                    // The next page starts with this title and its copies.
                    ended = true;
                    continue;
                }
                items = items.saturating_add(found.len());
                for copy in found {
                    if copy.title != projected.external_id {
                        return Err(ProjectionError::ItemIndex { row });
                    }
                    projected.items.push(copy.item);
                }
            } else if projected.items.len() > PAGE_ITEMS {
                projected.items.clear();
                projected.too_many_items = true;
            } else if items.saturating_add(projected.items.len()) > PAGE_ITEMS
                && !window.rows.is_empty()
            {
                // The next page starts with this title and its copies.
                ended = true;
                continue;
            } else {
                items = items.saturating_add(projected.items.len());
            }
            links = links.saturating_add(projected.links);
            window.end = window.total;
            window.rows.push(projected);
        }
        Ok(window)
    }

    /// Checks the decoded header of the subject member.
    /// # Errors
    /// Refuses a header that differs from the recipe's columns.
    pub fn check_header(&self, header: &[String]) -> Result<(), ProjectionError> {
        if same_header(&self.subject.columns, header) {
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
        self.project_linked(row, cells, LinkRows::Rows(Vec::new()))
    }

    /// As [`Self::project`], with the rows of other members that give the
    /// title its N:1 and N:N links.
    /// # Errors
    /// As [`Self::project`].
    pub fn project_linked(
        &self,
        row: u64,
        cells: &[String],
        outside: LinkRows,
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
        let mut record = self
            .mapping
            .record(lists.iter().map(Vec::as_slice))
            .ok_or(ProjectionError::Invalid { row })?;
        self.order_titles(cells, &mut record);
        let mut left_out_links = Vec::new();
        let (links, link_refusal) = match self.links(row, cells, outside, &mut left_out_links) {
            Ok(links) => (links, None),
            Err(refused) => {
                left_out_links.clear();
                (Vec::new(), Some(refused))
            }
        };
        let link_count = links.len();
        let mut mapping_links = vec![0; self.links.len()];
        for (index, _, _) in &links {
            if let Some(count) = mapping_links.get_mut(*index) {
                *count += 1;
            }
        }
        let heading_rows = link_values::apply(
            &mut record,
            links.into_iter().map(|(_, link, at)| (link, at)).collect(),
        );
        let items = self
            .copies(row, cells)
            .map_err(|problem| ProjectionError::Item { row, problem })?;
        Ok(Some(ProjectedRow {
            row,
            external_id,
            record,
            row_sha256: row_sha256(cells),
            preserved: preserved_cells(columns, &self.preserved, cells),
            items,
            too_many_items: false,
            link_refusal,
            links: link_count,
            mapping_links,
            left_out_links,
            heading_rows,
        }))
    }

    /// The copies one subject row describes: one, or one for each number of
    /// the column that numbers them (spec `import-recipe.md`, "Values for
    /// every copy and rows left out", point 4).
    fn copies(&self, row: u64, cells: &[String]) -> Result<Vec<ProjectedItem>, ItemRowProblem> {
        let columns = &self.subject.columns;
        let item = |external_id, fields| ProjectedItem {
            row,
            external_id,
            fields,
            lineage: None,
        };
        // The first copy, or the only one, has the title's own key.
        let key = self.identity(cells).ok_or(ItemRowProblem::BlankKey)?;
        let numbered = CopyNumbers::of(&self.item_fields, columns, cells);
        let Some(numbered) = numbered.filter(|found| !found.numbers.is_empty()) else {
            let fields = item_cells(&self.item_fields, &self.fixed, columns, cells)?;
            return Ok(fields.map(|fields| item(key, fields)).into_iter().collect());
        };
        let mut others = self.item_fields.clone();
        others.retain(|&(index, _)| index != numbered.index);
        let shared = item_cells(&others, &self.fixed, columns, cells)?
            .unwrap_or_else(|| of_fixed(&self.fixed).collect());
        let header = columns
            .get(numbered.index)
            .map_or("", |column| column.header.as_str());
        let mut copies = Vec::with_capacity(numbered.numbers.len());
        for (place, number) in numbered.numbers.into_iter().enumerate() {
            let external_id = if place == 0 {
                key.clone()
            } else {
                self.identity_of_copy(cells, header, &number)
                    .ok_or(ItemRowProblem::BlankKey)?
            };
            let mut fields = shared.clone();
            fields.insert(numbered.field, number);
            copies.push(item(external_id, fields));
        }
        Ok(copies)
    }

    /// The identity of a copy after the first of its row: the title's key and
    /// the copy's own number.
    fn identity_of_copy(&self, cells: &[String], header: &str, number: &str) -> Option<String> {
        let mut pairs = identity_pairs(&self.subject.columns, self.key, cells)?;
        pairs.push([Cow::Borrowed(header), Cow::Borrowed(number)]);
        serde_json::to_string(&pairs).ok()
    }

    /// Says where each title is ordered, for a title whose column takes its
    /// brackets away and whose bracket marks the article (spec
    /// `import-recipe.md`, "Column diagnosis and declared cleaning", point 3).
    fn order_titles(&self, cells: &[String], record: &mut NewRecord) {
        let marked = |place: Option<usize>| {
            let place = place?;
            let column = self.subject.columns.get(place)?;
            let cell = filled(column, cells.get(place)?)?;
            (column.clean == Some(Clean::Brackets) && column.separator.is_none())
                .then(|| marked_start(cell))
                .flatten()
        };
        let [of_work, of_instance] = self.titles;
        let work = marked(of_work);
        let instance = &mut record.instance;
        // Without a title of its own, the Instance has the Work's.
        instance.nonsort.instance = marked(of_instance)
            .or_else(|| work.filter(|_| instance.title.starts_with(&record.work_title)));
        instance.nonsort.work = work;
    }

    /// The links of one subject row, in mapping order then link order, each
    /// with its mapping's 0-based place and the row that holds its heading;
    /// the first link of the `primary` mapping is the main entry.
    /// A row of another member whose reference reaches no row is added to
    /// `left_out` when the mapping's reference leaves orphans out.
    /// # Errors
    /// The first refused link row.
    fn links(
        &self,
        row: u64,
        cells: &[String],
        outside: LinkRows,
        left_out: &mut Vec<LeftOutTitleLink>,
    ) -> Result<Vec<(usize, Link, HeadingRow)>, RefusedLink> {
        let member = self.subject_number;
        let refuse = |reason| RefusedLink {
            member,
            row,
            reason,
        };
        let outside = match outside {
            LinkRows::Rows(outside) => outside,
            LinkRows::TooMany => return Err(refuse(LinkRefusal::TooManyLinks)),
            // The window ends before such a title, so it is never projected.
            LinkRows::Later => Vec::new(),
        };
        let mut found = Vec::new();
        for (index, mapping) in self.links.iter().enumerate() {
            let parts: Vec<(LinkPart, HeadingRow)> = if link_shape(member, mapping)
                == LinkShape::Subject
            {
                let parts = link_values::parts(mapping, member, true, &self.subject.columns, cells)
                    .map_err(refuse)?;
                for part in &parts {
                    link_values::check_part(mapping, member, part).map_err(refuse)?;
                }
                let at = HeadingRow { member, row };
                parts.into_iter().map(|part| (part, at)).collect()
            } else {
                let mut parts = Vec::new();
                let leaves_out = leaves_out_orphans(self.sources, member, mapping);
                for link_row in outside.iter().filter(|link_row| link_row.mapping == index) {
                    if leaves_out && link_row.authority.is_none() {
                        // The junction row in N:N, the title row in N:1.
                        let (at_member, at_row) = match (mapping.via, &link_row.via) {
                            (Some(via), Some((via_row, _))) => (via, *via_row),
                            _ => (member, row),
                        };
                        left_out.push(LeftOutTitleLink {
                            link: index + 1,
                            member: at_member,
                            row: at_row,
                        });
                        continue;
                    }
                    let part =
                        link_values::outside_part(mapping, (member, row), link_row, self.sources)?;
                    // A part is read only from a row the reference points to.
                    if let (Some(part), Some((authority_row, _))) = (part, &link_row.authority) {
                        let at = HeadingRow {
                            member: mapping.member,
                            row: *authority_row,
                        };
                        parts.push((part, at));
                    }
                }
                parts
            };
            for (place, (part, at)) in parts.iter().enumerate() {
                let primary = mapping.primary && place == 0;
                if let Some(link) = link_values::link(mapping, part, primary).map_err(refuse)? {
                    found.push((index, link, *at));
                }
            }
            if found.len() > MAX_TITLE_LINKS {
                return Err(refuse(LinkRefusal::TooManyLinks));
            }
        }
        Ok(found)
    }

    /// The identity of one subject row: its key's `[header, value]` pairs
    /// in key order, each value read as the rehearsal reads it, or `None`
    /// when a component is missing. Copies of the item member refer to it.
    #[must_use]
    pub fn identity(&self, cells: &[String]) -> Option<String> {
        identity(&self.subject.columns, self.key, cells)
    }
}

/// The member that describes Items in a version 2 recipe, when it is not
/// the subject, compiled once (spec `import-recipe.md`, Writing items).
pub struct ItemProjector<'r> {
    number: usize,
    member: &'r Member,
    key: &'r [usize],
    /// Zero-based referring columns, in the order of the subject's key, each
    /// with the header of the subject key column it refers to.
    link: Vec<(usize, &'r str)>,
    fields: Vec<(usize, &'static str)>,
    /// Item fields with the same value in every copy.
    fixed: Vec<(&'static str, &'r str)>,
    /// Zero-based positions of the `preserve` columns, in column order.
    preserved: Vec<usize>,
    /// The reference to the subject leaves orphan rows out (ADR 0022).
    leaves_out_orphans: bool,
}

/// Item rows left out because their reference reaches no title row (spec
/// `import-recipe.md`, "References with orphans", point 3).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LeftOutItems {
    /// How many item rows were left out over the whole member.
    pub count: u64,
    /// The first of their logical rows, at most [`MAX_LEFT_OUT_LISTED`].
    pub rows: Vec<u64>,
}

/// Left-out rows listed by number in a review.
pub const MAX_LEFT_OUT_LISTED: usize = 50;

/// The copies of one title row, as [`Projector::window_with`] asks for
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copies {
    /// The rows of the item member that refer to the title, in member order.
    Rows(Vec<ItemRow>),
    /// More than [`PAGE_ITEMS`] rows refer to the title; none is read.
    TooMany,
}

/// One row of the item member as it will be written.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ItemRow {
    /// The `external_id` of the title row its foreign key refers to.
    pub title: String,
    /// The Item the row describes, with its lineage.
    pub item: ProjectedItem,
}

impl<'r> ItemProjector<'r> {
    /// The item member of a valid recipe; `None` without one.
    fn of(recipe: &'r Recipe, subject: &'r Member, subject_key: &'r [usize]) -> Option<Self> {
        let items = recipe.mapping.items.as_ref()?;
        let member = items
            .member
            .checked_sub(1)
            .and_then(|index| recipe.source.members.get(index))?;
        // Validation leaves exactly one reference to the subject, whose
        // referenced columns are the subject's key in its order.
        let reference = member
            .foreign_keys
            .iter()
            .flatten()
            .find(|reference| reference.member == recipe.mapping.subject)?;
        let link = reference
            .columns
            .iter()
            .zip(subject_key)
            .map(|(&column, &position)| {
                let header = subject.columns.get(position.checked_sub(1)?)?;
                Some((column.checked_sub(1)?, header.header.as_str()))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            number: items.member,
            member,
            key: member.primary_key.as_deref()?,
            link,
            fields: item_fields(&items.columns),
            fixed: fixed(recipe),
            preserved: items
                .columns
                .iter()
                .filter(|decision| decision.target == PRESERVE)
                .filter_map(|decision| decision.position.checked_sub(1))
                .collect(),
            leaves_out_orphans: reference.leaves_out_orphans(),
        })
    }

    /// Whether a row whose reference reaches no title row is left out
    /// rather than refused (ADR 0022).
    #[must_use]
    pub fn leaves_out_orphans(&self) -> bool {
        self.leaves_out_orphans
    }

    /// The 1-based place of the member in the recipe's source.
    #[must_use]
    pub fn number(&self) -> usize {
        self.number
    }

    /// The member whose rows describe Items.
    #[must_use]
    pub fn member(&self) -> &Member {
        self.member
    }

    /// Headers of the member's `preserve` columns, in column order.
    #[must_use]
    pub fn preserved_headers(&self) -> Vec<String> {
        self.preserved
            .iter()
            .filter_map(|&index| self.member.columns.get(index))
            .map(|column| column.header.clone())
            .collect()
    }

    /// Checks the decoded header of the item member.
    /// # Errors
    /// Refuses a header that differs from the recipe's columns.
    pub fn check_header(&self, header: &[String]) -> Result<(), ProjectionError> {
        if same_header(&self.member.columns, header) {
            Ok(())
        } else {
            Err(ProjectionError::ItemHeader)
        }
    }

    /// Projects one data row of the item member; `None` for a row whose
    /// cells are all missing, which the rehearsal counts as blank.
    /// # Errors
    /// Refuses a row of another width, a blank key or reference to its
    /// title, and a field the rehearsal counts as invalid.
    pub fn project(&self, row: u64, cells: &[String]) -> Result<Option<ItemRow>, ProjectionError> {
        let failed = |problem| ProjectionError::Item { row, problem };
        let columns = &self.member.columns;
        if cells.len() != columns.len() {
            return Err(failed(ItemRowProblem::Width));
        }
        if columns
            .iter()
            .zip(cells)
            .all(|(column, cell)| values(column, cell).is_empty())
        {
            // The rehearsal's test for a blank row, so both count alike.
            return Ok(None);
        }
        let external_id =
            identity(columns, self.key, cells).ok_or(failed(ItemRowProblem::BlankKey))?;
        let title = self
            .title(cells)
            .ok_or(failed(ItemRowProblem::BlankTitle))?;
        let fields = item_cells(&self.fields, &self.fixed, columns, cells)
            .map_err(failed)?
            .unwrap_or_else(|| of_fixed(&self.fixed).collect());
        Ok(Some(ItemRow {
            title,
            item: ProjectedItem {
                row,
                external_id,
                fields,
                lineage: Some(ItemLineage {
                    row_sha256: row_sha256(cells),
                    preserved: preserved_cells(columns, &self.preserved, cells),
                }),
            },
        }))
    }

    /// The `external_id` of the title row the foreign key refers to: the
    /// subject key's headers with this row's values.
    fn title(&self, cells: &[String]) -> Option<String> {
        let columns = &self.member.columns;
        let pairs = self
            .link
            .iter()
            .map(|&(index, header)| {
                let value = present(columns.get(index)?, cells.get(index)?)?;
                Some([Cow::Borrowed(header), value])
            })
            .collect::<Option<Vec<_>>>()?;
        serde_json::to_string(&pairs).ok()
    }
}

/// Whether a decoded header is the recipe's, column by column.
fn same_header(columns: &[Column], header: &[String]) -> bool {
    header.len() == columns.len()
        && header
            .iter()
            .zip(columns)
            .all(|(text, column)| *text == column.header)
}

/// The zero-based columns of `decisions` mapped to an Item field.
pub(super) fn item_fields(decisions: &[super::Decision]) -> Vec<(usize, &'static str)> {
    decisions
        .iter()
        .filter_map(|d| Some((d.position.checked_sub(1)?, item_field(&d.target)?)))
        .collect()
}

/// The Item fields with one value for every copy.
fn fixed(recipe: &Recipe) -> Vec<(&'static str, &str)> {
    recipe
        .mapping
        .fixed
        .iter()
        .filter_map(|(target, value)| Some((item_field(target)?, value.trim())))
        .collect()
}

fn of_fixed<'a>(
    fixed: &'a [(&'static str, &str)],
) -> impl Iterator<Item = (&'static str, String)> + 'a {
    fixed
        .iter()
        .map(|&(field, value)| (field, value.to_owned()))
}

/// The Item fields of one row, `None` when every mapped one is missing: a
/// `fixed` value alone describes no copy.
fn item_cells(
    fields: &[(usize, &'static str)],
    fixed: &[(&'static str, &str)],
    columns: &[Column],
    cells: &[String],
) -> Result<Option<BTreeMap<&'static str, String>>, ItemRowProblem> {
    let mut read = BTreeMap::new();
    for &(index, field) in fields {
        let (Some(column), Some(cell)) = (columns.get(index), cells.get(index)) else {
            return Err(ItemRowProblem::Width);
        };
        let list = values(column, cell);
        if !item_values_fit(field, &list) {
            return Err(ItemRowProblem::Invalid);
        }
        if let Some(value) = list.into_iter().next() {
            read.insert(field, value);
        }
    }
    if read.is_empty() {
        return Ok(None);
    }
    read.extend(of_fixed(fixed));
    Ok(Some(read))
}

/// The numbers that tell apart the copies of one subject row: the values of
/// a barcode or inventory number column that has a separator. A number
/// written twice is the same copy.
pub(super) struct CopyNumbers {
    /// Zero-based column.
    pub(super) index: usize,
    /// The Item field it fills.
    field: &'static str,
    /// The numbers, in the order of the cell.
    pub(super) numbers: Vec<String>,
}

impl CopyNumbers {
    /// The zero-based column that numbers the copies and its field. The
    /// barcode comes first, and the other column then has one value, as
    /// every other field.
    pub(super) fn column(
        fields: &[(usize, &'static str)],
        columns: &[Column],
    ) -> Option<(usize, &'static str)> {
        ["barcode", "inventory_number"].iter().find_map(|name| {
            let found = fields.iter().find(|(_, field)| field == name)?;
            let separated = columns.get(found.0)?.separator.is_some();
            separated.then_some(*found)
        })
    }

    /// `None` when no column numbers the copies.
    pub(super) fn of(
        fields: &[(usize, &'static str)],
        columns: &[Column],
        cells: &[String],
    ) -> Option<Self> {
        let (index, field) = Self::column(fields, columns)?;
        // The spaces around a number are of the list, not of the number: they
        // neither make another copy nor change its identity.
        let mut numbers: Vec<String> = values(columns.get(index)?, cells.get(index)?)
            .iter()
            .map(|number| number.trim().to_owned())
            .collect();
        let mut seen = HashSet::new();
        numbers.retain(|number| seen.insert(number.clone()));
        Some(Self {
            index,
            field,
            numbers,
        })
    }
}

/// The non-blank cells of the `preserve` columns, untouched, as
/// `[header, value]` pairs.
fn preserved_cells(columns: &[Column], preserved: &[usize], cells: &[String]) -> Vec<[String; 2]> {
    preserved
        .iter()
        .filter_map(|&index| {
            let cell = cells.get(index)?;
            let column = columns.get(index)?;
            (!cell.trim().is_empty()).then(|| [column.header.clone(), cell.clone()])
        })
        .collect()
}

/// The `[header, value]` pairs of the 1-based `key` columns, in key order,
/// each value read as the rehearsal reads it, or `None` when a component is
/// missing.
pub(super) fn identity(columns: &[Column], key: &[usize], cells: &[String]) -> Option<String> {
    // An array of string pairs serializes the same way every time.
    serde_json::to_string(&identity_pairs(columns, key, cells)?).ok()
}

fn identity_pairs<'a>(
    columns: &'a [Column],
    key: &[usize],
    cells: &'a [String],
) -> Option<Vec<[Cow<'a, str>; 2]>> {
    key.iter()
        .map(|&position| {
            let index = position.checked_sub(1)?;
            let column = columns.get(index)?;
            let value = present(column, cells.get(index)?)?;
            Some([Cow::Borrowed(column.header.as_str()), value])
        })
        .collect()
}

/// SHA-256 of a row as read, over the JSON array of its cells.
fn row_sha256(cells: &[String]) -> String {
    // A list of strings always serializes; the fallback is never reached
    // and would still give a fixed digest.
    let canonical = serde_json::to_vec(cells).unwrap_or_default();
    format!("{:x}", Sha256::digest(canonical))
}

/// The targets the link mappings write, in a fixed order, for the write
/// preview's comparison.
fn link_targets(links: &[LinkMapping]) -> impl Iterator<Item = String> + '_ {
    [
        (LinkRole::Contribution, "contribution"),
        (LinkRole::Subject, "subject"),
        (LinkRole::Place, "place"),
        (LinkRole::Publisher, "publisher"),
        (LinkRole::Note, "note"),
    ]
    .into_iter()
    .filter(|(role, _)| links.iter().any(|link| link.role == *role))
    .map(|(_, name)| name.to_owned())
}
