// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages' search index, beside the catalog's
//! (docs/specs/interface/page-builder.md, item 34). One document per published OPAC page,
//! by its title and the texts readers see.

use std::path::Path;

use elzevir_app::contents::ContentId;
use elzevir_app::page_search::{MAX_FOUND, PageBatch, PageIndex};
use elzevir_app::search::SearchError;
use elzevir_app::system_health::IndexedDocuments;

use crate::storage::OpenError;
use crate::whole::WholeIndex;

/// The index.
pub struct PagesIndex(WholeIndex);

impl PagesIndex {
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

    /// The index over `whole`, for the tests of a disk that fills up.
    #[cfg(test)]
    pub(crate) const fn over(whole: WholeIndex) -> Self {
        Self(whole)
    }
}

impl IndexedDocuments for PagesIndex {
    fn last_change(&self) -> Result<i64, SearchError> {
        Ok(self.0.cursor()?.unwrap_or(0))
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.0.documents())
    }
}

impl PageIndex for PagesIndex {
    fn cursor(&self) -> Result<Option<i64>, SearchError> {
        self.0.cursor()
    }

    fn apply(&self, batch: PageBatch) -> Result<(), SearchError> {
        let all = batch.pages.as_ref().map(|all| {
            all.iter()
                .map(|one| (one.id.0, one.title.as_str(), one.text.as_str()))
        });
        self.0.apply(all, batch.cursor)
    }

    fn find_pages(&self, text: &str) -> Result<Vec<ContentId>, SearchError> {
        let found = self.0.find(text, MAX_FOUND)?;
        Ok(found.into_iter().map(ContentId).collect())
    }
}

#[cfg(test)]
mod tests {
    use tantivy::Index;
    use tantivy::schema::Schema;

    use super::*;
    use elzevir_app::page_search::PageSearchDocument;

    fn page(id: i64, title: &str, text: &str) -> PageSearchDocument {
        PageSearchDocument {
            id: ContentId(id),
            title: title.to_owned(),
            text: text.to_owned(),
        }
    }

    fn found(index: &PagesIndex, text: &str) -> Vec<i64> {
        index
            .find_pages(text)
            .unwrap()
            .into_iter()
            .map(|id| id.0)
            .collect()
    }

    #[test]
    fn a_page_is_found_by_its_title_or_text_and_a_title_counts_more() {
        let index = PagesIndex::in_memory().unwrap();
        assert_eq!(index.cursor().unwrap(), None);
        index
            .apply(PageBatch {
                pages: Some(vec![
                    page(
                        1,
                        "Como emprestar",
                        "Traga o cartão ao balcão; o horário é o mesmo.",
                    ),
                    page(
                        2,
                        "Horário de funcionamento",
                        "Segunda a sexta, das 8h às 20h.",
                    ),
                    page(3, "Sala de estudo", "Mesas e tomadas."),
                ]),
                cursor: 0,
            })
            .unwrap();
        assert_eq!(index.cursor().unwrap(), Some(0));
        // Accents and case are ignored, every word must match, the title counts more.
        assert_eq!(found(&index, "HORARIO"), [2, 1]);
        assert_eq!(found(&index, "cartao balcao"), [1]);
        assert_eq!(found(&index, "mesas balcão"), Vec::<i64>::new());
        assert_eq!(found(&index, " ; "), Vec::<i64>::new());
        // A batch that replaces the pages drops the ones left out; one without keeps them.
        index
            .apply(PageBatch {
                pages: Some(vec![page(3, "Sala de leitura", "Poltronas.")]),
                cursor: 4,
            })
            .unwrap();
        assert_eq!(found(&index, "horario"), Vec::<i64>::new());
        index
            .apply(PageBatch {
                pages: None,
                cursor: 6,
            })
            .unwrap();
        assert_eq!(found(&index, "leitura poltronas"), [3]);
        assert_eq!(index.cursor().unwrap(), Some(6));
    }

    #[test]
    fn an_index_with_another_schema_is_built_again() {
        let directory = tempfile::tempdir().unwrap();
        Index::create_in_dir(directory.path(), Schema::builder().build()).unwrap();
        let index = PagesIndex::open(directory.path()).unwrap();
        assert_eq!(index.cursor().unwrap(), None);
    }
}
