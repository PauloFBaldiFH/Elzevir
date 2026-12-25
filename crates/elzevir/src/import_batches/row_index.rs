// SPDX-License-Identifier: GPL-3.0-or-later
//! Where each page of a member starts, kept beside the batch (spec
//! `import-recipe.md`, "Writing a recipe", point 11).
//!
//! A page of a write needs 1,024 rows, but the staged bytes are only known to
//! be the ones rehearsed once they were all read. Reading them all again for
//! every page makes a member of a million rows cost a thousand full reads.
//! So the first page reads the whole set, rehearses the recipe, and keeps
//! here that it was offerable, how many rows the member has, and the place
//! and SHA-256 of every block of [`PAGE_ROWS`] rows. A later page reads its
//! own blocks, and their digests say that the bytes are still the ones
//! rehearsed.
//!
//! The index holds no cell, only places and digests. It names the set, the
//! recipe, the member and the Elzevir version it was built for; any
//! difference rebuilds it. It counts against the staging quota and is
//! removed with the batch.

use std::io::{Read as _, Write as _, copy, sink};

use cap_std::fs::Dir;
use elzevir_app::import::batches::SourceMember;
use elzevir_app::import::recipe::project::PAGE_ROWS;
use elzevir_app::import::table::{TableError, TableRow};
use serde::{Deserialize, Serialize};

use super::item_index::{Budget, directory_size, line, remove_directory};
use super::{HashInput, create_dir, create_file, io_error, open_private_dir, read_file, sync_dir};

/// Index of the member whose rows describe the catalog.
pub(super) const CATALOG: &str = "row-index";
/// Index of the member whose rows describe patrons.
pub(super) const PATRONS: &str = "patron-row-index";
const FILE: &str = "index.json";
const FILE_NEXT: &str = "index.next";
/// Bumped whenever the shape of the index changes.
const FORMAT: u32 = 1;
/// Most bytes an index may take: a member has at most a million rows, so at
/// most 977 blocks, each a little over 100 bytes.
const MAX_BYTES: u64 = 512 * 1024;

/// What an index is for.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Subject {
    format: u32,
    elzevir: String,
    set_sha256: String,
    recipe_sha256: String,
    member_sha256: String,
}

impl Subject {
    pub(super) fn new(set_sha256: &str, recipe_sha256: &str, member_sha256: &str) -> Self {
        Self {
            format: FORMAT,
            elzevir: env!("CARGO_PKG_VERSION").to_owned(),
            set_sha256: set_sha256.to_owned(),
            recipe_sha256: recipe_sha256.to_owned(),
            member_sha256: member_sha256.to_owned(),
        }
    }
}

/// [`PAGE_ROWS`] consecutive data rows of the member; the last block has
/// what is left.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Block {
    /// First byte, counted from the start of the member.
    pub(super) offset: u64,
    pub(super) bytes: u64,
    pub(super) sha256: String,
}

/// The rows of a member whose recipe was rehearsed and is offerable.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct RowIndex {
    subject: Subject,
    /// Data rows of the member.
    pub(super) rows: usize,
    /// On a mixed set, data rows of the catalog subject.
    pub(super) catalog_rows: Option<usize>,
    blocks: Vec<Block>,
}

impl RowIndex {
    /// The blocks that hold the page after `committed` data rows, with the
    /// 0-based data row the first one starts at.
    pub(super) fn page(&self, committed: usize) -> (usize, &[Block]) {
        let first = (committed / PAGE_ROWS).min(self.blocks.len());
        let last = committed.saturating_add(PAGE_ROWS).div_ceil(PAGE_ROWS);
        let blocks = self
            .blocks
            .get(first..last.min(self.blocks.len()))
            .unwrap_or_default();
        (first.saturating_mul(PAGE_ROWS), blocks)
    }
}

/// The index `name` of the batch when it was built for `subject`.
pub(super) fn load(batch: &Dir, name: &str, subject: &Subject) -> Result<Option<RowIndex>, String> {
    if !batch.try_exists(name).map_err(io_error)? {
        return Ok(None);
    }
    let directory = open_private_dir(batch, name)?;
    if !directory.try_exists(FILE).map_err(io_error)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    read_file(&directory, FILE)?
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    // An index that cannot be read, or was built for something else, is no index.
    Ok(serde_json::from_slice::<RowIndex>(&bytes)
        .ok()
        .filter(|index| index.subject == *subject))
}

/// Builds the index `name` from the decoded rows of `member`, header first,
/// and then from its bytes. `catalog_rows` is kept as given.
pub(super) fn build(
    batch: &Dir,
    name: &str,
    limit: u64,
    (subject, member): (Subject, &SourceMember),
    catalog_rows: Option<usize>,
    rows: impl Iterator<Item = Result<TableRow, TableError>>,
    mut bytes: impl std::io::Read,
) -> Result<RowIndex, String> {
    remove_directory(batch, name)?;
    let (mut starts, mut count) = (Vec::new(), 0_usize);
    for row in rows.skip(1) {
        let row = row.map_err(|error| error.to_string())?;
        if count.is_multiple_of(PAGE_ROWS) {
            starts.push(row.offset);
        }
        count += 1;
    }
    let ends = starts.iter().skip(1).copied().chain([member.bytes]);
    // What comes before the first row: the header.
    let before = starts.first().copied().unwrap_or(member.bytes);
    copy(&mut (&mut bytes).take(before), &mut sink()).map_err(io_error)?;
    let mut blocks = Vec::with_capacity(starts.len());
    for (&offset, end) in starts.iter().zip(ends) {
        let length = end.saturating_sub(offset);
        let mut block = HashInput::new((&mut bytes).take(length));
        if copy(&mut block, &mut sink()).map_err(io_error)? != length {
            return Err("source member changed during analysis".into());
        }
        blocks.push(Block {
            offset,
            bytes: length,
            sha256: block.digest(),
        });
    }
    // The member's own digest is checked where its bytes end.
    if bytes.read(&mut [0]).map_err(io_error)? != 0 {
        return Err("source member changed during analysis".into());
    }
    let index = RowIndex {
        subject,
        rows: count,
        catalog_rows,
        blocks,
    };
    let bytes = line(&index)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("the member has more rows than its index can hold".into());
    }
    Budget(limit).spend(bytes.len())?;
    create_dir(batch, name).map_err(io_error)?;
    let directory = open_private_dir(batch, name)?;
    let mut file = create_file(&directory, FILE_NEXT)?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(io_error)?;
    drop(file);
    // Written last, so an index cut short is never used.
    directory
        .rename(FILE_NEXT, &directory, FILE)
        .map_err(io_error)?;
    sync_dir(&directory)?;
    Ok(index)
}

/// The index a batch entry is, `None` when it is something else.
pub(super) fn named(name: &std::ffi::OsStr) -> Option<&'static str> {
    [CATALOG, PATRONS].into_iter().find(|index| name == *index)
}

/// Removes both indexes of a batch.
pub(super) fn remove(batch: &Dir) -> Result<(), String> {
    remove_directory(batch, CATALOG)?;
    remove_directory(batch, PATRONS)
}

/// Bytes the index `name` holds, for the staging quota.
pub(super) fn size(batch: &Dir, name: &str) -> Result<u64, String> {
    directory_size(batch, name)
}

#[cfg(test)]
mod tests {
    use super::super::{Batch, Batches, ROOT, SOURCE};
    use super::*;
    use elzevir_app::import::batches::SourceInput;
    use elzevir_app::import::recipe::project::{Projector, Window};
    use elzevir_app::import::recipe::{Engine, Recipe};
    use elzevir_app::import::table::{Delimiter, Encoding, TableReader};
    use sha2::{Digest as _, Sha256};

    const ROWS: usize = 2 * PAGE_ROWS + 300;

    /// Fictional titles with what makes a row more than a line: a break and
    /// a delimiter inside quotes, blank lines, two line endings, and first
    /// cells that begin with the character a byte order mark is.
    fn titles() -> String {
        let mut text = "\u{feff}titulo,id\r\n".to_owned();
        for id in 1..=ROWS {
            let title = match id % 5 {
                0 => format!("\"Obra {id},\nem duas linhas\""),
                1 => format!("\u{feff}Obra {id}"),
                _ => format!("Obra {id}"),
            };
            text.push_str(&title);
            text.push(',');
            text.push_str(&id.to_string());
            text.push_str(if id % 3 == 0 { "\r\n" } else { "\n" });
            if id % 1024 == 0 {
                text.push_str("\n\r\n");
            }
        }
        text
    }

    /// The set with `text` as its second member, and a complete recipe.
    fn staged(data: &std::path::Path, text: &str) -> Result<(Batch, Recipe), String> {
        let inputs = [("outra.csv", "x\n1\n"), ("obras.csv", text)].map(|(name, text)| {
            Ok(SourceInput {
                name: name.into(),
                input: Box::new(std::io::Cursor::new(text.as_bytes().to_vec())),
            })
        });
        let batches = Batches::open(data, 1, true)?;
        let batch = batches.stage_set("test".into(), Box::new(inputs.into_iter()))?;
        let recipe = serde_json::json!({
            "recipe": "elzevir-import",
            "version": 1,
            "engine": Engine::current(),
            "source": {"members": [{
                "sha256": format!("{:x}", Sha256::digest(text.as_bytes())),
                "reader": "columns-csv",
                "columns": [
                    {"position": 1, "header": "titulo"},
                    {"position": 2, "header": "id"}
                ],
                "primary_key": [2]
            }]},
            "mapping": {"subject": 1, "columns": [
                {"position": 1, "target": "Work.title"},
                {"position": 2, "target": "ignore"}
            ]}
        });
        let recipe =
            Recipe::parse(recipe.to_string().as_bytes()).map_err(|error| error.to_string())?;
        Ok((batch, recipe))
    }

    fn window(
        data: &std::path::Path,
        batch: &Batch,
        recipe: &Recipe,
        committed: usize,
    ) -> Result<Window, String> {
        let projector = Projector::new(recipe).map_err(|error| error.to_string())?;
        let batches = Batches::open(data, 1, true)?;
        let batch = batches.load(&batch.id)?;
        batches
            .recipe_window(batch, &projector, recipe, committed)
            .map(|review| review.report)
    }

    fn in_batch(data: &std::path::Path, batch: &Batch, name: &str) -> std::path::PathBuf {
        data.join(ROOT).join(&batch.id).join(name)
    }

    #[test]
    fn every_page_is_the_one_a_whole_reading_gives() -> Result<(), String> {
        let text = titles();
        let data = tempfile::tempdir().map_err(io_error)?;
        let (batch, recipe) = staged(data.path(), &text)?;
        let projector = Projector::new(&recipe).map_err(|error| error.to_string())?;
        for committed in [
            0,
            1,
            PAGE_ROWS - 1,
            PAGE_ROWS,
            PAGE_ROWS + 1,
            2 * PAGE_ROWS,
            ROWS - 1,
        ] {
            let rows = TableReader::new(text.as_bytes(), Delimiter::Comma, Encoding::Utf8)
                .map_err(|error| error.to_string())?
                .map(|row| row.map(|row| row.cells));
            let whole = projector
                .window(rows, committed)
                .map_err(|error| error.to_string())?;
            assert_eq!(whole.total, ROWS);
            assert_eq!(
                window(data.path(), &batch, &recipe, committed)?,
                whole,
                "after {committed}"
            );
        }
        for committed in [ROWS, ROWS + 1, 10 * PAGE_ROWS] {
            assert!(window(data.path(), &batch, &recipe, committed).is_err());
        }
        Ok(())
    }

    #[test]
    fn a_page_whose_bytes_changed_is_refused_and_the_others_are_not() -> Result<(), String> {
        let text = titles();
        let data = tempfile::tempdir().map_err(io_error)?;
        let (batch, recipe) = staged(data.path(), &text)?;
        window(data.path(), &batch, &recipe, 0)?;
        let source = in_batch(data.path(), &batch, SOURCE);
        let mut bytes = std::fs::read(&source).map_err(io_error)?;
        let changed = bytes.len() - 4;
        *bytes.get_mut(changed).ok_or("the source is empty")? = b'9';
        std::fs::remove_file(&source).map_err(io_error)?;
        std::fs::write(&source, &bytes).map_err(io_error)?;

        assert!(window(data.path(), &batch, &recipe, 0).is_ok());
        assert!(window(data.path(), &batch, &recipe, 2 * PAGE_ROWS).is_err());
        // Without the index the whole set is read, and any page is refused.
        std::fs::remove_dir_all(in_batch(data.path(), &batch, CATALOG)).map_err(io_error)?;
        assert!(window(data.path(), &batch, &recipe, 0).is_err());
        Ok(())
    }

    #[test]
    fn an_index_for_something_else_is_built_again() -> Result<(), String> {
        let text = titles();
        let data = tempfile::tempdir().map_err(io_error)?;
        let (batch, recipe) = staged(data.path(), &text)?;
        let whole = window(data.path(), &batch, &recipe, PAGE_ROWS)?;
        let index = in_batch(data.path(), &batch, CATALOG).join(FILE);
        let kept = std::fs::read_to_string(&index).map_err(io_error)?;
        // It keeps where the rows are, and none of what they say.
        assert!(!kept.contains("Obra") && !kept.contains("titulo"));
        for other in [
            kept.replace(&batch.sha256, &"0".repeat(64)),
            kept.replace(env!("CARGO_PKG_VERSION"), "0.0.0"),
            kept.get(..40).ok_or("a short index")?.to_owned(),
        ] {
            assert_ne!(other, kept);
            std::fs::write(&index, other).map_err(io_error)?;
            assert_eq!(window(data.path(), &batch, &recipe, PAGE_ROWS)?, whole);
            assert_eq!(std::fs::read_to_string(&index).map_err(io_error)?, kept);
        }
        // The index goes with the batch.
        let batches = Batches::open(data.path(), 1, true)?;
        batches.clean(&batches.load(&batch.id)?)?;
        assert!(!data.path().join(ROOT).join(&batch.id).exists());
        Ok(())
    }

    #[test]
    fn a_recipe_that_is_not_offerable_keeps_no_index() -> Result<(), String> {
        let data = tempfile::tempdir().map_err(io_error)?;
        // The key repeats.
        let (batch, recipe) = staged(data.path(), "titulo,id\nObra A,1\nObra B,1\n")?;
        for _ in 0..2 {
            assert!(window(data.path(), &batch, &recipe, 0).is_err());
        }
        assert!(!in_batch(data.path(), &batch, CATALOG).exists());
        Ok(())
    }
}
