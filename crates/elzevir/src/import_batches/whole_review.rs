// SPDX-License-Identifier: GPL-3.0-or-later
//! The last review of everything a recipe has to write, kept beside the batch
//! (ADR 0048, items 1 to 3; spec `import-recipe.md`, "Reviewing everything at
//! once").
//!
//! Going through a million rows takes minutes, so what was found is kept: the
//! sum in one file, and each of its lists in a file of its own, one row
//! to a line, of which an answer shows a hundred. The sum is written last, so
//! a review that stopped midway is no review. It names what was asked; any
//! other question goes through the rows again. The sum holds a few records as
//! they will be written, which are cells of the source: it counts against the
//! staging quota and is removed with the batch, as the source is.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, BufWriter, Read as _, Seek as _, Write as _};

use cap_std::fs::Dir;
use elzevir_app::import::recipe::confirm::SaidRow;
use elzevir_app::import::recipe::project::ProjectedRow;
use elzevir_app::import::recipe::whole::{Decided, LISTED, List, Lists, Whole};
use elzevir_app::import::recipe::write::WriteRequest;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::item_index::{Budget, directory_size, line, remove_directory};
use super::{create_dir, create_file, io_error, open_private_dir, read_file, sync_dir};

pub(super) const DIRECTORY: &str = "whole-review";
const SUM: &str = "sum.json";
const SUM_NEXT: &str = "sum.next";
/// How far a review that has not ended is: rows done and rows in all.
const PROGRESS: &str = "progress";
/// What was said of each row that writes something, a line each after its
/// number, to judge them again when their
/// turn to be written comes.
const SAID: &str = "said";
/// Bumped whenever the files change shape.
const FORMAT: u32 = 4;
/// Most bytes the sum may take. Its lists and records are few, and a record
/// is one row of the source.
const MAX_SUM_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Sum {
    format: u32,
    elzevir: String,
    /// What was asked, by its digest.
    asked: String,
    /// What was asked, to ask it again.
    request: WriteRequest,
    revision: u64,
    /// The outcome of every row, by its digest.
    digest: String,
    /// SHA-256 of [`SAID`].
    said_sha256: String,
    whole: Whole,
}

/// A review being made.
pub(super) struct Writer {
    directory: Dir,
    budget: Budget,
    lists: Vec<(List, BufWriter<File>)>,
    said: BufWriter<File>,
    said_sha256: Sha256,
    progress: File,
}

impl Writer {
    /// Starts a review in place of the one before, on at most `limit` bytes.
    pub(super) fn create(batch: &Dir, limit: u64) -> Result<Self, String> {
        remove(batch)?;
        create_dir(batch, DIRECTORY).map_err(io_error)?;
        let directory = open_private_dir(batch, DIRECTORY)?;
        let lists = List::ALL
            .into_iter()
            .map(|list| Ok((list, BufWriter::new(create_file(&directory, list.name())?))))
            .collect::<Result<_, String>>()?;
        let progress = create_file(&directory, PROGRESS)?;
        let said = BufWriter::new(create_file(&directory, SAID)?);
        Ok(Self {
            directory,
            budget: Budget(limit),
            lists,
            said,
            said_sha256: Sha256::new(),
            progress,
        })
    }

    /// Leaves `bytes` less for the review.
    pub(super) fn spend(&mut self, bytes: u64) -> Result<(), String> {
        self.budget
            .spend(usize::try_from(bytes).unwrap_or(usize::MAX))
    }

    /// Says that `done` of `total` rows were gone through, for who waits.
    pub(super) fn went(&mut self, done: usize, total: usize) -> Result<(), String> {
        // One line of a fixed length written over the last: who reads it in
        // between sees a whole number, of this page or of the one before.
        self.progress
            .rewind()
            .and_then(|()| writeln!(self.progress, "{done:>20} {total:>20}"))
            .map_err(io_error)
    }

    /// Keeps what was said of the rows of a page.
    pub(super) fn say(&mut self, rows: &[ProjectedRow], page: &Decided) -> Result<(), String> {
        for ((row, title), items) in rows.iter().zip(&page.outcomes).zip(&page.items) {
            let line = format!("{} {}", row.row, SaidRow::line(title, items));
            self.budget.spend(line.len())?;
            self.said_sha256.update(&line);
            self.said.write_all(line.as_bytes()).map_err(io_error)?;
        }
        Ok(())
    }

    /// Keeps the rows a page lists.
    pub(super) fn add(&mut self, page: &Lists) -> Result<(), String> {
        for (list, file) in &mut self.lists {
            let budget = &mut self.budget;
            match list {
                List::Differs => write(file, budget, &page.differs),
                List::Refused => write(file, budget, &page.refused),
                List::Untitled => write(file, budget, &page.untitled),
                List::ItemDiffers => write(file, budget, &page.item_differs),
                List::ItemRefused => write(file, budget, &page.item_refused),
            }?;
        }
        Ok(())
    }

    /// Ends the review: `whole` answers `asked`.
    pub(super) fn finish(
        mut self,
        (asked, revision, request): (&str, u64, &WriteRequest),
        whole: Whole,
        digest: String,
    ) -> Result<(Whole, String), String> {
        for (_, file) in &mut self.lists {
            file.flush().map_err(io_error)?;
            file.get_ref().sync_all().map_err(io_error)?;
        }
        self.said.flush().map_err(io_error)?;
        self.said.get_ref().sync_all().map_err(io_error)?;
        let sum = Sum {
            format: FORMAT,
            elzevir: env!("CARGO_PKG_VERSION").to_owned(),
            asked: asked.to_owned(),
            request: request.clone(),
            revision,
            digest,
            said_sha256: format!("{:x}", self.said_sha256.finalize()),
            whole,
        };
        let bytes = line(&sum)?;
        self.budget.spend(bytes.len())?;
        let mut file = create_file(&self.directory, SUM_NEXT)?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(io_error)?;
        drop(file);
        self.directory
            .rename(SUM_NEXT, &self.directory, SUM)
            .map_err(io_error)?;
        sync_dir(&self.directory)?;
        Ok((sum.whole, sum.digest))
    }
}

fn write(
    file: &mut BufWriter<File>,
    budget: &mut Budget,
    rows: &[impl Serialize],
) -> Result<(), String> {
    for row in rows {
        let bytes = line(row)?;
        budget.spend(bytes.len())?;
        file.write_all(&bytes).map_err(io_error)?;
    }
    Ok(())
}

/// The kept review that answers `asked`, with the listed rows after the first
/// `from` of each list, and the digest of its outcomes.
pub(super) fn load(batch: &Dir, asked: &str, from: u64) -> Result<Option<(Whole, String)>, String> {
    let Some(directory) = opened(batch)? else {
        return Ok(None);
    };
    let Some(mut sum) = sum(&directory)?.filter(|sum| sum.asked == asked) else {
        return Ok(None);
    };
    if from > 0 {
        sum.whole.listed_from = from;
        let review = &mut sum.whole.review;
        review.differs = rows(&directory, List::Differs, from)?;
        review.refused = rows(&directory, List::Refused, from)?;
        review.untitled = rows(&directory, List::Untitled, from)?;
        if let Some(items) = review.items.as_mut() {
            items.differs = rows(&directory, List::ItemDiffers, from)?;
            items.refused = rows(&directory, List::ItemRefused, from)?;
        }
    }
    Ok(Some((sum.whole, sum.digest)))
}

/// What the last review was asked, or how far it is.
pub(super) fn last(batch: &Dir) -> Result<Last, String> {
    let Some(directory) = opened(batch)? else {
        return Ok(Last::Absent);
    };
    if let Some(sum) = sum(&directory)? {
        return Ok(Last::Ended(sum.revision, Box::new(sum.request)));
    }
    if !directory.try_exists(PROGRESS).map_err(io_error)? {
        return Ok(Last::Absent);
    }
    let mut text = String::new();
    read_file(&directory, PROGRESS)?
        .take(64)
        .read_to_string(&mut text)
        .map_err(io_error)?;
    let mut numbers = text.split_whitespace().map(str::parse);
    match (numbers.next(), numbers.next()) {
        (Some(Ok(done)), Some(Ok(total))) => Ok(Last::Midway(done, total)),
        // It reads the whole source before its first page.
        _ => Ok(Last::Midway(0, 0)),
    }
}

/// What a review said of each row from the logical row `first` on, with its
/// number; a row the recipe leaves out has none.
/// The whole file is checked before a line of it is read.
pub(super) fn said(
    batch: &Dir,
    asked: &str,
    first: u64,
) -> Result<impl Iterator<Item = Result<(u64, SaidRow), String>> + use<>, String> {
    let gone = "the review of everything is gone";
    let directory = opened(batch)?.ok_or(gone)?;
    let sum = sum(&directory)?
        .filter(|sum| sum.asked == asked)
        .ok_or(gone)?;
    let mut hash = Sha256::new();
    io::copy(&mut read_file(&directory, SAID)?, &mut hash).map_err(io_error)?;
    if format!("{:x}", hash.finalize()) != sum.said_sha256 {
        return Err("the review of everything changed".into());
    }
    let lines = BufReader::new(read_file(&directory, SAID)?).lines();
    Ok(lines
        .map(|line| {
            let line = line.map_err(io_error)?;
            let (row, said) = line.split_once(' ').unwrap_or_default();
            let row: u64 = row.parse().map_err(|_| gone.to_owned())?;
            Ok((row, SaidRow::read(said)))
        })
        .skip_while(move |line| matches!(line, Ok((row, _)) if *row < first))
        .map(|line: Result<_, String>| match line? {
            (row, Some(said)) => Ok((row, said)),
            (_, None) => Err("a row of the review cannot be written".to_owned()),
        }))
}

/// See [`last`].
pub(crate) enum Last {
    /// There is none.
    Absent,
    /// Rows done and rows in all.
    Midway(u64, u64),
    /// The revision read, and what was asked.
    Ended(u64, Box<WriteRequest>),
}

fn opened(batch: &Dir) -> Result<Option<Dir>, String> {
    if batch.try_exists(DIRECTORY).map_err(io_error)? {
        open_private_dir(batch, DIRECTORY).map(Some)
    } else {
        Ok(None)
    }
}

/// The sum of a review that ended. One that cannot be read, or is of another
/// version, is no review.
fn sum(directory: &Dir) -> Result<Option<Sum>, String> {
    if !directory.try_exists(SUM).map_err(io_error)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    read_file(directory, SUM)?
        .take(MAX_SUM_BYTES)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    Ok(serde_json::from_slice::<Sum>(&bytes)
        .ok()
        .filter(|sum| sum.format == FORMAT && sum.elzevir == env!("CARGO_PKG_VERSION")))
}

/// The rows of a list after its first `from`, as many as an answer shows.
fn rows<T: DeserializeOwned>(directory: &Dir, list: List, from: u64) -> Result<Vec<T>, String> {
    let skipped = usize::try_from(from).unwrap_or(usize::MAX);
    BufReader::new(read_file(directory, list.name())?)
        .lines()
        .skip(skipped)
        .take(LISTED)
        .map(|line| {
            let line = line.map_err(io_error)?;
            serde_json::from_str(&line).map_err(|error| error.to_string())
        })
        .collect()
}

/// Removes the kept review.
pub(super) fn remove(batch: &Dir) -> Result<(), String> {
    remove_directory(batch, DIRECTORY)
}

/// Bytes the kept review takes, for the staging quota.
pub(super) fn size(batch: &Dir) -> Result<u64, String> {
    directory_size(batch, DIRECTORY)
}
