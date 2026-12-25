// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions' search index, beside the catalog's, with Tantivy
//! (docs/specs/acquisitions/suggestions.md, item 25). One document per purchase
//! suggestion, one per vendor (docs/specs/acquisitions/vendors.md, item 24), one per
//! order line (docs/specs/acquisitions/orders.md, item 23) and one per invoice
//! (docs/specs/acquisitions/receiving.md, item 10), each under its own `kind`.
//! Like the catalog's, it owns its only writer and one shared reader, and each commit
//! stores the outbox cursor it reaches as its payload.

use std::ops::Bound;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::acquisition_search::{
    AcquisitionBatch, AcquisitionIndex, InvoiceDocument, LineDocument, LineQuery, MAX_FOUND,
    StatusWanted, SuggestionDocument, VendorDocument,
};
use elzevir_app::invoices::InvoiceId;
use elzevir_app::order_lines::LineId;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::SearchError;
use elzevir_app::subscription_search::day_number;
use elzevir_app::system_health::IndexedDocuments;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use tantivy::collector::TopDocs;
use tantivy::collector::sort_key::SortByStaticFastValue;
use tantivy::directory::MmapDirectory;
use tantivy::query::{BooleanQuery, Occur, Query, RangeQuery, TermQuery};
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

/// The `kind` of a vendor's document.
const VENDOR: &str = "vendor";

/// The `kind` of an order line's document.
const LINE: &str = "line";

/// The `kind` of an invoice's document.
const INVOICE: &str = "invoice";

/// The fields of the acquisitions schema.
struct Fields {
    /// What the document is: `suggestion`, `vendor` or `line`.
    kind: Field,
    /// The kind and the id together (`vendor:3`), the one term that names a document
    /// when it is replaced or removed: ids of different kinds repeat.
    key: Field,
    /// The suggestion's or vendor's id.
    id: Field,
    /// A suggestion's title, author, publisher and series, a vendor's name and other
    /// names, a line's title, or an invoice's number, vendor,
    /// records and fields of the library's own, as words.
    words: Field,
    /// The ISBN without hyphens; a line has one per ISBN of its record, an invoice one per
    /// ISBN of the records received on it.
    isbn: Field,
    /// The status's name.
    status: Field,
    /// The branch's id; none for a suggestion without one.
    branch: Field,
    /// Whether staff archived it.
    archived: Field,
    /// Whether the vendor is active.
    active: Field,
    /// A line's vendor's name, as words.
    vendor_words: Field,
    /// A line's basket's name, as words.
    basket_words: Field,
    /// What fills a line's basket's fields of the library's own, as words.
    own_words: Field,
    /// A line's basket's id.
    basket: Field,
    /// A line's fund's id.
    fund: Field,
    /// The day a line was ordered, as [`day_number`].
    ordered_on: Field,
}

fn schema() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(FOLDED)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let names = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(FOLDED)
            .set_index_option(IndexRecordOption::Basic),
    );
    let fields = Fields {
        kind: builder.add_text_field("kind", STRING),
        key: builder.add_text_field("key", STRING),
        id: builder.add_u64_field("id", INDEXED | STORED | FAST),
        words: builder.add_text_field("words", words),
        isbn: builder.add_text_field("isbn", STRING),
        status: builder.add_text_field("status", STRING),
        branch: builder.add_u64_field("branch", INDEXED),
        archived: builder.add_bool_field("archived", INDEXED),
        active: builder.add_bool_field("active", INDEXED),
        vendor_words: builder.add_text_field("vendor_words", names.clone()),
        basket_words: builder.add_text_field("basket_words", names.clone()),
        own_words: builder.add_text_field("own_words", names),
        basket: builder.add_u64_field("basket", INDEXED),
        fund: builder.add_u64_field("fund", INDEXED),
        ordered_on: builder.add_i64_field("ordered_on", INDEXED),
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
        document.add_text(fields.key, key(SUGGESTION, source.id.0));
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

    fn vendor(&self, source: &VendorDocument) -> TantivyDocument {
        let fields = &self.fields;
        let mut document = TantivyDocument::default();
        document.add_text(fields.kind, VENDOR);
        document.add_text(fields.key, key(VENDOR, source.id.0));
        document.add_u64(fields.id, id(source.id.0));
        document.add_text(fields.words, &source.name);
        for name in &source.other_names {
            document.add_text(fields.words, name);
        }
        document.add_bool(fields.active, source.active);
        document
    }

    fn line(&self, source: &LineDocument) -> TantivyDocument {
        let fields = &self.fields;
        let mut document = TantivyDocument::default();
        document.add_text(fields.kind, LINE);
        document.add_text(fields.key, key(LINE, source.id.0));
        document.add_u64(fields.id, id(source.id.0));
        document.add_text(fields.words, &source.title);
        for isbn in &source.isbns {
            document.add_text(fields.isbn, isbn);
        }
        document.add_text(fields.vendor_words, &source.vendor_name);
        document.add_text(fields.basket_words, &source.basket_name);
        for text in &source.own {
            document.add_text(fields.own_words, text);
        }
        document.add_u64(fields.basket, id(source.basket.0));
        document.add_u64(fields.fund, id(source.fund.0));
        document.add_text(fields.status, source.status.as_str());
        document.add_i64(fields.ordered_on, day_number(source.ordered_on));
        document
    }

    fn invoice(&self, source: &InvoiceDocument) -> TantivyDocument {
        let fields = &self.fields;
        let mut document = TantivyDocument::default();
        document.add_text(fields.kind, INVOICE);
        document.add_text(fields.key, key(INVOICE, source.id.0));
        document.add_u64(fields.id, id(source.id.0));
        document.add_text(fields.words, &source.number);
        document.add_text(fields.words, &source.vendor_name);
        for text in source.records.iter().chain(&source.own) {
            document.add_text(fields.words, text);
        }
        for isbn in &source.isbns {
            document.add_text(fields.isbn, isbn);
        }
        document
    }

    /// A query that every one of `words` must match.
    fn all_of(words: Vec<Term>) -> BooleanQuery {
        BooleanQuery::new(
            words
                .into_iter()
                .map(|term| {
                    let query: Box<dyn Query> =
                        Box::new(TermQuery::new(term, IndexRecordOption::Basic));
                    (Occur::Must, query)
                })
                .collect(),
        )
    }

    /// The query for the documents of `kind`.
    fn of_kind(&self, kind: &str) -> Box<dyn Query> {
        Box::new(TermQuery::new(
            Term::from_field_text(self.fields.kind, kind),
            IndexRecordOption::Basic,
        ))
    }

    /// The ids of the documents `query` finds, by id.
    fn ids(&self, query: &dyn Query) -> Result<Vec<i64>, SearchError> {
        self.ids_in(query, Order::Asc)
    }

    /// The ids of the documents `query` finds, by id in `order`.
    fn ids_in(&self, query: &dyn Query, order: Order) -> Result<Vec<i64>, SearchError> {
        let searcher = self.reader.searcher();
        let top = TopDocs::with_limit(MAX_FOUND)
            .order_by((SortByStaticFastValue::<u64>::for_field("id"), order));
        let found = searcher.search(query, &top).map_err(error)?;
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

    /// The words of `text` as the index keeps them.
    fn terms(&self, text: &str) -> Vec<Term> {
        self.terms_in(self.fields.words, text)
    }

    /// The words of `text` as the index keeps them in `field`.
    fn terms_in(&self, field: Field, text: &str) -> Vec<Term> {
        // `start` registers the tokenizer before anything else touches the index.
        let Some(mut analyzer) = self.index.tokenizers().get(FOLDED) else {
            return Vec::new();
        };
        let mut stream = analyzer.token_stream(text);
        let mut terms = Vec::new();
        while stream.advance() {
            terms.push(Term::from_field_text(field, &stream.token().text));
        }
        terms
    }

    /// A query on one field that `value` must equal.
    fn exact(term: Term) -> Box<dyn Query> {
        Box::new(TermQuery::new(term, IndexRecordOption::Basic))
    }

    /// The query of a line search; `None` when it can find nothing: it asks nothing, or a
    /// text typed has no word or ISBN to look for.
    fn line_query(&self, asked: &LineQuery) -> Option<BooleanQuery> {
        if !asked.asks_something() {
            return None;
        }
        let fields = &self.fields;
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, self.of_kind(LINE))];
        let mut words = |field: Field, text: &str| -> Option<()> {
            if !text.trim().is_empty() {
                let terms = self.terms_in(field, text);
                if terms.is_empty() {
                    return None;
                }
                clauses.push((Occur::Must, Box::new(Self::all_of(terms))));
            }
            Some(())
        };
        words(fields.words, &asked.title)?;
        words(fields.vendor_words, &asked.vendor)?;
        words(fields.own_words, &asked.own)?;
        if let Ok(basket) = asked.basket.trim().parse::<u64>() {
            // Koha's history search takes a number for the basket's number.
            let by_name = Self::all_of(self.terms_in(fields.basket_words, &asked.basket));
            clauses.push((
                Occur::Must,
                Box::new(BooleanQuery::new(vec![
                    (
                        Occur::Should,
                        Self::exact(Term::from_field_u64(fields.basket, basket)),
                    ),
                    (Occur::Should, Box::new(by_name)),
                ])),
            ));
        } else {
            words(fields.basket_words, &asked.basket)?;
        }
        if !asked.isbn.trim().is_empty() {
            let isbn = SuggestionDocument::isbn_key(&asked.isbn);
            if isbn.is_empty() {
                return None;
            }
            clauses.push((
                Occur::Must,
                Self::exact(Term::from_field_text(fields.isbn, &isbn)),
            ));
        }
        if let Some(fund) = asked.fund {
            clauses.push((
                Occur::Must,
                Self::exact(Term::from_field_u64(fields.fund, id(fund.0))),
            ));
        }
        let status =
            |status: LineStatus| Self::exact(Term::from_field_text(fields.status, status.as_str()));
        match asked.status {
            StatusWanted::NotCancelled => {
                clauses.push((Occur::MustNot, status(LineStatus::Cancelled)));
            }
            StatusWanted::Any => {}
            StatusWanted::Only(wanted) => clauses.push((Occur::Must, status(wanted))),
        }
        if asked.from.is_some() || asked.to.is_some() {
            let day = |date| Term::from_field_i64(fields.ordered_on, day_number(date));
            let from = asked
                .from
                .map_or(Bound::Unbounded, |date| Bound::Included(day(date)));
            let to = asked
                .to
                .map_or(Bound::Unbounded, |date| Bound::Included(day(date)));
            clauses.push((Occur::Must, Box::new(RangeQuery::new(from, to))));
        }
        Some(BooleanQuery::new(clauses))
    }

    fn query(&self, text: &str) -> Option<Box<dyn Query>> {
        self.words_or_isbn(SUGGESTION, text)
    }

    /// The documents of `kind` with every word of `text`, or whose ISBN is `text`.
    fn words_or_isbn(&self, kind: &str, text: &str) -> Option<Box<dyn Query>> {
        let wanted = self.of_kind(kind);
        let words = self.terms(text);
        let isbn = SuggestionDocument::isbn_key(text);
        let mut either: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        if !words.is_empty() {
            either.push((Occur::Should, Box::new(Self::all_of(words))));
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
            (Occur::Must, wanted),
            (Occur::Must, Box::new(BooleanQuery::new(either))),
        ])))
    }
}

impl IndexedDocuments for AcquisitionsIndex {
    fn last_change(&self) -> Result<i64, SearchError> {
        self.cursor()
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.reader.searcher().num_docs())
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
        let suggestions = batch
            .upserts
            .iter()
            .map(|document| document.id)
            .chain(batch.removals.iter().copied())
            .map(|suggestion| key(SUGGESTION, suggestion.0));
        let vendors = batch
            .vendors
            .iter()
            .map(|document| document.id)
            .chain(batch.gone_vendors.iter().copied())
            .map(|vendor| key(VENDOR, vendor.0));
        let lines = batch
            .lines
            .iter()
            .map(|document| document.id)
            .chain(batch.gone_lines.iter().copied())
            .map(|line| key(LINE, line.0));
        let invoices = batch
            .invoices
            .iter()
            .map(|document| document.id)
            .chain(batch.gone_invoices.iter().copied())
            .map(|invoice| key(INVOICE, invoice.0));
        for replaced in suggestions.chain(vendors).chain(lines).chain(invoices) {
            writer.delete_term(Term::from_field_text(self.fields.key, &replaced));
        }
        for document in &batch.upserts {
            writer
                .add_document(self.document(document))
                .map_err(error)?;
        }
        for document in &batch.vendors {
            writer.add_document(self.vendor(document)).map_err(error)?;
        }
        for document in &batch.lines {
            writer.add_document(self.line(document)).map_err(error)?;
        }
        for document in &batch.invoices {
            writer.add_document(self.invoice(document)).map_err(error)?;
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
        Ok(self.ids(&*query)?.into_iter().map(SuggestionId).collect())
    }

    fn find_vendors(&self, text: &str, inactive: bool) -> Result<Vec<VendorId>, SearchError> {
        let words = self.terms(text);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut wanted: Vec<(Occur, Box<dyn Query>)> = vec![
            (Occur::Must, self.of_kind(VENDOR)),
            (Occur::Must, Box::new(Self::all_of(words))),
        ];
        if !inactive {
            wanted.push((
                Occur::Must,
                Box::new(TermQuery::new(
                    Term::from_field_bool(self.fields.active, true),
                    IndexRecordOption::Basic,
                )),
            ));
        }
        let query = BooleanQuery::new(wanted);
        Ok(self.ids(&query)?.into_iter().map(VendorId).collect())
    }

    fn find_lines(&self, query: &LineQuery) -> Result<Vec<LineId>, SearchError> {
        let Some(query) = self.line_query(query) else {
            return Ok(Vec::new());
        };
        Ok(self
            .ids_in(&query, Order::Desc)?
            .into_iter()
            .map(LineId)
            .collect())
    }

    fn find_invoices(&self, text: &str) -> Result<Vec<InvoiceId>, SearchError> {
        let Some(query) = self.words_or_isbn(INVOICE, text) else {
            return Ok(Vec::new());
        };
        Ok(self
            .ids_in(&*query, Order::Desc)?
            .into_iter()
            .map(InvoiceId)
            .collect())
    }
}

/// The term that names one document: its kind and id.
fn key(kind: &str, value: i64) -> String {
    format!("{kind}:{value}")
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
    use elzevir_app::baskets::BasketId;
    use elzevir_domain::acquisitions::fund::FundId;
    use elzevir_domain::catalog::BranchId;
    use elzevir_domain::suggestion::SuggestionStatus;
    use jiff::civil::date;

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
                vendors: Vec::new(),
                gone_vendors: Vec::new(),
                lines: Vec::new(),
                gone_lines: Vec::new(),
                invoices: Vec::new(),
                gone_invoices: Vec::new(),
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
                vendors: Vec::new(),
                gone_vendors: Vec::new(),
                lines: Vec::new(),
                gone_lines: Vec::new(),
                invoices: Vec::new(),
                gone_invoices: Vec::new(),
                cursor: 9,
            })
            .unwrap();
        assert_eq!(found(&index, "mendes"), Vec::<i64>::new());
        assert_eq!(found(&index, "contos rio"), [2]);
        assert_eq!(found(&index, "lagoa"), Vec::<i64>::new());
    }

    fn vendor(id: i64, name: &str, other_names: &[&str]) -> VendorDocument {
        VendorDocument {
            id: VendorId(id),
            name: name.to_owned(),
            other_names: other_names.iter().map(|&n| n.to_owned()).collect(),
            active: true,
        }
    }

    fn vendors(index: &AcquisitionsIndex, text: &str, inactive: bool) -> Vec<i64> {
        index
            .find_vendors(text, inactive)
            .unwrap()
            .into_iter()
            .map(|id| id.0)
            .collect()
    }

    fn vendor_batch(vendors: Vec<VendorDocument>, gone: Vec<VendorId>) -> AcquisitionBatch {
        AcquisitionBatch {
            upserts: Vec::new(),
            removals: Vec::new(),
            vendors,
            gone_vendors: gone,
            lines: Vec::new(),
            gone_lines: Vec::new(),
            invoices: Vec::new(),
            gone_invoices: Vec::new(),
            cursor: 1,
        }
    }

    #[test]
    fn a_vendor_is_found_by_its_name_and_other_names() {
        // Test 23 of vendors.md: a word of the name or of an other name, accents and case
        // aside; new other names replace the old; a deleted vendor is gone.
        let index = AcquisitionsIndex::in_memory().unwrap();
        let closed = VendorDocument {
            active: false,
            ..vendor(2, "Papelaria Antiga", &[])
        };
        index
            .apply(vendor_batch(
                vec![
                    vendor(1, "Livraria Exemplo", &["Distribuidora Ação Cultural"]),
                    closed,
                ],
                Vec::new(),
            ))
            .unwrap();
        // A suggestion with the same id is a document of its own.
        index
            .apply(AcquisitionBatch {
                upserts: vec![suggestion(1, "Livraria de bairro")],
                ..vendor_batch(Vec::new(), Vec::new())
            })
            .unwrap();
        assert_eq!(vendors(&index, "LIVRARIA", false), [1]);
        assert_eq!(vendors(&index, "acao distribuidora", false), [1]);
        assert_eq!(vendors(&index, "exemplo cultural", false), [1]);
        assert_eq!(vendors(&index, "exemplo antiga", true), Vec::<i64>::new());
        assert_eq!(vendors(&index, "papelaria", false), Vec::<i64>::new());
        assert_eq!(vendors(&index, "papelaria", true), [2]);
        assert_eq!(vendors(&index, " ", true), Vec::<i64>::new());
        assert_eq!(found(&index, "livraria"), [1]);
        index
            .apply(vendor_batch(
                vec![vendor(1, "Livraria Exemplo", &["Edições Serra"])],
                vec![VendorId(2)],
            ))
            .unwrap();
        assert_eq!(vendors(&index, "serra edicoes", false), [1]);
        assert_eq!(vendors(&index, "cultural", false), Vec::<i64>::new());
        assert_eq!(vendors(&index, "papelaria", true), Vec::<i64>::new());
        // The suggestion stayed when vendor 1 was replaced.
        assert_eq!(found(&index, "bairro"), [1]);
    }

    #[test]
    fn an_index_with_another_schema_is_rebuilt() {
        let directory = tempfile::tempdir().unwrap();
        let other = Schema::builder().build();
        Index::create_in_dir(directory.path(), other).unwrap();
        let index = AcquisitionsIndex::open(directory.path()).unwrap();
        assert_eq!(index.cursor().unwrap(), 0);
    }

    fn line(id: i64, title: &str, basket: (i64, &str), vendor: &str) -> LineDocument {
        LineDocument {
            id: LineId(id),
            title: title.to_owned(),
            isbns: Vec::new(),
            basket: BasketId(basket.0),
            basket_name: basket.1.to_owned(),
            vendor_name: vendor.to_owned(),
            fund: FundId(1),
            status: LineStatus::Ordered,
            ordered_on: date(2027, 3, 10),
            own: Vec::new(),
        }
    }

    fn line_batch(lines: Vec<LineDocument>, gone: Vec<LineId>) -> AcquisitionBatch {
        AcquisitionBatch {
            lines,
            gone_lines: gone,
            ..vendor_batch(Vec::new(), Vec::new())
        }
    }

    fn lines_found(index: &AcquisitionsIndex, query: &LineQuery) -> Vec<i64> {
        index
            .find_lines(query)
            .unwrap()
            .into_iter()
            .map(|id| id.0)
            .collect()
    }

    /// Three lines of two vendors, the newest first in every answer.
    fn indexed_lines() -> AcquisitionsIndex {
        let index = AcquisitionsIndex::in_memory().unwrap();
        let rios = LineDocument {
            isbns: vec![SuggestionDocument::isbn_key("85-7232-040-x")],
            own: vec!["23000.001234/2027-11".to_owned()],
            ..line(
                1,
                "Rios do interior",
                (4, "Livros 2027"),
                "Livraria Fictícia",
            )
        };
        let lagoa = LineDocument {
            fund: FundId(2),
            status: LineStatus::Cancelled,
            ordered_on: date(2027, 1, 5),
            ..line(
                2,
                "Histórias da lagoa",
                (4, "Livros 2027"),
                "Livraria Fictícia",
            )
        };
        let serra = LineDocument {
            status: LineStatus::Complete,
            ordered_on: date(2026, 11, 30),
            ..line(3, "Rios da serra", (9, "Periódicos"), "Distribuidora Ação")
        };
        index
            .apply(line_batch(vec![rios, lagoa, serra], Vec::new()))
            .unwrap();
        index
    }

    #[test]
    fn lines_are_found_by_title_isbn_vendor_and_basket_newest_first() {
        let index = indexed_lines();
        let title = |text: &str| LineQuery {
            title: text.to_owned(),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &title("RIOS")), [3, 1]);
        assert_eq!(lines_found(&index, &title("rios interior")), [1]);
        let isbn = LineQuery {
            isbn: "857232040X".to_owned(),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &isbn), [1]);
        let vendor = LineQuery {
            vendor: "acao".to_owned(),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &vendor), [3]);
        // By what fills the library's own fields, which the words of a title never find.
        let own = |text: &str| LineQuery {
            own: text.to_owned(),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &own("23000.001234/2027-11")), [1]);
        assert_eq!(
            lines_found(&index, &own("23000.009999/2027-11")),
            Vec::<i64>::new()
        );
        assert_eq!(lines_found(&index, &title("23000")), Vec::<i64>::new());
        // The basket by its name's words or by its number; cancelled lines are left out
        // unless asked for.
        let basket = |text: &str, status| LineQuery {
            basket: text.to_owned(),
            status,
            ..LineQuery::default()
        };
        assert_eq!(
            lines_found(&index, &basket("livros", StatusWanted::NotCancelled)),
            [1]
        );
        assert_eq!(lines_found(&index, &basket("4", StatusWanted::Any)), [2, 1]);
        assert_eq!(
            lines_found(&index, &basket("periodicos", StatusWanted::Any)),
            [3]
        );
        // Nothing asked, or a text with no word, finds nothing.
        assert_eq!(
            lines_found(&index, &LineQuery::default()),
            Vec::<i64>::new()
        );
        assert_eq!(lines_found(&index, &title(" -- ")), Vec::<i64>::new());
        assert_eq!(lines_found(&index, &title("rios lagoa")), Vec::<i64>::new());
    }

    #[test]
    fn lines_are_narrowed_by_fund_status_and_the_day_ordered() {
        let index = indexed_lines();
        let fund = LineQuery {
            fund: Some(FundId(2)),
            status: StatusWanted::Any,
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &fund), [2]);
        let only = LineQuery {
            title: "rios".to_owned(),
            status: StatusWanted::Only(LineStatus::Complete),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &only), [3]);
        // Both ends of the span are included.
        let span = |from, to| LineQuery {
            from,
            to,
            status: StatusWanted::Any,
            ..LineQuery::default()
        };
        let in_2027 = span(Some(date(2027, 1, 5)), Some(date(2027, 3, 10)));
        assert_eq!(lines_found(&index, &in_2027), [2, 1]);
        assert_eq!(
            lines_found(&index, &span(None, Some(date(2027, 1, 4)))),
            [3]
        );
        assert_eq!(
            lines_found(&index, &span(Some(date(2027, 3, 11)), None)),
            Vec::<i64>::new()
        );
        // A changed line replaces its document and a gone one leaves the index.
        let moved = LineDocument {
            status: LineStatus::New,
            ..line(1, "Rios do interior", (5, "Doações"), "Livraria Fictícia")
        };
        index
            .apply(line_batch(vec![moved], vec![LineId(3)]))
            .unwrap();
        let rios = LineQuery {
            title: "rios".to_owned(),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &rios), [1]);
        let doacoes = LineQuery {
            basket: "doacoes".to_owned(),
            ..LineQuery::default()
        };
        assert_eq!(lines_found(&index, &doacoes), [1]);
    }

    #[test]
    fn invoices_are_found_by_number_vendor_records_and_isbn_newest_first() {
        let index = AcquisitionsIndex::in_memory().unwrap();
        let invoice =
            |id, number: &str, vendor: &str, records: &[&str], isbn: &str| InvoiceDocument {
                id: InvoiceId(id),
                number: number.to_owned(),
                vendor_name: vendor.to_owned(),
                records: records.iter().map(|text| (*text).to_owned()).collect(),
                isbns: [isbn]
                    .into_iter()
                    .filter(|isbn| !isbn.is_empty())
                    .map(SuggestionDocument::isbn_key)
                    .collect(),
                own: vec![format!("2027NE{id}")],
            };
        let apply = |invoices, gone| {
            index
                .apply(AcquisitionBatch {
                    invoices,
                    gone_invoices: gone,
                    ..vendor_batch(Vec::new(), Vec::new())
                })
                .unwrap();
        };
        apply(
            vec![
                invoice(
                    1,
                    "NF 100",
                    "Agência Alfa",
                    &["Rios do interior", "Clara Mendes", "Editora Serra"],
                    "85-7232-040-x",
                ),
                invoice(2, "NF 200", "Livraria Beta", &["Histórias da lagoa"], ""),
                invoice(3, "A-7", "Agência Alfa", &[], ""),
            ],
            Vec::new(),
        );
        let found = |text: &str| -> Vec<i64> {
            index
                .find_invoices(text)
                .unwrap()
                .into_iter()
                .map(|id| id.0)
                .collect()
        };
        assert_eq!(found("agencia alfa"), [3, 1]);
        assert_eq!(found("2027ne2"), [2]);
        assert_eq!(found("nf 200"), [2]);
        assert_eq!(found("mendes serra"), [1]);
        assert_eq!(found("8572320400"), Vec::<i64>::new());
        assert_eq!(found("85-7232-040-X"), [1]);
        assert_eq!(found("rios beta"), Vec::<i64>::new());
        assert_eq!(found("  "), Vec::<i64>::new());
        // A suggestion with the same words is not an invoice.
        index
            .apply(AcquisitionBatch {
                upserts: vec![suggestion(9, "Rios do interior")],
                ..vendor_batch(Vec::new(), Vec::new())
            })
            .unwrap();
        assert_eq!(found("rios"), [1]);
        apply(Vec::new(), vec![InvoiceId(1)]);
        assert_eq!(found("rios"), Vec::<i64>::new());
    }
}
