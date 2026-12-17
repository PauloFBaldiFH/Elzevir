// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows of other members that give each title its N:1 and N:N links,
//! grouped once beside the batch (spec `import-recipe.md`, Writing links,
//! point 7; ADR 0019).
//!
//! Each member the links read is read once. Authority rows and the
//! references to them meet in hash buckets keyed by mapping and authority
//! key; a junction row then meets its title in buckets keyed by the title's
//! key. The rows of each title are kept in chunk files of [`PAGE_ROWS`]
//! titles, as the item index keeps copies, within the same budget (ADR
//! 0014). A manifest, written last, records the recipe and the members the
//! index was built from; any difference rebuilds it. The index holds copies
//! of source cells, so it lives in the batch directory, counts against the
//! staging quota and is removed with the batch.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use cap_std::fs::Dir;
use elzevir_app::import::recipe::Member;
use elzevir_app::import::recipe::link_keys::LinkSource;
use elzevir_app::import::recipe::link_values::{LinkRow, LinkRows, MAX_TITLE_LINKS};
use elzevir_app::import::recipe::project::{PAGE_LINKS, PAGE_ROWS, Projector};
use elzevir_app::import::scratch::Scratch as _;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use super::item_index::{
    BUCKETS, Budget, bucket, chunk_name, directory_size, each_line, line, read_manifest,
    remove_directory, write_manifest,
};
use super::scratch::KeyScratch;
use super::{create_dir, io_error, open_private_dir, private_options};

/// Index subdirectory name inside a batch directory.
pub(super) const DIRECTORY: &str = "link-index";
/// Bumped whenever the files of the index change shape.
const FORMAT: u32 = 1;

/// What an index was built from.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Manifest {
    format: u32,
    recipe_sha256: String,
    /// The digest of every member read, in member order.
    members: Vec<String>,
}

impl Manifest {
    fn of(projector: &Projector<'_>, members: &[Member], read: &BTreeSet<usize>) -> Self {
        Self {
            format: FORMAT,
            recipe_sha256: projector.recipe_sha256().to_owned(),
            members: read
                .iter()
                .filter_map(|&number| members.get(number.checked_sub(1)?))
                .map(|member| member.sha256.clone())
                .collect(),
        }
    }
}

/// The members the index reads: the subject and every authority and
/// junction member of the N:1 and N:N mappings.
fn read_members(projector: &Projector<'_>, sources: &[LinkSource<'_>]) -> BTreeSet<usize> {
    std::iter::once(projector.subject_number())
        .chain(sources.iter().map(LinkSource::authority))
        .chain(sources.iter().filter_map(LinkSource::via))
        .collect()
}

/// Whether the batch holds an index built from `projector`'s recipe and
/// `members`.
pub(super) fn current(
    batch: &Dir,
    projector: &Projector<'_>,
    members: &[Member],
) -> Result<bool, String> {
    let sources = projector
        .link_sources()
        .map_err(|error| error.to_string())?;
    if sources.is_empty() {
        return Ok(false);
    }
    let expected = Manifest::of(projector, members, &read_members(projector, &sources));
    // A manifest that cannot be read describes no usable index.
    Ok(read_manifest(batch, DIRECTORY)?
        .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
        == Some(expected))
}

/// Who a reference links: a subject row by its 0-based data row (N:1), or a
/// title by its key (a junction row of N:N).
#[derive(Serialize, Deserialize)]
enum Title {
    Row(usize),
    Key(String),
}

/// One line of an authority bucket.
#[derive(Serialize, Deserialize)]
enum Spilled {
    Authority {
        mapping: usize,
        key: String,
        row: u64,
        cells: Vec<String>,
    },
    Reference {
        mapping: usize,
        key: String,
        title: Title,
        via: Option<(u64, Vec<String>)>,
    },
}

/// One link row as the index keeps it: `[data row, mapping, order, via,
/// authority]`, where `order` is the logical row that refers.
type Kept = (
    usize,
    usize,
    u64,
    Option<(u64, Vec<String>)>,
    Option<(u64, Vec<String>)>,
);

/// Spill buckets: authority rows and their references, junction links by
/// title key, then the titles' keys.
fn authority_bucket(mapping: usize, key: &str) -> usize {
    bucket(&format!("{mapping}\n{key}"))
}

fn title_bucket(key: &str) -> usize {
    BUCKETS + bucket(key)
}

fn identity_bucket(key: &str) -> usize {
    2 * BUCKETS + bucket(key)
}

/// Rebuilds the link index of `projector`'s recipe, reading each member
/// through `rows`, header first, and spending at most `limit` bytes of
/// disk. `members` are the recipe's members.
/// # Errors
/// Refuses a header that differs from the recipe, a subject key that
/// repeats, a grouping past `limit` and any disk error.
pub(super) fn build<I, E>(
    batch: &Dir,
    limit: u64,
    projector: &Projector<'_>,
    members: &[Member],
    mut rows: impl FnMut(usize) -> Result<I, String>,
) -> Result<(), String>
where
    I: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let sources = projector
        .link_sources()
        .map_err(|error| error.to_string())?;
    remove(batch)?;
    let mut budget = Budget(limit);
    let mut scratch = KeyScratch::create(batch)?;
    create_dir(batch, DIRECTORY).map_err(io_error)?;
    let directory = open_private_dir(batch, DIRECTORY)?;
    let read = read_members(projector, &sources);
    let mut chunks = Chunks::default();
    for &number in &read {
        let mut spill = |bucket: usize, value: &dyn erased::Line| -> Result<(), String> {
            let bytes = value.bytes()?;
            budget.spend(bytes.len())?;
            scratch.append(bucket, &bytes).map_err(io_error)
        };
        spill_member(projector, &sources, number, rows(number)?, &mut spill)?;
    }
    for number in 0..BUCKETS {
        join_authorities(&mut scratch, number, &mut budget, &mut chunks)?;
        chunks.append(&directory)?;
    }
    for number in 0..BUCKETS {
        join_titles(&mut scratch, number, &mut budget, &mut chunks)?;
        chunks.append(&directory)?;
    }
    write_manifest(&directory, &Manifest::of(projector, members, &read))
}

/// Spill lines are of a few types; this keeps one spill closure for all.
mod erased {
    use serde::Serialize;

    pub(super) trait Line {
        fn bytes(&self) -> Result<Vec<u8>, String>;
    }

    impl<T: Serialize> Line for T {
        fn bytes(&self) -> Result<Vec<u8>, String> {
            super::line(self)
        }
    }
}

/// Reads one member and spills what each mapping needs from it.
fn spill_member<E>(
    projector: &Projector<'_>,
    sources: &[LinkSource<'_>],
    number: usize,
    rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
    spill: &mut dyn FnMut(usize, &dyn erased::Line) -> Result<(), String>,
) -> Result<(), String> {
    let subject = number == projector.subject_number();
    let mut rows = rows.into_iter();
    let header = rows
        .next()
        .and_then(Result::ok)
        .ok_or_else(|| format!("member {number} could not be read at row 1"))?;
    if subject {
        projector.check_header(&header)
    } else {
        projector.check_link_header(number, &header)
    }
    .map_err(|error| error.to_string())?;
    let mut row = 1_u64;
    for cells in rows {
        row = row.saturating_add(1);
        let cells = cells.map_err(|_| format!("row {row} of member {number} could not be read"))?;
        // The data row of a subject row is its logical row less the header.
        let index = usize::try_from(row.saturating_sub(2)).unwrap_or(usize::MAX);
        if subject && let Some(identity) = projector.identity(&cells) {
            spill(identity_bucket(&identity), &(&identity, index))?;
        }
        for source in sources {
            let mapping = source.mapping();
            if source.authority() == number
                && let Some(key) = source.authority_key(&cells)
            {
                let line = Spilled::Authority {
                    mapping,
                    key,
                    row,
                    cells: cells.clone(),
                };
                spill(authority_bucket(mapping, line.key()), &line)?;
            }
            let title = match source.via() {
                Some(via) if via == number => source.refers_to_title(&cells).map(Title::Key),
                None if subject => Some(Title::Row(index)),
                Some(_) | None => None,
            };
            // A blank reference, to the title or the authority, links nothing.
            if let (Some(title), Some(key)) = (title, source.refers_to_authority(&cells)) {
                let via = source.via().map(|_| (row, cells.clone()));
                let line = Spilled::Reference {
                    mapping,
                    key,
                    title,
                    via,
                };
                spill(authority_bucket(mapping, line.key()), &line)?;
            }
        }
    }
    Ok(())
}

impl Spilled {
    fn key(&self) -> &str {
        match self {
            Self::Authority { key, .. } | Self::Reference { key, .. } => key,
        }
    }
}

fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|&byte| byte == b'\n')
        .filter(|text| !text.is_empty())
}

/// Joins one authority bucket: each reference gets the first row with its
/// key, or none, which the projection refuses as a dangling reference.
fn join_authorities(
    scratch: &mut KeyScratch<'_>,
    number: usize,
    budget: &mut Budget,
    chunks: &mut Chunks,
) -> Result<(), String> {
    let bytes = scratch.take(number).map_err(io_error)?;
    let mut authorities: HashMap<(usize, String), (u64, Vec<String>)> = HashMap::new();
    let mut references = Vec::new();
    for text in lines(&bytes) {
        match serde_json::from_slice(text).map_err(|error| error.to_string())? {
            Spilled::Authority {
                mapping,
                key,
                row,
                cells,
            } => {
                // A repeated key is reported by the key counts; the first
                // row stands for it, as in the rehearsal.
                authorities.entry((mapping, key)).or_insert((row, cells));
            }
            reference @ Spilled::Reference { .. } => references.push(reference),
        }
    }
    for reference in references {
        let Spilled::Reference {
            mapping,
            key,
            title,
            via,
        } = reference
        else {
            continue;
        };
        let authority = authorities.get(&(mapping, key)).cloned();
        match title {
            Title::Row(index) => {
                let order = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(2);
                let kept: Kept = (index, mapping, order, None, authority);
                chunks.push(budget, index, &kept)?;
            }
            Title::Key(title) => {
                let bytes = line(&(&title, mapping, via, authority))?;
                budget.spend(bytes.len())?;
                scratch
                    .append(title_bucket(&title), &bytes)
                    .map_err(io_error)?;
            }
        }
    }
    Ok(())
}

/// A junction row with the authority row it refers to, by title key.
type ByTitle = (
    String,
    usize,
    Option<(u64, Vec<String>)>,
    Option<(u64, Vec<String>)>,
);

/// Joins one title bucket: each junction row goes to the data row of its
/// title. A junction row whose title is not in the subject links nothing;
/// the rehearsal counts it as a dangling reference.
fn join_titles(
    scratch: &mut KeyScratch<'_>,
    number: usize,
    budget: &mut Budget,
    chunks: &mut Chunks,
) -> Result<(), String> {
    let mut titles = HashMap::new();
    for text in lines(&scratch.take(2 * BUCKETS + number).map_err(io_error)?) {
        let (identity, index): (String, usize) =
            serde_json::from_slice(text).map_err(|error| error.to_string())?;
        if titles.insert(identity, index).is_some() {
            return Err(format!(
                "subject row {} repeats the key of another title",
                index.saturating_add(2)
            ));
        }
    }
    for text in lines(&scratch.take(BUCKETS + number).map_err(io_error)?) {
        let (title, mapping, via, authority): ByTitle =
            serde_json::from_slice(text).map_err(|error| error.to_string())?;
        let (Some(&index), Some((order, _))) = (titles.get(&title), &via) else {
            continue;
        };
        let order = *order;
        chunks.push(budget, index, &(index, mapping, order, via, authority))?;
    }
    Ok(())
}

/// The lines one join gives, by chunk, until they are appended to their
/// chunk files.
#[derive(Default)]
struct Chunks(BTreeMap<usize, Vec<u8>>);

impl Chunks {
    fn push(
        &mut self,
        budget: &mut Budget,
        index: usize,
        kept: &impl Serialize,
    ) -> Result<(), String> {
        let bytes = line(kept)?;
        budget.spend(bytes.len())?;
        self.0
            .entry(index / PAGE_ROWS)
            .or_default()
            .extend_from_slice(&bytes);
        Ok(())
    }

    fn append(&mut self, directory: &Dir) -> Result<(), String> {
        let mut options = private_options();
        options.append(true).create(true);
        for (chunk, bytes) in std::mem::take(&mut self.0) {
            directory
                .open_with(chunk_name(chunk), &options)
                .and_then(|mut file| std::io::Write::write_all(&mut file, &bytes))
                .map_err(io_error)?;
        }
        Ok(())
    }
}

/// The link rows of one page, read from the index before the page is
/// projected.
pub(super) struct PageLinks {
    rows: HashMap<usize, Vec<LinkRow>>,
    too_many: BTreeSet<usize>,
    /// Titles with rows past the point where the page must end.
    later: BTreeSet<usize>,
}

impl PageLinks {
    /// The link rows of the title at 0-based data row `index`.
    pub(super) fn rows(&mut self, index: usize) -> LinkRows {
        if self.too_many.contains(&index) {
            LinkRows::TooMany
        } else if self.later.contains(&index) {
            LinkRows::Later
        } else {
            LinkRows::Rows(self.rows.remove(&index).unwrap_or_default())
        }
    }
}

/// Reads the link rows of the page that starts at 0-based data row
/// `committed`: one pass counts each title's rows, a second keeps those of
/// the titles in order until the next would pass [`PAGE_LINKS`].
/// # Errors
/// Refuses an index that cannot be read.
pub(super) fn page(batch: &Dir, committed: usize) -> Result<PageLinks, String> {
    let directory = open_private_dir(batch, DIRECTORY)?;
    let window = committed..committed.saturating_add(PAGE_ROWS);
    let chunks = committed / PAGE_ROWS..=window.end.saturating_sub(1) / PAGE_ROWS;
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for chunk in chunks.clone() {
        each_line(&directory, chunk, |text| {
            let (index, ..): (usize, IgnoredAny, IgnoredAny, IgnoredAny, IgnoredAny) =
                serde_json::from_slice(text).map_err(|error| error.to_string())?;
            if window.contains(&index) {
                *counts.entry(index).or_default() += 1;
            }
            Ok(())
        })?;
    }
    let mut links = PageLinks {
        rows: HashMap::new(),
        too_many: BTreeSet::new(),
        later: BTreeSet::new(),
    };
    // The first title with rows is always read; a title holds at most
    // MAX_TITLE_LINKS rows, far below PAGE_LINKS.
    let (mut total, mut ended) = (0_usize, false);
    let mut kept = BTreeSet::new();
    for (&index, &count) in &counts {
        if count > MAX_TITLE_LINKS {
            links.too_many.insert(index);
        } else if ended || (total > 0 && total.saturating_add(count) > PAGE_LINKS) {
            ended = true;
            links.later.insert(index);
        } else {
            total = total.saturating_add(count);
            kept.insert(index);
        }
    }
    let mut found: HashMap<usize, Vec<(usize, u64, LinkRow)>> = HashMap::new();
    for chunk in chunks {
        each_line(&directory, chunk, |text| {
            let (index, mapping, order, via, authority): Kept =
                serde_json::from_slice(text).map_err(|error| error.to_string())?;
            if kept.contains(&index) {
                let row = LinkRow {
                    mapping,
                    via,
                    authority,
                };
                found.entry(index).or_default().push((mapping, order, row));
            }
            Ok(())
        })?;
    }
    for (index, mut rows) in found {
        // Mapping order, then the order of the junction's rows.
        rows.sort_by_key(|&(mapping, order, _)| (mapping, order));
        links
            .rows
            .insert(index, rows.into_iter().map(|(.., row)| row).collect());
    }
    Ok(links)
}

/// Removes a batch's link index and every file in it.
pub(super) fn remove(batch: &Dir) -> Result<(), String> {
    remove_directory(batch, DIRECTORY)
}

/// Bytes held by a batch's link index, for the staging quota.
pub(super) fn size(batch: &Dir) -> Result<u64, String> {
    directory_size(batch, DIRECTORY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::import::recipe::{Engine, Recipe};
    use serde_json::{Value, json};

    fn columns(headers: &[&str]) -> Value {
        headers
            .iter()
            .enumerate()
            .map(|(index, header)| json!({"position": index + 1, "header": header}))
            .collect()
    }

    /// Titles (1), places (2) by the title's reference, authors (3) through
    /// a junction (4).
    fn recipe() -> Recipe {
        let document = json!({
            "recipe": "elzevir-import",
            "version": 3,
            "engine": serde_json::to_value(Engine::current()).unwrap(),
            "source": {"members": [
                {"sha256": "1".repeat(64), "reader": "columns-csv",
                 "columns": columns(&["id", "titulo", "local"]), "primary_key": [1],
                 "foreign_keys": [{"columns": [3], "member": 2, "key": [1]}]},
                {"sha256": "2".repeat(64), "reader": "columns-csv",
                 "columns": columns(&["id", "nome"]), "primary_key": [1]},
                {"sha256": "3".repeat(64), "reader": "columns-csv",
                 "columns": columns(&["id", "nome"]), "primary_key": [1]},
                {"sha256": "4".repeat(64), "reader": "columns-csv",
                 "columns": columns(&["obra", "autor"]),
                 "foreign_keys": [
                     {"columns": [1], "member": 1, "key": [1]},
                     {"columns": [2], "member": 3, "key": [1]}]}
            ]},
            "mapping": {
                "subject": 1,
                "columns": [
                    {"position": 1, "target": "ignore"},
                    {"position": 2, "target": "Work.title"},
                    {"position": 3, "target": "ignore"}
                ],
                "links": [
                    {"role": "contribution", "member": 3, "via": 4, "heading": 2,
                     "kind": "person"},
                    {"role": "place", "member": 2, "heading": 2}
                ]
            }
        });
        Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap()
    }

    fn table(header: &[&str], data: Vec<Vec<String>>) -> Vec<Result<Vec<String>, ()>> {
        std::iter::once(header.iter().map(|&text| text.to_owned()).collect())
            .chain(data)
            .map(Ok)
            .collect()
    }

    fn row(values: &[&str]) -> Vec<String> {
        values.iter().map(|&value| value.to_owned()).collect()
    }

    struct Source {
        titles: Vec<Vec<String>>,
        places: Vec<Vec<String>>,
        authors: Vec<Vec<String>>,
        junction: Vec<Vec<String>>,
    }

    impl Source {
        fn small() -> Self {
            Self {
                titles: vec![
                    row(&["1", "Dom Casmurro", "rj"]),
                    row(&["2", "Iracema", ""]),
                    row(&["3", "Sem lugar", "sp"]),
                ],
                places: vec![row(&["rj", "Rio de Janeiro"])],
                authors: vec![
                    row(&["7", "Assis, Machado de"]),
                    row(&["8", "Alencar, José de"]),
                    row(&["8", "Repetido"]),
                ],
                junction: vec![
                    row(&["2", "8"]),
                    row(&["1", "7"]),
                    row(&["1", "9"]),
                    row(&["4", "7"]),
                    row(&["1", ""]),
                ],
            }
        }

        fn rows(&self, number: usize) -> Result<Vec<Result<Vec<String>, ()>>, String> {
            Ok(match number {
                1 => table(&["id", "titulo", "local"], self.titles.clone()),
                2 => table(&["id", "nome"], self.places.clone()),
                3 => table(&["id", "nome"], self.authors.clone()),
                4 => table(&["obra", "autor"], self.junction.clone()),
                _ => return Err("no such member".into()),
            })
        }
    }

    fn batch() -> (tempfile::TempDir, Dir) {
        let temp = tempfile::tempdir().unwrap();
        let dir = Dir::open_ambient_dir(temp.path(), cap_std::ambient_authority()).unwrap();
        (temp, dir)
    }

    fn rows_of(page: &mut PageLinks, index: usize) -> Vec<LinkRow> {
        let LinkRows::Rows(rows) = page.rows(index) else {
            panic!("expected the link rows of data row {index}");
        };
        rows
    }

    fn link(
        mapping: usize,
        via: Option<(u64, &[&str])>,
        authority: Option<(u64, &[&str])>,
    ) -> LinkRow {
        LinkRow {
            mapping,
            via: via.map(|(number, cells)| (number, row(cells))),
            authority: authority.map(|(number, cells)| (number, row(cells))),
        }
    }

    #[test]
    fn junction_and_reference_rows_are_grouped_by_title_and_kept_with_the_batch() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let members = &plan.source.members;
        let source = Source::small();
        let (_temp, dir) = batch();
        assert!(!current(&dir, &projector, members).unwrap());
        build(&dir, u64::MAX, &projector, members, |number| {
            source.rows(number)
        })
        .unwrap();
        assert!(current(&dir, &projector, members).unwrap());
        assert!(size(&dir).unwrap() > 0);
        let mut page = page(&dir, 0).unwrap();
        assert_eq!(
            rows_of(&mut page, 0),
            [
                // Junction order, then the place; an authority key that
                // matches no row is kept for the projection to refuse.
                link(
                    0,
                    Some((3, &["1", "7"])),
                    Some((2, &["7", "Assis, Machado de"]))
                ),
                link(0, Some((4, &["1", "9"])), None),
                link(1, None, Some((2, &["rj", "Rio de Janeiro"]))),
            ]
        );
        // The first row of a repeated authority key stands for it.
        assert_eq!(
            rows_of(&mut page, 1),
            [link(
                0,
                Some((2, &["2", "8"])),
                Some((3, &["8", "Alencar, José de"]))
            )]
        );
        // A reference to no row is kept for the projection to refuse.
        assert_eq!(rows_of(&mut page, 2), [link(1, None, None)]);
        remove(&dir).unwrap();
        assert_eq!(size(&dir).unwrap(), 0);
        assert!(!current(&dir, &projector, members).unwrap());
    }

    #[test]
    fn another_member_digest_rebuilds_the_index() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let source = Source::small();
        let (_temp, dir) = batch();
        build(&dir, u64::MAX, &projector, &plan.source.members, |number| {
            source.rows(number)
        })
        .unwrap();
        let mut changed = plan.source.members.clone();
        changed[3].sha256 = "5".repeat(64);
        assert!(!current(&dir, &projector, &changed).unwrap());
    }

    #[test]
    fn a_page_reads_titles_until_the_next_would_pass_the_page_links() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let titles = PAGE_LINKS / MAX_TITLE_LINKS + 2;
        let mut source = Source::small();
        source.titles = (1..=titles)
            .map(|id| row(&[&id.to_string(), "Título", ""]))
            .collect();
        source.authors = vec![row(&["7", "Assis, Machado de"])];
        source.junction = (1..=titles)
            .flat_map(|id| {
                let count = if id == 1 {
                    MAX_TITLE_LINKS + 1
                } else {
                    MAX_TITLE_LINKS
                };
                std::iter::repeat_n(row(&[&id.to_string(), "7"]), count)
            })
            .collect();
        let (_temp, dir) = batch();
        build(&dir, u64::MAX, &projector, &plan.source.members, |number| {
            source.rows(number)
        })
        .unwrap();
        let mut page = page(&dir, 0).unwrap();
        assert_eq!(page.rows(0), LinkRows::TooMany);
        let read = PAGE_LINKS / MAX_TITLE_LINKS;
        assert_eq!(rows_of(&mut page, read).len(), MAX_TITLE_LINKS);
        assert_eq!(page.rows(read + 1), LinkRows::Later);
        let mut next = super::page(&dir, read + 1).unwrap();
        assert_eq!(rows_of(&mut next, read + 1).len(), MAX_TITLE_LINKS);
    }

    #[test]
    fn repeated_title_keys_other_headers_and_a_spent_budget_refuse_the_index() {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let members = &plan.source.members;
        let (_temp, dir) = batch();
        let mut repeated = Source::small();
        repeated.titles.push(row(&["1", "De novo", ""]));
        let twice = build(&dir, u64::MAX, &projector, members, |n| repeated.rows(n));
        assert!(twice.unwrap_err().contains("subject row 5"));
        let source = Source::small();
        let header = build(&dir, u64::MAX, &projector, members, |number| {
            let mut rows = source.rows(number)?;
            if number == 3 {
                rows[0] = Ok(row(&["id", "outro"]));
            }
            Ok(rows)
        });
        assert!(header.unwrap_err().contains("member 3"));
        let spent = build(&dir, 16, &projector, members, |n| source.rows(n));
        assert!(spent.unwrap_err().contains("budget"));
        // A failed build leaves no index to reuse.
        assert!(!current(&dir, &projector, members).unwrap());
    }
}
