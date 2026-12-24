// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial subscriptions' own index (docs/specs/serials/subscriptions.md, item 20).
//!
//! It works as the catalog's does: one writer, one reader reloaded after each commit, and
//! the outbox cursor saved as each commit's payload.

use std::ops::Bound;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::search::{SearchError, normalized_identifier};
use elzevir_app::subscription_search::{
    MAX_WORDS_CHARS, SubscriptionBatch, SubscriptionDocument, SubscriptionIndex, SubscriptionQuery,
    SubscriptionResults, SubscriptionState, day_number,
};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::system_health::IndexedDocuments;
use elzevir_domain::catalog::IdentifierKind;
use tantivy::collector::sort_key::{SortByStaticFastValue, SortByString};
use tantivy::collector::{Count, TopDocs};
use tantivy::directory::MmapDirectory;
use tantivy::query::{AllQuery, BooleanQuery, Occur, Query, RangeQuery, TermQuery};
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

/// Tantivy's smallest writer budget: subscriptions are few.
const WRITER_MEMORY: usize = 15 * 1024 * 1024;

/// The end date of a subscription without one: after every date.
const NO_END: i64 = i64::MAX;

const ID: &str = "subscription";
const TITLE_SORT: &str = "title_order";

struct Fields {
    id: Field,
    words: Field,
    title_sort: Field,
    branch: Field,
    vendor: Field,
    closed: Field,
    end: Field,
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
        branch: builder.add_u64_field("branch", INDEXED),
        vendor: builder.add_u64_field("vendor", INDEXED),
        closed: builder.add_u64_field("closed", INDEXED),
        end: builder.add_i64_field("end", INDEXED),
    };
    (builder.build(), fields)
}

/// The subscriptions' search index.
pub struct TantivySubscriptions {
    index: Index,
    fields: Fields,
    writer: Mutex<IndexWriter>,
    reader: IndexReader,
}

impl TantivySubscriptions {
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

    fn document(&self, subscription: &SubscriptionDocument) -> TantivyDocument {
        let fields = &self.fields;
        let mut document = TantivyDocument::new();
        document.add_u64(fields.id, id(subscription.id.0));
        document.add_text(fields.words, &subscription.title);
        for issn in &subscription.issns {
            document.add_text(fields.words, issn);
            document.add_text(
                fields.words,
                normalized_identifier(IdentifierKind::Issn, issn),
            );
        }
        if let Some(call_number) = &subscription.call_number {
            document.add_text(fields.words, call_number);
        }
        document.add_text(fields.title_sort, &subscription.title_key);
        document.add_u64(fields.branch, id(subscription.branch.0));
        if let Some(vendor) = subscription.vendor {
            document.add_u64(fields.vendor, id(vendor.0));
        }
        document.add_u64(fields.closed, u64::from(subscription.closed));
        document.add_i64(fields.end, subscription.end_date.map_or(NO_END, day_number));
        document
    }

    /// Every word of `typed` must match, folded as the documents are.
    fn words(&self, typed: &str) -> Result<Vec<Box<dyn Query>>, SearchError> {
        let typed: String = typed.chars().take(MAX_WORDS_CHARS).collect();
        let mut analyzer = self
            .index
            .tokenizer_for_field(self.fields.words)
            .map_err(error)?;
        let mut stream = analyzer.token_stream(&typed);
        let mut clauses: Vec<Box<dyn Query>> = Vec::new();
        while stream.advance() {
            let term = Term::from_field_text(self.fields.words, &stream.token().text);
            clauses.push(Box::new(TermQuery::new(term, IndexRecordOption::Basic)));
        }
        Ok(clauses)
    }

    fn query(&self, asked: &SubscriptionQuery<'_>) -> Result<Box<dyn Query>, SearchError> {
        let fields = &self.fields;
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = self
            .words(asked.words)?
            .into_iter()
            .map(|clause| (Occur::Must, clause))
            .collect();
        let exact = |field, value| -> Box<dyn Query> {
            Box::new(TermQuery::new(
                Term::from_field_u64(field, value),
                IndexRecordOption::Basic,
            ))
        };
        if let Some(branch) = asked.branch {
            clauses.push((Occur::Must, exact(fields.branch, id(branch.0))));
        }
        if let Some(vendor) = asked.vendor {
            clauses.push((Occur::Must, exact(fields.vendor, id(vendor.0))));
        }
        let today = day_number(asked.today);
        let end = |from: Bound<i64>, to: Bound<i64>| -> Box<dyn Query> {
            let term = |day| Term::from_field_i64(fields.end, day);
            Box::new(RangeQuery::new(from.map(term), to.map(term)))
        };
        match asked.state {
            None => {}
            Some(SubscriptionState::Closed) => {
                clauses.push((Occur::Must, exact(fields.closed, 1)));
            }
            Some(SubscriptionState::Open) => {
                clauses.push((Occur::Must, exact(fields.closed, 0)));
                clauses.push((Occur::Must, end(Bound::Included(today), Bound::Unbounded)));
            }
            Some(SubscriptionState::Expired) => {
                clauses.push((Occur::Must, exact(fields.closed, 0)));
                clauses.push((Occur::Must, end(Bound::Unbounded, Bound::Excluded(today))));
            }
        }
        if let Some(ending) = asked.ending {
            // A subscription without an end date is indexed with `NO_END`, so it never
            // ends before a date.
            clauses.push((Occur::Must, exact(fields.closed, 0)));
            let after = if ending.expired_too {
                Bound::Unbounded
            } else {
                Bound::Excluded(today)
            };
            let before = Bound::Excluded(day_number(ending.before));
            clauses.push((Occur::Must, end(after, before)));
        }
        if clauses.is_empty() {
            return Ok(Box::new(AllQuery));
        }
        Ok(Box::new(BooleanQuery::new(clauses)))
    }
}

impl IndexedDocuments for TantivySubscriptions {
    fn last_change(&self) -> Result<i64, SearchError> {
        self.cursor()
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.reader.searcher().num_docs())
    }
}

impl SubscriptionIndex for TantivySubscriptions {
    fn cursor(&self) -> Result<i64, SearchError> {
        let metas = self.index.load_metas().map_err(error)?;
        metas.payload.map_or(Ok(0), |payload| {
            payload
                .parse()
                .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
        })
    }

    fn apply(&self, batch: SubscriptionBatch) -> Result<(), SearchError> {
        // A poisoned lock means an earlier apply panicked; Tantivy discards uncommitted
        // work on the next commit, so the writer is still usable.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = batch
            .upserts
            .iter()
            .map(|document| document.id)
            .chain(batch.removals.iter().copied());
        for subscription in replaced {
            writer.delete_term(Term::from_field_u64(self.fields.id, id(subscription.0)));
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

    fn search(
        &self,
        asked: &SubscriptionQuery<'_>,
        offset: usize,
        limit: usize,
    ) -> Result<SubscriptionResults, SearchError> {
        let query = self.query(asked)?;
        let searcher = self.reader.searcher();
        if limit == 0 {
            let total = searcher.search(&*query, &Count).map_err(error)?;
            return Ok(SubscriptionResults {
                total,
                subscriptions: Vec::new(),
            });
        }
        let order = (
            (SortByString::for_field(TITLE_SORT), Order::Asc),
            (SortByStaticFastValue::<u64>::for_field(ID), Order::Asc),
        );
        let top = TopDocs::with_limit(limit).and_offset(offset);
        let (found, total) = searcher
            .search(&*query, &(top.order_by(order), Count))
            .map_err(error)?;
        let mut subscriptions = Vec::with_capacity(found.len());
        for (_, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            let number = document
                .get_first(self.fields.id)
                .and_then(|value| value.as_u64())
                .and_then(|value| i64::try_from(value).ok())
                .ok_or_else(|| SearchError("a subscription document has no number".to_owned()))?;
            subscriptions.push(SubscriptionId(number));
        }
        Ok(SubscriptionResults {
            total,
            subscriptions,
        })
    }
}

#[cfg(test)]
#[path = "subscriptions_tests.rs"]
mod tests;
