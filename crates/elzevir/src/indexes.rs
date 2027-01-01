// SPDX-License-Identifier: GPL-3.0-or-later
//! Opens the search indexes of a data directory, and makes again the ones that cannot be
//! trusted (docs/specs/catalog/search.md, items 11 to 11b).
//!
//! The catalog's index is in `index`, and the others are in folders inside it, so that
//! backups, restores and rebuilds treat all of them as one. An index made again is empty,
//! and the indexer fills it from the changes the database recorded.

use std::cell::RefCell;
use std::num::NonZeroUsize;
use std::path::Path;

use elzevir_app::parallelism::Parallelism;
use elzevir_app::system_health::{IndexName, IndexedDocuments, Remade};
use elzevir_search::{
    AcquisitionsIndex, LooseTitlesIndex, OpenError, PagesIndex, TantivyAuthorities, TantivyIndex,
    TantivyLoneWorks, TantivySubscriptions, emptied, set_aside,
};
use elzevir_store::ElzevirStore;

/// Where the files of a damaged index go, inside `index`.
const ASIDE: &str = "damaged";

/// Opens the indexes of one data directory.
pub(crate) struct Opener<'a> {
    data_dir: &'a Path,
    /// The last change the database has.
    newest: i64,
    remade: RefCell<Vec<(IndexName, Remade)>>,
}

impl<'a> Opener<'a> {
    /// For the indexes of `data_dir`, whose database is `store`.
    pub(crate) fn of(data_dir: &'a Path, store: &ElzevirStore) -> Result<Self, String> {
        Ok(Self {
            data_dir,
            newest: store.last_effect().map_err(|e| e.to_string())?,
            remade: RefCell::default(),
        })
    }

    /// The indexes made again so far, each with why.
    pub(crate) fn remade(self) -> Vec<(IndexName, Remade)> {
        self.remade.into_inner()
    }

    /// The catalog's index, written by as many threads as this computer allows.
    pub(crate) fn catalog(&self) -> Result<(TantivyIndex, Parallelism), String> {
        let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
        let switch = std::env::var("ELZEVIR_SERIAL").ok();
        let parallelism = Parallelism::from_serial_switch(switch.as_deref(), "index", cores);
        Ok((self.catalog_with(parallelism)?, parallelism))
    }

    /// The catalog's index, written with `parallelism`.
    pub(crate) fn catalog_with(&self, parallelism: Parallelism) -> Result<TantivyIndex, String> {
        self.open(IndexName::Records, |directory| {
            TantivyIndex::open(directory, parallelism)
        })
    }

    /// The acquisitions' index.
    pub(crate) fn acquisitions(&self) -> Result<AcquisitionsIndex, String> {
        self.open(IndexName::Acquisitions, AcquisitionsIndex::open)
    }

    /// The subscriptions' index (docs/specs/serials/subscriptions.md, item 20.1).
    pub(crate) fn subscriptions(&self) -> Result<TantivySubscriptions, String> {
        self.open(IndexName::Subscriptions, TantivySubscriptions::open)
    }

    /// The authorities' index (docs/specs/catalog/editing.md, item 63).
    pub(crate) fn authorities(&self) -> Result<TantivyAuthorities, String> {
        self.open(IndexName::Authorities, TantivyAuthorities::open)
    }

    /// The pages' index (docs/specs/interface/page-builder.md, item 34).
    pub(crate) fn pages(&self) -> Result<PagesIndex, String> {
        self.open(IndexName::Pages, PagesIndex::open)
    }

    /// The index of the Works with no Instance (docs/specs/catalog/moving.md, item 28).
    pub(crate) fn lone_works(&self) -> Result<TantivyLoneWorks, String> {
        self.open(IndexName::LoneWorks, TantivyLoneWorks::open)
    }

    /// The index of the titles of packages without a record
    /// (docs/specs/acquisitions/electronic-resources.md, item 72).
    pub(crate) fn loose_titles(&self) -> Result<LooseTitlesIndex, String> {
        self.open(IndexName::LooseTitles, LooseTitlesIndex::open)
    }

    /// Opens the index `name` with `open`. A damaged one is set aside, and one with changes
    /// the database does not have is dropped: either way a new one takes its place.
    fn open<T: IndexedDocuments>(
        &self,
        name: IndexName,
        open: impl Fn(&Path) -> Result<T, OpenError>,
    ) -> Result<T, String> {
        let root = self.data_dir.join("index");
        let directory = match name {
            IndexName::Records => root.clone(),
            other => root.join(other.code()),
        };
        crate::private_folder(&directory)?;
        let read = |index: T| match index.last_change() {
            Ok(reached) => Ok((index, reached)),
            Err(cause) => Err(OpenError::Damaged(cause.0)),
        };
        let why = match open(&directory).and_then(read) {
            Ok((index, reached)) if reached <= self.newest => return Ok(index),
            // The files are free again once the index is let go of, which is here.
            Ok(_) => Remade::Ahead,
            Err(OpenError::Damaged(_)) => Remade::Damaged,
            Err(refused @ OpenError::Refused(_)) => return Err(refused.to_string()),
        };
        match why {
            Remade::Ahead => emptied(&directory),
            Remade::Damaged => set_aside(&directory, &root.join(ASIDE).join(name.code())),
        }
        .map_err(|e| {
            format!(
                "cannot make the index in {} again: {e}",
                directory.display()
            )
        })?;
        self.remade.borrow_mut().push((name, why));
        open(&directory).map_err(|e| e.to_string())
    }
}
