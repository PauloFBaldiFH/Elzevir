// SPDX-License-Identifier: GPL-3.0-or-later
//! Full-text search over the catalog with Tantivy (docs/specs/catalog/search.md).
//!
//! [`TantivyIndex`] implements the [`SearchIndex`] port. It owns the only index writer
//! (one owner, like the SQLite writer) and one shared [`IndexReader`], reloaded after each
//! commit and never opened per request (docs/architecture/03-reconstruction-strategy.md,
//! §2.3). Each commit stores the outbox cursor it reaches as the commit payload, so the
//! documents and the cursor can never disagree after a crash.

mod acquisitions;
mod among;
mod authorities;
mod browse;
mod carousel;
mod facet_cache;
mod facets;
mod fields;
mod merge;
mod pages;
mod schema;
mod spelling;
mod subscriptions;
mod visibility;

pub use acquisitions::AcquisitionsIndex;
pub use authorities::TantivyAuthorities;
pub use pages::PagesIndex;

use std::collections::HashSet;
use std::ops::Bound;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, PoisonError};

use elzevir_app::field_search::{Truncation, WordMatch};
use elzevir_app::listing::sort_key;
use elzevir_app::material::{CarrierKind, ContentKind, Material};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::repository::DepositState;
use elzevir_app::search::{
    ANY_DEPOSIT, Facet, FacetCounts, Filter, IndexBatch, OpacVisibility, SearchDocument,
    SearchError, SearchHit, SearchIndex, SearchQuery, SearchResults, SearchScope, Sort,
    file_format, normalized_identifier,
};
use elzevir_domain::catalog::{HubId, IdentifierKind, InstanceId, WorkId};
use tantivy::collector::sort_key::{SortByStaticFastValue, SortByString};
use tantivy::collector::{Count, TopDocs};
use tantivy::directory::MmapDirectory;
use tantivy::query::{
    AllQuery, BooleanQuery, BoostQuery, Occur, Query, QueryParser, RangeQuery, RegexQuery,
    TermQuery,
};
use tantivy::schema::{IndexRecordOption, Schema, Value};
use tantivy::{
    DocAddress, Document, Index, IndexReader, IndexSettings, IndexWriter, Order, ReloadPolicy,
    Score, Searcher, TantivyDocument, Term,
};

pub use crate::subscriptions::TantivySubscriptions;

use crate::facets::FacetCollector;
use crate::schema::{
    ACQUIRED_FIRST, ACQUIRED_LAST, AUTHOR_SORT, Fields, HUB_FAMILY, SHELF_SORT, TITLE_SORT,
    YEAR_SORT,
};
use crate::visibility::audience;

/// Index writer memory per indexing thread. Tantivy needs at least 15 MB per thread.
const MEMORY_PER_THREAD: usize = 32 * 1024 * 1024;

/// Tantivy refuses more indexing threads than this.
const MAX_THREADS: usize = 8;

/// The whole catalog's facet counts and the searcher generation they were counted in.
type WholeCounts = (u64, Arc<FacetCounts>);

/// The catalog's search index.
pub struct TantivyIndex {
    index: Index,
    fields: Fields,
    catalog_query_schema: Schema,
    /// The catalog's fields and the digital collection names, for a repository search.
    repository_query_schema: Schema,
    writer: Mutex<IndexWriter>,
    reader: IndexReader,
    /// The facets of the whole catalog, every value of each, by searcher generation, for
    /// each scope: every browsing page shows them, a page with filters
    /// counts each filtered facet as if its filters were not there, and they change only
    /// with a commit.
    whole: Mutex<[Option<WholeCounts>; 3]>,
    /// The counts of the searches asked lately, other than the whole catalog's
    /// (docs/specs/catalog/facets.md, item 12a).
    counted: facet_cache::FacetCache,
    /// The numbered values of the facets (docs/performance/2026-12-otimizacao.md, step 2).
    facet_terms: Arc<facets::FacetTerms>,
    /// The families with more than one Instance, by searcher generation, for counting.
    shared: Mutex<Option<(u64, Arc<HashSet<u64>>)>>,
    /// Whether the search box completes each word, as Koha's `QueryAutoTruncate`
    /// (docs/specs/catalog/search.md, item 5a).
    complete_words: bool,
    /// The database's word on what the public may not see, once set
    /// (docs/specs/catalog/opac-visibility.md, item 7).
    visibility: Option<Arc<dyn OpacVisibility>>,
    /// The outbox cursor of the newest searcher: stored after each reload, so a searcher
    /// taken after reading it holds at least the changes up to it.
    searchable: AtomicI64,
}

impl TantivyIndex {
    /// Opens the index in `directory`, creating it if empty. `parallelism` sets the
    /// writer's indexing threads (`ELZEVIR_SERIAL=index` gives one).
    ///
    /// # Errors
    ///
    /// When the directory cannot be opened or emptied, or is already locked by another
    /// writer.
    pub fn open(directory: &Path, parallelism: Parallelism) -> Result<Self, SearchError> {
        let (schema, fields) = schema::build();
        let opened = MmapDirectory::open(directory).map_err(error)?;
        if Index::exists(&opened).map_err(error)?
            && Index::open(opened.clone()).map_err(error)?.schema() != schema
        {
            // The index is derived data: an index built with another schema is dropped,
            // and with no cursor the indexer replays the whole outbox into the new one.
            drop(opened);
            std::fs::remove_dir_all(directory).map_err(error)?;
            std::fs::create_dir_all(directory).map_err(error)?;
            let fresh = MmapDirectory::open(directory).map_err(error)?;
            return Self::start(
                Index::create(fresh, schema, IndexSettings::default()).map_err(error)?,
                fields,
                parallelism,
            );
        }
        let index = Index::open_or_create(opened, schema).map_err(error)?;
        Self::start(index, fields, parallelism)
    }

    /// A new index in memory, for tests and tools.
    ///
    /// # Errors
    ///
    /// When the writer or the reader cannot start.
    pub fn in_memory(parallelism: Parallelism) -> Result<Self, SearchError> {
        let (schema, fields) = schema::build();
        Self::start(Index::create_in_ram(schema), fields, parallelism)
    }

    fn start(
        mut index: Index,
        fields: Fields,
        parallelism: Parallelism,
    ) -> Result<Self, SearchError> {
        schema::register_tokenizers(&index);
        let threads = match parallelism {
            Parallelism::Serial => 1,
            Parallelism::Threads(threads) => threads.get().min(MAX_THREADS),
        };
        if threads > 1 {
            // Segments are searched in parallel: a filter that matches most of a large
            // catalog counts its facets on every core (facetas.md, item 12).
            index.set_multithread_executor(threads).map_err(error)?;
        }
        let writer = index
            .writer_with_num_threads(threads, threads.saturating_mul(MEMORY_PER_THREAD))
            .map_err(error)?;
        writer.set_merge_policy(Box::new(merge::CappedMergePolicy::default()));
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(error)?;
        // Field-qualified queries must not reach the deposit fields (a visitor could ask for
        // drafts). Both schemas are prefixes, so the parser uses the same Tantivy field IDs.
        let prefix = |last| {
            let mut schema = Schema::builder();
            for (_, field) in index.schema().fields().take_while(|(id, _)| *id != last) {
                schema.add_field(field.clone());
            }
            schema.build()
        };
        let started = Self {
            catalog_query_schema: prefix(fields.digital_collection),
            repository_query_schema: prefix(fields.deposit),
            index,
            fields,
            writer: Mutex::new(writer),
            reader,
            whole: Mutex::new([None, None, None]),
            counted: facet_cache::FacetCache::new(facet_cache::LIMIT),
            facet_terms: Arc::default(),
            shared: Mutex::new(None),
            complete_words: false,
            visibility: None,
            searchable: AtomicI64::new(0),
        };
        started
            .searchable
            .store(started.committed()?, AtomicOrdering::Release);
        Ok(started)
    }

    /// The cursor of the last commit (0 for a new index).
    fn committed(&self) -> Result<i64, SearchError> {
        let metas = self.index.load_metas().map_err(error)?;
        metas.payload.map_or(Ok(0), |payload| {
            payload
                .parse()
                .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
        })
    }

    /// Makes the search box complete each word it is given, or not: `histor` then finds
    /// "história" and "historiografia" (docs/specs/catalog/search.md, item 5a; Koha:
    /// `QueryAutoTruncate`). Off until set; a search by field never completes on its own.
    pub fn complete_words(&mut self, on: bool) {
        self.complete_words = on;
    }

    /// Makes every public query also leave out what `database` says the public may not
    /// see (docs/specs/catalog/opac-visibility.md, item 7). The server sets it; without
    /// it the index's own flag decides, which lags behind the database until the indexer
    /// catches up.
    pub fn follow_visibility(&mut self, database: Arc<dyn OpacVisibility>) {
        self.visibility = Some(database);
    }

    /// Every stored document as JSON, sorted, to compare two indexes built from the same
    /// effects (docs/architecture/03-reconstruction-strategy.md, §1.2 item 8).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    pub fn stored_documents(&self) -> Result<Vec<String>, SearchError> {
        let searcher = self.reader.searcher();
        let schema = self.index.schema();
        let mut documents = Vec::new();
        for segment in searcher.segment_readers() {
            let store = segment.get_store_reader(1).map_err(error)?;
            for doc in segment.doc_ids_alive() {
                let document: TantivyDocument = store.get(doc).map_err(error)?;
                documents.push(document.to_json(&schema));
            }
        }
        documents.sort();
        Ok(documents)
    }

    /// The whole values, headings and spellings of a document, as terms
    /// (docs/specs/catalog/advanced-search.md, items 42, 59 and 60).
    fn add_keys(&self, document: &mut TantivyDocument, source: &SearchDocument) {
        let f = &self.fields;
        for key in fields::exact_keys(source) {
            document.add_text(f.exact_key, key);
        }
        for term in fields::browse_terms(source) {
            document.add_text(f.browse_key, term);
        }
        for term in spelling::terms(source) {
            document.add_text(f.spelling, term);
        }
    }

    fn document(&self, source: &SearchDocument) -> TantivyDocument {
        let f = &self.fields;
        let mut document = TantivyDocument::default();
        document.add_u64(f.instance, id(source.instance.0));
        document.add_u64(f.work, id(source.work.0));
        if let Some(hub) = source.hub {
            document.add_u64(f.hub, id(hub.0));
        }
        document.add_u64(
            f.family,
            source
                .hub
                .map_or(id(source.work.0), |hub| id(hub.0) | HUB_FAMILY),
        );
        document.add_u64(f.opac_hidden, audience(source.finders));
        for host in &source.host_records {
            document.add_u64(f.host, id(host.0));
        }
        self.add_repository(&mut document, source);
        self.add_staff(&mut document, source);
        document.add_text(f.title, &source.title);
        document.add_text(f.work_title, &source.work_title);
        document.add_text(f.title_start, fields::start_key(&source.title));
        document.add_text(f.title_sort, &source.title_key);
        if source.work_title != source.title {
            document.add_text(f.title_start, fields::start_key(&source.work_title));
        }
        if let Some(main) = &source.main_contributor {
            document.add_text(f.main_contributor, main);
            document.add_text(f.author_start, fields::start_key(main));
            document.add_text(f.author_sort, sort_key(main));
        }
        let texts = [
            (f.other_title, &source.other_titles),
            (f.contributor, &source.contributors),
            (f.contributor, &source.contributor_variants),
            (f.series, &source.series),
            (f.host_item, &source.host_titles),
            (f.person, &source.persons),
            (f.organization, &source.organizations),
            (f.meeting, &source.meetings),
            (f.subject, &source.subjects),
            (f.subject, &source.subject_variants),
            (f.note, &source.notes),
            (f.identifier, &source.identifiers),
            (f.barcode, &source.barcodes),
            (f.inventory_number, &source.inventory_numbers),
            (f.location, &source.locations),
            (f.language, &source.languages),
            (f.branch, &source.branches),
            (f.genre, &source.genres),
            (f.audience, &source.audiences),
            (f.supplement, &source.supplements),
            (f.original_language, &source.original_languages),
            (f.collection, &source.collections),
            (f.subject_heading, &source.subjects),
            (f.author_heading, &source.contributors),
            (f.series_heading, &source.series_headings),
        ];
        for (field, values) in texts {
            for value in values {
                document.add_text(field, value);
            }
        }
        self.add_keys(&mut document, source);
        for call_number in &source.call_numbers {
            document.add_text(f.call_number, call_number);
            document.add_text(f.call_number_key, call_number.to_lowercase());
        }
        let optional = [
            (f.publisher, &source.publisher),
            (f.place, &source.place),
            (f.summary, &source.summary),
            (f.date, &source.date),
            (f.classification, &source.classification),
            (f.year, &source.year),
        ];
        for (field, value) in optional {
            if let Some(value) = value {
                document.add_text(field, value);
            }
        }
        if let Some(year) = source
            .year
            .as_deref()
            .and_then(|year| year.parse::<u64>().ok())
        {
            document.add_u64(f.year_number, year);
        }
        if source.available {
            document.add_text(f.availability, elzevir_app::search::AVAILABLE);
        }
        self.add_carousel(&mut document, source);
        if let Some(content) = source.material.content {
            document.add_text(f.content, content.name());
        }
        if let Some(carrier) = source.material.carrier {
            document.add_text(f.carrier, carrier.name());
        }
        document
    }

    /// Adds what the home carousel narrows its titles by: where the cover comes from and
    /// whether a copy is usable (docs/specs/opac/cover-carousel.md, item 4).
    fn add_carousel(&self, document: &mut TantivyDocument, source: &SearchDocument) {
        if let Some(cover) = source.cover {
            document.add_text(self.fields.cover, cover.code());
        }
        if source.usable {
            document.add_u64(self.fields.usable, 1);
        }
    }

    /// Adds the staff's own fields: the Items' statuses and acquisition days
    /// (docs/specs/catalog/advanced-search.md, items 45 and 48).
    fn add_staff(&self, document: &mut TantivyDocument, source: &SearchDocument) {
        let f = &self.fields;
        for status in &source.item_statuses {
            document.add_text(f.item_status, status);
        }
        for day in &source.acquired {
            document.add_u64(f.acquired, u64::from(*day));
        }
        if let Some(key) = &source.shelf_key {
            document.add_text(f.shelf_sort, key);
        }
        // The days are in order: the first is the oldest, the last the newest.
        if let (Some(first), Some(last)) = (source.acquired.first(), source.acquired.last()) {
            document.add_u64(f.acquired_first, u64::from(*first));
            document.add_u64(f.acquired_last, u64::from(*last));
        }
    }

    /// Adds the deposit's state, digital collections and file formats, if it has one.
    fn add_repository(&self, document: &mut TantivyDocument, source: &SearchDocument) {
        let f = &self.fields;
        if let Some(state) = source.deposit {
            document.add_text(f.deposit, ANY_DEPOSIT);
            document.add_text(f.deposit, deposit_state(state));
        }
        if let Some(deposit) = &source.repository {
            for (collection, name) in &deposit.collections {
                document.add_text(f.digital_collection_id, format!("{:032x}", collection.0));
                document.add_text(f.digital_collection, name);
            }
            let formats: std::collections::BTreeSet<_> =
                deposit.media_types.iter().map(|t| file_format(t)).collect();
            for format in formats {
                document.add_text(f.file_format, format);
            }
        }
    }

    /// The query for what a person typed: words over the descriptive fields, plus exact
    /// matches on codes (ISBN, barcode, tombo, call number) and a classification prefix
    /// (`82*`).
    fn query(&self, text: &str, repository: bool, complete: bool) -> Box<dyn Query> {
        let f = &self.fields;
        let mut fields = vec![
            f.title,
            f.work_title,
            f.other_title,
            f.contributor,
            f.subject,
            f.publisher,
            f.place,
            f.summary,
            f.note,
            f.host_item,
        ];
        // A repository search also finds the names of digital collections (stage 4b).
        let schema = if repository {
            fields.push(f.digital_collection);
            self.repository_query_schema.clone()
        } else {
            self.catalog_query_schema.clone()
        };
        let mut parser = QueryParser::new(schema, fields.clone(), self.index.tokenizers().clone());
        parser.set_conjunction_by_default();
        parser.set_field_boost(f.title, 2.0);
        parser.set_field_boost(f.work_title, 2.0);
        parser.set_field_boost(f.other_title, 2.0);
        // User input is never an error: whatever the grammar cannot read is dropped.
        let (mut words, _ignored) = parser.parse_query_lenient(text);
        // Koha completes every word but those of a phrase in quotes. The completed words
        // must all be there; the words as typed still weigh in the ranking.
        if complete && !text.contains('"') {
            let completed = self.truncated_words(
                &fields,
                WordMatch::All,
                &fields::plain(text),
                Truncation::Right,
            );
            words = Box::new(BooleanQuery::new(vec![
                (Occur::Must, completed),
                (Occur::Should, words),
            ]));
        }
        let typed = text.trim();
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Should, words)];
        let exact = [
            (
                f.identifier,
                normalized_identifier(IdentifierKind::Isbn, typed),
            ),
            (f.identifier, typed.to_owned()),
            (f.barcode, typed.to_owned()),
            (f.inventory_number, typed.to_owned()),
            (f.call_number_key, typed.to_lowercase()),
            (f.classification, typed.to_owned()),
        ];
        for (field, value) in exact {
            if !value.is_empty() {
                let term = TermQuery::new(
                    Term::from_field_text(field, &value),
                    IndexRecordOption::Basic,
                );
                // An exact code beats any word match.
                clauses.push((
                    Occur::Should,
                    Box::new(BoostQuery::new(Box::new(term), 10.0)),
                ));
            }
        }
        if let Some(prefix) = classification_prefix(typed)
            && let Ok(regex) = RegexQuery::from_pattern(&format!("{prefix}.*"), f.classification)
        {
            clauses.push((Occur::Should, Box::new(regex)));
        }
        Box::new(BooleanQuery::new(clauses))
    }

    /// The query for `asked`: its words (everything when there are none), its filters
    /// (each facet's values as alternatives, every facet required) and its range of years
    /// (docs/specs/catalog/advanced-search.md, items 1 and 3).
    fn filtered(&self, asked: &SearchQuery<'_>, scope: SearchScope) -> Box<dyn Query> {
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        let repository = is_repository(asked);
        if !asked.text.trim().is_empty() {
            clauses.push((
                Occur::Must,
                self.query(asked.text, repository, self.complete_words),
            ));
        }
        if let Some(rows) = asked.rows {
            clauses.push((Occur::Must, self.tree(rows)));
        }
        if clauses.is_empty() {
            clauses.push((Occur::Must, Box::new(AllQuery)));
        }
        for facet in Facet::EVERY {
            // The OPAC never reads a staff filter (advanced-search.md, item 45).
            if scope != SearchScope::Staff && Facet::STAFF.contains(&facet) {
                continue;
            }
            let field = self.facet(facet);
            let values: Vec<(Occur, Box<dyn Query>)> = asked
                .filters
                .iter()
                .filter(|filter| filter.facet == facet)
                .map(|filter| -> (Occur, Box<dyn Query>) {
                    // The OPAC sees published deposits only, whatever state is asked for
                    // (docs/specs/repository/deposit.md, stage 5, items 5 and 22).
                    let value = if facet == Facet::Deposit && scope != SearchScope::Staff {
                        "published"
                    } else {
                        filter.value.as_str()
                    };
                    (
                        Occur::Should,
                        Box::new(TermQuery::new(
                            Term::from_field_text(field, value),
                            IndexRecordOption::Basic,
                        )),
                    )
                })
                .collect();
            if !values.is_empty() {
                clauses.push((Occur::Must, Box::new(BooleanQuery::new(values))));
            }
        }
        if let Some(years) = asked.years {
            let end = |year: Option<u16>| {
                year.map_or(Bound::Unbounded, |year| {
                    Bound::Included(Term::from_field_u64(
                        self.fields.year_number,
                        u64::from(year),
                    ))
                })
            };
            clauses.push((
                Occur::Must,
                Box::new(RangeQuery::new(end(years.from), end(years.to))),
            ));
        }
        // Acquisition days are the staff's alone (advanced-search.md, item 47).
        if let Some(days) = asked.acquired.filter(|_| scope == SearchScope::Staff) {
            let end = |day: Option<u32>| {
                day.map_or(Bound::Unbounded, |day| {
                    Bound::Included(Term::from_field_u64(self.fields.acquired, u64::from(day)))
                })
            };
            clauses.push((
                Occur::Must,
                Box::new(RangeQuery::new(end(days.from), end(days.to))),
            ));
        }
        // What the database says is kept, the staff's alone too (quality-rules.md, item 22).
        if let Some(kept) = asked.within.filter(|_| scope == SearchScope::Staff) {
            clauses.push((Occur::Must, Box::new(self.instances_query(kept))));
        }
        Box::new(BooleanQuery::new(clauses))
    }

    const fn facet(&self, facet: Facet) -> tantivy::schema::Field {
        let f = &self.fields;
        match facet {
            Facet::Branch => f.branch,
            Facet::Content => f.content,
            Facet::Carrier => f.carrier,
            Facet::Genre => f.genre,
            Facet::Audience => f.audience,
            Facet::Supplement => f.supplement,
            Facet::OriginalLanguage => f.original_language,
            Facet::Location => f.location,
            Facet::Collection => f.collection,
            Facet::Availability => f.availability,
            Facet::Language => f.language,
            Facet::Subject => f.subject_heading,
            Facet::Author => f.author_heading,
            Facet::Series => f.series_heading,
            Facet::Year => f.year,
            Facet::Deposit => f.deposit,
            Facet::DigitalCollection => f.digital_collection_id,
            Facet::FileFormat => f.file_format,
            Facet::ItemStatus => f.item_status,
        }
    }

    /// The families with more than one Instance in what `searcher` reads, computed once
    /// per generation.
    fn shared_families(&self, searcher: &Searcher) -> Result<Arc<HashSet<u64>>, SearchError> {
        let generation = searcher.generation().generation_id();
        // A poisoned cache only holds a derived set; it is computed again.
        let mut cached = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, shared)) = cached.as_ref()
            && *at == generation
        {
            return Ok(Arc::clone(shared));
        }
        let shared = Arc::new(facets::shared_families(searcher).map_err(error)?);
        // A new commit: the segments it dropped no longer need their facet numbers.
        self.facet_terms.keep(searcher);
        *cached = Some((generation, Arc::clone(&shared)));
        Ok(shared)
    }

    fn hit(&self, score: f32, document: &TantivyDocument) -> Option<SearchHit> {
        let number = |field| {
            document
                .get_first(field)
                .and_then(|value| value.as_u64())
                .and_then(|n| i64::try_from(n).ok())
        };
        let text = |field| {
            document
                .get_first(field)
                .and_then(|value| value.as_str())
                .map(str::to_owned)
        };
        Some(SearchHit {
            instance: InstanceId(number(self.fields.instance)?),
            work: WorkId(number(self.fields.work)?),
            hub: number(self.fields.hub).map(HubId),
            score,
            title: text(self.fields.title).unwrap_or_default(),
            main_contributor: text(self.fields.main_contributor),
            date: text(self.fields.date),
            material: Material {
                content: text(self.fields.content).and_then(|name| ContentKind::from_name(&name)),
                carrier: text(self.fields.carrier).and_then(|name| CarrierKind::from_name(&name)),
            },
            call_number: text(self.fields.call_number),
        })
    }
    /// Runs `query` in `order`: by relevance (Instance order among equal scores), or by a
    /// key with ties in Instance order (docs/specs/catalog/advanced-search.md, item 10).
    fn run(
        &self,
        query: &dyn Query,
        order: Sort,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        let searcher = self.reader.searcher();
        if limit == 0 {
            let total = searcher.search(query, &Count).map_err(error)?;
            return Ok(SearchResults {
                total,
                hits: Vec::new(),
            });
        }
        let top = TopDocs::with_limit(limit).and_offset(offset);
        let instance = (
            SortByStaticFastValue::<u64>::for_field("instance"),
            Order::Asc,
        );
        let text = |field: &str, direction| (SortByString::for_field(field), direction);
        let (found, total) = match order {
            Sort::Relevance => searcher
                .search(query, &(top.order_by_score(), Count))
                .map_err(error)?,
            Sort::Title | Sort::TitleDesc | Sort::Author | Sort::AuthorDesc => {
                let key = match order {
                    Sort::TitleDesc => text(TITLE_SORT, Order::Desc),
                    Sort::Author => text(AUTHOR_SORT, Order::Asc),
                    Sort::AuthorDesc => text(AUTHOR_SORT, Order::Desc),
                    _ => text(TITLE_SORT, Order::Asc),
                };
                let (found, total) = searcher
                    .search(query, &(top.order_by((key, instance)), Count))
                    .map_err(error)?;
                (unscored(found), total)
            }
            Sort::Newest => {
                // Instance numbers grow as records are catalogued or imported.
                let newest = (
                    SortByStaticFastValue::<u64>::for_field("instance"),
                    Order::Desc,
                );
                let (found, total) = searcher
                    .search(query, &(top.order_by(newest), Count))
                    .map_err(error)?;
                (unscored(found), total)
            }
            Sort::CallNumber | Sort::CallNumberDesc => {
                let direction = if order == Sort::CallNumber {
                    Order::Asc
                } else {
                    Order::Desc
                };
                let (found, total) = searcher
                    .search(
                        query,
                        &(top.order_by((text(SHELF_SORT, direction), instance)), Count),
                    )
                    .map_err(error)?;
                (unscored(found), total)
            }
            Sort::Date | Sort::DateAsc | Sort::Acquired | Sort::AcquiredDesc => {
                let (field, direction) = match order {
                    Sort::Date => (YEAR_SORT, Order::Desc),
                    Sort::DateAsc => (YEAR_SORT, Order::Asc),
                    Sort::Acquired => (ACQUIRED_FIRST, Order::Asc),
                    _ => (ACQUIRED_LAST, Order::Desc),
                };
                let key = (SortByStaticFastValue::<u64>::for_field(field), direction);
                let (found, total) = searcher
                    .search(query, &(top.order_by((key, instance)), Count))
                    .map_err(error)?;
                (unscored(found), total)
            }
        };
        let mut hits = Vec::with_capacity(found.len());
        for (score, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            if let Some(hit) = self.hit(score, &document) {
                hits.push(hit);
            }
        }
        if order == Sort::Relevance {
            hits.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then(a.instance.0.cmp(&b.instance.0))
            });
        }
        Ok(SearchResults { total, hits })
    }
}

/// The facets counted for `scope`: the repository's only in a repository search, and the
/// staff's own for the staff alone (docs/specs/catalog/advanced-search.md, item 45).
fn counted_facets(repository: bool, scope: SearchScope) -> Vec<Facet> {
    let mut counted: Vec<Facet> = if repository {
        Facet::ALL.into_iter().chain(Facet::REPOSITORY).collect()
    } else {
        Facet::ALL.to_vec()
    };
    if scope == SearchScope::Staff {
        counted.extend(Facet::STAFF);
    }
    counted
}

impl SearchIndex for TantivyIndex {
    /// The cursor a search now answers from. The one of the last commit is ahead of it until
    /// the reload, when what a page keeps by the cursor would be from before.
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(self.searchable.load(AtomicOrdering::Acquire))
    }

    fn apply(&self, batch: IndexBatch) -> Result<(), SearchError> {
        // A poisoned lock means an earlier apply panicked; Tantivy discards uncommitted
        // work on the next commit or rollback, so the writer is still usable.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = batch
            .upserts
            .iter()
            .map(|document| document.instance)
            .chain(batch.removals.iter().copied());
        for instance in replaced {
            writer.delete_term(Term::from_field_u64(self.fields.instance, id(instance.0)));
        }
        for document in &batch.upserts {
            writer
                .add_document(self.document(document))
                .map_err(error)?;
        }
        let mut commit = writer.prepare_commit().map_err(error)?;
        commit.set_payload(&batch.cursor.to_string());
        commit.commit().map_err(error)?;
        // Reloaded while the writer is held, so the cursors stored below only grow.
        self.reader.reload().map_err(error)?;
        self.searchable
            .fetch_max(batch.cursor, AtomicOrdering::Release);
        drop(writer);
        Ok(())
    }

    fn search(
        &self,
        asked: &SearchQuery<'_>,
        scope: SearchScope,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        let seen = self.seen(scope)?;
        let query = self.scoped(self.filtered(asked, scope), &seen);
        // The OPAC keeps its default order for a staff order (item 50).
        let order = match asked.order() {
            staff if staff.is_staff_only() && scope != SearchScope::Staff => SearchQuery {
                sort: None,
                ..*asked
            }
            .order(),
            order => order,
        };
        self.run(&*query, order, offset, limit)
    }

    fn among(
        &self,
        instances: &[InstanceId],
        scope: SearchScope,
        sort: Option<Sort>,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        self.among_hits(instances, scope, sort, offset, limit)
    }

    fn carousel(
        &self,
        pick: &elzevir_app::carousel::CarouselPick<'_>,
    ) -> Result<Vec<SearchHit>, SearchError> {
        self.carousel_hits(pick)
    }

    fn browse(
        &self,
        field: elzevir_app::browse::BrowseField,
        from: &elzevir_app::browse::BrowseFrom,
        scope: SearchScope,
    ) -> Result<elzevir_app::browse::BrowsePage, SearchError> {
        self.browse_page(field, from, scope)
    }

    fn nearest_word(
        &self,
        field: elzevir_app::field_search::SearchField,
        word: &str,
    ) -> Result<Option<String>, SearchError> {
        TantivyIndex::nearest_word(self, field, word)
    }

    fn facets(
        &self,
        asked: &SearchQuery<'_>,
        scope: SearchScope,
    ) -> Result<FacetCounts, SearchError> {
        let seen = self.seen(scope)?;
        // Counts kept by generation hold only while the index alone decides what the
        // public sees; while the database hides more, they are counted afresh.
        // Nor are counts within a set the database keeps, which changes without a commit
        // of the index.
        let cacheable = seen.index_decides() && asked.within.is_none();
        let searcher = self.reader.searcher();
        let generation = searcher.generation().generation_id();
        // The repository's facets are counted only in a repository search (stage 5, item 6).
        let repository = is_repository(asked);
        let counted = counted_facets(repository, scope);
        let shared = self.shared_families(&searcher)?;
        // Every value of the facets `only` names, or of every facet, of what `narrowed`
        // matches. The whole catalog's are counted once per commit, every facet: a query
        // that matches nearly every document costs a pass over all of them, and a filtered
        // page needs it for each filtered facet.
        let all = |narrowed: &SearchQuery<'_>,
                   only: Option<Facet>|
         -> Result<Arc<FacetCounts>, SearchError> {
            let whole = narrowed.is_plain() && !repository;
            let slot = match scope {
                SearchScope::Public => 0,
                SearchScope::Exempt => 1,
                SearchScope::Staff => 2,
            };
            if whole && cacheable {
                // A poisoned cache only holds counts; they are recomputed below.
                let cached = self.whole.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(Some((at, counts))) = cached.get(slot)
                    && *at == generation
                {
                    return Ok(Arc::clone(counts));
                }
            }
            // Any other search keeps its counts until the next commit, while they fit
            // (item 12a).
            let key = (!whole && cacheable)
                .then(|| facet_cache::Key::of(narrowed, asked.filters, scope, only));
            if let Some(key) = &key
                && let Some(counts) = self.counted.get(generation, key)
            {
                return Ok(counts);
            }
            let collector = FacetCollector {
                shared: Arc::clone(&shared),
                terms: Arc::clone(&self.facet_terms),
                facets: match only {
                    Some(facet) if !whole => vec![facet],
                    _ => counted.clone(),
                },
            };
            let query = self.scoped(self.filtered(narrowed, scope), &seen);
            let counts = searcher
                .search(&*query, &collector)
                .map(|families| {
                    // The whole catalog's counts are kept with every value; any other
                    // search names only the values it shows.
                    Arc::new(if whole {
                        facets::tallied(families)
                    } else {
                        facets::top(families, asked.filters)
                    })
                })
                .map_err(error)?;
            if whole
                && cacheable
                && let Some(cached) = self
                    .whole
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_mut(slot)
            {
                *cached = Some((generation, Arc::clone(&counts)));
            }
            if let Some(key) = key {
                self.counted.put(generation, key, &counts);
            }
            Ok(counts)
        };
        // Every chosen value is kept in the menus, however few families it has.
        let active = asked.filters;
        let mut counts = facets::shown(&*all(asked, None)?, active);
        // A facet with chosen values counts without them, so its other values say how
        // many families they would add (docs/specs/catalog/advanced-search.md, item 2).
        for &facet in &counted {
            if !asked.filters.iter().any(|filter| filter.facet == facet) {
                continue;
            }
            let others: Vec<Filter> = asked
                .filters
                .iter()
                .filter(|filter| filter.facet != facet)
                .cloned()
                .collect();
            let without = facets::shown(
                &*all(
                    &SearchQuery {
                        filters: &others,
                        ..*asked
                    },
                    Some(facet),
                )?,
                active,
            );
            let mut values = without
                .facets
                .into_iter()
                .find_map(|(counted, values)| (counted == facet).then_some(values))
                .unwrap_or_default();
            facets::keep_chosen(&mut values, facet, active);
            counts.facets.retain(|(counted, _)| *counted != facet);
            counts.facets.push((facet, values));
        }
        counts
            .facets
            .sort_by_key(|(facet, _)| Facet::EVERY.iter().position(|each| each == facet));
        Ok(counts)
    }
}

/// Whether `asked` searches the repository: it has a deposit filter.
fn is_repository(asked: &SearchQuery<'_>) -> bool {
    asked
        .filters
        .iter()
        .any(|filter| filter.facet == Facet::Deposit)
}

/// The value of a deposit state in the index, as [`Facet::Deposit`] filters name it.
const fn deposit_state(state: DepositState) -> &'static str {
    match state {
        DepositState::Draft => "draft",
        DepositState::Published => "published",
        DepositState::Withdrawn => "withdrawn",
    }
}

/// `82*` or `869.3*` (digits and dots before a final `*`) asks for a classification prefix.
fn classification_prefix(typed: &str) -> Option<String> {
    let prefix = typed.strip_suffix('*')?;
    (!prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        .then(|| prefix.replace('.', "\\."))
}

/// Ids are positive SQLite rowids; a negative one would be a bug upstream, stored as 0.
fn id(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn error(e: impl std::fmt::Display) -> SearchError {
    SearchError(e.to_string())
}

/// Hits sorted by a key, each given the same score so the order stays as sorted.
fn unscored<K>(found: Vec<(K, DocAddress)>) -> Vec<(Score, DocAddress)> {
    found
        .into_iter()
        .map(|(_, address)| (1.0, address))
        .collect()
}

#[cfg(test)]
mod tests {
    use elzevir_app::advanced_search::Rows;
    use elzevir_app::search::Finders;
    use elzevir_app::search::{DayRange, FACET_VALUES, YearRange};

    use super::*;

    #[test]
    fn classification_prefixes_are_digits_and_dots() {
        assert_eq!(classification_prefix("82*").as_deref(), Some("82"));
        assert_eq!(classification_prefix("869.3*").as_deref(), Some("869\\.3"));
        assert_eq!(classification_prefix("82"), None);
        assert_eq!(classification_prefix("*"), None);
        assert_eq!(classification_prefix("dom*"), None);
    }

    /// An Instance of `work` (in `hub`) in `languages`, with Items at `branches`.
    pub(crate) fn document(
        instance: i64,
        work: i64,
        hub: Option<i64>,
        languages: &[&str],
        branches: &[&str],
    ) -> SearchDocument {
        let strings = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect();
        SearchDocument {
            repository: None,
            deposit: None,
            instance: InstanceId(instance),
            work: WorkId(work),
            hub: hub.map(HubId),
            title: format!("Livro {instance}"),
            work_title: format!("Livro {instance}"),
            title_key: format!("livro {instance}"),
            other_titles: Vec::new(),
            main_contributor: None,
            contributors: Vec::new(),
            series: Vec::new(),
            series_headings: Vec::new(),
            host_titles: Vec::new(),
            host_records: Vec::new(),
            persons: Vec::new(),
            organizations: Vec::new(),
            meetings: Vec::new(),
            subjects: vec!["Estatística".to_owned()],
            contributor_variants: Vec::new(),
            subject_variants: Vec::new(),
            publisher: None,
            place: None,
            summary: None,
            notes: Vec::new(),
            date: Some("c1998".to_owned()),
            material: Material::default(),
            classification: None,
            identifiers: Vec::new(),
            call_numbers: Vec::new(),
            locations: Vec::new(),
            barcodes: Vec::new(),
            inventory_numbers: Vec::new(),
            languages: strings(languages),
            branches: strings(branches),
            genres: vec!["Novels".to_owned()],
            audiences: Vec::new(),
            supplements: Vec::new(),
            original_languages: Vec::new(),
            collections: Vec::new(),
            available: false,
            year: Some("1998".to_owned()),
            finders: Finders::Everyone,
            item_statuses: Vec::new(),
            acquired: Vec::new(),
            shelf_key: None,
            cover: None,
            usable: false,
        }
    }

    pub(crate) fn indexed(documents: Vec<SearchDocument>) -> TantivyIndex {
        let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
        index
            .apply(IndexBatch {
                upserts: documents,
                removals: Vec::new(),
                cursor: 1,
            })
            .unwrap();
        index
    }

    /// Between a commit and the reload after it, a search still answers from before. What
    /// a page keeps by the cursor would else be the old titles under the new cursor, until
    /// some other change (docs/specs/opac/cover-carousel.md, item 4).
    #[test]
    fn the_cursor_moves_only_when_a_search_sees_the_change() {
        let index = indexed(vec![document(1, 1, None, &[], &[])]);
        {
            let mut writer = index.writer.lock().unwrap();
            let added = index.document(&document(2, 2, None, &[], &[]));
            writer.add_document(added).unwrap();
            let mut commit = writer.prepare_commit().unwrap();
            commit.set_payload("2");
            commit.commit().unwrap();
        }
        let shown = || index.reader.searcher().num_docs();
        assert_eq!((shown(), index.cursor().unwrap()), (1, 1));

        index
            .apply(IndexBatch {
                upserts: Vec::new(),
                removals: Vec::new(),
                cursor: 3,
            })
            .unwrap();
        assert_eq!((shown(), index.cursor().unwrap()), (2, 3));
    }

    fn values(counts: &FacetCounts, facet: Facet) -> Vec<(String, usize)> {
        counts
            .facets
            .iter()
            .find(|(f, _)| *f == facet)
            .map(|(_, values)| {
                values
                    .iter()
                    .map(|v| (v.value.clone(), v.families))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The Instances an advanced search finds, by number.
    fn found_by_rows(index: &TantivyIndex, url: &[(&str, &str)]) -> Vec<i64> {
        let pairs: Vec<(String, String)> = url
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let rows = Rows::from_pairs(&pairs, true).query();
        let asked = SearchQuery {
            text: "",
            rows: rows.as_ref(),
            filters: &[],
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let mut found: Vec<i64> = index
            .search(&asked, SearchScope::Staff, 0, 10)
            .unwrap()
            .hits
            .iter()
            .map(|hit| hit.instance.0)
            .collect();
        found.sort_unstable();
        found
    }

    fn public_hits(index: &TantivyIndex, rows: &Rows, years: Option<YearRange>) -> Vec<i64> {
        let terms = rows.query();
        let query = SearchQuery {
            rows: terms.as_ref(),
            years,
            ..SearchQuery::words("")
        };
        let results = index.search(&query, SearchScope::Public, 0, 10).unwrap();
        let mut ids: Vec<_> = results.hits.iter().map(|hit| hit.instance.0).collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn guided_discovery_call_numbers_match_any_item_of_visible_instances() {
        use elzevir_app::discovery::interpret;

        let index = indexed(
            (1..=5)
                .map(|id| SearchDocument {
                    classification: Some("004.2 M57".into()),
                    call_numbers: match id {
                        1 => vec!["Other".into(), "004.2 m57".into()],
                        2 => vec!["004.2 M570".into()],
                        3 => vec!["QA 76/3".into()],
                        4 => vec![],
                        _ => vec!["004.2 M57".into()],
                    },
                    finders: Finders::of(id == 5),
                    contributors: vec!["Mira".into()],
                    ..document(id, id, None, &[], &[])
                })
                .collect(),
        );
        for (request, expected) in [
            (r#"call number "004.2 M57""#, vec![1]),
            (
                r#"com número de chamada "004.2 M57" ou "QA 76/3" de "Mira""#,
                vec![1, 3],
            ),
            (r#"by "Mira" except call number "004.2 M57""#, vec![2, 3, 4]),
        ] {
            let plan = interpret(request).unwrap();
            assert_eq!(
                public_hits(&index, &plan.rows, plan.years),
                expected,
                "{request}"
            );
        }
    }

    #[test]
    fn guided_discovery_classification_distinguishes_whole_numbers_from_prefixes() {
        use elzevir_app::discovery::interpret;

        let index = indexed(
            (1..=7)
                .map(|id| SearchDocument {
                    title: "869.3".into(),
                    call_numbers: vec!["869.3".into()],
                    classification: match id {
                        1 => Some("869.3".into()),
                        3 => Some("869X31".into()),
                        4 => None,
                        _ => Some("869.31".into()),
                    },
                    finders: Finders::of(id == 5),
                    year: Some(if id == 6 { "1989" } else { "1990" }.into()),
                    contributors: vec![if id == 7 { "Vale" } else { "Mira" }.into()],
                    ..document(id, id, None, &[], &[])
                })
                .collect(),
        );
        for (request, expected) in [
            (r#"classification "869.3""#, vec![1]),
            (
                r#"com classificação "869.3*" de "Mira" desde 1990"#,
                vec![1, 2],
            ),
            (r#"classification "869.3" or "869X*" by "Mira""#, vec![1, 3]),
            (r#"by "Mira" except classification "869.3*""#, vec![3, 4]),
        ] {
            let plan = interpret(request).unwrap();
            assert_eq!(
                public_hits(&index, &plan.rows, plan.years),
                expected,
                "{request}"
            );
        }
    }

    #[test]
    fn guided_discovery_issn_uses_public_identifiers_and_keeps_limits() {
        use elzevir_app::discovery::interpret;

        let index = indexed(
            (1..=5)
                .map(|id| SearchDocument {
                    title: "0378-5955".into(),
                    identifiers: match id {
                        1 => vec!["2434561X".into()],
                        3 => vec![],
                        _ => vec!["03785955".into()],
                    },
                    finders: Finders::of(id == 4),
                    year: Some(if id == 5 { "1989" } else { "1990" }.into()),
                    ..document(id, id, None, &[], &[])
                })
                .collect(),
        );
        for (request, expected) in [
            (r#"issn "2434-561x""#, vec![1]),
            (r#"com ISSN "0378 5955" desde 1990"#, vec![2]),
            (
                r#"with ISSN "0378-5955" or "2434561X" since 1990"#,
                vec![1, 2],
            ),
            (r#"titled "0378-5955" except issn "03785955""#, vec![1, 3]),
        ] {
            let plan = interpret(request).unwrap();
            assert_eq!(
                public_hits(&index, &plan.rows, plan.years),
                expected,
                "{request}"
            );
        }
    }

    #[test]
    fn guided_discovery_isbn_matches_only_supplied_public_identifiers() {
        use elzevir_app::discovery::interpret;

        let index = indexed(
            (1..=6)
                .map(|id| SearchDocument {
                    title: "9780804429573".into(),
                    identifiers: match id {
                        1 => vec!["080442957X".into()],
                        3 => vec![],
                        _ => vec!["9780804429573".into()],
                    },
                    finders: Finders::of(id == 4),
                    year: Some(if id == 5 { "1989" } else { "1990" }.into()),
                    contributors: vec![if id == 6 { "Vale" } else { "Mira" }.into()],
                    ..document(id, id, None, &[], &[])
                })
                .collect(),
        );
        for (request, expected) in [
            (r#"isbn "0-8044-2957-x""#, vec![1]),
            (
                r#"com ISBN "978 0 8044 2957 3" de "Mira" desde 1990"#,
                vec![2],
            ),
            (
                r#"isbn "080442957X" or "9780804429573" by "Mira" since 1990"#,
                vec![1, 2],
            ),
            (r#"by "Mira" except isbn "9780804429573""#, vec![1, 3]),
        ] {
            let plan = interpret(request).unwrap();
            assert_eq!(
                public_hits(&index, &plan.rows, plan.years),
                expected,
                "{request}"
            );
        }
    }

    #[test]
    fn guided_discovery_notes_find_summaries_and_notes_only_in_public_editions() {
        use elzevir_app::discovery::interpret;

        let index = indexed(
            (1..=6)
                .map(|id| SearchDocument {
                    title: "Farol".into(),
                    subjects: vec!["Farol".into()],
                    summary: matches!(id, 1 | 4).then(|| "Um farol na ilha".into()),
                    notes: if matches!(id, 2 | 5 | 6) {
                        vec!["Farol".into()]
                    } else {
                        vec![]
                    },
                    finders: Finders::of(id == 4),
                    year: Some(if id == 5 { "1991" } else { "1992" }.into()),
                    contributors: vec![if id == 6 { "Vale" } else { "Mira" }.into()],
                    ..document(id, id, None, &[], &[])
                })
                .collect(),
        );
        for request in [
            r#"in notes "Farol" by "Mira" since 1992"#,
            r#"de "Mira" no resumo ou nas notas "Farol" desde 1992"#,
        ] {
            let plan = interpret(request).unwrap();
            assert_eq!(public_hits(&index, &plan.rows, plan.years), [1, 2]);
        }
        let excluded = interpret(r#"by "Mira" except in notes "Farol""#).unwrap();
        assert_eq!(public_hits(&index, &excluded.rows, excluded.years), [3]);
    }

    #[test]
    fn guided_discovery_decade_matches_manual_public_year_bounds() {
        use elzevir_app::discovery::interpret;

        let book = |id, year: Option<&str>| SearchDocument {
            subjects: vec![if id == 3 { "Lakes" } else { "Rivers" }.into()],
            contributors: vec![if id == 7 { "Mira" } else { "Vale" }.into()],
            year: year.map(str::to_owned),
            finders: Finders::of(id == 6),
            ..document(id, id, None, &[], &[])
        };
        let index = indexed(vec![
            book(1, Some("1989")),
            book(2, Some("1990")),
            book(3, Some("1999")),
            book(4, Some("2000")),
            book(5, None),
            book(6, Some("1994")),
            book(7, Some("1995")),
            book(8, Some("1996")),
        ]);
        let fields = r#"about "Rivers" or "Lakes" except by "Mira""#;
        let plan = interpret(&format!("{fields} in the 1990s")).unwrap();
        let manual = interpret(fields).unwrap();
        assert_eq!(plan.rows, manual.rows);
        let expected = public_hits(
            &index,
            &manual.rows,
            YearRange::parse(Some("1990"), Some("1999")),
        );
        assert_eq!(expected, [2, 3, 8]);
        assert_eq!(public_hits(&index, &plan.rows, plan.years), expected);

        let strict = interpret(&format!("{fields} after 1990 and before 1999")).unwrap();
        assert_eq!(strict.rows, manual.rows);
        assert_eq!(public_hits(&index, &strict.rows, strict.years), [8]);

        let interval = interpret(&format!("{fields} 1994–2000")).unwrap();
        assert_eq!(interval.rows, manual.rows);
        assert_eq!(
            public_hits(&index, &interval.rows, interval.years),
            [3, 4, 8]
        );
    }

    #[test]
    fn guided_discovery_matches_the_manual_public_search() {
        use elzevir_app::discovery::interpret;

        let books = (1..=7).map(|id| SearchDocument {
            contributors: vec![if id == 2 { "Lake" } else { "Mira" }.to_owned()],
            subjects: vec![if id == 3 { "Clouds" } else { "Rivers" }.to_owned()],
            year: match id {
                7 => None,
                4 => Some("1999".to_owned()),
                _ => Some("1998".to_owned()),
            },
            finders: Finders::of(id == 5),
            ..document(id, id, None, &[], &[])
        });
        let index = indexed(books.collect());
        let plan = interpret(r#"by "Mira" about "Rivers" between 1990 and 1998"#).unwrap();
        let manual = Rows::from_pairs(
            &[
                ("in".into(), "author".into()),
                ("q".into(), "Mira".into()),
                ("in2".into(), "subject".into()),
                ("q2".into(), "Rivers".into()),
                ("op2".into(), "and".into()),
            ],
            false,
        );
        let hits = public_hits(&index, &plan.rows, plan.years);
        assert_eq!(hits, [1, 6]);
        assert_eq!(
            hits,
            public_hits(
                &index,
                &manual,
                YearRange::parse(Some("1990"), Some("1998"))
            )
        );
        for (period, from, to, expected) in [
            ("desde 1998", Some("1998"), None, vec![1, 4, 6]),
            ("through 1998", None, Some("1998"), vec![1, 6]),
            ("after 1998", Some("1999"), None, vec![4]),
            ("antes de 1999", None, Some("1998"), vec![1, 6]),
        ] {
            let text = format!(r#"by "Mira" about "Rivers" {period}"#);
            let plan = interpret(&text).unwrap();
            let hits = public_hits(&index, &plan.rows, plan.years);
            assert_eq!(hits, expected, "{period}");
            assert_eq!(
                hits,
                public_hits(&index, &manual, YearRange::parse(from, to))
            );
        }
        let empty = interpret(r#"by "Mira" about "Rivers" in 1997"#).unwrap();
        assert!(public_hits(&index, &empty.rows, empty.years).is_empty());
    }

    #[test]
    fn guided_discovery_matches_manual_publication_filters_on_one_edition() {
        use elzevir_app::discovery::interpret;

        // Editions 2 and 3 belong to the same Work, but neither matches all three fields.
        let books = (1..=6).map(|id| SearchDocument {
            publisher: Some(if id == 2 { "South" } else { "North" }.into()),
            place: Some(if id == 3 { "Lisboa" } else { "Porto" }.into()),
            series: vec![if id == 4 { "Sails" } else { "Tides" }.into()],
            year: Some(if id == 5 { "1999" } else { "2000" }.into()),
            finders: Finders::of(id == 6),
            ..document(id, if id == 3 { 2 } else { id }, None, &[], &[])
        });
        let index = indexed(books.collect());
        let manual = Rows::from_pairs(
            &[
                ("in".into(), "publisher".into()),
                ("q".into(), "North".into()),
                ("in2".into(), "place".into()),
                ("q2".into(), "Porto".into()),
                ("op2".into(), "and".into()),
                ("in3".into(), "series".into()),
                ("q3".into(), "Tides".into()),
                ("op3".into(), "and".into()),
            ],
            false,
        );
        let expected = public_hits(&index, &manual, YearRange::parse(Some("2000"), None));
        assert_eq!(expected, [1]);
        for text in [
            r#"published by "North" published in "Porto" in the series "Tides" since 2000"#,
            "Buscar obras da editora “North” publicadas em “Porto” na série “Tides” desde 2000",
        ] {
            let plan = interpret(text).unwrap();
            assert_eq!(plan.rows, manual);
            assert_eq!(public_hits(&index, &plan.rows, plan.years), expected);
        }
    }

    #[test]
    fn guided_discovery_matches_manual_public_name_rows() {
        use elzevir_app::discovery::interpret;

        // Identical words in the wrong role must not satisfy a typed name row.
        let books = (1..=6).map(|id| SearchDocument {
            contributors: vec!["Vale".into(), "North".into(), "Forum".into()],
            subjects: vec!["Vale".into(), "North".into(), "Forum".into()],
            persons: vec![if id == 2 { "North" } else { "Vale" }.into()],
            organizations: vec![if id == 3 { "Forum" } else { "North" }.into()],
            meetings: vec![if id == 4 { "Vale" } else { "Forum" }.into()],
            year: Some(if id == 5 { "1999" } else { "2000" }.into()),
            finders: Finders::of(id == 6),
            ..document(id, id, None, &[], &[])
        });
        let index = indexed(books.collect());
        let manual = Rows::from_pairs(
            &[
                ("in".into(), "person".into()),
                ("q".into(), "Vale".into()),
                ("in2".into(), "organization".into()),
                ("q2".into(), "North".into()),
                ("op2".into(), "and".into()),
                ("in3".into(), "meeting".into()),
                ("q3".into(), "Forum".into()),
                ("op3".into(), "and".into()),
            ],
            false,
        );
        let expected = public_hits(&index, &manual, YearRange::parse(Some("2000"), None));
        assert_eq!(expected, [1]);
        for text in [
            r#"Find works person "Vale" organization "North" and event "Forum" since 2000"#,
            "Buscar obras pessoa ou família “Vale” instituição “North” e evento “Forum” desde 2000",
        ] {
            let plan = interpret(text).unwrap();
            assert_eq!(plan.rows, manual);
            assert_eq!(public_hits(&index, &plan.rows, plan.years), expected);
        }
    }

    #[test]
    fn guided_discovery_applies_shared_conditions_to_both_alternatives() {
        use elzevir_app::discovery::interpret;

        let books = (1..=9).map(|id| SearchDocument {
            contributors: vec![if id == 3 { "Lake" } else { "Mira" }.to_owned()],
            subjects: match id {
                1 | 3 => vec!["Rivers".into()],
                4 => vec!["Rivers and lakes".into()],
                5 => vec!["Rivers".into(), "Lakes".into()],
                _ => vec!["Lakes".into()],
            },
            publisher: Some(if id == 6 { "Vale" } else { "Sun" }.to_owned()),
            year: match id {
                7 => None,
                8 => Some("1999".into()),
                _ => Some("2000".into()),
            },
            finders: Finders::of(id == 9),
            ..document(id, id, None, &[], &[])
        });
        let index = indexed(books.collect());
        let plan = interpret(
            r#"exact subject "Rivers" or "Lakes" by "Mira" except publisher "Vale" since 2000"#,
        )
        .unwrap();
        let manual = Rows::from_pairs(
            &[
                ("in".into(), "subject".into()),
                ("q".into(), "Rivers".into()),
                ("m".into(), "exact".into()),
                ("op2".into(), "or".into()),
                ("in2".into(), "subject".into()),
                ("q2".into(), "Lakes".into()),
                ("m2".into(), "exact".into()),
                ("op3".into(), "and".into()),
                ("in3".into(), "author".into()),
                ("q3".into(), "Mira".into()),
                ("op4".into(), "not".into()),
                ("in4".into(), "publisher".into()),
                ("q4".into(), "Vale".into()),
            ],
            false,
        );
        assert_eq!(plan.rows, manual);
        let expected = public_hits(&index, &manual, YearRange::parse(Some("2000"), None));
        assert_eq!(expected, [1, 2, 5]);
        assert_eq!(public_hits(&index, &plan.rows, plan.years), expected);
    }

    #[test]
    fn guided_discovery_exact_fields_match_whole_public_values() {
        use elzevir_app::discovery::interpret;

        // Each role has one whole value. A longer label, or a variant alone, cannot qualify.
        let books = (1..=9).map(|id| {
            let heading = |role| {
                if id == role || id == 9 {
                    "São Bento".to_owned()
                } else {
                    "São Bento do Sul".to_owned()
                }
            };
            SearchDocument {
                contributors: vec!["Mira".into(), heading(1)],
                contributor_variants: vec!["São Bento".into()],
                persons: vec![heading(2)],
                organizations: vec![heading(3)],
                meetings: vec![heading(4)],
                subjects: vec![heading(5)],
                subject_variants: vec!["São Bento".into()],
                series: vec![heading(6)],
                publisher: Some(heading(7)),
                place: Some(heading(8)),
                finders: Finders::of(id == 9),
                ..document(id, id, None, &[], &[])
            }
        });
        let index = indexed(books.collect());
        for (marker, field, expected) in [
            ("exact author", "author", 1),
            ("pessoa exata", "person", 2),
            ("exact organization", "organization", 3),
            ("evento exato", "meeting", 4),
            ("exact subject", "subject", 5),
            ("série exata", "series", 6),
            ("exact publisher", "publisher", 7),
            ("local de publicação exato", "place", 8),
        ] {
            let plan = interpret(&format!(r#"{marker} "SAO, Bento""#)).unwrap();
            let manual = Rows::from_pairs(
                &[
                    ("in".into(), field.into()),
                    ("q".into(), "SAO, Bento".into()),
                    ("m".into(), "exact".into()),
                ],
                false,
            );
            assert_eq!(plan.rows, manual);
            assert_eq!(public_hits(&index, &manual, None), [expected]);
            assert_eq!(public_hits(&index, &plan.rows, plan.years), [expected]);
        }
        let plan = interpret(r#"by "Mira" except exact subject "São Bento""#).unwrap();
        assert_eq!(
            public_hits(&index, &plan.rows, plan.years),
            [1, 2, 3, 4, 6, 7, 8]
        );
    }

    #[test]
    fn guided_discovery_spelling_matches_manual_public_rows_without_rewriting() {
        use elzevir_app::discovery::interpret;

        let book = |id, title: &str, author: &str, subject: &str| SearchDocument {
            title: title.to_owned(),
            work_title: title.to_owned(),
            title_key: sort_key(title),
            contributors: vec![author.to_owned()],
            subjects: vec![subject.to_owned()],
            finders: Finders::of(id == 2),
            ..document(id, id, None, &[], &[])
        };
        let index = indexed(vec![
            book(1, "Jardim de inverno", "Machado", "Botânica"),
            book(2, "Jardim", "Machado", "Botânica"),
            book(3, "Jardim", "Mira", "Botânica"),
            book(4, "Jardim", "Machado", "História"),
            book(5, "Farol do Sul", "Machado", "Botânica"),
        ]);
        let plan = interpret(
            r#"título aproximado "Jardin" autor aproximado "Machdo" assunto aproximado "botanika""#,
        )
        .unwrap();
        let manual = Rows::from_pairs(
            &[
                ("in".into(), "title".into()),
                ("q".into(), "Jardin".into()),
                ("m".into(), "approximate".into()),
                ("in2".into(), "author".into()),
                ("q2".into(), "Machdo".into()),
                ("m2".into(), "approximate".into()),
                ("in3".into(), "subject".into()),
                ("q3".into(), "botanika".into()),
                ("m3".into(), "approximate".into()),
            ],
            false,
        );
        assert_eq!(plan.rows, manual);
        assert_eq!(public_hits(&index, &manual, None), [1]);
        let search = |text| public_hits(&index, &interpret(text).unwrap().rows, None);
        assert_eq!(
            search(r#"approximate title "Jardin" or "Sul" except approximate author "Machdo""#),
            [3]
        );
        assert_eq!(
            search(r#"approximate title "Jardin" exact author "Machado""#),
            [1, 4]
        );
        assert!(search(r#"approximate title "Jardin" exact author "Machdo""#).is_empty());
        assert!(search(r#"approximate title "Sol""#).is_empty());
        assert!(search(r#"approximate title "Jardxyz""#).is_empty());
    }

    #[test]
    fn guided_discovery_title_modes_match_manual_public_results() {
        use elzevir_app::discovery::interpret;

        let book = |id, title: &str| SearchDocument {
            title: title.to_owned(),
            work_title: title.to_owned(),
            title_key: sort_key(title),
            finders: Finders::of(id == 5),
            ..document(id, id, None, &[], &[])
        };
        let index = indexed(vec![
            book(1, "North Wind"),
            book(2, "North Wind Rising"),
            book(3, "The North Wind"),
            book(4, "Wind from the North"),
            book(5, "North Wind"),
            book(6, "North Star"),
        ]);
        for (prefix, mode, ids) in [
            ("titled exactly", "exact", vec![1]),
            ("com título que começa com", "start", vec![1, 2]),
            ("whose title contains the phrase", "phrase", vec![1, 2, 3]),
            ("com título", "all", vec![1, 2, 3, 4]),
        ] {
            let manual = Rows::from_pairs(
                &[
                    ("in".into(), "title".into()),
                    ("q".into(), "North Wind".into()),
                    ("m".into(), mode.into()),
                ],
                false,
            );
            let plan = interpret(&format!(r#"{prefix} "North Wind""#)).unwrap();
            assert_eq!(plan.rows, manual);
            assert_eq!(public_hits(&index, &manual, None), ids, "{mode}");
            assert_eq!(public_hits(&index, &plan.rows, plan.years), ids, "{prefix}");
        }
    }

    #[test]
    fn guided_discovery_exclusions_match_manual_public_results() {
        use elzevir_app::discovery::interpret;

        // Instances 1 and 2 belong to one Work. Only its North edition is excluded.
        let index = indexed(
            (1..=7)
                .map(|id| SearchDocument {
                    subjects: vec![if id == 3 { "Sea" } else { "River" }.into()],
                    publisher: Some(if id == 1 { "North" } else { "East" }.into()),
                    series: vec![if id == 4 { "Tides" } else { "Rain" }.into()],
                    place: Some(if id == 5 { "Lisboa" } else { "Porto" }.into()),
                    year: Some(if id == 6 { "1999" } else { "2001" }.into()),
                    finders: Finders::of(id == 7),
                    ..document(id, if id == 2 { 1 } else { id }, None, &[], &[])
                })
                .collect(),
        );
        let manual = Rows::from_pairs(
            &[
                ("in".into(), "subject".into()),
                ("q".into(), "River".into()),
                ("op2".into(), "not".into()),
                ("in2".into(), "publisher".into()),
                ("q2".into(), "North".into()),
                ("op3".into(), "not".into()),
                ("in3".into(), "series".into()),
                ("q3".into(), "Tides".into()),
                ("op4".into(), "and".into()),
                ("in4".into(), "place".into()),
                ("q4".into(), "Porto".into()),
            ],
            false,
        );
        let expected = public_hits(&index, &manual, YearRange::parse(Some("2000"), None));
        assert_eq!(expected, [2]);
        for text in [
            r#"about "River" except publisher "North" and not series "Tides" published in "Porto" since 2000"#,
            "sobre “River” exceto da editora “North” e não na série “Tides” publicadas em “Porto” desde 2000",
        ] {
            let plan = interpret(text).unwrap();
            assert_eq!(plan.rows, manual);
            assert_eq!(public_hits(&index, &plan.rows, plan.years), expected);
        }
    }

    #[test]
    fn advanced_rows_join_fields_top_to_bottom() {
        let book = |instance: i64, title: &str, author: &str, subject: &str| SearchDocument {
            title: title.to_owned(),
            work_title: title.to_owned(),
            title_key: sort_key(title),
            main_contributor: Some(author.to_owned()),
            contributors: vec![author.to_owned()],
            subjects: vec![subject.to_owned()],
            ..document(instance, instance, None, &["por"], &["1"])
        };
        let index = indexed(vec![
            SearchDocument {
                place: Some("Rio de Janeiro".to_owned()),
                classification: Some("869.3".to_owned()),
                ..book(1, "Dom Casmurro", "Assis, Machado de", "Ficção")
            },
            SearchDocument {
                classification: Some("869.31".to_owned()),
                ..book(2, "Contos fluminenses", "Assis, Machado de", "Contos")
            },
            book(3, "O cortiço", "Azevedo, Aluísio", "Teatro"),
        ]);
        let author = [("q", "assis"), ("in", "author")];
        assert_eq!(found_by_rows(&index, &author), [1, 2]);
        let either = [
            author[0],
            author[1],
            ("q2", "teatro"),
            ("in2", "subject"),
            ("op2", "or"),
        ];
        assert_eq!(found_by_rows(&index, &either), [1, 2, 3]);
        let mut without = either.to_vec();
        without.extend([("q3", "contos"), ("in3", "title"), ("op3", "not")]);
        assert_eq!(found_by_rows(&index, &without), [1, 3]);
        // A leading `not` leaves out of everything.
        let but = [("q2", "assis"), ("in2", "author"), ("op2", "not")];
        assert_eq!(found_by_rows(&index, &but), [3]);
        // "Starts with" ignores accents, case and punctuation, and only at the start.
        let start = |field: &'static str, text: &'static str| {
            found_by_rows(&index, &[("q", text), ("in", field), ("m", "start")])
        };
        assert_eq!(start("title", "dom casm"), [1]);
        assert_eq!(start("title", "casmurro"), Vec::<i64>::new());
        assert_eq!(start("author", "ASSIS,  Mach"), [1, 2]);
        assert_eq!(start("author", "azevedo aluisio"), [3]);
        // A classification is whole, or a prefix with `*`; a place is words.
        let class =
            |text: &'static str| found_by_rows(&index, &[("q", text), ("in", "classification")]);
        assert_eq!(class("869.3"), [1]);
        assert_eq!(class("869.3*"), [1, 2]);
        assert_eq!(
            found_by_rows(&index, &[("q", "janeiro"), ("in", "place")]),
            [1]
        );
    }

    /// A merged authority's former heading finds the record in its field, but is not a
    /// facet value (docs/specs/catalog/authority-merge.md, item 9).
    #[test]
    fn variant_forms_are_searched_in_their_field_and_are_not_facet_values() {
        let index = indexed(vec![SearchDocument {
            contributors: vec!["Ribeiro, Lia, 1950-".to_owned()],
            contributor_variants: vec!["Ribeyro, Lia".to_owned()],
            subject_variants: vec!["Estatistica aplicada".to_owned()],
            ..document(1, 1, None, &["por"], &["1"])
        }]);
        assert_eq!(
            found_by_rows(&index, &[("q", "ribeyro"), ("in", "author")]),
            [1]
        );
        assert_eq!(
            found_by_rows(&index, &[("q", "aplicada"), ("in", "subject")]),
            [1]
        );
        assert_eq!(
            found_by_rows(&index, &[("q", "ribeyro"), ("in", "subject")]),
            Vec::<i64>::new()
        );
        let counts = index
            .facets(&SearchQuery::words(""), SearchScope::Staff)
            .unwrap();
        assert_eq!(
            values(&counts, Facet::Subject),
            [("Estatística".to_owned(), 1)]
        );
    }

    #[test]
    fn exact_field_matches_a_whole_value_and_approximate_forgives_typos() {
        let book = |instance: i64, title: &str, author: &str, subject: &str| SearchDocument {
            title: title.to_owned(),
            work_title: title.to_owned(),
            title_key: sort_key(title),
            main_contributor: Some(author.to_owned()),
            contributors: vec![author.to_owned(), "Lins, Beatriz".to_owned()],
            subjects: vec![subject.to_owned()],
            ..document(instance, instance, None, &["por"], &["1"])
        };
        let index = indexed(vec![
            SearchDocument {
                series: vec!["Coleção Lanterna ; 3".to_owned()],
                series_headings: vec!["Coleção Lanterna".to_owned()],
                publisher: Some("Edições Rezende".to_owned()),
                ..book(1, "Farol do norte", "Prado, Iolanda", "Poesia brasileira")
            },
            book(
                2,
                "Farol do norte e do sul",
                "Nogueira, Caetano",
                "Poesia brasileira -- História",
            ),
            SearchDocument {
                notes: vec!["Inclui índice remissivo.".to_owned()],
                ..book(3, "Jardim de inverno", "Machado, Teodora", "Botânica")
            },
        ]);
        let rows = |field: &'static str, mode: &'static str, text: &'static str| {
            found_by_rows(&index, &[("q", text), ("in", field), ("m", mode)])
        };
        // The whole value, without accents, case or punctuation; never a part of it.
        assert_eq!(rows("title", "exact", "FAROL DO NORTE"), [1]);
        assert_eq!(rows("title", "exact", "farol"), Vec::<i64>::new());
        assert_eq!(rows("subject", "exact", "poesia brasileira"), [1]);
        assert_eq!(rows("subject", "exact", "Poesia brasileira--Historia"), [2]);
        // Any contributor, not only the main one; a series by its title or statement.
        assert_eq!(rows("author", "exact", "lins beatriz"), [1, 2, 3]);
        assert_eq!(rows("author", "exact", "Prado, Iolanda"), [1]);
        assert_eq!(rows("series", "exact", "colecao lanterna"), [1]);
        assert_eq!(rows("publisher", "exact", "edicoes rezende"), [1]);
        // A field without whole values reads "exact" as every word.
        assert_eq!(rows("note", "exact", "inclui"), [3]);
        // Approximate: one error up to seven letters, two from eight, none up to three.
        assert_eq!(rows("title", "approximate", "jardin"), [3]);
        assert_eq!(rows("author", "approximate", "machdo"), [3]);
        assert_eq!(rows("subject", "approximate", "botanika"), [3]);
        assert_eq!(rows("any", "approximate", "farol nrote"), [1, 2]);
        assert_eq!(rows("title", "approximate", "jardxyz"), Vec::<i64>::new());
        assert_eq!(rows("title", "approximate", "sol"), Vec::<i64>::new());
        assert_eq!(rows("title", "approximate", "sul"), [2]);
    }

    #[test]
    fn coded_audiences_and_supplements_are_facets_with_or_inside() {
        let strings = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect();
        let index = indexed(vec![
            SearchDocument {
                audiences: strings(&["Ensino médio.", "maudience:juv"]),
                supplements: strings(&["bibliography", "index"]),
                ..document(1, 1, None, &["por"], &["1"])
            },
            SearchDocument {
                audiences: strings(&["maudience:adu"]),
                supplements: strings(&["index"]),
                ..document(2, 2, None, &["por"], &["1"])
            },
            document(3, 3, None, &["por"], &["1"]),
        ]);
        let all = SearchQuery {
            text: "",
            rows: None,
            filters: &[],
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(
            values(&counts, Facet::Supplement),
            [("index".to_owned(), 2), ("bibliography".to_owned(), 1)]
        );
        assert_eq!(
            values(&counts, Facet::Audience),
            [
                ("Ensino médio.".to_owned(), 1),
                ("maudience:adu".to_owned(), 1),
                ("maudience:juv".to_owned(), 1)
            ]
        );
        let found = |filters: &[Filter]| -> Vec<i64> {
            let asked = SearchQuery { filters, ..all };
            let mut ids: Vec<i64> = index
                .search(&asked, SearchScope::Staff, 0, 10)
                .unwrap()
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect();
            ids.sort_unstable();
            ids
        };
        // Two coded audiences are either; a supplement narrows them.
        let either = Filter::parse([("audience", "maudience:juv"), ("audience", "maudience:adu")]);
        assert_eq!(found(&either), [1, 2]);
        let both = Filter::parse([("audience", "maudience:adu"), ("supplement", "index")]);
        assert_eq!(found(&both), [2]);
        assert_eq!(found(&Filter::parse([("supplement", "bibliography")])), [1]);
    }

    #[test]
    fn original_language_location_and_collection_are_facets() {
        let strings = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect();
        let index = indexed(vec![
            SearchDocument {
                original_languages: strings(&["eng"]),
                locations: strings(&["4"]),
                collections: strings(&["7"]),
                ..document(1, 1, None, &["por"], &["1"])
            },
            SearchDocument {
                original_languages: strings(&["fre"]),
                locations: strings(&["4", "5"]),
                ..document(2, 2, None, &["por"], &["1"])
            },
        ]);
        let all = SearchQuery {
            text: "",
            rows: None,
            filters: &[],
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(
            values(&counts, Facet::OriginalLanguage),
            [("eng".to_owned(), 1), ("fre".to_owned(), 1)]
        );
        assert_eq!(
            values(&counts, Facet::Location),
            [("4".to_owned(), 2), ("5".to_owned(), 1)]
        );
        assert_eq!(values(&counts, Facet::Collection), [("7".to_owned(), 1)]);
        let narrowed = Filter::parse([("location", "5"), ("original_language", "fre")]);
        let asked = SearchQuery {
            filters: &narrowed,
            ..all
        };
        let found = index.search(&asked, SearchScope::Staff, 0, 10).unwrap();
        assert_eq!(
            found
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect::<Vec<_>>(),
            [2]
        );
        let collected = Filter::parse([("collection", "7")]);
        let asked = SearchQuery {
            filters: &collected,
            ..all
        };
        assert_eq!(
            index
                .search(&asked, SearchScope::Staff, 0, 10)
                .unwrap()
                .total,
            1
        );
    }

    #[test]
    fn authors_and_series_are_facets_with_or_inside() {
        let strings = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect();
        let index = indexed(vec![
            SearchDocument {
                contributors: strings(&["Prado, Iolanda", "Siqueira, Bento"]),
                series_headings: strings(&["Coleção Lanterna Mágica"]),
                ..document(1, 1, None, &["por"], &["1"])
            },
            SearchDocument {
                contributors: strings(&["Prado, Iolanda"]),
                ..document(2, 2, None, &["por"], &["1"])
            },
            SearchDocument {
                contributors: strings(&["Nogueira, Caetano"]),
                series_headings: strings(&["Série Caminhos do Sul"]),
                ..document(3, 3, None, &["por"], &["1"])
            },
        ]);
        let all = SearchQuery {
            text: "",
            rows: None,
            filters: &[],
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(
            values(&counts, Facet::Author),
            [
                ("Prado, Iolanda".to_owned(), 2),
                ("Nogueira, Caetano".to_owned(), 1),
                ("Siqueira, Bento".to_owned(), 1)
            ]
        );
        assert_eq!(
            values(&counts, Facet::Series),
            [
                ("Coleção Lanterna Mágica".to_owned(), 1),
                ("Série Caminhos do Sul".to_owned(), 1)
            ]
        );
        // Two authors are either; a series narrows them.
        let either = Filter::parse([
            ("author", "Siqueira, Bento"),
            ("author", "Nogueira, Caetano"),
        ]);
        let asked = SearchQuery {
            filters: &either,
            ..all
        };
        let found = index.search(&asked, SearchScope::Staff, 0, 10).unwrap();
        let mut ids: Vec<i64> = found.hits.iter().map(|hit| hit.instance.0).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 3]);
        let narrowed = Filter::parse([
            ("author", "Prado, Iolanda"),
            ("series", "Coleção Lanterna Mágica"),
        ]);
        let asked = SearchQuery {
            filters: &narrowed,
            ..all
        };
        let found = index.search(&asked, SearchScope::Staff, 0, 10).unwrap();
        assert_eq!(
            found
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn availability_counts_and_keeps_families_with_an_instance_on_the_shelf() {
        // Family 1 has one Instance available and one not; family 2 has none.
        let index = indexed(vec![
            SearchDocument {
                available: true,
                ..document(1, 1, None, &["por"], &["1"])
            },
            document(2, 1, None, &["por"], &["1"]),
            document(3, 2, None, &["por"], &["1"]),
        ]);
        let all = SearchQuery {
            text: "",
            rows: None,
            filters: &[],
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(
            values(&counts, Facet::Availability),
            [(elzevir_app::search::AVAILABLE.to_owned(), 1)]
        );
        let available = Filter::parse([("availability", "available")]);
        let asked = SearchQuery {
            filters: &available,
            ..all
        };
        let found = index.search(&asked, SearchScope::Staff, 0, 10).unwrap();
        assert_eq!(found.total, 1);
        assert_eq!(
            found
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn item_statuses_and_acquisition_days_are_the_staffs_alone() {
        // docs/specs/catalog/advanced-search.md, items 45 to 48.
        let index = indexed(vec![
            SearchDocument {
                item_statuses: vec!["on_loan", "damaged"],
                acquired: vec![20_250_324],
                ..document(1, 1, None, &["por"], &["1"])
            },
            SearchDocument {
                item_statuses: vec!["damaged"],
                acquired: vec![20_190_101, 20_260_115],
                ..document(2, 2, None, &["por"], &["1"])
            },
            document(3, 3, None, &["por"], &["1"]),
        ]);
        let all = SearchQuery::words("");
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(
            values(&counts, Facet::ItemStatus),
            [("damaged".to_owned(), 2), ("on_loan".to_owned(), 1)]
        );
        let public = index.facets(&all, SearchScope::Public).unwrap();
        assert!(
            public
                .facets
                .iter()
                .all(|(facet, _)| *facet != Facet::ItemStatus)
        );
        let found = |asked: &SearchQuery<'_>, scope| -> Vec<i64> {
            let mut found: Vec<i64> = index
                .search(asked, scope, 0, 10)
                .unwrap()
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect();
            found.sort_unstable();
            found
        };
        let damaged = Filter::parse([("item_status", "damaged"), ("item_status", "lost")]);
        let filtered = SearchQuery {
            filters: &damaged,
            ..all
        };
        assert_eq!(found(&filtered, SearchScope::Staff), [1, 2]);
        // The OPAC ignores the filter: every Instance.
        assert_eq!(found(&filtered, SearchScope::Public), [1, 2, 3]);
        let range = |from: Option<&str>, to: Option<&str>| SearchQuery {
            acquired: DayRange::parse(from, to),
            ..all
        };
        let staff = |asked: &SearchQuery<'_>| found(asked, SearchScope::Staff);
        assert_eq!(staff(&range(Some("2025-03-24"), Some("2025-03-24"))), [1]);
        // Ends swapped, either end alone, and a day between two of one Instance's Items.
        assert_eq!(
            staff(&range(Some("2026-12-31"), Some("2025-01-01"))),
            [1, 2]
        );
        assert_eq!(staff(&range(Some("2025-04-01"), None)), [2]);
        assert_eq!(staff(&range(None, Some("2019-01-01"))), [2]);
        assert!(staff(&range(Some("2020-01-01"), Some("2025-01-01"))).is_empty());
        assert_eq!(
            found(&range(Some("2025-03-24"), None), SearchScope::Public),
            [1, 2, 3]
        );
    }

    #[test]
    fn name_and_series_rows_search_their_own_fields() {
        let strings = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect();
        let index = indexed(vec![
            SearchDocument {
                series: strings(&["Coleção Farol ; 2", "Coleção Farol"]),
                persons: strings(&["Lima, Teodora", "Prado, Família"]),
                ..document(1, 1, None, &["por"], &["1"])
            },
            SearchDocument {
                organizations: strings(&["Sociedade dos Faroleiros"]),
                meetings: strings(&["Encontro de Marinheiros (3. : 1990 : Ilhéus)"]),
                ..document(2, 2, None, &["por"], &["1"])
            },
            SearchDocument {
                other_titles: strings(&["Farol do norte"]),
                contributors: strings(&["Lima, Teodora"]),
                ..document(3, 3, None, &["por"], &["1"])
            },
        ]);
        let row = |field: &'static str, text: &'static str| {
            found_by_rows(&index, &[("q", text), ("in", field)])
        };
        // Each field finds only its own headings: the title "Farol" is not a series, and a
        // contributor that only `contributors` holds is not a person here.
        assert_eq!(row("series", "farol"), [1]);
        assert_eq!(row("person", "teodora lima"), [1]);
        assert_eq!(row("person", "família prado"), [1]);
        assert_eq!(row("organization", "faroleiros"), [2]);
        assert_eq!(row("meeting", "marinheiros ilheus"), [2]);
        assert_eq!(row("organization", "marinheiros"), Vec::<i64>::new());
        // Modes apply as on any word field.
        let phrase = [("q", "farol coleção"), ("in", "series"), ("m", "phrase")];
        assert_eq!(found_by_rows(&index, &phrase), Vec::<i64>::new());
        let either = [
            ("q", "faroleiros teodora"),
            ("in", "organization"),
            ("m", "any"),
        ];
        assert_eq!(found_by_rows(&index, &either), [2]);
    }

    #[test]
    fn a_part_is_found_by_its_hosts_titles_and_by_its_hosts_numbers() {
        // docs/specs/catalog/parts-and-host.md, item 25.
        let index = indexed(vec![
            SearchDocument {
                title: "Os faróis da costa".to_owned(),
                work_title: "Os faróis da costa".to_owned(),
                title_key: "farois da costa".to_owned(),
                host_titles: vec!["Revista de Navegação Inventada".to_owned()],
                host_records: vec![InstanceId(9)],
                ..document(1, 1, None, &["por"], &["1"])
            },
            SearchDocument {
                host_titles: vec!["Anais do Congresso Fictício".to_owned()],
                ..document(2, 2, None, &["por"], &["1"])
            },
            SearchDocument {
                host_records: vec![InstanceId(9), InstanceId(12)],
                ..document(3, 3, None, &["por"], &["1"])
            },
            // The host itself: its title is its own, not a host's.
            SearchDocument {
                title: "Revista de Navegação Inventada".to_owned(),
                work_title: "Revista de Navegação Inventada".to_owned(),
                title_key: "revista de navegacao inventada".to_owned(),
                ..document(9, 9, None, &["por"], &["1"])
            },
        ]);
        let row = |field: &'static str, text: &'static str| {
            found_by_rows(&index, &[("q", text), ("in", field)])
        };
        // The keyword search finds the host and its part; "Host item" only the part.
        assert_eq!(
            found(&index, "navegacao inventada", &[], SearchScope::Public),
            [1, 9]
        );
        assert_eq!(row("host-item", "navegação inventada"), [1]);
        assert_eq!(row("host-item", "congresso"), [2]);
        assert_eq!(row("title", "congresso"), Vec::<i64>::new());
        // The staff's `host` field finds every part linked to a host, by its number.
        assert_eq!(row("host", "9"), [1, 3]);
        assert_eq!(row("host", "12"), [3]);
        assert_eq!(row("host", "nove"), Vec::<i64>::new());
    }

    #[test]
    fn the_staff_sort_by_call_number_and_acquisition_and_the_opac_does_not() {
        // docs/specs/catalog/advanced-search.md, items 49 and 50.
        let book = |instance: i64, call_number: Option<&str>, acquired: &[u32]| SearchDocument {
            shelf_key: call_number.map(elzevir_domain::inventory::shelf_key),
            acquired: acquired.to_vec(),
            ..document(instance, instance, None, &["por"], &["1"])
        };
        let index = indexed(vec![
            book(1, Some("869.3 A848d"), &[20_250_324]),
            book(2, Some("82 L732c"), &[20_190_101, 20_260_115]),
            book(3, None, &[]),
            book(4, Some("869.1 B214"), &[20_210_710]),
            book(5, Some("82 L732c"), &[20_190_101]),
        ]);
        let sorted = |sort: Sort, scope| -> Vec<i64> {
            let asked = SearchQuery {
                sort: Some(sort),
                ..SearchQuery::words("")
            };
            index
                .search(&asked, scope, 0, 10)
                .unwrap()
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect()
        };
        let staff = |sort| sorted(sort, SearchScope::Staff);
        // Dewey numbers in shelf order; ties in Instance order; none last both ways.
        assert_eq!(staff(Sort::CallNumber), [2, 5, 4, 1, 3]);
        assert_eq!(staff(Sort::CallNumberDesc), [1, 4, 2, 5, 3]);
        // By the oldest Item ascending, by the newest one descending.
        assert_eq!(staff(Sort::Acquired), [2, 5, 4, 1, 3]);
        assert_eq!(staff(Sort::AcquiredDesc), [2, 1, 4, 5, 3]);
        // The OPAC keeps its default order: title, all titles equal, so Instance order.
        assert_eq!(
            sorted(Sort::CallNumber, SearchScope::Public),
            [1, 2, 3, 4, 5]
        );
        assert_eq!(
            sorted(Sort::AcquiredDesc, SearchScope::Public),
            [1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn hits_sort_by_title_author_or_year_with_ties_in_instance_order() {
        let book =
            |instance: i64, title: &str, author: Option<&str>, year: Option<&str>| SearchDocument {
                title: title.to_owned(),
                work_title: title.to_owned(),
                title_key: sort_key(title),
                main_contributor: author.map(str::to_owned),
                year: year.map(str::to_owned),
                ..document(instance, instance, None, &["por"], &["1"])
            };
        let index = indexed(vec![
            book(1, "Zebra", Some("Assis, Machado de"), Some("1990")),
            book(2, "Ética,", None, Some("2001")),
            book(3, "[Abelha]", Some("Ávila, Ana"), None),
            book(4, "ética", Some("Bandeira, Manuel"), Some("1950")),
        ]);
        let sorted = |sort: Option<Sort>| -> Vec<i64> {
            let asked = SearchQuery {
                text: "",
                rows: None,
                filters: &[],
                years: None,
                sort,
                acquired: None,
                within: None,
            };
            index
                .search(&asked, SearchScope::Staff, 0, 10)
                .unwrap()
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect()
        };
        // Without words the default is title; accents, case and punctuation do not count.
        assert_eq!(sorted(None), [3, 2, 4, 1]);
        assert_eq!(sorted(Some(Sort::Title)), [3, 2, 4, 1]);
        assert_eq!(sorted(Some(Sort::TitleDesc)), [1, 2, 4, 3]);
        // Instances without the key come last both ways.
        assert_eq!(sorted(Some(Sort::Author)), [1, 3, 4, 2]);
        assert_eq!(sorted(Some(Sort::AuthorDesc)), [4, 3, 1, 2]);
        assert_eq!(sorted(Some(Sort::Date)), [2, 1, 4, 3]);
        assert_eq!(sorted(Some(Sort::DateAsc)), [4, 1, 2, 3]);
        assert_eq!(sorted(Some(Sort::Relevance)), [1, 2, 3, 4]);
        assert_eq!(sorted(Some(Sort::Newest)), [4, 3, 2, 1]);
        // A later page goes on in the same order.
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &[],
            years: None,
            sort: Some(Sort::Date),
            acquired: None,
            within: None,
        };
        let page: Vec<i64> = index
            .search(&asked, SearchScope::Staff, 2, 10)
            .unwrap()
            .hits
            .iter()
            .map(|hit| hit.instance.0)
            .collect();
        assert_eq!(page, [4, 3]);
    }

    #[test]
    fn a_set_the_database_names_narrows_the_staff_search_and_its_counts() {
        let index = indexed(vec![
            document(1, 10, None, &["por"], &["1"]),
            document(2, 20, None, &["por"], &["1"]),
            document(3, 30, None, &["eng"], &["1"]),
        ]);
        let kept = [InstanceId(1), InstanceId(3), InstanceId(9)];
        let asked = SearchQuery {
            within: Some(&kept),
            ..SearchQuery::words("")
        };
        let found = |asked: &SearchQuery<'_>, scope| {
            let results = index.search(asked, scope, 0, 10).unwrap();
            let mut found: Vec<_> = results.hits.iter().map(|hit| hit.instance.0).collect();
            found.sort_unstable();
            found
        };
        assert!(!asked.is_plain());
        assert_eq!(found(&asked, SearchScope::Staff), [1, 3]);
        // The public search does not know the set (quality-rules.md, item 22).
        assert_eq!(found(&asked, SearchScope::Public), [1, 2, 3]);
        let portuguese = [Filter {
            facet: Facet::Language,
            value: "por".to_owned(),
        }];
        let narrowed = SearchQuery {
            filters: &portuguese,
            ..asked
        };
        assert_eq!(found(&narrowed, SearchScope::Staff), [1]);
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 2);
        // Another set, with no commit between: counted again, not remembered.
        let fewer = SearchQuery {
            within: Some(&kept[1..]),
            ..asked
        };
        assert_eq!(
            index.facets(&fewer, SearchScope::Staff).unwrap().families,
            1
        );
        let none = SearchQuery {
            within: Some(&[]),
            ..asked
        };
        assert!(found(&none, SearchScope::Staff).is_empty());
    }

    #[test]
    fn facets_count_families_not_instances() {
        let index = indexed(vec![
            // A Hub with two Works, three Instances in Portuguese.
            document(1, 10, Some(5), &["por"], &["1"]),
            document(2, 10, Some(5), &["por", "eng"], &["1", "2"]),
            document(3, 11, Some(5), &["por"], &[]),
            // A Work alone with the Hub's number: another family.
            document(4, 5, None, &["por"], &["2"]),
            document(5, 12, None, &["spa"], &["1"]),
        ]);
        let all = SearchQuery::words("");
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 3);
        assert_eq!(
            values(&counts, Facet::Language),
            [
                ("por".to_owned(), 2),
                ("eng".to_owned(), 1),
                ("spa".to_owned(), 1)
            ]
        );
        assert_eq!(
            values(&counts, Facet::Branch),
            [("1".to_owned(), 2), ("2".to_owned(), 2)]
        );
        assert_eq!(values(&counts, Facet::Year), [("1998".to_owned(), 3)]);
        assert_eq!(values(&counts, Facet::Genre), [("Novels".to_owned(), 3)]);
        assert_eq!(
            values(&counts, Facet::Subject),
            [("Estatística".to_owned(), 3)]
        );
        assert!(values(&counts, Facet::Audience).is_empty());
        assert_eq!(
            index.search(&all, SearchScope::Staff, 0, 10).unwrap().total,
            5
        );
    }

    #[test]
    fn filters_narrow_both_hits_and_counts() {
        let index = indexed(vec![
            document(1, 10, None, &["por"], &["1"]),
            document(2, 11, None, &["por", "eng"], &["2"]),
            document(3, 12, None, &["eng"], &["2"]),
        ]);
        let one = Filter::parse([("language", "por")]);
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &one,
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let found = index.search(&asked, SearchScope::Staff, 0, 10).unwrap();
        let ids: Vec<i64> = found.hits.iter().map(|hit| hit.instance.0).collect();
        assert_eq!((found.total, ids), (2, vec![1, 2]));
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 2);
        assert_eq!(
            values(&counts, Facet::Branch),
            [("1".to_owned(), 1), ("2".to_owned(), 1)]
        );
        // The language menu counts without its own filter: English would add a family.
        assert_eq!(
            values(&counts, Facet::Language),
            [("eng".to_owned(), 2), ("por".to_owned(), 2)]
        );
        // Two values of one facet: either (advanced-search.md, item 1).
        let either = Filter::parse([("language", "por"), ("language", "eng")]);
        let asked = SearchQuery {
            text: "livro",
            rows: None,
            filters: &either,
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let found = index.search(&asked, SearchScope::Staff, 0, 10).unwrap();
        let mut ids: Vec<i64> = found.hits.iter().map(|h| h.instance.0).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 3]);
        // With a second facet, each facet counts under the other's filter only.
        let mixed = Filter::parse([("language", "eng"), ("branch", "2")]);
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &mixed,
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        assert_eq!(
            index
                .search(&asked, SearchScope::Staff, 0, 10)
                .unwrap()
                .total,
            2
        );
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 2);
        assert_eq!(
            values(&counts, Facet::Language),
            [("eng".to_owned(), 2), ("por".to_owned(), 1)]
        );
        assert_eq!(values(&counts, Facet::Branch), [("2".to_owned(), 2)]);
        let none = Filter::parse([("branch", "1"), ("language", "eng")]);
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &none,
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        assert_eq!(
            index
                .search(&asked, SearchScope::Staff, 0, 10)
                .unwrap()
                .total,
            0
        );
        // Nothing matches, yet each menu shows what its other values would find under the
        // other facet's filter, the chosen value kept with none.
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 0);
        assert_eq!(
            values(&counts, Facet::Branch),
            [("2".to_owned(), 2), ("1".to_owned(), 0)]
        );
        assert_eq!(
            values(&counts, Facet::Language),
            [("por".to_owned(), 1), ("eng".to_owned(), 0)]
        );
    }

    #[test]
    fn a_facet_shows_twenty_values_and_the_active_one() {
        let documents = (1..=25)
            .map(|n| {
                let year = format!("{}", 1900 + n);
                let mut document = document(n, n, None, &["por"], &[]);
                document.year = Some(year);
                document
            })
            .collect();
        let index = indexed(documents);
        let all = SearchQuery::words("");
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        let years = values(&counts, Facet::Year);
        assert_eq!(years.len(), FACET_VALUES);
        // Ties go by value.
        assert_eq!(years.first().map(|(v, _)| v.as_str()), Some("1901"));
        let late = vec![Filter {
            facet: Facet::Year,
            value: "1925".to_owned(),
        }];
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &late,
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        // The year menu counts without its own filter: the top twenty, and the chosen one.
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        let years = values(&counts, Facet::Year);
        assert_eq!(years.len(), FACET_VALUES + 1);
        assert_eq!(years.last(), Some(&("1925".to_owned(), 1)));
        assert_eq!(counts.families, 1);
        let searcher = index.reader.searcher();
        let collector = FacetCollector {
            shared: index.shared_families(&searcher).unwrap(),
            terms: Arc::clone(&index.facet_terms),
            facets: Facet::ALL.to_vec(),
        };
        let counts = facets::shown(
            &facets::tallied(searcher.search(&AllQuery, &collector).unwrap()),
            &late,
        );
        let years = values(&counts, Facet::Year);
        assert_eq!(years.len(), FACET_VALUES + 1);
        assert_eq!(years.last().map(|(v, _)| v.as_str()), Some("1925"));
    }

    #[test]
    fn facets_count_the_same_document_by_document_and_by_blocks() {
        use tantivy::collector::{Collector, SegmentCollector};
        // Two Hubs shared by several Instances, lone Works, and Instances with no value,
        // one value or several in the same facet, and one that carries a value twice,
        // which counts once (docs/specs/catalog/facets.md, item 2).
        let index = indexed(vec![
            document(1, 1, Some(7), &["por", "eng"], &["NORTH"]),
            document(2, 2, Some(7), &["por"], &[]),
            document(3, 3, None, &[], &["NORTH", "SOUTH"]),
            document(4, 4, None, &["spa"], &[]),
            document(5, 5, Some(8), &["eng"], &["SOUTH"]),
            document(6, 6, Some(8), &[], &[]),
            document(7, 7, None, &["por", "spa", "por", "eng"], &["NORTH"]),
        ]);
        let searcher = index.reader.searcher();
        let collector = FacetCollector {
            shared: index.shared_families(&searcher).unwrap(),
            terms: Arc::clone(&index.facet_terms),
            facets: Facet::ALL.into_iter().chain(Facet::STAFF).collect(),
        };
        let segment = searcher.segment_readers().first().unwrap();
        let docs: Vec<tantivy::DocId> = segment.doc_ids_alive().collect();
        let mut by_document = collector.for_segment(0, segment).unwrap();
        for &doc in &docs {
            by_document.collect(doc, 0.0);
        }
        let mut by_blocks = collector.for_segment(0, segment).unwrap();
        // Blocks of three, so that a block can end inside a family.
        for block in docs.chunks(3) {
            by_blocks.collect_block(block);
        }
        let expected = facets::tallied(by_document.harvest());
        assert_eq!(facets::tallied(by_blocks.harvest()), expected);
        assert_eq!(expected.families, 5);
        assert_eq!(
            values(&expected, Facet::Language),
            vec![
                ("eng".to_owned(), 3),
                ("por".to_owned(), 2),
                ("spa".to_owned(), 2)
            ]
        );
    }

    #[test]
    fn a_year_range_keeps_both_ends_and_narrows_the_facets() {
        let dated = |instance: i64, year: Option<&str>, language: &str| {
            let mut document = document(instance, instance, None, &[language], &[]);
            document.year = year.map(str::to_owned);
            document
        };
        let index = indexed(vec![
            dated(1, Some("1949"), "por"),
            dated(2, Some("1950"), "por"),
            dated(3, Some("1970"), "eng"),
            dated(4, Some("1971"), "eng"),
            dated(5, None, "por"),
        ]);
        let found = |years: Option<YearRange>, filters: &[Filter]| {
            let asked = SearchQuery {
                text: "",
                rows: None,
                filters,
                years,
                sort: None,
                acquired: None,
                within: None,
            };
            let mut ids: Vec<i64> = index
                .search(&asked, SearchScope::Staff, 0, 10)
                .unwrap()
                .hits
                .iter()
                .map(|hit| hit.instance.0)
                .collect();
            ids.sort_unstable();
            ids
        };
        let range = YearRange::parse(Some("1950"), Some("1970"));
        assert_eq!(found(range, &[]), [2, 3]);
        assert_eq!(found(YearRange::parse(Some("1970"), None), &[]), [3, 4]);
        assert_eq!(found(YearRange::parse(None, Some("1949")), &[]), [1]);
        let english = Filter::parse([("language", "eng")]);
        assert_eq!(found(range, &english), [3]);
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &[],
            years: range,
            sort: None,
            acquired: None,
            within: None,
        };
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 2);
        assert_eq!(
            values(&counts, Facet::Language),
            [("eng".to_owned(), 1), ("por".to_owned(), 1)]
        );
        assert_eq!(
            values(&counts, Facet::Year),
            [("1950".to_owned(), 1), ("1970".to_owned(), 1)]
        );
    }

    #[test]
    fn a_family_split_across_segments_counts_once() {
        let index = indexed(vec![document(1, 10, Some(5), &["por"], &["1"])]);
        // A second commit makes a second segment with the same Hub.
        index
            .apply(IndexBatch {
                upserts: vec![
                    document(2, 11, Some(5), &["por"], &["1"]),
                    document(3, 12, None, &["por"], &["1"]),
                ],
                removals: Vec::new(),
                cursor: 2,
            })
            .unwrap();
        assert!(index.reader.searcher().segment_readers().len() >= 2);
        let filters = Filter::parse([("branch", "1")]);
        let asked = SearchQuery {
            text: "",
            rows: None,
            filters: &filters,
            years: None,
            sort: None,
            acquired: None,
            within: None,
        };
        let counts = index.facets(&asked, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 2);
        assert_eq!(values(&counts, Facet::Language), [("por".to_owned(), 2)]);
    }

    #[test]
    fn the_whole_catalog_counts_follow_each_commit() {
        let index = indexed(vec![document(1, 10, None, &["por"], &[])]);
        let all = SearchQuery::words("");
        assert_eq!(index.facets(&all, SearchScope::Staff).unwrap().families, 1);
        assert_eq!(index.facets(&all, SearchScope::Staff).unwrap().families, 1);
        index
            .apply(IndexBatch {
                upserts: vec![document(2, 11, None, &["eng"], &[])],
                removals: Vec::new(),
                cursor: 2,
            })
            .unwrap();
        let counts = index.facets(&all, SearchScope::Staff).unwrap();
        assert_eq!(counts.families, 2);
        assert_eq!(values(&counts, Facet::Language).len(), 2);
    }

    /// The counts kept for a search are those of the index as it is read
    /// (docs/specs/catalog/facets.md, item 12a).
    #[test]
    fn a_repeated_search_has_the_same_counts_until_a_commit_changes_them() {
        let index = indexed(vec![
            document(1, 10, None, &["por"], &[]),
            document(2, 11, None, &["eng"], &[]),
        ]);
        let portuguese = vec![Filter {
            facet: Facet::Language,
            value: "por".to_owned(),
        }];
        let filtered = SearchQuery {
            filters: &portuguese,
            ..SearchQuery::words("")
        };
        let first = index.facets(&filtered, SearchScope::Public).unwrap();
        assert_eq!(first.families, 1);
        // The facet with a chosen value counts without it: both languages are offered.
        assert_eq!(values(&first, Facet::Language).len(), 2);
        assert_eq!(index.facets(&filtered, SearchScope::Public).unwrap(), first);
        index
            .apply(IndexBatch {
                upserts: vec![document(3, 12, None, &["por"], &[])],
                removals: Vec::new(),
                cursor: 3,
            })
            .unwrap();
        let after = index.facets(&filtered, SearchScope::Public).unwrap();
        assert_eq!(after.families, 2);
        assert_eq!(
            values(&after, Facet::Language),
            vec![("por".to_owned(), 2), ("eng".to_owned(), 1)]
        );
    }

    /// Instances 1 to 5: a published deposit in a collection named "Herbário" with a PDF,
    /// a draft, a withdrawn deposit, none, and a published deposit of a hidden Instance.
    fn repository_index() -> (TantivyIndex, String) {
        use elzevir_app::repository::{DepositId, DigitalCollectionId, PublishedDeposit};
        let herbarium = DigitalCollectionId(0xab);
        let states = [
            Some(DepositState::Published),
            Some(DepositState::Draft),
            Some(DepositState::Withdrawn),
            None,
            Some(DepositState::Published),
        ];
        let documents = (1..=5)
            .zip(states)
            .map(|(instance, state)| {
                let mut document = document(instance, instance, None, &["por"], &[]);
                document.deposit = state;
                document.finders = Finders::of(instance == 5);
                if instance == 1 {
                    document.repository = Some(PublishedDeposit {
                        id: DepositId(1),
                        collections: vec![(herbarium, "Herbário".to_owned())],
                        media_types: vec!["application/pdf".to_owned()],
                        primary_media_type: Some("application/pdf".to_owned()),
                    });
                }
                document
            })
            .collect();
        let mut index = indexed(documents);
        index.complete_words(true);
        (index, format!("{:032x}", herbarium.0))
    }

    fn found(
        index: &TantivyIndex,
        text: &str,
        filters: &[(&str, &str)],
        scope: SearchScope,
    ) -> Vec<i64> {
        let filters = Filter::parse(filters.iter().copied());
        let asked = SearchQuery {
            filters: &filters,
            ..SearchQuery::words(text)
        };
        let mut found: Vec<i64> = index
            .search(&asked, scope, 0, 10)
            .unwrap()
            .hits
            .iter()
            .map(|hit| hit.instance.0)
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn the_repository_is_a_filter_of_the_catalog_search() {
        // docs/specs/repository/deposit.md, stage 5, items 2, 5, 15 and 20.
        let (index, herbarium) = repository_index();
        let staff = |filters: &[(&str, &str)]| found(&index, "", filters, SearchScope::Staff);
        assert_eq!(staff(&[("deposit", "any")]), [1, 2, 3, 5]);
        assert_eq!(staff(&[("deposit", "draft")]), [2]);
        assert_eq!(
            staff(&[("deposit", "withdrawn"), ("deposit", "draft")]),
            [2, 3]
        );
        // The OPAC turns every state into "published" and leaves hidden Instances out.
        let public = |text: &str, filters: &[(&str, &str)]| {
            found(&index, text, filters, SearchScope::Public)
        };
        assert_eq!(public("", &[("deposit", "draft")]), [1]);
        assert_eq!(public("", &[("deposit", "any")]), [1]);
        assert_eq!(public("", &[("digital_collection", &herbarium)]), [1]);
        assert_eq!(public("", &[("file_format", "pdf")]), [1]);
        assert!(public("", &[("file_format", "image")]).is_empty());
        // Collection names are words of a repository search only, completed like the rest.
        assert_eq!(public("herb", &[("deposit", "published")]), [1]);
        assert!(public("herbario", &[]).is_empty());
        // Typed field names never reach the deposit fields.
        assert!(public("deposit:draft", &[]).is_empty());
        assert!(public("deposit:draft", &[("deposit", "published")]).is_empty());
        assert!(public("digital_collection:herbario", &[]).is_empty());
    }

    #[test]
    fn repository_facets_are_counted_in_a_repository_search_only() {
        let (index, herbarium) = repository_index();
        let counts = |filters: &[(&str, &str)]| {
            let filters = Filter::parse(filters.iter().copied());
            let asked = SearchQuery {
                filters: &filters,
                ..SearchQuery::words("")
            };
            index.facets(&asked, SearchScope::Public).unwrap()
        };
        let repository = counts(&[("deposit", "published")]);
        assert_eq!(repository.families, 1);
        assert_eq!(
            values(&repository, Facet::DigitalCollection),
            [(herbarium.clone(), 1)]
        );
        assert_eq!(
            values(&repository, Facet::FileFormat),
            [("pdf".to_owned(), 1)]
        );
        assert!(values(&repository, Facet::Deposit).is_empty());
        let catalog = counts(&[]);
        assert_eq!(catalog.families, 4);
        assert!(values(&catalog, Facet::DigitalCollection).is_empty());
        assert!(values(&catalog, Facet::FileFormat).is_empty());
        // A chosen collection still counts its own facet without itself (item 6).
        let chosen = counts(&[("deposit", "published"), ("digital_collection", &herbarium)]);
        assert_eq!(values(&chosen, Facet::DigitalCollection), [(herbarium, 1)]);
    }

    #[test]
    fn an_index_with_another_schema_is_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = Schema::builder();
        old.add_text_field("title", tantivy::schema::STORED);
        let directory = MmapDirectory::open(dir.path()).unwrap();
        drop(Index::create(directory, old.build(), IndexSettings::default()).unwrap());
        let index = TantivyIndex::open(dir.path(), Parallelism::Serial).unwrap();
        assert_eq!(index.cursor().unwrap(), 0);
        assert_eq!(index.index.schema(), schema::build().0);
    }
}
