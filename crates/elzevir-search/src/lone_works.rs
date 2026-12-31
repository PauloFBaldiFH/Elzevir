// SPDX-License-Identifier: GPL-3.0-or-later
//! The index of the Works with no Instance (docs/specs/catalog/moving.md, item 28).
//!
//! It works as the subscriptions' does: one writer, one reader reloaded after each commit,
//! and the outbox cursor saved as each commit's payload.

use std::path::Path;

use elzevir_app::lone_works::{
    LoneWorkBatch, LoneWorkDocument, LoneWorkIndex, LoneWorksFound, MAX_WORDS_CHARS,
};
use elzevir_app::search::SearchError;
use elzevir_app::system_health::IndexedDocuments;
use elzevir_domain::catalog::WorkId;
use tantivy::collector::sort_key::{SortByStaticFastValue, SortByString};
use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, Query, TermQuery};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
    TextOptions, Value,
};
use tantivy::tokenizer::TokenStream;
use tantivy::{Index, IndexReader, Order, TantivyDocument, Term};

use crate::schema::{FOLDED, register_tokenizers};
use crate::storage::{self, OpenError, Writer};
use crate::{error, id};

/// Tantivy's smallest writer budget: these Works are few.
const WRITER_MEMORY: usize = 15 * 1024 * 1024;

const ID: &str = "work";
const TITLE_SORT: &str = "title_order";

pub(crate) struct Fields {
    id: Field,
    words: Field,
    title_sort: Field,
}

pub(crate) fn schema() -> (Schema, Fields) {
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
    storage::mark_written(&mut builder);
    (builder.build(), fields)
}

/// The search index of the Works with no Instance.
pub struct TantivyLoneWorks {
    index: Index,
    fields: Fields,
    writer: Writer,
    reader: IndexReader,
}

impl TantivyLoneWorks {
    /// Opens the index in `directory`, creating it if empty; an index with another schema
    /// is dropped, and the indexer replays the whole outbox into the new one.
    ///
    /// # Errors
    ///
    /// When the index is damaged, or the directory cannot be used or is locked by another writer.
    pub fn open(directory: &Path) -> Result<Self, OpenError> {
        let (schema, fields) = schema();
        Ok(Self::start(storage::opened(directory, schema)?, fields)?)
    }

    /// A new index in memory, for tests and tools.
    ///
    /// # Errors
    ///
    /// When the writer or the reader cannot start.
    pub fn in_memory() -> Result<Self, SearchError> {
        let (schema, fields) = schema();
        Self::start(Index::create_in_ram(schema), fields).map_err(error)
    }

    pub(crate) fn start(index: Index, fields: Fields) -> tantivy::Result<Self> {
        register_tokenizers(&index);
        let reader = storage::reader(&index)?;
        let written = index.clone();
        let writer = Writer::new(reader.clone(), move || {
            written.writer_with_num_threads(1, WRITER_MEMORY)
        })?;
        Ok(Self {
            index,
            fields,
            writer,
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
        self.writer.write(&batch.cursor.to_string(), |writer| {
            let upserts = batch.upserts.iter().map(|document| document.id);
            for work in upserts.chain(batch.removals.iter().copied()) {
                writer.delete_term(Term::from_field_u64(self.fields.id, id(work.0)));
            }
            for document in &batch.upserts {
                writer.add_document(self.document(document))?;
            }
            Ok(())
        })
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
