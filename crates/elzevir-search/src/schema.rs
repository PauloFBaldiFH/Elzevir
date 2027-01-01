// SPDX-License-Identifier: GPL-3.0-or-later
//! The index schema: one document per Instance (docs/specs/catalog/search.md, §1).

use elzevir_app::search::Facet;
use tantivy::Index;
use tantivy::schema::{
    FAST, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
};
use tantivy::tokenizer::{
    AsciiFoldingFilter, Language, LowerCaser, RemoveLongFilter, Stemmer, TextAnalyzer,
};

use crate::plurals::Singulars;
use crate::words::Words;

/// Words lower-cased, stemmed as Portuguese and without accents, so `coração` finds
/// `Coracao` and `histórias` finds `história`. Folding runs before stemming so that a
/// word typed without accents gets the same stem as the accented one. The schema of each index
/// has this name, which changes with the way words are kept, so that an index written
/// another way is built again when it opens. Two: plurals became singulars (item 2c).
pub(crate) const FOLDED: &str = "elzevir_folded_2";

/// The fields of the schema.
pub(crate) struct Fields {
    /// The names of a published deposit's digital collections, as words; the first field
    /// after the catalog's, so a repository search parses it and a catalog search cannot.
    pub(crate) digital_collection: tantivy::schema::Field,
    /// The deposit's state and [`ANY_DEPOSIT`](elzevir_app::search::ANY_DEPOSIT); no text
    /// query parses it (docs/specs/repository/deposit.md, stage 5, item 20).
    pub(crate) deposit: tantivy::schema::Field,
    /// The 32-digit IDs of a published deposit's digital collections.
    pub(crate) digital_collection_id: tantivy::schema::Field,
    /// The format groups of a published deposit's current public files.
    pub(crate) file_format: tantivy::schema::Field,
    pub(crate) instance: tantivy::schema::Field,
    pub(crate) work: tantivy::schema::Field,
    pub(crate) hub: tantivy::schema::Field,
    pub(crate) title: tantivy::schema::Field,
    pub(crate) work_title: tantivy::schema::Field,
    pub(crate) other_title: tantivy::schema::Field,
    pub(crate) main_contributor: tantivy::schema::Field,
    pub(crate) contributor: tantivy::schema::Field,
    /// The series statement and series titles, as words (advanced-search.md, item 21).
    pub(crate) series: tantivy::schema::Field,
    /// The titles of the Instance's hosts, as words (docs/specs/catalog/parts-and-host.md,
    /// item 25).
    pub(crate) host_item: tantivy::schema::Field,
    /// Persons and families, as contributors or subjects, as words.
    pub(crate) person: tantivy::schema::Field,
    /// Organizations, as contributors or subjects, as words.
    pub(crate) organization: tantivy::schema::Field,
    /// Meetings, as contributors or subjects, as words.
    pub(crate) meeting: tantivy::schema::Field,
    pub(crate) subject: tantivy::schema::Field,
    pub(crate) publisher: tantivy::schema::Field,
    pub(crate) place: tantivy::schema::Field,
    pub(crate) summary: tantivy::schema::Field,
    pub(crate) note: tantivy::schema::Field,
    pub(crate) detail: tantivy::schema::Field,
    pub(crate) date: tantivy::schema::Field,
    pub(crate) content: tantivy::schema::Field,
    pub(crate) carrier: tantivy::schema::Field,
    pub(crate) classification: tantivy::schema::Field,
    pub(crate) identifier: tantivy::schema::Field,
    pub(crate) cancelled_number: tantivy::schema::Field,
    pub(crate) call_number: tantivy::schema::Field,
    pub(crate) call_number_key: tantivy::schema::Field,
    pub(crate) location: tantivy::schema::Field,
    pub(crate) barcode: tantivy::schema::Field,
    pub(crate) inventory_number: tantivy::schema::Field,
    pub(crate) language: tantivy::schema::Field,
    /// `1` for an Instance hidden from the OPAC, `0` otherwise.
    pub(crate) opac_hidden: tantivy::schema::Field,
    /// The family: the Hub (with [`HUB_FAMILY`] set) or else the Work.
    pub(crate) family: tantivy::schema::Field,
    pub(crate) branch: tantivy::schema::Field,
    pub(crate) branch_now: tantivy::schema::Field,
    pub(crate) genre: tantivy::schema::Field,
    pub(crate) audience: tantivy::schema::Field,
    /// The `msupplcont` codes of the Work's supplementary contents (advanced-search.md,
    /// item 27).
    pub(crate) supplement: tantivy::schema::Field,
    /// The languages of the Work's original (advanced-search.md, item 29).
    pub(crate) original_language: tantivy::schema::Field,
    /// The Items' collections by number (advanced-search.md, item 30).
    pub(crate) collection: tantivy::schema::Field,
    /// [`AVAILABLE`](elzevir_app::search::AVAILABLE) when an Item can be lent now
    /// (advanced-search.md, item 32).
    pub(crate) availability: tantivy::schema::Field,
    /// Each subject heading whole, for its facet; `subject` holds its words.
    pub(crate) subject_heading: tantivy::schema::Field,
    /// Contributor headings, whole, for the author facet.
    pub(crate) author_heading: tantivy::schema::Field,
    /// Series titles, whole, for the series facet.
    pub(crate) series_heading: tantivy::schema::Field,
    pub(crate) year: tantivy::schema::Field,
    /// The year of publication as a number, for a range
    /// (docs/specs/catalog/advanced-search.md, item 3).
    pub(crate) year_number: tantivy::schema::Field,
    /// The Instance's and the Work's titles whole, folded, for "starts with"
    /// (docs/specs/catalog/advanced-search.md, item 9).
    pub(crate) title_start: tantivy::schema::Field,
    /// The Instance's title whole, folded, with and without its initial article: the title a
    /// search names comes first (docs/specs/catalog/search.md, item 6a).
    pub(crate) title_key: tantivy::schema::Field,
    /// The main contributor whole, folded, for "starts with".
    pub(crate) author_start: tantivy::schema::Field,
    /// Each name or title of a row field whole, folded, after its field's name and a
    /// colon (`subject:poesia brasileira`), for "Exact field"
    /// (docs/specs/catalog/advanced-search.md, item 42).
    pub(crate) exact_key: tantivy::schema::Field,
    /// The Work's title sort key, for sorting by title (advanced-search.md, item 10).
    pub(crate) title_sort: tantivy::schema::Field,
    /// The main contributor's sort key, for sorting by author.
    pub(crate) author_sort: tantivy::schema::Field,
    /// The statuses the Items have now, for the staff's facet (advanced-search.md,
    /// item 45); after the query schemas, so no typed text reaches it.
    pub(crate) item_status: tantivy::schema::Field,
    pub(crate) item_source: tantivy::schema::Field,
    /// The Items' acquisition days as `yyyymmdd`, for a range (item 48); after the query
    /// schemas too.
    pub(crate) acquired: tantivy::schema::Field,
    /// The shelf key of the first Item's call number, for its order (item 49).
    pub(crate) shelf_sort: tantivy::schema::Field,
    /// The oldest Item's acquisition day, for the ascending order (item 49).
    pub(crate) acquired_first: tantivy::schema::Field,
    /// The newest Item's acquisition day, for the descending order.
    pub(crate) acquired_last: tantivy::schema::Field,
    /// Each heading of a browsed field as `{field}\u{1f}{key}\u{1f}{form}`: its field's
    /// name, its folded key and the form a record gives, so the terms walk the headings
    /// in key order (docs/specs/catalog/advanced-search.md, item 59). Never read by a
    /// query parser.
    pub(crate) browse_key: tantivy::schema::Field,
    /// Each word of a searched field as `{field}\u{1f}{folded}` and, for its written form,
    /// `{field}\u{1f}{folded}\u{1f}{lower-case}`, with `any` for every field, so a word
    /// the index does not hold finds the nearest ones
    /// (docs/specs/catalog/advanced-search.md, item 60). Never read by a query parser.
    pub(crate) spelling: tantivy::schema::Field,
    /// The Instances its linked hosts are, for the staff's `host` field (parts-and-host.md,
    /// item 25).
    pub(crate) host: tantivy::schema::Field,
    /// Where the cover it shows comes from, for the home carousel (cover-carousel.md,
    /// item 4); after the query schemas, so no typed text reaches it.
    pub(crate) cover: tantivy::schema::Field,
    /// 1 when an Item is neither lost nor withdrawn, for the home carousel (item 4).
    pub(crate) usable: tantivy::schema::Field,
}

/// Set in [`Fields::family`] for a Hub, so a Hub and a Work with the same number are
/// different families.
pub(crate) const HUB_FAMILY: u64 = 1 << 63;

/// The fast field hits are sorted by title on. The name changed when the key stopped
/// counting the initial article, so an index with the old keys is built again
/// (docs/specs/catalog/title-order.md, item 15).
pub(crate) const TITLE_SORT: &str = "title_order";
/// The fast field hits are sorted by author on.
pub(crate) const AUTHOR_SORT: &str = "author_sort";
/// The fast field hits are sorted by year on.
pub(crate) const YEAR_SORT: &str = "year_number";
/// The fast field hits are sorted by call number on.
pub(crate) const SHELF_SORT: &str = "shelf_sort";
/// The fast field hits are sorted by the oldest acquisition on.
pub(crate) const ACQUIRED_FIRST: &str = "acquired_first";
/// The fast field hits are sorted by the newest acquisition on.
pub(crate) const ACQUIRED_LAST: &str = "acquired_last";

/// The fast field each facet is counted on (docs/specs/catalog/facets.md, item 1).
pub(crate) const fn facet_field(facet: Facet) -> &'static str {
    match facet {
        Facet::Branch => "branch",
        // A place is a filter alone: the index counts nothing by it.
        Facet::BranchNow | Facet::Place => "branch_now",
        Facet::Content => "content",
        Facet::Carrier => "carrier",
        Facet::Genre => "genre",
        Facet::Audience => "audience",
        Facet::Supplement => "supplement",
        Facet::OriginalLanguage => "original_language",
        Facet::Location => "location",
        Facet::Collection => "collection",
        Facet::Availability => "available_now",
        Facet::Language => "language",
        Facet::Subject => "subject_heading",
        Facet::Author => "author_heading",
        Facet::Series => "series_heading",
        Facet::Year => "year",
        Facet::Deposit => "deposit",
        Facet::DigitalCollection => "digital_collection_id",
        Facet::FileFormat => "file_format",
        Facet::ItemStatus => "item_status",
        Facet::ItemSource => "item_source",
    }
}

pub(crate) fn build() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let indexed_words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(FOLDED)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let words = indexed_words.clone().set_stored();
    let code = STRING | STORED;
    // A facet is a whole value counted from its column.
    let facet = STRING | FAST;
    let fields = Fields {
        instance: builder.add_u64_field("instance", INDEXED | STORED | FAST),
        work: builder.add_u64_field("work", STORED | FAST),
        hub: builder.add_u64_field("hub", STORED | FAST),
        title: builder.add_text_field("title", words.clone()),
        work_title: builder.add_text_field("work_title", words.clone()),
        other_title: builder.add_text_field("other_title", words.clone()),
        main_contributor: builder.add_text_field("main_contributor", STORED),
        // Named with "forms" since they hold the forms of imported authority records too
        // (search-and-record.md, item 26): the new names change the schema, so an index
        // built without those forms is dropped and filled again when it is opened.
        contributor: builder.add_text_field("contributor_forms", words.clone()),
        subject: builder.add_text_field("subject_forms", words.clone()),
        publisher: builder.add_text_field("publisher", words.clone()),
        place: builder.add_text_field("place", words.clone()),
        summary: builder.add_text_field("summary", words.clone()),
        // Opening an index that predates note visibility must discard its private terms.
        note: builder.add_text_field("public_note", words),
        // What the OPAC shows under "More details" (search.md, item 2a). An index without it
        // has another schema, so it is dropped and filled again when it is opened.
        detail: builder.add_text_field("detail", indexed_words.clone()),
        date: builder.add_text_field("date", STORED),
        content: builder.add_text_field("content", code.clone() | FAST),
        carrier: builder.add_text_field("carrier", code.clone() | FAST),
        classification: builder.add_text_field("classification", code.clone()),
        identifier: builder.add_text_field("identifier", code.clone()),
        cancelled_number: builder.add_text_field("cancelled_number", code.clone()),
        call_number: builder.add_text_field("call_number", STORED),
        call_number_key: builder.add_text_field("call_number_key", STRING),
        // A facet named by the place's registered name (advanced-search.md, item 30).
        location: builder.add_text_field("location", facet.clone()),
        barcode: builder.add_text_field("barcode", code.clone()),
        inventory_number: builder.add_text_field("inventory_number", code.clone()),
        language: builder.add_text_field("language", code | FAST),
        opac_hidden: builder.add_u64_field("opac_hidden", INDEXED),
        family: builder.add_u64_field("family", FAST),
        branch: builder.add_text_field("branch", facet.clone()),
        branch_now: builder.add_text_field("branch_now", facet.clone()),
        genre: builder.add_text_field("genre", facet.clone()),
        audience: builder.add_text_field("audience", facet.clone()),
        subject_heading: builder.add_text_field("subject_heading", facet.clone()),
        author_heading: builder.add_text_field("author_heading", facet.clone()),
        series_heading: builder.add_text_field("series_heading", facet.clone()),
        year: builder.add_text_field("year", facet.clone()),
        year_number: builder.add_u64_field(YEAR_SORT, INDEXED | FAST),
        title_start: builder.add_text_field("title_start", STRING),
        author_start: builder.add_text_field("author_start", STRING),
        title_sort: builder.add_text_field(TITLE_SORT, STRING | FAST),
        author_sort: builder.add_text_field(AUTHOR_SORT, STRING | FAST),
        series: builder.add_text_field("series", indexed_words.clone()),
        person: builder.add_text_field("person", indexed_words.clone()),
        organization: builder.add_text_field("organization", indexed_words.clone()),
        meeting: builder.add_text_field("meeting", indexed_words.clone()),
        host_item: builder.add_text_field("host_item", indexed_words.clone()),
        supplement: builder.add_text_field("supplement", facet.clone()),
        original_language: builder.add_text_field("original_language", facet.clone()),
        collection: builder.add_text_field("collection", facet.clone()),
        // Named `available_now` since online access counts as availability
        // (search-and-record.md, item 24): the new name changes the schema, so an index
        // built under the older rule is dropped and filled again when it is opened.
        availability: builder.add_text_field("available_now", facet.clone()),
        exact_key: builder.add_text_field("exact_key", STRING),
        // Keep repository-only fields after the catalog query schema, the collection
        // names first: query parsers take a prefix of this schema.
        digital_collection: builder.add_text_field("digital_collection", indexed_words),
        deposit: builder.add_text_field("deposit", STRING),
        digital_collection_id: builder.add_text_field("digital_collection_id", facet.clone()),
        file_format: builder.add_text_field("file_format", facet.clone()),
        // Staff-only fields last: no query parser's prefix reaches them.
        item_status: builder.add_text_field("item_status", facet.clone()),
        item_source: builder.add_text_field("item_source", facet),
        acquired: builder.add_u64_field("acquired", INDEXED),
        shelf_sort: builder.add_text_field(SHELF_SORT, STRING | FAST),
        acquired_first: builder.add_u64_field(ACQUIRED_FIRST, FAST),
        acquired_last: builder.add_u64_field(ACQUIRED_LAST, FAST),
        browse_key: builder.add_text_field("browse_key", STRING),
        spelling: builder.add_text_field("spelling", STRING),
        host: builder.add_u64_field("host", INDEXED),
        cover: builder.add_text_field("cover", STRING),
        usable: builder.add_u64_field("usable", INDEXED),
        title_key: builder.add_text_field("title_key", STRING),
    };
    // No document has it: its name says how the values are written, so that an index with
    // them written another way has another schema and is built again when it opens. Two: the
    // ISBN and the ISSN lost every sign, not only the hyphen (BIB-9). Three: accents apart
    // from their letters are joined (item 2b).
    builder.add_text_field("written_3", TextOptions::default());
    (builder.build(), fields)
}

/// Tokenizers are not saved in the index, so every open registers them again.
pub(crate) fn register_tokenizers(index: &Index) {
    index.tokenizers().register(
        FOLDED,
        TextAnalyzer::builder(Words::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .filter(AsciiFoldingFilter)
            .filter(Singulars)
            .filter(Stemmer::new(Language::Portuguese))
            .build(),
    );
}
