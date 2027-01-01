// SPDX-License-Identifier: GPL-3.0-or-later
//! A small search index with a number, a title, and a text in each document, with Tantivy.
//! Every change replaces them all. Like the catalog's, it owns its only writer and one shared
//! reader, and each commit stores the outbox cursor it reaches as its payload.

use std::path::Path;

use elzevir_app::search::SearchError;
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, BoostQuery, Occur, Query, TermQuery};
use tantivy::schema::{
    Field, INDEXED, IndexRecordOption, STORED, Schema, TextFieldIndexing, TextOptions, Value,
};
use tantivy::tokenizer::TokenStream;
use tantivy::{Index, IndexReader, TantivyDocument, Term};

use crate::schema::{FOLDED, register_tokenizers};
use crate::storage::{self, OpenError, Writer};

/// Writer memory: one thread, the least Tantivy takes with room to spare.
const WRITER_MEMORY: usize = 32 * 1024 * 1024;

/// How much more a word in the title counts than one in the text.
const TITLE_BOOST: f32 = 2.0;

/// The fields of the schema.
pub(crate) struct Fields {
    /// What it is of.
    id: Field,
    /// Its title, as words.
    title: Field,
    /// Its other words.
    text: Field,
}

pub(crate) fn schema() -> (Schema, Fields) {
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
    storage::mark_written(&mut builder);
    (builder.build(), fields)
}

/// The index.
pub(crate) struct WholeIndex {
    index: Index,
    fields: Fields,
    writer: Writer,
    reader: IndexReader,
}

impl WholeIndex {
    /// Opens the index in `directory`, creating it if empty; one built with another schema
    /// is dropped, and the indexer fills the new one from storage.
    ///
    /// # Errors
    ///
    /// When the index is damaged, or the directory cannot be used or is locked by another writer.
    pub(crate) fn open(directory: &Path) -> Result<Self, OpenError> {
        let (schema, fields) = schema();
        Ok(Self::start(storage::opened(directory, schema)?, fields)?)
    }

    /// A new index in memory, for tests and tools.
    ///
    /// # Errors
    ///
    /// When the writer or the reader cannot start.
    pub(crate) fn in_memory() -> Result<Self, SearchError> {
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

    fn document(&self, (number, title, text): (i64, &str, &str)) -> TantivyDocument {
        let mut document = TantivyDocument::default();
        document.add_u64(self.fields.id, id(number));
        document.add_text(self.fields.title, title);
        document.add_text(self.fields.text, text);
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

    /// How many it holds.
    pub(crate) fn documents(&self) -> u64 {
        self.reader.searcher().num_docs()
    }

    /// The last outbox id in it; `None` when it was never built.
    pub(crate) fn cursor(&self) -> Result<Option<i64>, SearchError> {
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

    /// Puts `all`, each with its number, its title, and its other words, in the place of what
    /// it held, or keeps that; and commits it with `cursor`.
    pub(crate) fn apply<'a>(
        &self,
        all: Option<impl Iterator<Item = (i64, &'a str, &'a str)>>,
        cursor: i64,
    ) -> Result<(), SearchError> {
        self.writer.write(&cursor.to_string(), |writer| {
            if let Some(all) = all {
                writer.delete_all_documents()?;
                for one in all {
                    writer.add_document(self.document(one))?;
                }
            }
            Ok(())
        })
    }

    /// The numbers of those with every word of `text`, best first; at most `most`.
    pub(crate) fn find(&self, text: &str, most: usize) -> Result<Vec<i64>, SearchError> {
        let Some(query) = self.query(text) else {
            return Ok(Vec::new());
        };
        let searcher = self.reader.searcher();
        let found = searcher
            .search(&query, &TopDocs::with_limit(most).order_by_score())
            .map_err(error)?;
        let mut ids = Vec::with_capacity(found.len());
        for (_, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            if let Some(value) = document.get_first(self.fields.id).and_then(|v| v.as_u64())
                && let Ok(value) = i64::try_from(value)
            {
                ids.push(value);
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
