// SPDX-License-Identifier: GPL-3.0-or-later
//! The review of every row a recipe has still to write (ADR 0048, items 1 to
//! 4; spec `import-recipe.md`, "Reviewing everything at once"). Each page is
//! decided as it is when written alone; here their counts are added up, and
//! the rows a person has to look at are kept apart, for a source has too
//! many of them for one screen.
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::confirm::ConfirmedReport;
use super::item_write::{ItemListed, ItemOutcome};
use super::project::ProjectedRow;
use super::untitled::UntitledRow;
use super::write::{Listed, Outcome, Review, SAMPLE, WriteRequest};
use crate::catalog::NewRecord;

/// Listed rows one answer carries.
pub const LISTED: usize = 100;
/// Records shown from all over the source, besides the first ones.
pub const SPREAD: usize = 10;

/// One page as it was decided, with what the writer would do to each row.
pub struct Decided {
    /// The page's review, with every row it lists.
    pub review: Review,
    /// The outcome of each row, in row order.
    pub outcomes: Vec<Outcome>,
    /// The outcomes of each row's copies, in copy order.
    pub items: Vec<Vec<ItemOutcome>>,
}

/// A record from the middle of the source, as it will be written.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Spread {
    /// Logical row, counting the header as 1.
    pub row: u64,
    /// The record.
    pub record: NewRecord,
}

/// The lists of a review.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum List {
    /// Titles already imported whose values differ.
    Differs,
    /// Titles that cannot be written.
    Refused,
    /// Rows left out for having no usable title.
    Untitled,
    /// Copies already imported whose values differ.
    ItemDiffers,
    /// Copies that cannot be written.
    ItemRefused,
}

impl List {
    /// Every list.
    pub const ALL: [Self; 5] = [
        Self::Differs,
        Self::Refused,
        Self::Untitled,
        Self::ItemDiffers,
        Self::ItemRefused,
    ];

    /// The name it is kept under.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Differs => "differs",
            Self::Refused => "refused",
            Self::Untitled => "untitled",
            Self::ItemDiffers => "item-differs",
            Self::ItemRefused => "item-refused",
        }
    }
}

/// What writing everything that is left would do.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Whole {
    /// The counts of every page added up, over one window that ends with the
    /// member. Its lists hold at most [`LISTED`] rows, from
    /// [`Self::listed_from`] on.
    pub review: Review,
    /// Listed rows of each list before those shown.
    pub listed_from: u64,
    /// Records from all over the source.
    pub spread: Vec<Spread>,
}

impl Whole {
    /// Whether everything can be confirmed: one refused title or copy stops
    /// the whole import before it starts.
    #[must_use]
    pub fn confirmable(&self) -> bool {
        let items = self.review.items.as_ref();
        self.review.counts.refused == 0 && items.is_none_or(|items| items.counts.refused == 0)
    }
}

/// The review of everything as the operator sees it.
#[derive(Serialize, Clone, PartialEq, Eq)]
pub struct WholeReview {
    /// What writing everything that is left would do.
    #[serde(flatten)]
    pub review: Whole,
    /// Digest of the canonical recipe the rows were read with.
    pub recipe_sha256: String,
    /// Stamp over the question and the outcome of every row.
    pub stamp: String,
}

/// The last review of everything asked about a batch.
pub enum LastReview {
    /// None was asked, or it left nothing.
    Absent,
    /// One that has not ended, with the data rows it went through and how
    /// many there are. It goes on, or it was interrupted.
    Midway(u64, u64),
    /// One that ended.
    Ended(Box<EndedReview>),
}

/// A review of everything that ended, with what was asked.
pub struct EndedReview {
    /// Revision of the batch it read.
    pub revision: u64,
    /// The recipe and the choices reviewed.
    pub request: WriteRequest,
    /// What was found; `None` when it no longer answers for what is left,
    /// because rows were written or the set changed, or when someone else
    /// asked for it.
    pub review: Option<WholeReview>,
    /// What came of its confirmation, once it was confirmed.
    pub confirmed: Option<ConfirmedReport>,
}

/// Adds the pages of a source up.
pub struct Gather {
    whole: Option<Whole>,
    /// Data rows of the source at or after which the next record of
    /// [`Whole::spread`] is taken, the next one last.
    places: Vec<u64>,
    digest: Sha256,
}

/// The rows one page adds to the lists.
#[derive(Debug, Default)]
pub struct Lists {
    /// See [`List::Differs`].
    pub differs: Vec<Listed>,
    /// See [`List::Refused`].
    pub refused: Vec<Listed>,
    /// See [`List::Untitled`].
    pub untitled: Vec<UntitledRow>,
    /// See [`List::ItemDiffers`].
    pub item_differs: Vec<ItemListed>,
    /// See [`List::ItemRefused`].
    pub item_refused: Vec<ItemListed>,
}

impl Gather {
    /// A review of the data rows from `committed` to `total`.
    #[must_use]
    pub fn new(committed: usize, total: usize) -> Self {
        let count = |rows: usize| u64::try_from(rows).unwrap_or(u64::MAX);
        let left = count(total.saturating_sub(committed));
        let parts = count(SPREAD);
        // The middle of each of ten equal parts. Data row 0 is logical row 2.
        let places = (0..parts)
            .rev()
            .map(|part| count(committed) + (2 * part + 1).saturating_mul(left) / (2 * parts) + 2)
            .collect();
        Self {
            whole: None,
            places,
            digest: Sha256::new(),
        }
    }

    /// Adds the next page and gives back the rows it lists.
    /// # Errors
    /// Reports a page that cannot be serialized.
    pub fn add(
        &mut self,
        rows: &[ProjectedRow],
        page: Decided,
    ) -> Result<Lists, serde_json::Error> {
        serde_json::to_writer(&mut self.digest, &(&page.outcomes, &page.items))?;
        let mut review = page.review;
        let mut lists = Lists {
            differs: std::mem::take(&mut review.differs),
            refused: std::mem::take(&mut review.refused),
            untitled: std::mem::take(&mut review.untitled),
            ..Lists::default()
        };
        if let Some(items) = review.items.as_mut() {
            lists.item_differs = std::mem::take(&mut items.differs);
            lists.item_refused = std::mem::take(&mut items.refused);
        }
        let whole = match self.whole.as_mut() {
            Some(whole) => {
                whole.review.absorb(review);
                whole
            }
            None => self.whole.insert(Whole {
                review,
                listed_from: 0,
                spread: Vec::new(),
            }),
        };
        let shown = &mut whole.review;
        keep_first(&mut shown.differs, &lists.differs);
        keep_first(&mut shown.refused, &lists.refused);
        keep_first(&mut shown.untitled, &lists.untitled);
        if let Some(items) = shown.items.as_mut() {
            keep_first(&mut items.differs, &lists.item_differs);
            keep_first(&mut items.refused, &lists.item_refused);
        }
        for (row, outcome) in rows.iter().zip(&page.outcomes) {
            if matches!(outcome, Outcome::New)
                && self.places.last().is_some_and(|place| *place <= row.row)
            {
                // One record stands for every place it is the first new one after.
                while self.places.last().is_some_and(|place| *place <= row.row) {
                    self.places.pop();
                }
                whole.spread.push(Spread {
                    row: row.row,
                    record: row.record.clone(),
                });
            }
        }
        Ok(lists)
    }

    /// The review, with a digest of the outcome of every row; `None` when no
    /// page was added.
    #[must_use]
    pub fn finish(self) -> Option<(Whole, String)> {
        let digest = format!("{:x}", self.digest.finalize());
        self.whole.map(|whole| (whole, digest))
    }
}

/// Adds `more` to a list that shows its first [`LISTED`] rows.
fn keep_first<T: Clone>(shown: &mut Vec<T>, more: &[T]) {
    let room = LISTED.saturating_sub(shown.len());
    shown.extend(more.iter().take(room).cloned());
}

impl Review {
    /// Adds the counts of the page after this one.
    fn absorb(&mut self, next: Self) {
        self.page.end = next.page.end;
        self.counts.absorb(&next.counts);
        for (kept, more) in self.preserved.iter_mut().zip(next.preserved) {
            kept.cells += more.cells;
        }
        for more in next.links {
            match self.links.iter_mut().find(|link| link.index == more.index) {
                Some(link) => {
                    link.links += more.links;
                    link.left_out += more.left_out;
                    link.first_left_out = link.first_left_out.or(more.first_left_out);
                }
                None => self.links.push(more),
            }
        }
        let room = SAMPLE.saturating_sub(self.sample.len());
        self.sample.extend(next.sample.into_iter().take(room));
        if let (Some(items), Some(more)) = (self.items.as_mut(), next.items) {
            items.counts.absorb(&more.counts);
            let room = SAMPLE.saturating_sub(items.sample.len());
            items.sample.extend(more.sample.into_iter().take(room));
        }
    }
}
