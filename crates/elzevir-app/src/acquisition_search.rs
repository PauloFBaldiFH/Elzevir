// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions' own search index, beside the catalog's: purchase suggestions
//! (docs/specs/acquisitions/suggestions.md, item 25), vendors
//! (docs/specs/acquisitions/vendors.md, item 24) and order lines
//! (docs/specs/acquisitions/orders.md, item 23) and invoices
//! (docs/specs/acquisitions/receiving.md, item 10).
//! It is kept by the same effect outbox as the catalog's, with its own cursor, and holds no
//! patron data.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::civil::Date;

use crate::baskets::BasketId;
use crate::invoices::InvoiceId;
use crate::order_lines::LineId;
use crate::purchase_suggestions::SuggestionId;
use crate::search::{
    Effect, EffectLog, EffectLogError, IndexReport, SearchError, normalized_identifier,
};
use crate::vendors::VendorId;

/// Effect kind asking the acquisitions index to rebuild one suggestion's document.
pub const REINDEX_SUGGESTION: &str = "acquisitions.reindex_suggestion";

/// Effect kind asking the acquisitions index to rebuild one vendor's document.
pub const REINDEX_VENDOR: &str = "acquisitions.reindex_vendor";

/// Effect kind asking the acquisitions index to rebuild one order line's document.
pub const REINDEX_ORDER_LINE: &str = "acquisitions.reindex_order_line";

/// Effect kind asking the acquisitions index to rebuild one invoice's document.
pub const REINDEX_INVOICE: &str = "acquisitions.reindex_invoice";

/// Most suggestions, vendors, order lines or invoices one search gives back.
pub const MAX_FOUND: usize = 1_000;

/// What the index knows of a suggestion: what staff search by and what narrows a tab,
/// never the patron (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionDocument {
    /// Which suggestion.
    pub id: SuggestionId,
    /// The title.
    pub title: String,
    /// The author, if typed.
    pub author: Option<String>,
    /// The publisher, if typed.
    pub publisher: Option<String>,
    /// The series, if typed.
    pub series: Option<String>,
    /// The ISBN, if typed, without hyphens or spaces.
    pub isbn: Option<String>,
    /// Its status.
    pub status: SuggestionStatus,
    /// The branch it is for, if any.
    pub branch: Option<BranchId>,
    /// Whether staff archived it.
    pub archived: bool,
}

impl SuggestionDocument {
    /// The ISBN as the index keeps and compares it: `85-7232-040-x` is `857232040X`.
    #[must_use]
    pub fn isbn_key(typed: &str) -> String {
        normalized_identifier(IdentifierKind::Isbn, typed.trim())
    }
}

/// What the index knows of a vendor: the names staff find it by and whether it is
/// active (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorDocument {
    /// Which vendor.
    pub id: VendorId,
    /// Its name.
    pub name: String,
    /// Its other names, in their order.
    pub other_names: Vec<String>,
    /// Whether it is active.
    pub active: bool,
}

/// What the index knows of an order line: what staff search lines by (item 23; Koha:
/// `C4::Acquisition::GetHistory`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDocument {
    /// Which line.
    pub id: LineId,
    /// The title of the record it buys, or of the record deleted since.
    pub title: String,
    /// The record's ISBNs, as [`SuggestionDocument::isbn_key`] keeps them.
    pub isbns: Vec<String>,
    /// The basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The basket's vendor's name.
    pub vendor_name: String,
    /// What fills the basket's searchable fields of the library's own, as
    /// [`crate::purchase_fields::searched_texts`] writes it (purchase-fields.md, item 13).
    pub own: Vec<String>,
    /// The fund that pays for it.
    pub fund: FundId,
    /// Where it stands.
    pub status: LineStatus,
    /// The day it was ordered: its basket's creation day, as Koha's
    /// `aqbasket.creationdate`.
    pub ordered_on: Date,
}

/// What the index knows of an invoice: what staff search invoices by (receiving item 10;
/// Koha: `C4::Acquisition::GetInvoices` with `invoicenumber`, `suppliername`, `title`,
/// `author`, `isbneanissn` and `publisher`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceDocument {
    /// Which invoice.
    pub id: InvoiceId,
    /// Its number.
    pub number: String,
    /// Its vendor's name.
    pub vendor_name: String,
    /// The titles, main authors and publishers of the records received on it.
    pub records: Vec<String>,
    /// What fills its searchable fields of the library's own, as in [`LineDocument`].
    pub own: Vec<String>,
    /// Those records' ISBNs, as [`SuggestionDocument::isbn_key`] keeps them.
    pub isbns: Vec<String>,
}

/// Which statuses a line search wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusWanted {
    /// Every line but the cancelled ones, as Koha's history search by default.
    #[default]
    NotCancelled,
    /// Every line, cancelled ones too.
    Any,
    /// Only the lines in this status.
    Only(LineStatus),
}

/// The longest text one field of a line search reads.
pub const MAX_LINE_QUERY_CHARS: usize = 200;

/// What staff ask of the order lines (item 23; Koha: `acqui/histsearch.pl`). Every
/// criterion given must hold; words are compared as the catalog's (accents and case
/// ignored), every word must match.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineQuery {
    /// Words of the title.
    pub title: String,
    /// An ISBN, with or without hyphens.
    pub isbn: String,
    /// Words of the vendor's name.
    pub vendor: String,
    /// Words of the basket's name, or its number.
    pub basket: String,
    /// Words of what fills the basket's fields of the library's own.
    pub own: String,
    /// Only this fund's lines.
    pub fund: Option<FundId>,
    /// Which statuses.
    pub status: StatusWanted,
    /// Ordered on this day or later.
    pub from: Option<Date>,
    /// Ordered on this day or earlier.
    pub to: Option<Date>,
}

impl LineQuery {
    /// Whether staff asked for anything beyond the status: a search with nothing typed or
    /// chosen lists no line, rather than every line of every year.
    #[must_use]
    pub fn asks_something(&self) -> bool {
        [
            &self.title,
            &self.isbn,
            &self.vendor,
            &self.basket,
            &self.own,
        ]
        .iter()
        .any(|text| !text.trim().is_empty())
            || self.fund.is_some()
            || self.from.is_some()
            || self.to.is_some()
    }
}

/// One change to the acquisitions index, committed with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcquisitionBatch {
    /// Suggestions to add or replace.
    pub upserts: Vec<SuggestionDocument>,
    /// Suggestions that no longer exist.
    pub removals: Vec<SuggestionId>,
    /// Vendors to add or replace.
    pub vendors: Vec<VendorDocument>,
    /// Vendors that no longer exist.
    pub gone_vendors: Vec<VendorId>,
    /// Order lines to add or replace.
    pub lines: Vec<LineDocument>,
    /// Order lines that no longer exist.
    pub gone_lines: Vec<LineId>,
    /// Invoices to add or replace.
    pub invoices: Vec<InvoiceDocument>,
    /// Invoices that no longer exist.
    pub gone_invoices: Vec<InvoiceId>,
    /// The last outbox id this batch covers.
    pub cursor: i64,
}

/// Port: the acquisitions' full-text index.
pub trait AcquisitionIndex: Send + Sync {
    /// The last outbox id already in the index (0 for a new index).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn cursor(&self) -> Result<i64, SearchError>;

    /// Applies `batch` and commits it with its cursor, atomically.
    ///
    /// # Errors
    ///
    /// When the index cannot be written.
    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError>;

    /// The suggestions with every word of `text` in their title, author, publisher or
    /// series (accents and case ignored, as the catalog), or whose ISBN is `text` with or
    /// without hyphens; at most [`MAX_FOUND`], by id.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_suggestions(&self, text: &str) -> Result<Vec<SuggestionId>, SearchError>;

    /// The vendors with every word of `text` in their name or in one of their other names
    /// (accents and case ignored, as the catalog), the inactive ones only when `inactive`;
    /// at most [`MAX_FOUND`], by id. Koha: `Koha::Acquisition::Booksellers->search` on
    /// `name` and `aliases.alias` (`acqui/booksellers.pl`).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_vendors(&self, text: &str, inactive: bool) -> Result<Vec<VendorId>, SearchError>;

    /// The order lines that meet every criterion of `query`, the newest first; at most
    /// [`MAX_FOUND`], none when it [asks nothing](LineQuery::asks_something). Koha:
    /// `C4::Acquisition::GetHistory`.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_lines(&self, query: &LineQuery) -> Result<Vec<LineId>, SearchError>;

    /// The invoices with every word of `text` in their number, their vendor's name or
    /// the titles, main authors and publishers of the records received on them, or one
    /// of whose records has `text` as its ISBN, with or without hyphens; at most
    /// [`MAX_FOUND`], the newest first. Koha: `C4::Acquisition::GetInvoices`.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_invoices(&self, text: &str) -> Result<Vec<InvoiceId>, SearchError>;
}

/// Port: the suggestions as the index sees them.
pub trait SuggestionDocuments: Send + Sync {
    /// The document of each suggestion, or `None` for one that no longer exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn suggestion_documents(
        &self,
        ids: &[SuggestionId],
    ) -> Result<Vec<(SuggestionId, Option<SuggestionDocument>)>, SearchError>;
}

/// Port: the vendors as the index sees them.
pub trait VendorDocuments: Send + Sync {
    /// The document of each vendor, or `None` for one that no longer exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn vendor_documents(
        &self,
        ids: &[VendorId],
    ) -> Result<Vec<(VendorId, Option<VendorDocument>)>, SearchError>;
}

/// Port: the order lines as the index sees them.
pub trait LineDocuments: Send + Sync {
    /// The document of each line, or `None` for one that no longer exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn line_documents(
        &self,
        ids: &[LineId],
    ) -> Result<Vec<(LineId, Option<LineDocument>)>, SearchError>;

    /// The lines that buy one of `records`, whose title or ISBNs may have changed.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn lines_of_records(&self, records: &[InstanceId]) -> Result<Vec<LineId>, SearchError>;
}

/// Port: the invoices as the index sees them.
pub trait InvoiceDocuments: Send + Sync {
    /// The document of each invoice, or `None` for one that no longer exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn invoice_documents(
        &self,
        ids: &[InvoiceId],
    ) -> Result<Vec<(InvoiceId, Option<InvoiceDocument>)>, SearchError>;

    /// The invoices that received one of `records`, whose title, author, publisher or
    /// ISBNs may have changed.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn invoices_of_records(&self, records: &[InstanceId]) -> Result<Vec<InvoiceId>, SearchError>;
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AcquisitionIndexError {
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// Storage or the index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// Brings the acquisitions index up to the end of the outbox, batch by batch, until
/// `should_stop` returns true before a batch. Running it twice is harmless.
///
/// # Errors
///
/// [`AcquisitionIndexError`] when the outbox, storage or the index fails.
pub fn index_acquisitions_until<L, D, I>(
    log: &L,
    documents: &D,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<IndexReport, AcquisitionIndexError>
where
    L: EffectLog + ?Sized,
    D: SuggestionDocuments + VendorDocuments + LineDocuments + InvoiceDocuments + ?Sized,
    I: AcquisitionIndex + ?Sized,
{
    let mut report = IndexReport::default();
    while !should_stop() {
        let effects = log.after(index.cursor()?, batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        report.effects = report.effects.saturating_add(count(effects.len()));
        let mut wanted = Wanted::default();
        for logged in &effects {
            match logged.effect {
                Effect::ReindexSuggestion(id) => {
                    wanted.suggestions.insert(id);
                }
                Effect::ReindexVendor(id) => {
                    wanted.vendors.insert(id);
                }
                Effect::ReindexOrderLine(id) => {
                    wanted.lines.insert(id);
                }
                Effect::ReindexInvoice(id) => {
                    wanted.invoices.insert(id);
                }
                // A record's title or ISBNs are in the documents of the lines that buy it
                // and of the invoices that received it.
                Effect::ReindexInstance(id) => {
                    wanted.records.insert(id);
                }
                Effect::ReindexSubscription(_)
                | Effect::ReindexAuthority(_)
                | Effect::ReindexLoneWork(_)
                | Effect::ReindexPages
                | Effect::ReindexLooseTitles
                | Effect::Other => {}
            }
        }
        let out = batch_of(documents, wanted, last)?;
        let indexed = [
            out.upserts.len(),
            out.vendors.len(),
            out.lines.len(),
            out.invoices.len(),
        ];
        let removed = [
            out.removals.len(),
            out.gone_vendors.len(),
            out.gone_lines.len(),
            out.gone_invoices.len(),
        ];
        let (indexed, removed) = (indexed.iter().sum::<usize>(), removed.iter().sum::<usize>());
        report.indexed = report.indexed.saturating_add(count(indexed));
        report.removed = report.removed.saturating_add(count(removed));
        index.apply(out)?;
    }
    Ok(report)
}

/// What one batch of effects names.
#[derive(Default)]
struct Wanted {
    suggestions: BTreeSet<SuggestionId>,
    vendors: BTreeSet<VendorId>,
    lines: BTreeSet<LineId>,
    invoices: BTreeSet<InvoiceId>,
    records: BTreeSet<InstanceId>,
}

/// The documents of the suggestions, vendors, lines and invoices one batch of effects
/// names.
fn batch_of<D>(documents: &D, wanted: Wanted, cursor: i64) -> Result<AcquisitionBatch, SearchError>
where
    D: SuggestionDocuments + VendorDocuments + LineDocuments + InvoiceDocuments + ?Sized,
{
    let Wanted {
        suggestions,
        vendors,
        mut lines,
        mut invoices,
        records,
    } = wanted;
    let mut out = AcquisitionBatch {
        upserts: Vec::new(),
        removals: Vec::new(),
        vendors: Vec::new(),
        gone_vendors: Vec::new(),
        lines: Vec::new(),
        gone_lines: Vec::new(),
        invoices: Vec::new(),
        gone_invoices: Vec::new(),
        cursor,
    };
    if !records.is_empty() {
        let records: Vec<InstanceId> = records.into_iter().collect();
        lines.extend(documents.lines_of_records(&records)?);
        invoices.extend(documents.invoices_of_records(&records)?);
    }
    if !invoices.is_empty() {
        let ids: Vec<InvoiceId> = invoices.into_iter().collect();
        for (id, document) in documents.invoice_documents(&ids)? {
            match document {
                Some(document) => out.invoices.push(document),
                None => out.gone_invoices.push(id),
            }
        }
    }
    if !lines.is_empty() {
        let ids: Vec<LineId> = lines.into_iter().collect();
        for (id, document) in documents.line_documents(&ids)? {
            match document {
                Some(document) => out.lines.push(document),
                None => out.gone_lines.push(id),
            }
        }
    }
    if !suggestions.is_empty() {
        let ids: Vec<SuggestionId> = suggestions.iter().copied().collect();
        for (id, document) in documents.suggestion_documents(&ids)? {
            match document {
                Some(document) => out.upserts.push(document),
                None => out.removals.push(id),
            }
        }
    }
    if !vendors.is_empty() {
        let ids: Vec<VendorId> = vendors.iter().copied().collect();
        for (id, document) in documents.vendor_documents(&ids)? {
            match document {
                Some(document) => out.vendors.push(document),
                None => out.gone_vendors.push(id),
            }
        }
    }
    Ok(out)
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::search::LoggedEffect;

    struct Log(Vec<LoggedEffect>);

    impl EffectLog for Log {
        fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
            Ok(self
                .0
                .iter()
                .filter(|logged| logged.id > cursor)
                .take(limit)
                .copied()
                .collect())
        }
    }

    struct Stored;

    impl SuggestionDocuments for Stored {
        fn suggestion_documents(
            &self,
            ids: &[SuggestionId],
        ) -> Result<Vec<(SuggestionId, Option<SuggestionDocument>)>, SearchError> {
            Ok(ids
                .iter()
                .map(|id| {
                    let document = (id.0 != 2).then(|| SuggestionDocument {
                        id: *id,
                        title: format!("Title {}", id.0),
                        author: None,
                        publisher: None,
                        series: None,
                        isbn: None,
                        status: SuggestionStatus::Pending,
                        branch: None,
                        archived: false,
                    });
                    (*id, document)
                })
                .collect())
        }
    }

    impl VendorDocuments for Stored {
        fn vendor_documents(
            &self,
            ids: &[VendorId],
        ) -> Result<Vec<(VendorId, Option<VendorDocument>)>, SearchError> {
            Ok(ids
                .iter()
                .map(|id| {
                    let document = (id.0 != 8).then(|| VendorDocument {
                        id: *id,
                        name: format!("Vendor {}", id.0),
                        other_names: Vec::new(),
                        active: true,
                    });
                    (*id, document)
                })
                .collect())
        }
    }

    /// Line 4 is gone; record 30 is bought by lines 5 and 6.
    impl LineDocuments for Stored {
        fn line_documents(
            &self,
            ids: &[LineId],
        ) -> Result<Vec<(LineId, Option<LineDocument>)>, SearchError> {
            Ok(ids
                .iter()
                .map(|id| {
                    let document = (id.0 != 4).then(|| LineDocument {
                        id: *id,
                        title: format!("Line {}", id.0),
                        isbns: Vec::new(),
                        basket: BasketId(1),
                        basket_name: "Livros".to_owned(),
                        vendor_name: "Vendor".to_owned(),
                        fund: FundId(1),
                        status: LineStatus::New,
                        ordered_on: jiff::civil::date(2027, 3, 10),
                        own: Vec::new(),
                    });
                    (*id, document)
                })
                .collect())
        }

        fn lines_of_records(&self, records: &[InstanceId]) -> Result<Vec<LineId>, SearchError> {
            Ok(if records.contains(&InstanceId(30)) {
                vec![LineId(5), LineId(6)]
            } else {
                Vec::new()
            })
        }
    }

    /// Invoice 2 is gone; record 32 was received on invoice 7.
    impl InvoiceDocuments for Stored {
        fn invoice_documents(
            &self,
            ids: &[InvoiceId],
        ) -> Result<Vec<(InvoiceId, Option<InvoiceDocument>)>, SearchError> {
            Ok(ids
                .iter()
                .map(|id| {
                    let document = (id.0 != 2).then(|| InvoiceDocument {
                        id: *id,
                        number: format!("NF {}", id.0),
                        vendor_name: "Vendor".to_owned(),
                        records: Vec::new(),
                        isbns: Vec::new(),
                        own: Vec::new(),
                    });
                    (*id, document)
                })
                .collect())
        }

        fn invoices_of_records(
            &self,
            records: &[InstanceId],
        ) -> Result<Vec<InvoiceId>, SearchError> {
            Ok(if records.contains(&InstanceId(32)) {
                vec![InvoiceId(7)]
            } else {
                Vec::new()
            })
        }
    }

    #[derive(Default)]
    struct Index(Mutex<Vec<AcquisitionBatch>>);

    impl AcquisitionIndex for Index {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .last()
                .map_or(0, |batch| batch.cursor))
        }

        fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
            self.0.lock().unwrap().push(batch);
            Ok(())
        }

        fn find_suggestions(&self, _: &str) -> Result<Vec<SuggestionId>, SearchError> {
            Ok(Vec::new())
        }

        fn find_vendors(&self, _: &str, _: bool) -> Result<Vec<VendorId>, SearchError> {
            Ok(Vec::new())
        }

        fn find_lines(&self, _: &LineQuery) -> Result<Vec<LineId>, SearchError> {
            Ok(Vec::new())
        }

        fn find_invoices(&self, _: &str) -> Result<Vec<InvoiceId>, SearchError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn invoices_are_indexed_with_those_of_a_changed_record_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexInvoice(InvoiceId(1))),
            logged(2, Effect::ReindexInstance(InstanceId(32))),
            logged(3, Effect::ReindexInvoice(InvoiceId(2))),
            logged(4, Effect::ReindexInvoice(InvoiceId(1))),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(10).unwrap();
        let report = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (4, 2, 1));
        let batches = index.0.lock().unwrap();
        let numbers: Vec<&str> = batches[0]
            .invoices
            .iter()
            .map(|invoice| invoice.number.as_str())
            .collect();
        assert_eq!(numbers, ["NF 1", "NF 7"]);
        assert_eq!(batches[0].gone_invoices, [InvoiceId(2)]);
    }

    #[test]
    fn suggestions_are_indexed_once_per_batch_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexSuggestion(SuggestionId(1))),
            logged(2, Effect::ReindexInstance(InstanceId(9))),
            logged(3, Effect::ReindexSuggestion(SuggestionId(1))),
            logged(4, Effect::ReindexSuggestion(SuggestionId(2))),
            logged(5, Effect::Other),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(4).unwrap();
        let report = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (5, 1, 1));
        let batches = index.0.lock().unwrap();
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].cursor, 4);
        assert_eq!(batches[0].upserts.len(), 1);
        assert_eq!(batches[0].removals, [SuggestionId(2)]);
        // A batch without suggestions still moves the cursor.
        assert_eq!((batches[1].cursor, batches[1].upserts.len()), (5, 0));
        drop(batches);
        let again = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!(again, IndexReport::default());
    }

    #[test]
    fn vendors_are_indexed_beside_suggestions_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexVendor(VendorId(7))),
            logged(2, Effect::ReindexSuggestion(SuggestionId(1))),
            logged(3, Effect::ReindexVendor(VendorId(7))),
            logged(4, Effect::ReindexVendor(VendorId(8))),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(10).unwrap();
        let report = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (4, 2, 1));
        let batches = index.0.lock().unwrap();
        assert_eq!(batches.len(), 1);
        let names: Vec<&str> = batches[0].vendors.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["Vendor 7"]);
        assert_eq!(batches[0].gone_vendors, [VendorId(8)]);
        assert_eq!(batches[0].upserts.len(), 1);
    }

    #[test]
    fn an_isbn_is_compared_without_hyphens() {
        assert_eq!(
            SuggestionDocument::isbn_key(" 85-7232-040-x "),
            "857232040X"
        );
    }

    #[test]
    fn lines_are_indexed_with_those_of_a_changed_record_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexOrderLine(LineId(5))),
            logged(2, Effect::ReindexInstance(InstanceId(30))),
            logged(3, Effect::ReindexInstance(InstanceId(31))),
            logged(4, Effect::ReindexOrderLine(LineId(4))),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(10).unwrap();
        let report = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (4, 2, 1));
        let batches = index.0.lock().unwrap();
        let titles: Vec<&str> = batches[0].lines.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, ["Line 5", "Line 6"]);
        assert_eq!(batches[0].gone_lines, [LineId(4)]);
    }

    #[test]
    fn a_line_query_asks_something_only_beyond_the_status() {
        let mut query = LineQuery {
            status: StatusWanted::Any,
            title: "  ".to_owned(),
            ..LineQuery::default()
        };
        assert!(!query.asks_something());
        query.basket = "12".to_owned();
        assert!(query.asks_something());
        let dated = LineQuery {
            from: Some(jiff::civil::date(2027, 1, 1)),
            ..LineQuery::default()
        };
        assert!(dated.asks_something());
    }
}
