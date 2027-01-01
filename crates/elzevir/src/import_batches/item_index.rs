// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of each title, grouped once beside the batch (spec
//! `import-recipe.md`, Writing items, point 5; ADR 0018).
//!
//! A recipe whose Items are in a member of their own refers to each title by
//! a foreign key, in any order. The item member is read once, its rows are
//! grouped by the data row of the title they refer to and kept in chunk
//! files of [`PAGE_ROWS`] titles, so a page reads one or two of them. The
//! grouping spills to hash buckets in the batch's key scratch, within the
//! same budget as key discovery (ADR 0014). A manifest, written last,
//! records the recipe and members the index was built from; any difference
//! rebuilds it. The index holds copies of source cells, so it lives in the
//! batch directory, counts against the staging quota and is removed with
//! the batch.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{BufRead as _, BufReader, ErrorKind, Read as _, Write as _};

use cap_fs_ext::DirExt as _;
use cap_std::fs::Dir;
use elzevir_app::import::recipe::project::{
    Copies, ItemProjector, LeftOutItems, MAX_LEFT_OUT_LISTED, PAGE_ITEMS, PAGE_ROWS,
    ProjectionError, Projector,
};
use elzevir_app::import::scratch::Scratch as _;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use super::scratch::KeyScratch;
use super::{
    create_dir, create_file, io_error, open_private_dir, private_options, read_file, sync_dir,
};

/// Index subdirectory name inside a batch directory.
pub(super) const DIRECTORY: &str = "item-index";
const MANIFEST: &str = "manifest.json";
const MANIFEST_NEXT: &str = "manifest.next";
/// Bumped whenever the files of the index change shape: 2 adds the
/// left-out rows of a confirmed orphan reference.
const FORMAT: u32 = 2;
/// Item rows left out for a confirmed orphan reference (ADR 0022).
const LEFT_OUT: &str = "left-out.json";
/// Hash buckets of the grouping; each holds about this share of the
/// member while it is joined, so the join stays small in memory.
pub(super) const BUCKETS: usize = 64;
/// Most bytes a manifest may take; it holds a digest of the recipe and one
/// per member it read, and a source set has at most 64 members.
const MAX_MANIFEST_BYTES: u64 = 16 * 1024;

/// What an index was built from.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Manifest {
    format: u32,
    recipe_sha256: String,
    subject_sha256: String,
    item_sha256: String,
}

impl Manifest {
    fn of(projector: &Projector<'_>, item: &ItemProjector<'_>) -> Self {
        Self {
            format: FORMAT,
            recipe_sha256: projector.recipe_sha256().to_owned(),
            subject_sha256: projector.subject().sha256.clone(),
            item_sha256: item.member().sha256.clone(),
        }
    }
}

/// Whether the batch holds an index built from `projector`'s recipe and
/// members.
pub(super) fn current(batch: &Dir, projector: &Projector<'_>) -> Result<bool, String> {
    let Some(item) = projector.item_member() else {
        return Ok(false);
    };
    let bytes = read_manifest(batch, DIRECTORY)?;
    // A manifest that cannot be read describes no usable index.
    Ok(
        bytes.and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
            == Some(Manifest::of(projector, item)),
    )
}

/// The manifest of the index directory `name`, `None` when there is none.
pub(super) fn read_manifest(batch: &Dir, name: &str) -> Result<Option<Vec<u8>>, String> {
    let directory = match batch.open_dir_nofollow(name) {
        Ok(directory) => directory,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(error)),
    };
    if !directory.try_exists(MANIFEST).map_err(io_error)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    read_file(&directory, MANIFEST)?
        .take(MAX_MANIFEST_BYTES)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    Ok(Some(bytes))
}

/// Writes an index's manifest last, so an index without one is never used.
pub(super) fn write_manifest(directory: &Dir, manifest: &impl Serialize) -> Result<(), String> {
    let mut file = create_file(directory, MANIFEST_NEXT)?;
    file.write_all(&line(manifest)?)
        .and_then(|()| file.sync_all())
        .map_err(io_error)?;
    drop(file);
    directory
        .rename(MANIFEST_NEXT, directory, MANIFEST)
        .map_err(io_error)?;
    sync_dir(directory)
}

/// Bytes the grouping may still write before it passes its budget.
pub(super) struct Budget(pub(super) u64);

impl Budget {
    pub(super) fn spend(&mut self, bytes: usize) -> Result<(), String> {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        self.0 = self
            .0
            .checked_sub(bytes)
            .ok_or("grouping the rows by title needs more disk than the import budget leaves")?;
        Ok(())
    }
}

pub(super) fn bucket(title: &str) -> usize {
    let mut hasher = DefaultHasher::new();
    title.hash(&mut hasher);
    // The remainder is below BUCKETS, so it always fits.
    usize::try_from(hasher.finish() % BUCKETS as u64).unwrap_or(0)
}

pub(super) fn line(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn chunk_name(chunk: usize) -> String {
    format!("chunk-{chunk:06}")
}

/// Rebuilds the index of `projector`'s item member from both members' rows,
/// header first, spending at most `limit` bytes of disk.
/// # Errors
/// Refuses a header that differs from the recipe, a row the projection
/// refuses, a subject key that repeats, a copy whose title the subject does
/// not have, a grouping past `limit` and any disk error.
pub(super) fn build<E, F>(
    batch: &Dir,
    limit: u64,
    projector: &Projector<'_>,
    items: impl IntoIterator<Item = Result<Vec<String>, E>>,
    subject: impl IntoIterator<Item = Result<Vec<String>, F>>,
) -> Result<(), String> {
    let item = projector
        .item_member()
        .ok_or("the recipe describes no item member")?;
    remove(batch)?;
    let mut budget = Budget(limit);
    let mut scratch = KeyScratch::create(batch)?;
    spill_items(item, items, &mut scratch, &mut budget)?;
    spill_titles(projector, subject, &mut scratch, &mut budget)?;
    create_dir(batch, DIRECTORY).map_err(io_error)?;
    let directory = open_private_dir(batch, DIRECTORY)?;
    let mut left_out = item.leaves_out_orphans().then(Vec::new);
    for number in 0..BUCKETS {
        join(
            &directory,
            &mut scratch,
            number,
            &mut budget,
            left_out.as_mut(),
        )?;
    }
    if let Some(mut rows) = left_out.filter(|rows| !rows.is_empty()) {
        rows.sort_unstable();
        let listed = LeftOutItems {
            count: rows.len() as u64,
            rows: rows.into_iter().take(MAX_LEFT_OUT_LISTED).collect(),
        };
        let bytes = line(&listed)?;
        budget.spend(bytes.len())?;
        let mut file = create_file(&directory, LEFT_OUT)?;
        file.write_all(&bytes).map_err(io_error)?;
    }
    write_manifest(&directory, &Manifest::of(projector, item))
}

/// The item rows a current index left out, `None` when it left none.
pub(super) fn left_out(batch: &Dir) -> Result<Option<LeftOutItems>, String> {
    let directory = open_private_dir(batch, DIRECTORY)?;
    if !directory.try_exists(LEFT_OUT).map_err(io_error)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    read_file(&directory, LEFT_OUT)?
        .take(MAX_MANIFEST_BYTES)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// Pass 1: each copy, as `[title, row, cells]`, into its title's bucket.
fn spill_items<E>(
    item: &ItemProjector<'_>,
    rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
    scratch: &mut KeyScratch<'_>,
    budget: &mut Budget,
) -> Result<(), String> {
    let mut rows = rows.into_iter();
    let header = rows
        .next()
        .and_then(Result::ok)
        .ok_or("the item member could not be read at row 1")?;
    item.check_header(&header)
        .map_err(|error| error.to_string())?;
    let mut row = 1_u64;
    for cells in rows {
        row = row.saturating_add(1);
        let cells = cells.map_err(|_| format!("item row {row} could not be read"))?;
        let Some(copy) = item
            .project(row, &cells)
            .map_err(|error| error.to_string())?
        else {
            continue;
        };
        let bytes = line(&(&copy.title, row, &cells))?;
        budget.spend(bytes.len())?;
        scratch
            .append(bucket(&copy.title), &bytes)
            .map_err(io_error)?;
    }
    Ok(())
}

/// Pass 2: each title's identity, as `[identity, data row]`, into the
/// bucket after the copies' buckets.
fn spill_titles<F>(
    projector: &Projector<'_>,
    rows: impl IntoIterator<Item = Result<Vec<String>, F>>,
    scratch: &mut KeyScratch<'_>,
    budget: &mut Budget,
) -> Result<(), String> {
    let mut rows = rows.into_iter();
    let header = rows
        .next()
        .and_then(Result::ok)
        .ok_or("the subject member could not be read at row 1")?;
    projector
        .check_header(&header)
        .map_err(|error| error.to_string())?;
    for (index, cells) in rows.enumerate() {
        let cells = cells.map_err(|_| "the subject member could not be read".to_owned())?;
        // A row without a key is blank or refused by the page itself.
        let Some(identity) = projector.identity(&cells) else {
            continue;
        };
        let bytes = line(&(&identity, index))?;
        budget.spend(bytes.len())?;
        scratch
            .append(BUCKETS + bucket(&identity), &bytes)
            .map_err(io_error)?;
    }
    Ok(())
}

/// Pass 3: joins one bucket and appends each copy, as `[data row, row,
/// cells]`, to the chunk of its title. A title's copies share a bucket and
/// were spilled in member order, so they stay in member order.
/// A copy whose title the subject does not have is refused, or, when the
/// recipe leaves such rows out, its row is added to `left_out`.
fn join(
    directory: &Dir,
    scratch: &mut KeyScratch<'_>,
    number: usize,
    budget: &mut Budget,
    mut left_out: Option<&mut Vec<u64>>,
) -> Result<(), String> {
    let mut titles = HashMap::new();
    for text in scratch
        .take(BUCKETS + number)
        .map_err(io_error)?
        .split(|&byte| byte == b'\n')
        .filter(|text| !text.is_empty())
    {
        let (identity, index): (String, usize) =
            serde_json::from_slice(text).map_err(|error| error.to_string())?;
        if titles.insert(identity, index).is_some() {
            return Err(format!(
                "subject row {} repeats the key of another title",
                index.saturating_add(2)
            ));
        }
    }
    let mut chunks: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    for text in scratch
        .take(number)
        .map_err(io_error)?
        .split(|&byte| byte == b'\n')
        .filter(|text| !text.is_empty())
    {
        let (title, row, cells): (String, u64, Vec<String>) =
            serde_json::from_slice(text).map_err(|error| error.to_string())?;
        let Some(&index) = titles.get(&title) else {
            if let Some(rows) = left_out.as_mut() {
                rows.push(row);
                continue;
            }
            return Err(format!(
                "item row {row} refers to a title the subject does not have"
            ));
        };
        let bytes = line(&(index, row, cells))?;
        budget.spend(bytes.len())?;
        chunks
            .entry(index / PAGE_ROWS)
            .or_default()
            .extend_from_slice(&bytes);
    }
    let mut options = private_options();
    options.append(true).create(true);
    for (chunk, bytes) in chunks {
        directory
            .open_with(chunk_name(chunk), &options)
            .and_then(|mut file| file.write_all(&bytes))
            .map_err(io_error)?;
    }
    Ok(())
}

/// The copies of one page, read from the index before the page is
/// projected.
pub(super) struct PageCopies {
    rows: HashMap<usize, Vec<(u64, Vec<String>)>>,
    too_many: BTreeSet<usize>,
    /// Titles with copies past the point where the page must end.
    unread: BTreeSet<usize>,
}

impl PageCopies {
    /// The copies of the title at 0-based data row `index`, whose logical
    /// row is `row`.
    /// # Errors
    /// Refuses a title whose copies were not read, which means the page
    /// does not end where the index expects.
    pub(super) fn copies(
        &mut self,
        item: &ItemProjector<'_>,
        index: usize,
        row: u64,
    ) -> Result<Copies, ProjectionError> {
        if self.too_many.contains(&index) {
            return Ok(Copies::TooMany);
        }
        if self.unread.contains(&index) {
            return Err(ProjectionError::ItemIndex { row });
        }
        let mut found = Vec::new();
        for (copy_row, cells) in self.rows.remove(&index).unwrap_or_default() {
            if let Some(copy) = item.project(copy_row, &cells)? {
                found.push(copy);
            }
        }
        Ok(Copies::Rows(found))
    }
}

/// Reads the copies of the page that starts at 0-based data row
/// `committed`: one pass counts each title's copies, a second keeps the
/// cells of the titles the page can carry, so a page never holds more than
/// twice [`PAGE_ITEMS`] copies in memory.
/// # Errors
/// Refuses an index that cannot be read.
pub(super) fn page(batch: &Dir, committed: usize) -> Result<PageCopies, String> {
    let directory = open_private_dir(batch, DIRECTORY)?;
    let window = committed..committed.saturating_add(PAGE_ROWS);
    let chunks = committed / PAGE_ROWS..=window.end.saturating_sub(1) / PAGE_ROWS;
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for chunk in chunks.clone() {
        each_line(&directory, chunk, |text| {
            let (index, _, _): (usize, IgnoredAny, IgnoredAny) =
                serde_json::from_slice(text).map_err(|error| error.to_string())?;
            if window.contains(&index) {
                *counts.entry(index).or_default() += 1;
            }
            Ok(())
        })?;
    }
    let mut copies = PageCopies {
        rows: HashMap::new(),
        too_many: BTreeSet::new(),
        unread: BTreeSet::new(),
    };
    // The same walk as the page's: titles in order until the next one
    // would pass PAGE_ITEMS. Reading the first such title too, when nothing
    // came before it, keeps at most PAGE_ITEMS more than the page carries.
    let (mut total, mut ended) = (0_usize, false);
    let mut kept = BTreeSet::new();
    for (&index, &count) in &counts {
        if count > PAGE_ITEMS {
            copies.too_many.insert(index);
        } else if ended || (total > 0 && total.saturating_add(count) > PAGE_ITEMS) {
            ended = true;
            copies.unread.insert(index);
        } else {
            total = total.saturating_add(count);
            kept.insert(index);
        }
    }
    for chunk in chunks {
        each_line(&directory, chunk, |text| {
            let (index, row, cells): (usize, u64, Vec<String>) =
                serde_json::from_slice(text).map_err(|error| error.to_string())?;
            if kept.contains(&index) {
                copies.rows.entry(index).or_default().push((row, cells));
            }
            Ok(())
        })?;
    }
    Ok(copies)
}

/// Calls `visit` with each line of one chunk; a chunk no row reached has
/// no file.
pub(super) fn each_line(
    directory: &Dir,
    chunk: usize,
    mut visit: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let name = chunk_name(chunk);
    if !directory.try_exists(&name).map_err(io_error)? {
        return Ok(());
    }
    let mut reader = BufReader::new(read_file(directory, &name)?);
    let mut text = Vec::new();
    loop {
        text.clear();
        if reader.read_until(b'\n', &mut text).map_err(io_error)? == 0 {
            return Ok(());
        }
        let trimmed = text.strip_suffix(b"\n").unwrap_or(&text);
        if !trimmed.is_empty() {
            visit(trimmed)
                .map_err(|error| format!("an index beside the batch is damaged: {error}"))?;
        }
    }
}

/// Removes a batch's index and every file in it.
pub(super) fn remove(batch: &Dir) -> Result<(), String> {
    remove_directory(batch, DIRECTORY)
}

/// Removes the index directory `name` of a batch and every file in it.
pub(super) fn remove_directory(batch: &Dir, name: &str) -> Result<(), String> {
    match batch.symlink_metadata(name) {
        Ok(meta) if meta.is_dir() => batch.remove_dir_all(name).map_err(io_error),
        Ok(_) => Err("an index beside the batch must be a directory".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

/// Bytes held by a batch's index, for the staging quota. A rebuild may be
/// removing files while another operator stages, so a file that vanishes
/// while it is counted counts as zero.
pub(super) fn size(batch: &Dir) -> Result<u64, String> {
    directory_size(batch, DIRECTORY)
}

/// Bytes held by the index directory `name` of a batch, as [`size`].
pub(super) fn directory_size(batch: &Dir, name: &str) -> Result<u64, String> {
    let directory = match batch.open_dir_nofollow(name) {
        Ok(directory) => directory,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(io_error(error)),
    };
    let mut bytes = 0_u64;
    for entry in directory.entries().map_err(io_error)? {
        let name = entry.map_err(io_error)?.file_name();
        match directory.symlink_metadata(&name) {
            Ok(meta) if meta.is_file() => bytes = bytes.saturating_add(meta.len()),
            Ok(_) => return Err("index entries must be regular files".into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::import::recipe::{
        Column, Decision, Engine, ForeignKey, Format, ItemMapping, Mapping, Member, Orphans,
        Reader, Recipe, Source, VERSION_ITEMS,
    };

    fn member(digest: char, header: &[&str]) -> Member {
        Member {
            sha256: digest.to_string().repeat(64),
            reader: Reader::Csv,
            columns: header
                .iter()
                .enumerate()
                .map(|(index, text)| Column {
                    position: index + 1,
                    header: (*text).to_owned(),
                    null: Vec::new(),
                    separator: None,
                    trim: true,
                    clean: None,
                })
                .collect(),
            primary_key: Some(vec![1]),
            foreign_keys: None,
        }
    }

    fn decisions(targets: &[&str]) -> Vec<Decision> {
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| Decision {
                position: index + 1,
                target: (*target).to_owned(),
            })
            .collect()
    }

    fn recipe() -> Recipe {
        let mut copies = member('b', &["tombo", "obra", "barcode"]);
        copies.foreign_keys = Some(vec![ForeignKey {
            columns: vec![2],
            member: 1,
            key: vec![1],
            orphans: None,
            chosen: None,
        }]);
        Recipe {
            recipe: Format::ElzevirImport,
            version: VERSION_ITEMS,
            engine: Engine::current(),
            source: Source {
                members: vec![member('a', &["id", "titulo"]), copies],
            },
            mapping: Mapping {
                fixed: BTreeMap::default(),
                leave_out: Vec::new(),
                untitled: None,
                subject: 1,
                columns: decisions(&["ignore", "Work.title"]),
                items: Some(ItemMapping {
                    member: 2,
                    columns: decisions(&["ignore", "ignore", "Item.catalog.barcode"]),
                }),
                links: None,
                patrons: None,
            },
        }
    }

    fn rows(header: &[&str], data: Vec<Vec<String>>) -> Vec<Result<Vec<String>, ()>> {
        std::iter::once(header.iter().map(|&text| text.to_owned()).collect())
            .chain(data)
            .map(Ok)
            .collect()
    }

    fn titles(count: usize) -> Vec<Result<Vec<String>, ()>> {
        rows(
            &["id", "titulo"],
            (1..=count)
                .map(|id| vec![id.to_string(), format!("Título {id}")])
                .collect(),
        )
    }

    /// `(title, copies)` pairs, written interleaved so no title's copies
    /// are contiguous in the member.
    fn copies(counts: &[(usize, usize)]) -> Vec<Result<Vec<String>, ()>> {
        let most = counts.iter().map(|&(_, count)| count).max().unwrap_or(0);
        let mut data = Vec::new();
        for copy in 0..most {
            for &(title, count) in counts {
                if copy < count {
                    data.push(vec![
                        format!("T{title}-{copy}"),
                        title.to_string(),
                        format!("B{title}-{copy}"),
                    ]);
                }
            }
        }
        rows(&["tombo", "obra", "barcode"], data)
    }

    fn batch() -> (tempfile::TempDir, Dir) {
        let temp = tempfile::tempdir().unwrap();
        let dir = Dir::open_ambient_dir(temp.path(), cap_std::ambient_authority()).unwrap();
        (temp, dir)
    }

    fn barcodes(copies: &mut PageCopies, item: &ItemProjector<'_>, index: usize) -> Vec<String> {
        let Ok(Copies::Rows(rows)) = copies.copies(item, index, 2) else {
            panic!("expected the copies of row {index}");
        };
        rows.into_iter()
            .map(|row| row.item.fields.get("barcode").unwrap().clone())
            .collect()
    }

    #[test]
    fn copies_are_grouped_by_title_in_member_order_and_kept_with_the_batch() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let item = projector.item_member().unwrap();
        let (_temp, dir) = batch();
        assert!(!current(&dir, &projector).unwrap());
        build(
            &dir,
            u64::MAX,
            &projector,
            copies(&[(1, 2), (3, 1), (2, 3)]),
            titles(3),
        )
        .unwrap();
        assert!(current(&dir, &projector).unwrap());
        assert!(size(&dir).unwrap() > 0);
        let mut page = page(&dir, 0).unwrap();
        assert_eq!(barcodes(&mut page, item, 0), ["B1-0", "B1-1"]);
        assert_eq!(barcodes(&mut page, item, 1), ["B2-0", "B2-1", "B2-2"]);
        assert_eq!(barcodes(&mut page, item, 2), ["B3-0"]);
        remove(&dir).unwrap();
        assert_eq!(size(&dir).unwrap(), 0);
        assert!(!current(&dir, &projector).unwrap());
    }

    #[test]
    fn a_page_reads_the_titles_it_can_carry_and_marks_the_rest() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let item = projector.item_member().unwrap();
        let (_temp, dir) = batch();
        let counts = [(1, PAGE_ITEMS + 1), (2, PAGE_ITEMS - 1), (3, 2), (4, 1)];
        build(&dir, u64::MAX, &projector, copies(&counts), titles(4)).unwrap();
        let mut page = page(&dir, 0).unwrap();
        assert_eq!(page.copies(item, 0, 2), Ok(Copies::TooMany));
        assert_eq!(barcodes(&mut page, item, 1).len(), PAGE_ITEMS - 1);
        // The third title would pass the limit, so the page ends before it.
        assert_eq!(
            page.copies(item, 2, 4),
            Err(ProjectionError::ItemIndex { row: 4 })
        );
        // The next page starts with it.
        let mut next = super::page(&dir, 2).unwrap();
        assert_eq!(barcodes(&mut next, item, 2), ["B3-0", "B3-1"]);
        assert_eq!(barcodes(&mut next, item, 3), ["B4-0"]);
    }

    #[test]
    fn a_window_reads_across_two_chunks() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let item = projector.item_member().unwrap();
        let (_temp, dir) = batch();
        let last = PAGE_ROWS + 2;
        build(
            &dir,
            u64::MAX,
            &projector,
            copies(&[(PAGE_ROWS, 1), (last, 1)]),
            titles(last),
        )
        .unwrap();
        let mut page = page(&dir, PAGE_ROWS - 1).unwrap();
        assert_eq!(
            barcodes(&mut page, item, PAGE_ROWS - 1),
            [format!("B{PAGE_ROWS}-0")]
        );
        assert_eq!(barcodes(&mut page, item, last - 1), [format!("B{last}-0")]);
    }

    #[test]
    fn confirmed_orphan_copies_are_left_out_and_listed() {
        let mut plan = recipe();
        if let Some(keys) = plan.source.members[1].foreign_keys.as_mut() {
            keys[0].orphans = Some(Orphans::LeaveOut);
        }
        let projector = Projector::new(&plan).unwrap();
        let item = projector.item_member().unwrap();
        assert!(item.leaves_out_orphans());
        let (_temp, dir) = batch();
        build(&dir, u64::MAX, &projector, copies(&[(1, 1)]), titles(1)).unwrap();
        assert_eq!(left_out(&dir).unwrap(), None, "nothing to list");
        // Rows 3 and 5 belong to title 4, which is not there.
        let counts = [(1, 1), (4, 2), (2, 1)];
        build(&dir, u64::MAX, &projector, copies(&counts), titles(3)).unwrap();
        assert_eq!(
            left_out(&dir).unwrap(),
            Some(LeftOutItems {
                count: 2,
                rows: vec![3, 5]
            })
        );
        let mut page = page(&dir, 0).unwrap();
        assert_eq!(barcodes(&mut page, item, 0), ["B1-0"]);
        assert_eq!(barcodes(&mut page, item, 1), ["B2-0"]);
        assert_eq!(page.copies(item, 2, 4), Ok(Copies::Rows(Vec::new())));
        // Rebuilding without orphans forgets the old list.
        build(&dir, u64::MAX, &projector, copies(&[(1, 1)]), titles(1)).unwrap();
        assert_eq!(left_out(&dir).unwrap(), None);
    }

    #[test]
    fn orphans_repeated_keys_and_a_spent_budget_refuse_the_index() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let (_temp, dir) = batch();
        let orphan = build(&dir, u64::MAX, &projector, copies(&[(4, 1)]), titles(3));
        assert!(orphan.unwrap_err().contains("item row 2"));
        let mut repeated = titles(2);
        repeated.push(Ok(vec!["1".to_owned(), "De novo".to_owned()]));
        let twice = build(&dir, u64::MAX, &projector, copies(&[(1, 1)]), repeated);
        assert!(twice.unwrap_err().contains("subject row 4"));
        let spent = build(&dir, 16, &projector, copies(&[(1, 1)]), titles(1));
        assert!(spent.unwrap_err().contains("budget"));
        // A failed build leaves no index to reuse.
        assert!(!current(&dir, &projector).unwrap());
    }
}
