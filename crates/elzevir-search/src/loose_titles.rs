// SPDX-License-Identifier: GPL-3.0-or-later
//! The search index of the titles of packages that have no record, beside the catalog's
//! (docs/specs/acquisitions/electronic-resources.md, item 72).

use std::path::Path;

use elzevir_app::online_collection::title_search::{
    LooseTitleBatch, LooseTitleIndex, MAX_FOUND, asked,
};
use elzevir_app::online_collection::titles::TitleId;
use elzevir_app::search::SearchError;
use elzevir_app::system_health::IndexedDocuments;

use crate::storage::OpenError;
use crate::whole::WholeIndex;

/// The index.
pub struct LooseTitlesIndex(WholeIndex);

impl LooseTitlesIndex {
    /// Opens the index in `directory`, creating it if empty; one built with another schema
    /// is dropped, and the indexer fills the new one from storage.
    ///
    /// # Errors
    ///
    /// When the index is damaged, or the directory cannot be used or is locked by another writer.
    pub fn open(directory: &Path) -> Result<Self, OpenError> {
        WholeIndex::open(directory).map(Self)
    }

    /// A new index in memory, for tests and tools.
    ///
    /// # Errors
    ///
    /// When the writer or the reader cannot start.
    pub fn in_memory() -> Result<Self, SearchError> {
        WholeIndex::in_memory().map(Self)
    }
}

impl IndexedDocuments for LooseTitlesIndex {
    fn last_change(&self) -> Result<i64, SearchError> {
        Ok(self.0.cursor()?.unwrap_or(0))
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.0.documents())
    }
}

impl LooseTitleIndex for LooseTitlesIndex {
    fn cursor(&self) -> Result<Option<i64>, SearchError> {
        self.0.cursor()
    }

    fn apply(&self, batch: LooseTitleBatch) -> Result<(), SearchError> {
        let all = batch.titles.as_ref().map(|all| {
            all.iter()
                .map(|one| (one.id.0, one.name.as_str(), one.others.as_str()))
        });
        self.0.apply(all, batch.cursor)
    }

    fn find_titles(&self, text: &str) -> Result<Vec<TitleId>, SearchError> {
        let found = self.0.find(&asked(text), MAX_FOUND)?;
        Ok(found.into_iter().map(TitleId).collect())
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::online_collection::title_search::LooseTitle;

    use super::*;

    #[test]
    fn a_title_is_found_by_its_name_by_its_number_and_by_its_author() {
        let index = LooseTitlesIndex::in_memory().unwrap();
        let title = |id, name: &str, others: &str| LooseTitle {
            id: TitleId(id),
            name: name.to_owned(),
            others: others.to_owned(),
        };
        let titles = vec![
            title(1, "Revista de Botânica", "12345678 87654321 "),
            title(2, "Botânica geral", " 9788500000001 Souza"),
        ];
        index
            .apply(LooseTitleBatch {
                titles: Some(titles),
                cursor: 3,
            })
            .unwrap();
        let found = |text| {
            let found = index.find_titles(text).unwrap();
            found.into_iter().map(|id| id.0).collect::<Vec<_>>()
        };
        assert_eq!(found("revista BOTANICA"), [1]);
        assert_eq!(found("1234-5678"), [1]);
        assert_eq!(found("978-85-000-0000-1"), [2]);
        assert_eq!(found("souza"), [2]);
        assert!(found("zoologia").is_empty());
        assert_eq!((index.cursor(), index.documents()), (Ok(Some(3)), Ok(2)));
    }
}
