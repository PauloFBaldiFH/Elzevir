// SPDX-License-Identifier: GPL-3.0-or-later
//! Release the institution mutation lock while scanning private, immutable ranges.
use super::{
    Batch, Batches, CANCEL_READ, HashInput, MANIFEST, READER_LOCK, RECIPE, RECIPE_NEXT,
    RELATION_LOCK, SOURCE, State, create_file, io_error, item_index, link_index, load_json,
    lock_file, read_file, remove_if_present, row_index, scratch, source_set, sync_dir,
    whole_review,
};
use cap_std::fs::Dir;
use elzevir_app::import::batches::{
    CatalogProposal, InspectedMember, PatronProposalNotes, PatronRecipeReview, ProposeRequest,
    RecipeReview, RelationPreview, SourceMember, SourceReview, SourceSet,
};
use elzevir_app::import::declared_keys::MemberReference;
use elzevir_app::import::evidence::keys::pass;
use elzevir_app::import::inspection;
use elzevir_app::import::recipe::confirm::{PART_ROWS, SaidRow};
use elzevir_app::import::recipe::convert::Staged;
use elzevir_app::import::recipe::link_values::LinkRows;
use elzevir_app::import::recipe::patron_rows::{PatronProjector, PatronRow, ProjectedPatron};
use elzevir_app::import::recipe::patron_write::PAGE_ROWS;
use elzevir_app::import::recipe::project::{
    Copies, LeftOutItems, ProjectedRow, ProjectionError, Projector, Window,
};
use elzevir_app::import::recipe::propose::{Declared, propose_declared};
use elzevir_app::import::recipe::propose_patrons::propose_patrons;
use elzevir_app::import::recipe::ready::{self, Known};
use elzevir_app::import::recipe::whole::{Decided, Gather, Whole};
use elzevir_app::import::recipe::write::WriteRequest;
use elzevir_app::import::recipe::{
    Document, Engine, PatronRecipe, Reader, Recipe as ImportRecipe, RecipeError, rehearse,
};
use elzevir_app::import::relations::{self, Selection};
use elzevir_app::import::table::{Delimiter, Encoding, TableError, TableReader};
use elzevir_app::import_detection::{ImportFormat, MAX_DETECTION_BYTES, table_delimiter};
use sha2::Digest;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Take};

// Fields drop in declaration order. Cleanup may remove the directory as soon
// as the reader releases the lock, including on an early return.
struct ReviewFiles {
    directory: Dir,
    _reader: File,
}

impl ReviewFiles {
    fn open(directory: Dir) -> Result<Self, String> {
        let reader = lock_file(&directory, READER_LOCK)?;
        Ok(Self {
            directory,
            _reader: reader,
        })
    }
}

struct ActiveSource<'a> {
    directory: &'a Dir,
    file: File,
    until_check: usize,
}

impl<'a> ActiveSource<'a> {
    fn open(directory: &'a Dir, offset: u64) -> Result<Self, String> {
        let mut file = read_file(directory, SOURCE)?;
        file.seek(SeekFrom::Start(offset)).map_err(io_error)?;
        Ok(Self {
            directory,
            file,
            until_check: 0,
        })
    }
}

impl Read for ActiveSource<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.until_check == 0 {
            if self.directory.try_exists(CANCEL_READ)? {
                return Err(io::Error::other("source set cancelled"));
            }
            self.until_check = 1024 * 1024;
        }
        let len = out.len().min(self.until_check);
        let n = self.file.read(out.split_at_mut(len).0)?;
        self.until_check = self.until_check.saturating_sub(n);
        Ok(n)
    }
}

pub(super) struct MemberBytes<'a> {
    source: HashInput<Take<ActiveSource<'a>>>,
    expected: &'a str,
}

impl Read for MemberBytes<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = self.source.read(out)?;
        if count == 0
            && !out.is_empty()
            && (self.source.input.limit() != 0
                || format!("{:x}", self.source.hash.clone().finalize()) != self.expected)
        {
            return Err(io::Error::other("source member changed during analysis"));
        }
        Ok(count)
    }
}

pub(super) fn member_bytes<'a>(
    directory: &'a Dir,
    sources: &'a SourceSet,
    position: usize,
) -> Result<BufReader<MemberBytes<'a>>, String> {
    let member = position
        .checked_sub(1)
        .and_then(|i| sources.members.get(i))
        .filter(|m| m.position == position)
        .ok_or("unknown source member")?;
    checked_bytes(directory, member.offset, member.bytes, &member.sha256)
}

/// `bytes` bytes of the source from `offset`, whose digest is checked where
/// they end.
fn checked_bytes<'a>(
    directory: &'a Dir,
    offset: u64,
    bytes: u64,
    expected: &'a str,
) -> Result<BufReader<MemberBytes<'a>>, String> {
    let reader = ActiveSource::open(directory, offset)?;
    Ok(BufReader::new(MemberBytes {
        source: HashInput::new(reader.take(bytes)),
        expected,
    }))
}

fn unique_member<'a>(sources: &'a SourceSet, digest: &str) -> Result<&'a SourceMember, String> {
    let mut candidates = sources.members.iter().filter(|m| m.sha256 == digest);
    let member = candidates.next().ok_or("selected digest absent")?;
    if candidates.next().is_some() {
        return Err("ambiguous source digest".into());
    }
    Ok(member)
}

pub(crate) struct RegistrationMembers<'a> {
    directory: &'a Dir,
    sources: &'a SourceSet,
}

impl RegistrationMembers<'_> {
    pub(crate) fn open(&self, digest: &str) -> Result<impl io::BufRead + '_, String> {
        let member = unique_member(self.sources, digest)?;
        member_bytes(self.directory, self.sources, member.position)
    }

    pub(crate) fn catalog(&self, digest: &str) -> Result<Vec<u8>, String> {
        let member = unique_member(self.sources, digest)?;
        if member.bytes > elzevir_app::import::joint_catalog::MAX_BYTES as u64 {
            return Err("joint catalog byte limit exceeded".into());
        }
        let mut bytes = Vec::new();
        member_bytes(self.directory, self.sources, member.position)?
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        Ok(bytes)
    }
}

impl Batches {
    pub(crate) fn mixed_review(
        self,
        batch: Batch,
        digest: &str,
        plan: &elzevir_app::import::mixed::Plan,
        classes: &[elzevir_app::import::mixed::Class],
        movements: bool,
    ) -> Result<Box<SourceReview<elzevir_app::import::batches::MixedMember>>, String> {
        self.review_sources(batch, |directory, sources| {
            let dependencies =
                elzevir_app::import::mixed::review_set(digest, plan, classes, movements, |sha| {
                    let position = unique_member(sources, sha)?.position;
                    member_bytes(directory, sources, position)
                })?;
            Ok(elzevir_app::import::batches::MixedMember {
                member_sha256: digest.to_owned(),
                dependencies,
            })
        })
    }

    pub(crate) fn stop_source_review(&self, batch: &Batch) -> Result<(), String> {
        if batch.is_source_set() {
            let dir = self.batch_dir(&batch.id)?;
            if dir.try_exists(READER_LOCK).map_err(io_error)? {
                if !dir.try_exists(CANCEL_READ).map_err(io_error)? {
                    create_file(&dir, CANCEL_READ)?;
                }
                // No new review may start while the caller owns the mutation lock.
                read_file(&dir, READER_LOCK)?.lock().map_err(io_error)?;
            }
        }
        Ok(())
    }

    pub(crate) fn relations(
        self,
        batch: Batch,
        selection: Selection,
        from: u64,
    ) -> Result<Box<RelationPreview>, String> {
        self.review_sources(batch, |directory, sources| {
            let digests: Vec<_> = sources.members.iter().map(|m| m.sha256.as_str()).collect();
            relations::analyze(&digests, selection, from, |pos| {
                member_bytes(directory, sources, pos)
            })
        })
    }

    pub(crate) fn inspect(
        self,
        batch: Batch,
        digest: &str,
        request: inspection::Request,
    ) -> Result<Box<SourceReview<InspectedMember>>, String> {
        let (id, revision, manifest) = (batch.id.clone(), batch.revision, batch.sha256.clone());
        let limit = self.spill_limit()?;
        self.review_sources(batch, |directory, sources| {
            let member = unique_member(sources, digest)?;
            let mut scratch = scratch::KeyScratch::create(directory)?;
            Ok(InspectedMember {
                member_sha256: member.sha256.clone(),
                member: member.position,
                inventory: request.read_set_with(
                    member.position,
                    sources.members.len(),
                    inspection::Scope {
                        batch: &id,
                        revision,
                        manifest_sha256: &manifest,
                        origin: &sources.origin,
                    },
                    inspection::Spill {
                        scratch: &mut scratch,
                        limit,
                    },
                    |pos| member_bytes(directory, sources, pos),
                )?,
            })
        })
    }

    /// Rehearses an import recipe against this source set. Each recipe
    /// member is found by digest, exactly once, and decoded with the reader
    /// the recipe names; nothing is written.
    /// Checks and rehearses a recipe, then keeps its canonical bytes in the
    /// batch directory in place of the one rehearsed before.
    pub(crate) fn rehearse_recipe(
        self,
        batch: Batch,
        recipe: ImportRecipe,
    ) -> Result<Box<SourceReview<RecipeReview>>, String> {
        let canonical = recipe.canonical().map_err(|error| error.to_string())?;
        self.recipe_room(&batch, &canonical)?;
        self.review_sources(batch, |directory, sources| {
            let rehearsal = rehearse_members(&recipe, directory, sources)?;
            let offerable = rehearsal.offerable();
            // The analysis lock is held here, so two rehearsals never write at once.
            store_recipe(directory, &canonical)?;
            Ok(RecipeReview {
                recipe,
                rehearsal,
                offerable,
            })
        })
    }

    /// Proposes a patron draft for a set captured for patrons, rehearses it
    /// and keeps it in place of the recipe rehearsed before (spec
    /// `import-recipe.md`, "Writing patrons", point 13).
    pub(crate) fn propose_patron_recipe(
        self,
        batch: Batch,
    ) -> Result<Box<SourceReview<PatronRecipeReview>>, String> {
        let room = self.recipe_bytes_left(&batch)?;
        self.review_sources(batch, |directory, sources| {
            let tables = patron_tables(directory, sources)?;
            let staged: Vec<Staged<'_>> = tables
                .iter()
                .map(|table| Staged {
                    sha256: &table.sha256,
                    reader: Reader::for_delimiter(table.delimiter),
                    header: &table.header,
                })
                .collect();
            let proposal = propose_patrons(&staged, |number: usize| {
                let table = number
                    .checked_sub(1)
                    .and_then(|index| tables.get(index))
                    .ok_or("unknown recipe member")?;
                table_rows(directory, sources, table.position, table.delimiter)
            })
            .map_err(|error| error.to_string())?;
            let recipe = proposal.recipe;
            let canonical = recipe.canonical().map_err(|error| error.to_string())?;
            fits(&canonical, room)?;
            let rehearsal = rehearse_patron_member(&recipe, directory, sources)?;
            let offerable = rehearsal.offerable();
            // The analysis lock is held here, so two rehearsals never write at once.
            store_recipe(directory, &canonical)?;
            Ok(PatronRecipeReview {
                recipe,
                rehearsal,
                offerable,
                proposal: Some(PatronProposalNotes {
                    proposed: proposal.proposed,
                    primary_candidates: proposal.primary_candidates,
                }),
            })
        })
    }

    /// Proposes a catalog draft: key discovery on every delimited member,
    /// then the proposal and the operator's choices among alternatives
    /// (spec `import-recipe.md`, "Proposing and editing" and "Choosing among
    /// alternatives"). Nothing is stored or rehearsed.
    pub(crate) fn propose_recipe(
        self,
        batch: Batch,
        request: &ProposeRequest,
    ) -> Result<Box<SourceReview<CatalogProposal>>, String> {
        let limit = self.spill_limit()?;
        self.review_sources(batch, |directory, sources| {
            let tables = patron_tables(directory, sources)?;
            let rows = |number: usize| {
                let table = number
                    .checked_sub(1)
                    .and_then(|index| tables.get(index))
                    .ok_or("unknown proposal member")?;
                table_rows(directory, sources, table.position, table.delimiter)
            };
            let mut inventories = Vec::with_capacity(tables.len());
            // One table has no other to be compared with.
            let compared = if tables.len() > 1 { tables.len() } else { 0 };
            for child in 1..=compared {
                let mut scratch = scratch::KeyScratch::create(directory)?;
                let inventory = pass::analyze(child, tables.len(), rows, &mut scratch, limit)
                    .map_err(|error| error.to_string())?;
                inventories.push(inventory);
            }
            let staged: Vec<Staged<'_>> = tables
                .iter()
                .map(|table| Staged {
                    sha256: &table.sha256,
                    reader: Reader::for_delimiter(table.delimiter),
                    header: &table.header,
                })
                .collect();
            let declared = declared_keys(sources, &tables);
            let headers: Vec<&[String]> = tables.iter().map(|t| t.header.as_slice()).collect();
            let found = ready::known(&headers);
            let subject = request
                .subject
                .or(found.map(|(_, titles)| titles))
                .unwrap_or(1);
            // Another table was asked for: its columns are not the known ones.
            let known = found
                .filter(|&(_, titles)| titles == subject)
                .map(|(system, _)| system);
            let mut proposal = propose_declared(&staged, &inventories, &declared, subject)
                .map_err(|error| error.to_string())?;
            for choice in &request.choices {
                proposal.choose(choice).map_err(|error| error.to_string())?;
            }
            if known == Some(Known::BibliotecaFacil) {
                ready::biblioteca_facil(&mut proposal.recipe, request.copies.as_ref());
                proposal
                    .recipe
                    .validate()
                    .map_err(|error| error.to_string())?;
            }
            Ok(CatalogProposal {
                positions: tables.iter().map(|table| table.position).collect(),
                proposal,
                known,
            })
        })
    }

    /// Reads the window of a complete recipe's subject member that starts at
    /// `committed`. The first window reads the whole set, rehearses the
    /// recipe, refuses one that is not offerable and keeps where each page
    /// starts beside the batch; a later one reads its own page alone.
    /// A recipe whose Items are in a member of their own reads each title's
    /// copies from the index beside the batch, built first when it is
    /// missing or was built from another recipe or member (spec
    /// `import-recipe.md`, Writing items, point 5). A recipe with N:1 or
    /// N:N links reads each title's link rows from the link index, kept the
    /// same way (Writing links, point 7).
    pub(crate) fn recipe_window(
        self,
        batch: Batch,
        projector: &Projector<'_>,
        recipe: &ImportRecipe,
        committed: usize,
    ) -> Result<Box<SourceReview<Window>>, String> {
        let limit = self.spill_limit()?;
        let set_sha256 = batch.sha256.clone();
        self.review_unread(batch, |directory, sources| {
            RecipePages::open(
                (directory, sources, &set_sha256),
                (projector, recipe),
                limit,
                committed,
            )?
            .window(committed)
        })
    }

    /// Goes through every page a recipe has still to write (ADR 0048, item
    /// 1): `decide` says what the writer would do to each one. The sum and
    /// the listed rows are kept beside the batch under `asked`, in place of
    /// the review before, and the sum is returned with its digest.
    pub(crate) fn recipe_whole(
        self,
        batch: Batch,
        projector: &Projector<'_>,
        committed: usize,
        (asked, request): (&str, &WriteRequest),
        mut decide: impl FnMut(&Window) -> Result<Decided, String>,
    ) -> Result<Box<SourceReview<(Whole, String)>>, String> {
        let limit = self.spill_limit()?;
        let set_sha256 = batch.sha256.clone();
        let revision = batch.revision;
        self.review_unread(batch, |directory, sources| {
            let mut kept = whole_review::Writer::create(directory, limit)?;
            let indexed = index_sizes(directory)?;
            let pages = RecipePages::open(
                (directory, sources, &set_sha256),
                (projector, &request.recipe),
                limit,
                committed,
            )?;
            // An index built now takes its room from the review.
            kept.spend(index_sizes(directory)?.saturating_sub(indexed))?;
            let mut gather = Gather::new(committed, pages.index.rows);
            let mut next = committed;
            while next < pages.index.rows {
                let window = pages.window(next)?;
                if window.end <= next {
                    return Err("a page of the recipe has no row".into());
                }
                next = window.end;
                let page = decide(&window)?;
                kept.say(&window.rows, &page)?;
                let lists = gather
                    .add(&window.rows, page)
                    .map_err(|error| error.to_string())?;
                kept.add(&lists)?;
                kept.went(next - committed, pages.index.rows - committed)?;
            }
            let (whole, digest) = gather.finish().ok_or("the recipe has no row to review")?;
            kept.finish((asked, revision, request), whole, digest)
        })
    }

    /// Goes through the rows after `committed` in small parts, each with what
    /// the review that answers `asked` said of it (ADR 0048, item 6). That
    /// review began after `first` rows. `write` says whether to go on.
    pub(crate) fn recipe_parts(
        self,
        batch: Batch,
        (projector, request): (&Projector<'_>, &WriteRequest),
        (asked, first, committed): (&str, usize, usize),
        mut write: impl FnMut(Part) -> Result<bool, String>,
    ) -> Result<(), String> {
        let limit = self.spill_limit()?;
        let set_sha256 = batch.sha256.clone();
        self.review_unread(batch, |directory, sources| {
            if committed < first {
                return Err("the import began after this row".into());
            }
            // Data row 0 is logical row 2.
            let from = u64::try_from(committed)
                .unwrap_or(u64::MAX)
                .saturating_add(2);
            let mut said = whole_review::said(directory, asked, from)?;
            let pages = RecipePages::open(
                (directory, sources, &set_sha256),
                (projector, &request.recipe),
                limit,
                committed,
            )?;
            let mut next = committed;
            while next < pages.index.rows {
                let mut window = pages.window(next)?;
                // A window whose rows are all left out is a part without any.
                while next < window.end {
                    let size = window.rows.len().min(PART_ROWS);
                    let rows: Vec<_> = window.rows.drain(..size).collect();
                    let said = said_of(&rows, &mut said)?;
                    // It goes up to the next row that writes something, so
                    // the rows left out between them are gone through.
                    let end = window
                        .rows
                        .first()
                        .and_then(|row| usize::try_from(row.row).ok()?.checked_sub(2))
                        .unwrap_or(window.end);
                    let part = Part {
                        committed: next,
                        end,
                        total: pages.index.rows,
                        rows,
                        said,
                    };
                    if end <= next {
                        return Err("a part of the import has no row".into());
                    }
                    next = end;
                    if !write(part)? {
                        return Ok(());
                    }
                }
            }
            Ok(())
        })
        .map(|_| ())
    }

    /// What the last review of everything was asked, or how far it is.
    pub(crate) fn last_whole(&self, batch: &Batch) -> Result<whole_review::Last, String> {
        whole_review::last(&self.batch_dir(&batch.id)?)
    }

    /// The kept answer to `asked`, showing the listed rows after `from`.
    pub(crate) fn kept_whole(
        &self,
        batch: &Batch,
        asked: &str,
        from: u64,
    ) -> Result<Option<(Whole, String)>, String> {
        whole_review::load(&self.batch_dir(&batch.id)?, asked, from)
    }

    /// Checks and rehearses a recipe for a set captured for patrons (spec
    /// `import-recipe.md`, "Writing patrons", point 5), then keeps its
    /// canonical bytes in place of the recipe rehearsed before.
    pub(crate) fn rehearse_patron_recipe(
        self,
        batch: Batch,
        recipe: PatronRecipe,
    ) -> Result<Box<SourceReview<PatronRecipeReview>>, String> {
        let canonical = recipe.canonical().map_err(|error| error.to_string())?;
        self.recipe_room(&batch, &canonical)?;
        self.review_sources(batch, |directory, sources| {
            let rehearsal = rehearse_patron_member(&recipe, directory, sources)?;
            let offerable = rehearsal.offerable();
            // The analysis lock is held here, so two rehearsals never write at once.
            store_recipe(directory, &canonical)?;
            Ok(PatronRecipeReview {
                recipe,
                rehearsal,
                offerable,
                proposal: None,
            })
        })
    }

    /// Reads the page of a complete recipe's patron member that starts after
    /// `committed` rows ("Writing patrons", point 7). As with
    /// [`Self::recipe_window`], only the first page reads the whole set and
    /// rehearses the recipe.
    pub(crate) fn patron_window(
        self,
        batch: Batch,
        document: &Document,
        committed: usize,
    ) -> Result<Box<SourceReview<PatronWindow>>, String> {
        let not_offerable = || "the recipe is not offerable for writing".to_owned();
        let limit = self.spill_limit()?;
        let set_sha256 = batch.sha256.clone();
        let (mapping, members, engine, recipe_sha256) = match document {
            Document::Patrons(recipe) => (
                &recipe.mapping.patrons,
                &recipe.source.members,
                &recipe.engine,
                recipe.recipe_sha256(),
            ),
            Document::Catalog(recipe) => (
                recipe.mapping.patrons.as_ref().ok_or_else(not_offerable)?,
                &recipe.source.members,
                &recipe.engine,
                recipe.recipe_sha256(),
            ),
        };
        let recipe_sha256 = recipe_sha256.map_err(|error| error.to_string())?;
        self.review_unread(batch, |directory, sources| {
            let member = mapping
                .member
                .checked_sub(1)
                .and_then(|index| members.get(index))
                .ok_or("the recipe names a member it does not have")?;
            let subject = RecipeRows::new(sources, (&set_sha256, &recipe_sha256, engine), member)?;
            let index = subject.index(directory, row_index::PATRONS, limit, || {
                source_set::verify(sources, ActiveSource::open(directory, 0)?)?;
                let (offerable, catalog_rows) = match document {
                    Document::Patrons(recipe) => {
                        let rehearsal = rehearse_patron_member(recipe, directory, sources)?;
                        (rehearsal.offerable(), None)
                    }
                    Document::Catalog(recipe) => {
                        let rehearsal = rehearse_members(recipe, directory, sources)?;
                        let rows = rehearsal.valid
                            + rehearsal.invalid
                            + rehearsal.blank
                            + rehearsal.left_out;
                        (rehearsal.offerable(), usize::try_from(rows).ok())
                    }
                };
                if offerable {
                    Ok(catalog_rows)
                } else {
                    Err(not_offerable())
                }
            })?;
            let projector = PatronProjector::new(mapping, member).ok_or_else(not_offerable)?;
            let total = index.rows;
            let end = total.min(committed.saturating_add(PAGE_ROWS));
            let mut window = PatronWindow {
                rows: Vec::new(),
                blank: 0,
                committed,
                end,
                total,
                catalog_total: index.catalog_rows,
            };
            let (first, rows) = subject.page(directory, &index, committed)?;
            // Row 1 is the header; data row n is logical row n + 1.
            for (cells, index) in rows.zip(first..) {
                let cells = cells.map_err(|error| error.to_string())?;
                if index < committed || index >= end {
                    // Read to its end, where the block's digest is checked.
                    continue;
                }
                let row = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(2);
                match projector.project(row, &cells) {
                    PatronRow::Blank => window.blank += 1,
                    PatronRow::Patron(patron) => window.rows.push(*patron),
                    PatronRow::Refused(_) => return Err(not_offerable()),
                }
            }
            Ok(window)
        })
    }

    /// Refuses a recipe whose canonical bytes do not fit the import quota;
    /// the recipe stored before is replaced, so its bytes count as free.
    fn recipe_room(&self, batch: &Batch, canonical: &[u8]) -> Result<(), String> {
        fits(canonical, self.recipe_bytes_left(batch)?)
    }

    /// Bytes a recipe may take in `batch`: the free quota and the recipe
    /// stored before, which a new one replaces.
    fn recipe_bytes_left(&self, batch: &Batch) -> Result<u64, String> {
        let dir = self.batch_dir(&batch.id)?;
        let held = match dir.metadata(RECIPE) {
            Ok(meta) => meta.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
            Err(error) => return Err(io_error(error)),
        };
        Ok(self.available(&dir)?.saturating_add(held))
    }

    pub(crate) fn review_registration_members<T>(
        self,
        batch: Batch,
        analyze: impl FnOnce(RegistrationMembers<'_>) -> Result<T, String>,
    ) -> Result<Box<SourceReview<T>>, String> {
        self.review_sources(batch, |directory, sources| {
            analyze(RegistrationMembers { directory, sources })
        })
    }

    pub(crate) fn review_member<T>(
        self,
        batch: Batch,
        digest: &str,
        analyze: impl FnOnce(&SourceMember, &mut dyn io::BufRead) -> Result<T, String>,
    ) -> Result<Box<SourceReview<T>>, String> {
        self.review_sources(batch, |directory, sources| {
            let member = unique_member(sources, digest)?;
            analyze(
                member,
                &mut member_bytes(directory, sources, member.position)?,
            )
        })
    }

    /// Canonical bytes of the recipe last rehearsed against `batch`, if any.
    pub(crate) fn stored_recipe(&self, batch: &Batch) -> Result<Option<Vec<u8>>, String> {
        let dir = self.batch_dir(&batch.id)?;
        if !dir.try_exists(RECIPE).map_err(io_error)? {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        read_file(&dir, RECIPE)?
            .take(elzevir_app::import::recipe::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        // A file changed outside Elzevir is refused rather than offered.
        let canonical = match Document::parse(&bytes).map_err(|error| error.to_string())? {
            Document::Catalog(recipe) => recipe.canonical(),
            Document::Patrons(recipe) => recipe.canonical(),
        };
        if canonical.map_err(|error| error.to_string())? != bytes {
            return Err("stored recipe is not canonical".into());
        }
        Ok(Some(bytes))
    }

    /// Analyzes a set whose bytes are first all read and checked.
    pub(super) fn review_sources<T>(
        self,
        batch: Batch,
        analyze: impl FnOnce(&Dir, &SourceSet) -> Result<T, String>,
    ) -> Result<Box<SourceReview<T>>, String> {
        self.review_unread(batch, |directory, sources| {
            source_set::verify(sources, ActiveSource::open(directory, 0)?)?;
            analyze(directory, sources)
        })
    }

    /// As [`Self::review_sources`], for an analysis that checks by itself
    /// the bytes it reads.
    fn review_unread<T>(
        self,
        mut batch: Batch,
        analyze: impl FnOnce(&Dir, &SourceSet) -> Result<T, String>,
    ) -> Result<Box<SourceReview<T>>, String> {
        if batch.state != State::Review {
            return Err("reviewable source set required".into());
        }
        let sources = batch.sources.take().ok_or("expected a source set")?;
        if source_set::stamp(&sources)? != batch.sha256 {
            return Err("source set manifest changed".into());
        }
        let _analysis_lock = lock_file(&self.data, RELATION_LOCK)?;
        let files = ReviewFiles::open(self.batch_dir(&batch.id)?)?;
        let directory = &files.directory;
        drop(self); // An operator can cancel or manage other batches during a large scan.
        let report = analyze(directory, &sources)?;
        let current: Batch = load_json(read_file(directory, MANIFEST)?)?;
        if directory.try_exists(CANCEL_READ).map_err(io_error)?
            || current.id != batch.id
            || current.operator != batch.operator
            || current.institution != batch.institution
            || current.revision != batch.revision
            || current.state != State::Review
            || current.sha256 != batch.sha256
            || current
                .sources
                .as_ref()
                .map(source_set::stamp)
                .transpose()?
                .as_ref()
                != Some(&batch.sha256)
        {
            return Err("source set changed during relation review".into());
        }
        Ok(Box::new(SourceReview {
            batch: batch.id,
            revision: batch.revision,
            manifest_sha256: batch.sha256,
            sources,
            report,
        }))
    }
}

fn store_recipe(directory: &Dir, canonical: &[u8]) -> Result<(), String> {
    remove_if_present(directory, RECIPE_NEXT)?;
    let mut file = create_file(directory, RECIPE_NEXT)?;
    io::Write::write_all(&mut file, canonical)
        .and_then(|()| file.sync_all())
        .map_err(io_error)?;
    drop(file);
    directory
        .rename(RECIPE_NEXT, directory, RECIPE)
        .map_err(io_error)?;
    sync_dir(directory)
}

/// Rehearses `recipe` against the members of `sources`, each found by
/// digest exactly once and decoded with the reader the recipe names.
fn rehearse_members(
    recipe: &ImportRecipe,
    directory: &Dir,
    sources: &SourceSet,
) -> Result<rehearse::Rehearsal, String> {
    recipe.validate().map_err(|error| error.to_string())?;
    if recipe.engine != Engine::current() {
        return Err(RecipeError::Engine.to_string());
    }
    let positions = recipe
        .source
        .members
        .iter()
        .enumerate()
        .map(|(index, member)| {
            let number = index + 1;
            let mut found = sources.members.iter().filter(|m| m.sha256 == member.sha256);
            match (found.next(), found.next()) {
                (Some(found), None) => Ok((found.position, member.reader.delimiter())),
                (None, _) => Err(RecipeError::MissingMember { member: number }),
                (Some(_), Some(_)) => Err(RecipeError::AmbiguousMember { member: number }),
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let rehearsal = rehearse::rehearse(recipe, |number| {
        let (position, delimiter) = number
            .checked_sub(1)
            .and_then(|index| positions.get(index))
            .copied()
            .ok_or("unknown recipe member")?;
        let bytes = member_bytes(directory, sources, position)?;
        let rows = TableReader::new(bytes, delimiter, Encoding::Utf8)
            .map_err(|error| error.to_string())?;
        Ok::<_, String>(rows.map(|row| row.map(|row| row.cells)))
    })
    .map_err(|error| error.to_string())?;
    Ok(rehearsal)
}

/// One page of a recipe's patron member, read from the staged member.
pub(crate) struct PatronWindow {
    /// The page's rows that describe a patron.
    pub(crate) rows: Vec<ProjectedPatron>,
    /// The page's blank rows.
    pub(crate) blank: u64,
    /// Data rows written before this page.
    pub(crate) committed: usize,
    /// Exclusive end of the page, in data rows.
    pub(crate) end: usize,
    /// Data rows of the patron member.
    pub(crate) total: usize,
    /// On a mixed set, data rows of the catalog subject, which are written
    /// first ("Writing patrons", point 9).
    pub(crate) catalog_total: Option<usize>,
}

/// Rehearses a patron-set recipe against its patron member.
fn rehearse_patron_member(
    recipe: &PatronRecipe,
    directory: &Dir,
    sources: &SourceSet,
) -> Result<rehearse::PatronRehearsal, String> {
    if recipe.engine != Engine::current() {
        return Err(RecipeError::Engine.to_string());
    }
    rehearse::rehearse_patrons(recipe, |number| {
        let member = number
            .checked_sub(1)
            .and_then(|index| recipe.source.members.get(index))
            .ok_or("unknown recipe member")?;
        member_rows(directory, sources, member)
    })
    .map_err(|error| error.to_string())
}

/// Refuses a recipe whose canonical bytes take more than `room`.
fn fits(canonical: &[u8], room: u64) -> Result<(), String> {
    if canonical.len() as u64 > room {
        return Err("recipe exceeds the available import quota".into());
    }
    Ok(())
}

/// The keys that the dump of `sources` declares for each of `tables`, in
/// their numbering. A key of a table that takes no part is left out.
fn declared_keys(sources: &SourceSet, tables: &[PatronTable]) -> Vec<Declared> {
    let member = |position| sources.members.iter().find(|m| m.position == position);
    // A copy of an earlier member stands for it, column by column.
    let number = |position| {
        let position = member(position)?.duplicate_of.unwrap_or(position);
        tables.iter().position(|table| table.position == position)
    };
    tables
        .iter()
        .map(|table| {
            let Some(written) = member(table.position).and_then(|m| m.extraction.as_ref()) else {
                return Declared::default();
            };
            Declared {
                primary: written.primary_key.clone(),
                foreign: written
                    .foreign_keys
                    .iter()
                    .filter_map(|reference| {
                        Some(MemberReference {
                            member: number(reference.member)? + 1,
                            ..reference.clone()
                        })
                    })
                    .collect(),
                lists: written.lists.clone(),
                separator: written.text.map(|text| text.separator),
            }
        })
        .collect()
}

/// A member that can take part in a patron or catalog proposal.
struct PatronTable {
    position: usize,
    sha256: String,
    delimiter: Delimiter,
    header: Vec<String>,
}

/// The members read as a delimited table that are not a copy of an earlier
/// member, in manifest order, each with the delimiter its first bytes show
/// ("Writing patrons", point 13). A recipe member must be in the set
/// exactly once, so a copy never takes part.
fn patron_tables(directory: &Dir, sources: &SourceSet) -> Result<Vec<PatronTable>, String> {
    let mut tables = Vec::new();
    for member in &sources.members {
        if member.format != ImportFormat::Delimited || member.duplicate_of.is_some() {
            continue;
        }
        let mut prefix = Vec::new();
        member_bytes(directory, sources, member.position)?
            .take(MAX_DETECTION_BYTES as u64)
            .read_to_end(&mut prefix)
            .map_err(io_error)?;
        let Some(delimiter) = table_delimiter(&prefix) else {
            continue;
        };
        let header = table_rows(directory, sources, member.position, delimiter)?
            .next()
            .ok_or("a delimited member has no header")?
            .map_err(|error| error.to_string())?;
        tables.push(PatronTable {
            position: member.position,
            sha256: member.sha256.clone(),
            delimiter,
            header,
        });
    }
    Ok(tables)
}

/// The decoded rows of the staged member at `position`, header first.
fn table_rows<'a>(
    directory: &'a Dir,
    sources: &'a SourceSet,
    position: usize,
    delimiter: Delimiter,
) -> Result<impl Iterator<Item = Result<Vec<String>, TableError>> + 'a, String> {
    let bytes = member_bytes(directory, sources, position)?;
    Ok(TableReader::new(bytes, delimiter, Encoding::Utf8)
        .map_err(|error| error.to_string())?
        .map(|row| row.map(|row| row.cells)))
}

/// The decoded rows of one recipe member, header first.
fn member_rows<'a>(
    directory: &'a Dir,
    sources: &'a SourceSet,
    member: &elzevir_app::import::recipe::Member,
) -> Result<impl Iterator<Item = Result<Vec<String>, TableError>> + 'a, String> {
    let (position, delimiter) = recipe_member(sources, &member.sha256, member.reader)?;
    table_rows(directory, sources, position, delimiter)
}

/// The rows of the member a complete recipe writes, one page at a time.
struct RecipeRows<'a> {
    member: &'a SourceMember,
    delimiter: Delimiter,
    subject: row_index::Subject,
}

impl<'a> RecipeRows<'a> {
    /// The rows of `member` in the set and for the recipe with these
    /// digests. A recipe of another engine is refused, also when its
    /// rehearsal is kept.
    fn new(
        sources: &'a SourceSet,
        (set_sha256, recipe_sha256, engine): (&str, &str, &Engine),
        member: &elzevir_app::import::recipe::Member,
    ) -> Result<Self, String> {
        if *engine != Engine::current() {
            return Err(RecipeError::Engine.to_string());
        }
        let (position, delimiter) = recipe_member(sources, &member.sha256, member.reader)?;
        let staged = sources
            .members
            .iter()
            .find(|staged| staged.position == position)
            .ok_or("unknown source member")?;
        Ok(Self {
            member: staged,
            delimiter,
            subject: row_index::Subject::new(set_sha256, recipe_sha256, &member.sha256),
        })
    }

    /// The index `name` kept beside the batch, built first when there is
    /// none for this recipe. `rehearse` then reads the whole set, refuses a
    /// recipe that is not offerable, and gives the rows of the catalog
    /// subject on a mixed set.
    fn index(
        &self,
        directory: &Dir,
        name: &str,
        limit: u64,
        rehearse: impl FnOnce() -> Result<Option<usize>, String>,
    ) -> Result<row_index::RowIndex, String> {
        if let Some(index) = row_index::load(directory, name, &self.subject)? {
            return Ok(index);
        }
        let catalog_rows = rehearse()?;
        let rows = TableReader::new(self.bytes(directory)?, self.delimiter, Encoding::Utf8)
            .map_err(|error| error.to_string())?;
        row_index::build(
            directory,
            name,
            limit,
            (self.subject.clone(), self.member),
            catalog_rows,
            rows,
            self.bytes(directory)?,
        )
    }

    fn bytes(&self, directory: &'a Dir) -> Result<BufReader<MemberBytes<'a>>, String> {
        checked_bytes(
            directory,
            self.member.offset,
            self.member.bytes,
            &self.member.sha256,
        )
    }

    /// The decoded rows of the page after `committed` data rows and the
    /// 0-based data row they start at, at or before `committed`. The digest
    /// of each block is checked where it ends, so a caller reads them all.
    fn page<'b>(
        &self,
        directory: &'b Dir,
        index: &'b row_index::RowIndex,
        committed: usize,
    ) -> Result<
        (
            usize,
            impl Iterator<Item = Result<Vec<String>, TableError>> + 'b,
        ),
        String,
    > {
        let (first, blocks) = index.page(committed);
        // The reader takes one byte order mark off the start of its input.
        // Giving it one keeps a row that begins with that character whole.
        let mut bytes: Box<dyn Read + 'b> = Box::new(io::Cursor::new("\u{feff}"));
        for block in blocks {
            let offset = self.member.offset.saturating_add(block.offset);
            let block = checked_bytes(directory, offset, block.bytes, &block.sha256)?;
            bytes = Box::new(bytes.chain(block));
        }
        let rows = TableReader::new(BufReader::new(bytes), self.delimiter, Encoding::Utf8)
            .map_err(|error| error.to_string())?
            .map(|row| row.map(|row| row.cells));
        Ok((first, rows))
    }
}

/// Some rows of a confirmed import, with what the person was shown of them.
pub(crate) struct Part {
    /// Data rows before the part.
    pub(crate) committed: usize,
    /// Data rows gone through with it, the ones left out included.
    pub(crate) end: usize,
    /// Data rows of the source.
    pub(crate) total: usize,
    /// The rows.
    pub(crate) rows: Vec<ProjectedRow>,
    /// What the review said of each one.
    pub(crate) said: Vec<SaidRow>,
}

/// What the review said of each of `rows`, the next ones it speaks of.
fn said_of(
    rows: &[ProjectedRow],
    said: &mut impl Iterator<Item = Result<(u64, SaidRow), String>>,
) -> Result<Vec<SaidRow>, String> {
    rows.iter()
        .map(|row| match said.next().transpose()? {
            Some((number, said)) if number == row.row => Ok(said),
            _ => Err("the review of everything has other rows".into()),
        })
        .collect()
}

/// Bytes the indexes of a batch take.
fn index_sizes(directory: &Dir) -> Result<u64, String> {
    Ok(row_index::size(directory, row_index::CATALOG)?
        .saturating_add(item_index::size(directory)?)
        .saturating_add(link_index::size(directory)?))
}

/// The pages of the member a complete recipe writes, with the copies and
/// links of each title.
struct RecipePages<'a> {
    directory: &'a Dir,
    projector: &'a Projector<'a>,
    subject: RecipeRows<'a>,
    index: row_index::RowIndex,
    left_out_items: Option<LeftOutItems>,
}

impl<'a> RecipePages<'a> {
    /// Rehearses the recipe and builds each index beside the batch that is
    /// missing or was built from another recipe or member. `committed` rows
    /// are written already, and there has to be one more.
    fn open(
        (directory, sources, set_sha256): (&'a Dir, &'a SourceSet, &str),
        (projector, recipe): (&'a Projector<'a>, &ImportRecipe),
        limit: u64,
        committed: usize,
    ) -> Result<Self, String> {
        let subject = RecipeRows::new(
            sources,
            (set_sha256, projector.recipe_sha256(), &recipe.engine),
            projector.subject(),
        )?;
        let index = subject.index(directory, row_index::CATALOG, limit, || {
            source_set::verify(sources, ActiveSource::open(directory, 0)?)?;
            if rehearse_members(recipe, directory, sources)?.offerable() {
                Ok(None)
            } else {
                Err("the recipe is not offerable for writing".into())
            }
        })?;
        if committed >= index.rows {
            return Err(ProjectionError::Range.to_string());
        }
        let mut limit = limit.saturating_sub(row_index::size(directory, row_index::CATALOG)?);
        let mut left_out_items = None;
        if let Some(item) = projector.item_member() {
            if !item_index::current(directory, projector)? {
                item_index::build(
                    directory,
                    limit,
                    projector,
                    member_rows(directory, sources, item.member())?,
                    member_rows(directory, sources, projector.subject())?,
                )?;
                // The link index shares what the quota left.
                limit = limit.saturating_sub(item_index::size(directory)?);
            }
            left_out_items = item_index::left_out(directory)?;
        }
        let members = &recipe.source.members;
        if projector.reads_other_members() && !link_index::current(directory, projector, members)? {
            link_index::build(directory, limit, projector, members, |number| {
                let member = number
                    .checked_sub(1)
                    .and_then(|index| members.get(index))
                    .ok_or("the recipe names a member it does not have")?;
                member_rows(directory, sources, member)
            })?;
        }
        Ok(Self {
            directory,
            projector,
            subject,
            index,
            left_out_items,
        })
    }

    /// The page after `committed` data rows.
    fn window(&self, committed: usize) -> Result<Window, String> {
        let mut copies = match self.projector.item_member() {
            Some(item) => Some((item, item_index::page(self.directory, committed)?)),
            None => None,
        };
        let mut links = if self.projector.reads_other_members() {
            Some(link_index::page(self.directory, committed)?)
        } else {
            None
        };
        let (first, rows) = self.subject.page(self.directory, &self.index, committed)?;
        self.projector
            .window_from(
                first,
                rows,
                committed,
                |index, row| match copies.as_mut() {
                    Some((item, page)) => page.copies(item, index, row),
                    None => Ok(Copies::Rows(Vec::new())),
                },
                |index, _| {
                    Ok(links
                        .as_mut()
                        .map_or(LinkRows::Rows(Vec::new()), |page| page.rows(index)))
                },
            )
            .map(|window| Window {
                total: self.index.rows,
                left_out_items: self.left_out_items.clone(),
                ..window
            })
            .map_err(|error| error.to_string())
    }
}

/// The staged position and delimiter of the member with `sha256`.
fn recipe_member(
    sources: &SourceSet,
    sha256: &str,
    reader: Reader,
) -> Result<(usize, Delimiter), String> {
    let mut found = sources.members.iter().filter(|m| m.sha256 == sha256);
    match (found.next(), found.next()) {
        (Some(found), None) => Ok((found.position, reader.delimiter())),
        _ => Err("the recipe's subject member is not in the source set exactly once".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::import::batches::{BatchCommand, SourceInput};
    #[test]
    fn cancelled_set_interrupts_an_open_reader_while_analysis_lock_is_held() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(io_error)?;
        let batches = Batches::open(dir.path(), 1, true)?;
        let input = SourceInput {
            name: "rows".into(),
            input: Box::new(io::repeat(1).take(2 * 1024 * 1024)),
        };
        let batch = batches.stage_set("test".into(), Box::new(std::iter::once(Ok(input))))?;
        let files = ReviewFiles::open(batches.batch_dir(&batch.id)?)?;
        let directory = &files.directory;
        let _analysis_lock = lock_file(&batches.data, RELATION_LOCK)?;
        assert!(lock_file(&batches.data, RELATION_LOCK).is_err());
        drop(batches);
        let mut reader = ActiveSource::open(directory, 0)?;
        io::copy(&mut (&mut reader).take(1024 * 1024), &mut io::sink()).map_err(io_error)?;
        let data = dir.path().to_owned();
        let path = data.join(super::super::ROOT).join(&batch.id);
        let (done, result) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let cancelled = crate::import_service::execute(
                &data,
                1,
                None,
                true,
                BatchCommand::Cancel(batch.id, Some(1), false),
            )
            .map(|_| ())
            .map_err(|e| e.to_string());
            drop(done.send(cancelled));
        });
        let timeout = std::time::Duration::from_secs(10);
        let start = std::time::Instant::now();
        while !directory.try_exists(CANCEL_READ).map_err(io_error)? {
            assert!(
                start.elapsed() < timeout,
                "cancel never signalled the reader"
            );
            if let Ok(early) = result.try_recv() {
                early?;
                return Err("cancel exited before the reader".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(directory.try_exists(SOURCE).map_err(io_error)?);
        assert_eq!(
            reader
                .read(&mut [0])
                .err()
                .ok_or("cancelled reader returned data")?
                .to_string(),
            "source set cancelled"
        );
        drop(reader);
        drop(files);
        result.recv_timeout(timeout).map_err(|e| e.to_string())??;
        worker.join().map_err(|_| "cancel worker panicked")?;
        assert!(!path.try_exists().map_err(io_error)?);
        Ok(())
    }

    fn staged(batches: &Batches, files: &[(&str, &str)]) -> Result<Batch, String> {
        let inputs: Vec<_> = files
            .iter()
            .map(|(name, text)| {
                Ok(SourceInput {
                    name: (*name).into(),
                    input: Box::new(io::Cursor::new(text.as_bytes().to_vec())),
                })
            })
            .collect();
        batches.stage_set("test".into(), Box::new(inputs.into_iter()))
    }

    fn rehearse_in(
        data: &std::path::Path,
        batch: &Batch,
        recipe: ImportRecipe,
    ) -> Result<RecipeReview, String> {
        let reply = crate::import_service::execute(
            data,
            1,
            None,
            true,
            BatchCommand::Recipe(batch.id.clone(), batch.revision, Box::new(recipe)),
        )
        .map_err(|e| e.to_string())?;
        match reply {
            elzevir_app::import::batches::BatchReply::Recipe(review) => Ok(review.report),
            _ => Err("expected a recipe review".into()),
        }
    }

    #[test]
    fn a_recipe_finds_its_members_by_digest_and_reports_without_values() -> Result<(), String> {
        let parent = "id,titulo\n1,Dom Casmurro\n2,Iracema\n";
        let child = "livro\n1\n3\n";
        let dir = tempfile::tempdir().map_err(io_error)?;
        let batches = Batches::open(dir.path(), 1, true)?;
        let batch = staged(
            &batches,
            &[("obras.csv", parent), ("exemplares.csv", child)],
        )?;
        drop(batches);
        let digest = |text: &str| format!("{:x}", sha2::Sha256::digest(text.as_bytes()));
        // The recipe lists the members in another order than the batch.
        let json = format!(
            r#"{{"recipe":"elzevir-import","version":1,
            "engine":{engine},
            "source":{{"members":[
              {{"sha256":"{child}","reader":"columns-csv",
                "columns":[{{"position":1,"header":"livro"}}],
                "foreign_keys":[{{"columns":[1],"member":2,"key":[1]}}]}},
              {{"sha256":"{parent}","reader":"columns-csv",
                "columns":[{{"position":1,"header":"id"}},{{"position":2,"header":"titulo"}}],
                "primary_key":[1]}}]}},
            "mapping":{{"subject":2,"columns":[
              {{"position":1,"target":"preserve"}},{{"position":2,"target":"Work.title"}}]}}}}"#,
            engine = serde_json::to_string(&Engine::current()).map_err(|e| e.to_string())?,
            child = digest(child),
            parent = digest(parent),
        );
        let recipe = ImportRecipe::parse(json.as_bytes()).map_err(|e| e.to_string())?;
        let review = rehearse_in(dir.path(), &batch, recipe)?;
        let rehearsal = &review.rehearsal;
        assert_eq!(
            (rehearsal.valid, rehearsal.invalid, rehearsal.blank),
            (2, 0, 0)
        );
        assert_eq!(rehearsal.references.len(), 1);
        assert_eq!(rehearsal.references[0].unresolved, 1);
        assert!(!review.offerable);
        let text = serde_json::to_string(&review).map_err(|e| e.to_string())?;
        assert!(!text.contains("Iracema") && !text.contains("Dom Casmurro"));
        Ok(())
    }

    #[test]
    fn a_recipe_for_another_member_or_header_is_refused() -> Result<(), String> {
        let rows = "id,titulo\n1,A\n";
        let dir = tempfile::tempdir().map_err(io_error)?;
        let batches = Batches::open(dir.path(), 1, true)?;
        let batch = staged(&batches, &[("obras.csv", rows), ("outra.csv", "x\n1\n")])?;
        drop(batches);
        let engine = serde_json::to_string(&Engine::current()).map_err(|e| e.to_string())?;
        let recipe = |digest: String, header: &str| {
            let json = format!(
                r#"{{"recipe":"elzevir-import","version":1,"engine":{engine},
                "source":{{"members":[{{"sha256":"{digest}","reader":"columns-csv",
                  "columns":[{{"position":1,"header":"id"}},{{"position":2,"header":"{header}"}}]}}]}},
                "mapping":{{"subject":1,"columns":[
                  {{"position":1,"target":"preserve"}},{{"position":2,"target":"Work.title"}}]}}}}"#
            );
            ImportRecipe::parse(json.as_bytes()).map_err(|e| e.to_string())
        };
        let own = format!("{:x}", sha2::Sha256::digest(rows.as_bytes()));
        let review = rehearse_in(dir.path(), &batch, recipe(own.clone(), "titulo")?)?;
        assert!(review.offerable);
        assert!(rehearse_in(dir.path(), &batch, recipe("0".repeat(64), "titulo")?).is_err());
        assert!(rehearse_in(dir.path(), &batch, recipe(own, "title")?).is_err());
        Ok(())
    }

    fn propose_in(
        data: &std::path::Path,
        batch: &Batch,
        subject: usize,
        choices: Vec<elzevir_app::import::recipe::propose::Choice>,
    ) -> Result<CatalogProposal, String> {
        let request = ProposeRequest {
            subject: Some(subject),
            choices,
            copies: None,
        };
        let reply = crate::import_service::execute(
            data,
            1,
            None,
            true,
            BatchCommand::Propose(batch.id.clone(), batch.revision, Box::new(request)),
        )
        .map_err(|e| e.to_string())?;
        match reply {
            elzevir_app::import::batches::BatchReply::Proposal(review) => Ok(review.report),
            _ => Err("expected a proposal".into()),
        }
    }

    /// ADR 0036, 5a: branch codes 1 to 4 sit in two parents, so the copy's
    /// reference is offered as alternatives; the operator's choice is
    /// written, an option not offered is refused, and nothing is stored.
    #[test]
    fn a_proposal_offers_alternatives_and_writes_the_chosen_one() -> Result<(), String> {
        use elzevir_app::import::recipe::{Chosen, propose::Choice};
        let dir = tempfile::tempdir().map_err(io_error)?;
        let batches = Batches::open(dir.path(), 1, true)?;
        let batch = staged(
            &batches,
            &[
                (
                    "unidades.csv",
                    "codigo,nome\n1,Norte\n2,Sul\n3,Leste\n4,Oeste\n",
                ),
                ("multas.csv", "id,valor\n1,x9\n2,y9\n3,z9\n4,w9\n"),
                (
                    "exemplares.csv",
                    "unidade,tombo\n1,a1\n2,a2\n2,a3\n3,a4\n4,a5\n1,a6\n4,a7\n",
                ),
            ],
        )?;
        drop(batches);
        let proposed = propose_in(dir.path(), &batch, 1, Vec::new())?;
        assert_eq!(proposed.positions, vec![1, 2, 3]);
        // The two code columns also match each other one to one, so they
        // are offered too; the copy's reference is the one under test.
        let offered = proposed
            .proposal
            .alternatives
            .iter()
            .find(|a| a.member == 3 && a.columns == [1])
            .ok_or("the copy's reference was not offered")?;
        let mut parents: Vec<_> = offered.options.iter().map(|o| o.parent).collect();
        parents.sort_unstable();
        assert_eq!(parents, vec![1, 2]);
        let text = serde_json::to_string(&proposed).map_err(|e| e.to_string())?;
        assert!(!text.contains("Norte") && !text.contains("x9") && !text.contains("Leste"));

        let choice = |parent, key| Choice {
            member: 3,
            columns: vec![1],
            parent,
            key: vec![key],
        };
        let chosen = propose_in(dir.path(), &batch, 1, vec![choice(1, 1)])?;
        let written = chosen.proposal.recipe.source.members[2]
            .foreign_keys
            .clone()
            .ok_or("no foreign key written")?;
        assert_eq!(written.len(), 1);
        assert_eq!(
            (written[0].member, written[0].chosen),
            (1, Some(Chosen::Person))
        );
        assert!(propose_in(dir.path(), &batch, 1, vec![choice(1, 2)]).is_err());
        assert!(stored(dir.path(), &batch).is_err());
        Ok(())
    }

    fn stored(data: &std::path::Path, batch: &Batch) -> Result<Vec<u8>, String> {
        match crate::import_service::execute(
            data,
            1,
            None,
            true,
            BatchCommand::StoredRecipe(batch.id.clone()),
        )
        .map_err(|e| e.to_string())?
        {
            elzevir_app::import::batches::BatchReply::StoredRecipe(bytes) => Ok(bytes),
            _ => Err("expected a stored recipe".into()),
        }
    }

    #[test]
    fn the_last_rehearsed_recipe_is_kept_and_removed_with_the_batch() -> Result<(), String> {
        let rows = "id,titulo,autor\n1,A,B\n";
        let dir = tempfile::tempdir().map_err(io_error)?;
        let batches = Batches::open(dir.path(), 1, true)?;
        let batch = staged(&batches, &[("obras.csv", rows)])?;
        drop(batches);
        assert!(stored(dir.path(), &batch).is_err());
        let engine = serde_json::to_string(&Engine::current()).map_err(|e| e.to_string())?;
        let digest = format!("{:x}", sha2::Sha256::digest(rows.as_bytes()));
        let recipe = |third: &str, header: &str| {
            let json = format!(
                r#"{{"recipe":"elzevir-import","version":1,"engine":{engine},
                "source":{{"members":[{{"sha256":"{digest}","reader":"columns-csv",
                  "columns":[{{"position":1,"header":"id"}},{{"position":2,"header":"titulo"}},
                    {{"position":3,"header":"{header}"}}]}}]}},
                "mapping":{{"subject":1,"columns":[
                  {{"position":1,"target":"preserve"}},{{"position":2,"target":"Work.title"}},
                  {{"position":3,"target":"{third}"}}]}}}}"#
            );
            ImportRecipe::parse(json.as_bytes()).map_err(|e| e.to_string())
        };
        // A compact recipe is kept in canonical form.
        let first = recipe("pending", "autor")?;
        let canonical = first.canonical().map_err(|e| e.to_string())?;
        rehearse_in(dir.path(), &batch, first)?;
        assert_eq!(stored(dir.path(), &batch)?, canonical);
        let second = recipe("preserve", "autor")?;
        let replaced = second.canonical().map_err(|e| e.to_string())?;
        rehearse_in(dir.path(), &batch, second)?;
        assert_eq!(stored(dir.path(), &batch)?, replaced);
        // A refused recipe leaves the kept one in place.
        assert!(rehearse_in(dir.path(), &batch, recipe("preserve", "editora")?).is_err());
        assert_eq!(stored(dir.path(), &batch)?, replaced);

        let path = dir.path().join("imports").join(&batch.id).join(RECIPE);
        std::fs::write(&path, b"{}").map_err(io_error)?;
        assert!(stored(dir.path(), &batch).is_err());
        crate::import_service::execute(
            dir.path(),
            1,
            None,
            true,
            BatchCommand::Cancel(batch.id.clone(), Some(batch.revision), false),
        )
        .map_err(|e| e.to_string())?;
        assert!(!dir.path().join("imports").join(&batch.id).exists());
        Ok(())
    }
}
