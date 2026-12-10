// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions' search index, beside the catalog's, with Tantivy
//! (docs/specs/acquisitions/suggestions.md, item 25). One document per purchase
//! suggestion now; orders and vendors join it in later tasks under their own `kind`.
//! Like the catalog's, it owns its only writer and one shared reader, and each commit
//! stores the outbox cursor it reaches as its payload.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::acquisition_search::{
    AcquisitionBatch, AcquisitionIndex, MAX_FOUND, SuggestionDocument,
};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::SearchError;
use tantivy::collector::TopDocs;
use tantivy::collector::sort_key::SortByStaticFastValue;
use tantivy::directory::MmapDirectory;
use tantivy::query::{BooleanQuery, Occur, Query, TermQuery};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
    TextOptions, Value,
};
use tantivy::tokenizer::TokenStream;
use tantivy::{
    Index, IndexReader, IndexSettings, IndexWriter, Order, ReloadPolicy, TantivyDocument, Term,
};

use crate::schema::{FOLDED, register_tokenizers};

/// Writer memory: one thread, the least Tantivy takes with room to spare.
const WRITER_MEMORY: usize = 32 * 1024 * 1024;

/// The `kind` of a suggestion's document.
const SUGGESTION: &str = "suggestion";

/// The fields of the acquisitions schema.
struct Fields {
    /// What the document is: `suggestion` (orders and vendors later).
    kind: Field,
    /// The suggestion's id.
    id: Field,
    /// Title, author, publisher and series, as words.
    words: Field,
    /// The ISBN without hyphens.
    isbn: Field,
    /// The status's name.
    status: Field,
    /// The branch's id; none for a suggestion without one.
    branch: Field,
    /// Whether staff archived it.
    archived: Field,
}

fn schema() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(FOLDED)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let fields = Fields {
        kind: builder.add_text_field("kind", STRING),
        id: builder.add_u64_field("id", INDEXED | STORED | FAST),
        words: builder.add_text_field("words", words),
        isbn: builder.add_text_field("isbn", STRING),
        status: builder.add_text_field("status", STRING),
        branch: builder.add_u64_field("branch", INDEXED),
        archived: builder.add_bool_field("archived", INDEXED),
    };
    (builder.build(), fields)
}

/// The acquisitions' search index.
pub struct AcquisitionsIndex {
    index: Index,
    fields: Fields,
    writer: Mutex<IndexWriter>,
    reader: IndexReader,
}

impl AcquisitionsIndex {
    /// Opens the index in `directory`, creating it if empty; one built with another schema
    /// is dropped, and with no cursor the indexer replays the whole outbox into the new
    /// one.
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

    fn document(&self, source: &SuggestionDocument) -> TantivyDocument {
        let fields = &self.fields;
        let mut document = TantivyDocument::default();
        document.add_text(fields.kind, SUGGESTION);
        document.add_u64(fields.id, id(source.id.0));
        let typed = [&source.author, &source.publisher, &source.series];
        document.add_text(fields.words, &source.title);
        for text in typed.into_iter().flatten() {
            document.add_text(fields.words, text);
        }
        if let Some(isbn) = &source.isbn {
            document.add_text(fields.isbn, isbn);
        }
        document.add_text(fields.status, source.status.as_str());
        if let Some(branch) = source.branch {
            document.add_u64(fields.branch, id(branch.0));
        }
        document.add_bool(fields.archived, source.archived);
        document
    }

    /// The words of `text` as the index keeps them.
    fn terms(&self, text: &str) -> Vec<Term> {
        // `start` registers the tokenizer before anything else touches the index.
        let Some(mut analyzer) = self.index.tokenizers().get(FOLDED) else {
            return Vec::new();
        };
        let mut stream = analyzer.token_stream(text);
        let mut terms = Vec::new();
        while stream.advance() {
            terms.push(Term::from_field_text(
                self.fields.words,
                &stream.token().text,
            ));
        }
        terms
    }

    fn query(&self, text: &str) -> Option<Box<dyn Query>> {
        let suggestion: Box<dyn Query> = Box::new(TermQuery::new(
            Term::from_field_text(self.fields.kind, SUGGESTION),
            IndexRecordOption::Basic,
        ));
        let words = self.terms(text);
        let isbn = SuggestionDocument::isbn_key(text);
        let mut either: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        if !words.is_empty() {
            let all = words
                .into_iter()
                .map(|term| {
                    let query: Box<dyn Query> =
                        Box::new(TermQuery::new(term, IndexRecordOption::Basic));
                    (Occur::Must, query)
                })
                .collect();
            either.push((Occur::Should, Box::new(BooleanQuery::new(all))));
        }
        if !isbn.is_empty() {
            either.push((
                Occur::Should,
                Box::new(TermQuery::new(
                    Term::from_field_text(self.fields.isbn, &isbn),
                    IndexRecordOption::Basic,
                )),
            ));
        }
        if either.is_empty() {
            return None;
        }
        Some(Box::new(BooleanQuery::new(vec![
            (Occur::Must, suggestion),
            (Occur::Must, Box::new(BooleanQuery::new(either))),
        ])))
    }
}

impl AcquisitionIndex for AcquisitionsIndex {
    fn cursor(&self) -> Result<i64, SearchError> {
        let metas = self.index.load_metas().map_err(error)?;
        metas.payload.map_or(Ok(0), |payload| {
            payload
                .parse()
                .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
        })
    }

    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
        // A poisoned lock means an earlier apply panicked; Tantivy discards uncommitted
        // work on the next commit, so the writer is still usable.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = batch
            .upserts
            .iter()
            .map(|document| document.id)
            .chain(batch.removals.iter().copied());
        for suggestion in replaced {
            // Only suggestions are in the index yet; orders and vendors will key their
            // documents by kind as well as id.
            writer.delete_term(Term::from_field_u64(self.fields.id, id(suggestion.0)));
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

    fn find_suggestions(&self, text: &str) -> Result<Vec<SuggestionId>, SearchError> {
        let Some(query) = self.query(text) else {
            return Ok(Vec::new());
        };
        let searcher = self.reader.searcher();
        let top = TopDocs::with_limit(MAX_FOUND)
            .order_by((SortByStaticFastValue::<u64>::for_field("id"), Order::Asc));
        let found = searcher.search(&query, &top).map_err(error)?;
        let mut ids = Vec::with_capacity(found.len());
        for (_, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            if let Some(value) = document.get_first(self.fields.id).and_then(|v| v.as_u64())
                && let Ok(value) = i64::try_from(value)
            {
                ids.push(SuggestionId(value));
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
    use elzevir_domain::catalog::BranchId;
    use elzevir_domain::suggestion::SuggestionStatus;

    use super::*;

    fn suggestion(id: i64, title: &str) -> SuggestionDocument {
        SuggestionDocument {
            id: SuggestionId(id),
            title: title.to_owned(),
            author: None,
            publisher: None,
            series: None,
            isbn: None,
            status: SuggestionStatus::Pending,
            branch: Some(BranchId(1)),
            archived: false,
        }
    }

    fn found(index: &AcquisitionsIndex, text: &str) -> Vec<i64> {
        index
            .find_suggestions(text)
            .unwrap()
            .into_iter()
            .map(|id| id.0)
            .collect()
    }

    #[test]
    fn a_suggestion_is_found_by_its_words_or_its_isbn() {
        let index = AcquisitionsIndex::in_memory().unwrap();
        let rios = SuggestionDocument {
            author: Some("Clara Mendes".to_owned()),
            publisher: Some("Editora Serra".to_owned()),
            isbn: Some(SuggestionDocument::isbn_key("85-7232-040-x")),
            ..suggestion(1, "Rios do interior")
        };
        let lagoa = SuggestionDocument {
            series: Some("Coleção Águas".to_owned()),
            ..suggestion(2, "Histórias da lagoa")
        };
        index
            .apply(AcquisitionBatch {
                upserts: vec![rios, lagoa],
                removals: Vec::new(),
                cursor: 7,
            })
            .unwrap();
        assert_eq!(index.cursor().unwrap(), 7);
        assert_eq!(found(&index, "rios"), [1]);
        assert_eq!(found(&index, "MENDES interior"), [1]);
        assert_eq!(found(&index, "serra"), [1]);
        // Accents and case are ignored, and every word must match.
        assert_eq!(found(&index, "historias AGUAS"), [2]);
        assert_eq!(found(&index, "historias serra"), Vec::<i64>::new());
        assert_eq!(found(&index, "857232040X"), [1]);
        assert_eq!(found(&index, "85-7232-040-x"), [1]);
        assert_eq!(found(&index, "  "), Vec::<i64>::new());
        // A removed suggestion is no longer found; a changed one is found by its new words.
        index
            .apply(AcquisitionBatch {
                upserts: vec![suggestion(2, "Contos do rio")],
                removals: vec![SuggestionId(1)],
                cursor: 9,
            })
            .unwrap();
        assert_eq!(found(&index, "mendes"), Vec::<i64>::new());
        assert_eq!(found(&index, "contos rio"), [2]);
        assert_eq!(found(&index, "lagoa"), Vec::<i64>::new());
    }

    #[test]
    fn an_index_with_another_schema_is_rebuilt() {
        let directory = tempfile::tempdir().unwrap();
        let other = Schema::builder().build();
        Index::create_in_dir(directory.path(), other).unwrap();
        let index = AcquisitionsIndex::open(directory.path()).unwrap();
        assert_eq!(index.cursor().unwrap(), 0);
    }
}
