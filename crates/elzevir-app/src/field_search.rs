// SPDX-License-Identifier: GPL-3.0-or-later
//! Search by field: the query tree that the SRU and Z39.50 servers build from CQL or RPN,
//! and the port of the index that answers it (docs/specs/opac/sru.md, items 9 and 10).

use crate::search::{SearchError, SearchResults, SearchScope};

/// What a term is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchField {
    /// Everything, as the OPAC's search box: words and exact codes.
    Any,
    /// The titles of the Instance and of the Work, and the other titles.
    Title,
    /// The contributors.
    Contributor,
    /// The subjects.
    Subject,
    /// The series statement and the titles of the Work's series
    /// (docs/specs/catalog/advanced-search.md, item 21).
    Series,
    /// The titles of the hosts an Instance is part of
    /// (docs/specs/catalog/parts-and-host.md, item 25).
    HostItem,
    /// Persons and families, as contributors or subjects.
    Person,
    /// Organizations, as contributors or subjects.
    Organization,
    /// Meetings, as contributors or subjects.
    Meeting,
    /// The publisher.
    Publisher,
    /// The place of publication.
    Place,
    /// The summary and the notes.
    Note,
    /// The identifiers (ISBN without hyphens, ISSN, others as written).
    Identifier,
    /// A classification number, as written.
    Classification,
    /// The year of publication.
    Year,
    /// A language code.
    Language,
    /// An Item's barcode.
    Barcode,
    /// An Item's call number.
    CallNumber,
    /// An Item's inventory number.
    InventoryNumber,
    /// The Instance's number.
    Record,
    /// The number of a host the Instance is part of (parts-and-host.md, item 25).
    Host,
}

impl SearchField {
    /// Compared as words; otherwise, as a whole code.
    #[must_use]
    pub const fn is_words(self) -> bool {
        matches!(
            self,
            Self::Any
                | Self::Title
                | Self::Contributor
                | Self::Subject
                | Self::Series
                | Self::HostItem
                | Self::Person
                | Self::Organization
                | Self::Meeting
                | Self::Publisher
                | Self::Place
                | Self::Note
        )
    }
}

/// How the words of a term must appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WordMatch {
    /// Every word, in any order.
    All,
    /// Every word, each completed at its end when the index completes the search box's
    /// words (`[search] complete_words`; docs/specs/catalog/advanced-search.md, item 9).
    AllCompleted,
    /// At least one word.
    Any,
    /// The words together, in order. On a code field, the whole value.
    Phrase,
    /// The title or the main contributor starts with the words, compared without
    /// accents, case or punctuation. On other fields, every word.
    Start,
    /// One value of the field is the text, whole, compared without accents, case or
    /// punctuation (docs/specs/catalog/advanced-search.md, item 42). On a field without
    /// whole values, every word.
    Exact,
    /// Every word, each allowed one or two typing errors as it is longer
    /// (docs/specs/catalog/advanced-search.md, item 43).
    Approximate,
}

/// Where a code may have more characters than the term (Bib-1 attribute type 5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Truncation {
    /// The whole value.
    #[default]
    None,
    /// The term starts the value.
    Right,
    /// The term ends the value.
    Left,
    /// The term is inside the value.
    Both,
}

/// One term: a field, how it matches and the text asked for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FieldTerm {
    /// The field.
    pub field: SearchField,
    /// How the words match.
    pub matching: WordMatch,
    /// The text, without query syntax.
    pub text: String,
    /// On a code field, whether the value may go on past the term. Words ignore it.
    pub truncation: Truncation,
}

/// A query by field.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FieldQuery {
    /// One term.
    Term(FieldTerm),
    /// Both.
    And(Box<Self>, Box<Self>),
    /// Either.
    Or(Box<Self>, Box<Self>),
    /// The first without the second.
    Not(Box<Self>, Box<Self>),
    /// Every Instance: what a leading `not` row leaves things out of
    /// (docs/specs/catalog/advanced-search.md, item 7).
    Everything,
}

/// Port: the index searched by field. The search index implements it.
pub trait FieldSearch: Send + Sync {
    /// The Instances matching `query` in `scope`, best first, skipping `offset` and
    /// returning at most `limit`, with the total count.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn search_fields(
        &self,
        query: &FieldQuery,
        scope: SearchScope,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError>;
}
