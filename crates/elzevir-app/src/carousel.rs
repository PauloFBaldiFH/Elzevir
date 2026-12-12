// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of the cover carousel on the OPAC home (docs/specs/opac/cover-carousel.md,
//! items 1 to 5): the first titles of its source that the OPAC shows, with a cover from a
//! source and a usable copy, read through the index and kept until its next commit.

use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::ListSort;

use crate::cover_lookup::LinkSource;
use crate::opac_lists::index_order;
use crate::record_lists::{LibraryLists, LibraryListsError, ListId};
use crate::search::{SearchError, SearchHit, SearchIndex, Sort};

/// Fewer titles than this show the text strip in place of the carousel (item 5).
pub const FEWEST_TITLES: usize = 4;

/// Where the cover an Instance shows comes from (item 1; covers.md, item 27): a cover
/// the server keeps comes before an outside address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoverOrigin {
    /// An image the server keeps: sent by the staff, brought by the Koha switch, or
    /// kept from Open Library or the Internet Archive.
    Kept,
    /// An address the reader's browser loads from Google Books or Amazon.
    Link(LinkSource),
}

impl CoverOrigin {
    /// The value the index keeps.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Kept => "kept",
            Self::Link(source) => source.as_str(),
        }
    }

    /// The origin of [`code`](Self::code), or of a cover link's source as the database
    /// keeps it.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "kept" => Some(Self::Kept),
            "google" => Some(Self::Link(LinkSource::Google)),
            "amazon" => Some(Self::Link(LinkSource::Amazon)),
            _ => None,
        }
    }

    /// The origins a carousel shows when `links` are the outside sources turned on in
    /// `[covers] sources`: kept covers always, and an address only while its source is
    /// on (item 4).
    #[must_use]
    pub fn shown(links: &[LinkSource]) -> Vec<Self> {
        std::iter::once(Self::Kept)
            .chain(
                [LinkSource::Google, LinkSource::Amazon]
                    .into_iter()
                    .filter(|source| links.contains(source))
                    .map(Self::Link),
            )
            .collect()
    }
}

/// How many titles the carousel shows: from 4 to 24, 12 unless the library picks
/// another (item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CarouselCount(u8);

impl CarouselCount {
    /// The fewest the library may pick.
    pub const MIN: u8 = 4;
    /// The most the library may pick.
    pub const MAX: u8 = 24;

    /// `count`, when it is within the limits.
    #[must_use]
    pub const fn new(count: u8) -> Option<Self> {
        if count >= Self::MIN && count <= Self::MAX {
            Some(Self(count))
        } else {
            None
        }
    }

    /// The count.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for CarouselCount {
    fn default() -> Self {
        Self(12)
    }
}

/// What the carousel shows titles of (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CarouselSource {
    /// The Instances catalogued or imported last, newest first.
    #[default]
    NewTitles,
    /// A published library list, in its own sort.
    List(ListId),
}

/// The library's choices that decide the carousel's titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CarouselSettings {
    /// Its source.
    pub source: CarouselSource,
    /// How many titles.
    pub count: CarouselCount,
}

/// The titles the index is asked for (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarouselTitles<'a> {
    /// Every Instance, newest first.
    Newest,
    /// The Instances of a list: in `sort`, or in the order given when `None`.
    Among(&'a [InstanceId], Option<Sort>),
}

/// What the index is asked for the carousel: the first `limit` Instances of `titles`
/// that the OPAC shows, with a cover of one of `origins` and a usable copy (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarouselPick<'a> {
    /// Which Instances, in which order.
    pub titles: CarouselTitles<'a>,
    /// The cover origins that count.
    pub origins: &'a [CoverOrigin],
    /// How many at most.
    pub limit: usize,
}

/// Where the titles read came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadSource {
    /// The new titles, as the library chose.
    NewTitles,
    /// The library's published list, with its name, for the carousel's heading.
    List(ListId, String),
    /// The chosen list is unpublished or gone, so the new titles stand in and the
    /// appearance page says so (item 2).
    ListGone(ListId),
}

/// The carousel's titles, as read for the home.
#[derive(Debug, Clone, PartialEq)]
pub struct CarouselRead {
    /// Where they came from.
    pub source: ReadSource,
    /// The titles, in the carousel's order.
    pub titles: Vec<SearchHit>,
}

impl CarouselRead {
    /// Whether the home shows the carousel; with fewer than [`FEWEST_TITLES`] it shows
    /// the text strip of new titles (item 5).
    #[must_use]
    pub fn shows_carousel(&self) -> bool {
        self.titles.len() >= FEWEST_TITLES
    }
}

/// The carousel could not be read.
#[derive(Debug, thiserror::Error)]
pub enum CarouselError {
    /// The lists could not be read.
    #[error(transparent)]
    Lists(#[from] LibraryListsError),
    /// The index failed.
    #[error(transparent)]
    Search(#[from] SearchError),
}

/// What a read depends on besides the index: the same key at the same index commit
/// gives the same titles.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReadKey {
    cursor: i64,
    settings: CarouselSettings,
    list: Option<ListState>,
}

/// What of the chosen list changes its titles.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListState {
    name: String,
    sort: ListSort,
    published: bool,
    changed_at: Timestamp,
    entries: usize,
}

/// Reads the carousel's titles and keeps them until the index commits again or the
/// settings or the chosen list change, so a busy home does not search on each visit
/// (item 4).
#[derive(Debug)]
pub struct Carousel {
    origins: Vec<CoverOrigin>,
    kept: Mutex<Option<(ReadKey, CarouselRead)>>,
}

impl Carousel {
    /// A carousel that counts kept covers and the addresses of `links`, the outside
    /// sources turned on when the server started (item 4).
    #[must_use]
    pub fn new(links: &[LinkSource]) -> Self {
        Self {
            origins: CoverOrigin::shown(links),
            kept: Mutex::new(None),
        }
    }

    /// The carousel's titles for `settings`.
    ///
    /// # Errors
    ///
    /// When the chosen list or the index cannot be read.
    pub fn read(
        &self,
        settings: CarouselSettings,
        index: &dyn SearchIndex,
        lists: &dyn LibraryLists,
    ) -> Result<CarouselRead, CarouselError> {
        let list = match settings.source {
            CarouselSource::NewTitles => None,
            CarouselSource::List(id) => Some((id, lists.library_list(id)?)),
        };
        let key = ReadKey {
            cursor: index.cursor()?,
            settings,
            list: list
                .as_ref()
                .and_then(|(_, list)| list.as_ref())
                .map(|list| ListState {
                    name: list.name.clone(),
                    sort: list.sort,
                    published: list.published,
                    changed_at: list.changed_at,
                    entries: list.entries.len(),
                }),
        };
        // A poisoned lock only means an earlier read panicked: what it kept is whole.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, read)) = kept.as_ref()
            && *at == key
        {
            return Ok(read.clone());
        }
        let limit = usize::from(settings.count.get());
        let pick = |titles| CarouselPick {
            titles,
            origins: &self.origins,
            limit,
        };
        let read = match list {
            None => CarouselRead {
                source: ReadSource::NewTitles,
                titles: index.carousel(&pick(CarouselTitles::Newest))?,
            },
            Some((id, Some(list))) if list.published => {
                let instances: Vec<InstanceId> =
                    list.entries.iter().map(|entry| entry.instance).collect();
                let titles = CarouselTitles::Among(&instances, index_order(list.sort));
                CarouselRead {
                    titles: index.carousel(&pick(titles))?,
                    source: ReadSource::List(id, list.name),
                }
            }
            Some((id, _)) => CarouselRead {
                source: ReadSource::ListGone(id),
                titles: index.carousel(&pick(CarouselTitles::Newest))?,
            },
        };
        *kept = Some((key, read.clone()));
        Ok(read)
    }
}

#[cfg(test)]
#[path = "carousel_tests.rs"]
mod tests;
