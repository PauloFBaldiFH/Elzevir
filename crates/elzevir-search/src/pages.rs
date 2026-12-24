// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages' search index, beside the catalog's, with Tantivy
//! (docs/specs/interface/page-builder.md, item 34). One document per published OPAC page,
//! by its title and the texts readers see; every change replaces them all. Like the
//! catalog's, it owns its only writer and one shared reader, and each commit stores the
//! outbox cursor it reaches as its payload.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::contents::ContentId;
use elzevir_app::page_search::{MAX_FOUND, PageBatch, PageIndex, PageSearchDocument};
use elzevir_app::search::SearchError;
use elzevir_app::system_health::IndexedDocuments;
use tantivy::collector::TopDocs;
use tantivy::directory::MmapDirectory;
use tantivy::query::{BooleanQuery, BoostQuery, Occur, Query, TermQuery};
use tantivy::schema::{
    Field, INDEXED, IndexRecordOption, STORED, Schema, TextFieldIndexing, TextOptions, Value,
};
use tantivy::tokenizer::TokenStream;
use tantivy::{
    Index, IndexReader, IndexSettings, IndexWriter, ReloadPolicy, TantivyDocument, Term,
};

use crate::schema::{FOLDED, register_tokenizers};

/// Writer memory: one thread, the least Tantivy takes with room to spare.
const WRITER_MEMORY: usize = 32 * 1024 * 1024;

/// How much more a word in the title counts than one in the text.
const TITLE_BOOST: f32 = 2.0;

/// The fields of the pages' schema.
struct Fields {
    /// The page's id.
    id: Field,
    /// Its title, as words.
    title: Field,
    /// The texts readers see in it, as words.
    text: Field,
}

fn schema() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(FOLDED)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let fields = Fields {
        id: builder.add_u64_field("id", INDEXED | STORED),
        title: builder.add_text_field("title", words.clone()),
        text: builder.add_text_field("text", words),
    };
    (builder.build(), fields)
}

/// The pages' search index.
pub struct PagesIndex {
    index: Index,
    fields: Fields,
    writer: Mutex<IndexWriter>,
    reader: IndexReader,
}

impl PagesIndex {
    /// Opens the index in `directory`, creating it if empty; one built with another schema
    /// is dropped, and the indexer fills the new one from storage.
    ///
    /// # Errors
    ///
    /// When the directory cannot be opened or emptied, or is locked by another writer.
    pub fn open(directory: &Path) -> Result<Self, SearchError> {
        let (schema, fields) = schema();
        let opened = MmapDirectory::open(directory).map_err(error)?;
        if Index::exists(&opened).map_err(error)?
            && Index::open(opened.clone()).map_err(error)?.schema() != schema
        {
            drop(opened);
            std::fs::remove_dir_all(directory).map_err(error)?;
            std::fs::create_dir_all(directory).map_err(error)?;
            let fresh = MmapDirectory::open(directory).map_err(error)?;
            let index = Index::create(fresh, schema, IndexSettings::default()).map_err(error)?;
            return Self::start(index, fields);
        }
        Self::start(
            Index::open_or_create(opened, schema).map_err(error)?,
            fields,
        )
    }

    /// A new index in memory, for tests and tools.
    ///
    /// # Errors
    ///
    /// When the writer or the reader cannot start.
    pub fn in_memory() -> Result<Self, SearchError> {
        let (schema, fields) = schema();
        Self::start(Index::create_in_ram(schema), fields)
    }

    fn start(index: Index, fields: Fields) -> Result<Self, SearchError> {
        register_tokenizers(&index);
        let writer = index
            .writer_with_num_threads(1, WRITER_MEMORY)
            .map_err(error)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(error)?;
        Ok(Self {
            index,
            fields,
            writer: Mutex::new(writer),
            reader,
        })
    }

    fn document(&self, source: &PageSearchDocument) -> TantivyDocument {
        let mut document = TantivyDocument::default();
        document.add_u64(self.fields.id, id(source.id.0));
        document.add_text(self.fields.title, &source.title);
        document.add_text(self.fields.text, &source.text);
        document
    }

    /// The words of `text` as the index keeps them.
    fn words(&self, text: &str) -> Vec<String> {
        // `start` registers the tokenizer before anything else touches the index.
        let Some(mut analyzer) = self.index.tokenizers().get(FOLDED) else {
            return Vec::new();
        };
        let mut stream = analyzer.token_stream(text);
        let mut words = Vec::new();
        while stream.advance() {
            words.push(stream.token().text.clone());
        }
        words
    }

    /// Every word of `text` in the title or the text, a title counting more.
    fn query(&self, text: &str) -> Option<BooleanQuery> {
        let words = self.words(text);
        if words.is_empty() {
            return None;
        }
        let all = words
            .iter()
            .map(|word| {
                let title: Box<dyn Query> = Box::new(BoostQuery::new(
                    Box::new(TermQuery::new(
                        Term::from_field_text(self.fields.title, word),
                        IndexRecordOption::WithFreqs,
                    )),
                    TITLE_BOOST,
                ));
                let text: Box<dyn Query> = Box::new(TermQuery::new(
                    Term::from_field_text(self.fields.text, word),
                    IndexRecordOption::WithFreqs,
                ));
                let either: Box<dyn Query> = Box::new(BooleanQuery::new(vec![
                    (Occur::Should, title),
                    (Occur::Should, text),
                ]));
                (Occur::Must, either)
            })
            .collect();
        Some(BooleanQuery::new(all))
    }
}

impl IndexedDocuments for PagesIndex {
    fn last_change(&self) -> Result<i64, SearchError> {
        Ok(self.cursor()?.unwrap_or(0))
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.reader.searcher().num_docs())
    }
}

impl PageIndex for PagesIndex {
    fn cursor(&self) -> Result<Option<i64>, SearchError> {
        let metas = self.index.load_metas().map_err(error)?;
        metas
            .payload
            .map(|payload| {
                payload
                    .parse()
                    .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
            })
            .transpose()
    }

    fn apply(&self, batch: PageBatch) -> Result<(), SearchError> {
        // A poisoned lock means an earlier apply panicked; Tantivy discards uncommitted
        // work on the next commit, so the writer is still usable.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(pages) = &batch.pages {
            writer.delete_all_documents().map_err(error)?;
            for page in pages {
                writer.add_document(self.document(page)).map_err(error)?;
            }
        }
        let mut commit = writer.prepare_commit().map_err(error)?;
        commit.set_payload(&batch.cursor.to_string());
        commit.commit().map_err(error)?;
        drop(writer);
        self.reader.reload().map_err(error)
    }

    fn find_pages(&self, text: &str) -> Result<Vec<ContentId>, SearchError> {
        let Some(query) = self.query(text) else {
            return Ok(Vec::new());
        };
        let searcher = self.reader.searcher();
        let found = searcher
            .search(&query, &TopDocs::with_limit(MAX_FOUND).order_by_score())
            .map_err(error)?;
        let mut ids = Vec::with_capacity(found.len());
        for (_, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            if let Some(value) = document.get_first(self.fields.id).and_then(|v| v.as_u64())
                && let Ok(value) = i64::try_from(value)
            {
                ids.push(ContentId(value));
            }
        }
        Ok(ids)
    }
}

/// An id as the index stores it; ids are never negative.
fn id(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

fn error(e: impl std::fmt::Display) -> SearchError {
    SearchError(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
