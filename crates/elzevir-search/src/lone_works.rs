// SPDX-License-Identifier: GPL-3.0-or-later
//! The index of the Works with no Instance (docs/specs/catalog/moving.md, item 28).
//!
//! It works as the subscriptions' does: one writer, one reader reloaded after each commit,
//! and the outbox cursor saved as each commit's payload.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::lone_works::{
    LoneWorkBatch, LoneWorkDocument, LoneWorkIndex, LoneWorksFound, MAX_WORDS_CHARS,
};
use elzevir_app::search::SearchError;
use elzevir_app::system_health::IndexedDocuments;
use elzevir_domain::catalog::WorkId;
use tantivy::collector::sort_key::{SortByStaticFastValue, SortByString};
use tantivy::collector::{Count, TopDocs};
use tantivy::directory::MmapDirectory;
use tantivy::query::{BooleanQuery, Query, TermQuery};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
    TextOptions, Value,
};
use tantivy::tokenizer::TokenStream;
use tantivy::{
    Index, IndexReader, IndexSettings, IndexWriter, Order, ReloadPolicy, TantivyDocument, Term,
};

use crate::schema::{FOLDED, register_tokenizers};
use crate::{error, id};

/// Tantivy's smallest writer budget: these Works are few.
const WRITER_MEMORY: usize = 15 * 1024 * 1024;

const ID: &str = "work";
const TITLE_SORT: &str = "title_order";

struct Fields {
    id: Field,
    words: Field,
    title_sort: Field,
}

fn schema() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(FOLDED)
            .set_index_option(IndexRecordOption::Basic),
    );
    let fields = Fields {
        id: builder.add_u64_field(ID, INDEXED | FAST | STORED),
        words: builder.add_text_field("words", words),
        title_sort: builder.add_text_field(TITLE_SORT, STRING | FAST),
    };
    (builder.build(), fields)
}

/// The search index of the Works with no Instance.
pub struct TantivyLoneWorks {
    index: Index,
    fields: Fields,
    writer: Mutex<IndexWriter>,
    reader: IndexReader,
}

impl TantivyLoneWorks {
    /// Opens the index in `directory`, creating it if empty; an index with another schema
    /// is dropped, and the indexer replays the whole outbox into the new one.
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
        let index = Index::open_or_create(opened, schema).map_err(error)?;
        Self::start(index, fields)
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

    fn document(&self, work: &LoneWorkDocument) -> TantivyDocument {
        let mut document = TantivyDocument::new();
        document.add_u64(self.fields.id, id(work.id.0));
        document.add_text(self.fields.words, &work.title);
        for contributor in &work.contributors {
            document.add_text(self.fields.words, contributor);
        }
        document.add_text(self.fields.title_sort, &work.title_key);
        document
    }

    /// One clause for each word of `text`, folded as the documents are.
    fn words(&self, text: &str) -> Result<Vec<Box<dyn Query>>, SearchError> {
        let text: String = text.chars().take(MAX_WORDS_CHARS).collect();
        let words = self.fields.words;
        let mut analyzer = self.index.tokenizer_for_field(words).map_err(error)?;
        let mut stream = analyzer.token_stream(&text);
        let mut clauses: Vec<Box<dyn Query>> = Vec::new();
        while stream.advance() {
            let term = Term::from_field_text(words, &stream.token().text);
            clauses.push(Box::new(TermQuery::new(term, IndexRecordOption::Basic)));
        }
        Ok(clauses)
    }
}

impl IndexedDocuments for TantivyLoneWorks {
    fn last_change(&self) -> Result<i64, SearchError> {
        self.cursor()
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.reader.searcher().num_docs())
    }
}

impl LoneWorkIndex for TantivyLoneWorks {
    fn cursor(&self) -> Result<i64, SearchError> {
        let metas = self.index.load_metas().map_err(error)?;
        metas.payload.map_or(Ok(0), |payload| {
            payload
                .parse()
                .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
        })
    }

    fn apply(&self, batch: LoneWorkBatch) -> Result<(), SearchError> {
        // A poisoned lock means an earlier apply panicked; Tantivy discards uncommitted
        // work on the next commit, so the writer is still usable.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let upserts = batch.upserts.iter().map(|document| document.id);
        for work in upserts.chain(batch.removals.iter().copied()) {
            writer.delete_term(Term::from_field_u64(self.fields.id, id(work.0)));
        }
        for document in &batch.upserts {
            writer
                .add_document(self.document(document))
                .map_err(error)?;
        }
        let mut commit = writer.prepare_commit().map_err(error)?;
        commit.set_payload(&batch.cursor.to_string());
        commit.commit().map_err(error)?;
        drop(writer);
        self.reader.reload().map_err(error)
    }

    fn search(&self, text: &str, limit: usize) -> Result<LoneWorksFound, SearchError> {
        let clauses = self.words(text)?;
        if clauses.is_empty() || limit == 0 {
            return Ok(LoneWorksFound::default());
        }
        let query = BooleanQuery::intersection(clauses);
        let searcher = self.reader.searcher();
        let order = (
            (SortByString::for_field(TITLE_SORT), Order::Asc),
            (SortByStaticFastValue::<u64>::for_field(ID), Order::Asc),
        );
        let top = TopDocs::with_limit(limit).order_by(order);
        let (found, total) = searcher.search(&query, &(top, Count)).map_err(error)?;
        let mut works = Vec::with_capacity(found.len());
        for (_, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            let number = document
                .get_first(self.fields.id)
                .and_then(|value| value.as_u64())
                .and_then(|value| i64::try_from(value).ok())
                .ok_or_else(|| SearchError("a Work's document has no number".to_owned()))?;
            works.push(WorkId(number));
        }
        Ok(LoneWorksFound { total, works })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(id: i64, title: &str, contributor: &str) -> LoneWorkDocument {
        LoneWorkDocument {
            id: WorkId(id),
            title: title.to_owned(),
            title_key: title.to_lowercase(),
            contributors: vec![contributor.to_owned()],
        }
    }

    #[test]
    fn every_word_typed_matches_the_title_or_a_contributor_without_accents() {
        let directory = tempfile::tempdir().unwrap();
        let index = TantivyLoneWorks::open(directory.path()).unwrap();
        let machado = "Assis, Machado de, 1839-1908";
        index
            .apply(LoneWorkBatch {
                upserts: vec![
                    work(3, "Memórias póstumas de Brás Cubas", machado),
                    work(2, "Dom Casmurro", machado),
                    work(5, "Dom Quixote", "Cervantes Saavedra, Miguel de"),
                ],
                removals: Vec::new(),
                cursor: 7,
            })
            .unwrap();
        let found = |text: &str, limit| {
            let found = index.search(text, limit).unwrap();
            let works: Vec<i64> = found.works.iter().map(|work| work.0).collect();
            (found.total, works)
        };
        assert_eq!(found("machado", 8), (2, vec![2, 3]));
        assert_eq!(found("dom", 1), (2, vec![2]));
        assert_eq!(found("memorias assis", 8), (1, vec![3]));
        assert_eq!(found("dom alienista", 8), (0, vec![]));
        assert_eq!(found(" . ", 8), (0, vec![]));

        index
            .apply(LoneWorkBatch {
                upserts: vec![work(5, "O engenhoso fidalgo", "Cervantes Saavedra")],
                removals: vec![WorkId(2)],
                cursor: 9,
            })
            .unwrap();
        assert_eq!(found("dom", 8), (0, vec![]));
        drop(index);
        let index = TantivyLoneWorks::open(directory.path()).unwrap();
        assert_eq!(index.cursor().unwrap(), 9);
        assert_eq!(index.search("cervantes", 8).unwrap().works, vec![WorkId(5)]);
    }
}
