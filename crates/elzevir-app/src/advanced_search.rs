// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows of an advanced search: read from the address, written back to it, and joined
//! into one query by field (docs/specs/catalog/advanced-search.md, items 6 to 9 and 11).
//!
//! Koha: `catalogue/search.pl` reads the rows (`idx`, `q`, `op`) of `advsearch.tt`, and
//! `C4::Search::buildQuery` joins them in order.

use crate::field_search::{FieldQuery, FieldTerm, SearchField, Truncation, WordMatch};
use crate::opac::MAX_QUERY_CHARS;

/// The most rows a search has (item 6).
pub const MAX_ROWS: usize = 8;

/// What a row searches (item 8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RowField {
    /// Words and codes, as the search box.
    #[default]
    Any,
    /// The titles.
    Title,
    /// Every contributor.
    Author,
    /// Persons and families, as contributors or subjects (item 21).
    Person,
    /// Organizations, as contributors or subjects.
    Organization,
    /// Meetings, as contributors or subjects.
    Meeting,
    /// The subjects.
    Subject,
    /// The series statement and the Work's series.
    Series,
    /// The titles of the Instance's hosts (docs/specs/catalog/parts-and-host.md,
    /// item 25).
    HostItem,
    /// The publisher.
    Publisher,
    /// The place of publication.
    Place,
    /// The summary and the notes.
    Note,
    /// ISBN, ISSN and other identifiers, normalized.
    Identifier,
    /// A classification number, whole or as a prefix ending in `*`.
    Classification,
    /// An Item's call number.
    CallNumber,
    /// An Item's barcode (staff only).
    Barcode,
    /// An Item's inventory number (staff only).
    Inventory,
    /// The Instance's number (staff only).
    Record,
    /// The number of a host the Instance is part of (staff only; parts-and-host.md,
    /// item 25).
    Host,
}

impl RowField {
    /// Every field, in the order the panel lists them.
    pub const ALL: [Self; 19] = [
        Self::Any,
        Self::Title,
        Self::Author,
        Self::Person,
        Self::Organization,
        Self::Meeting,
        Self::Subject,
        Self::Series,
        Self::HostItem,
        Self::Publisher,
        Self::Place,
        Self::Note,
        Self::Identifier,
        Self::Classification,
        Self::CallNumber,
        Self::Barcode,
        Self::Inventory,
        Self::Record,
        Self::Host,
    ];

    /// The name in the address (`in=title`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Title => "title",
            Self::Author => "author",
            Self::Person => "person",
            Self::Organization => "organization",
            Self::Meeting => "meeting",
            Self::Subject => "subject",
            Self::Series => "series",
            Self::HostItem => "host-item",
            Self::Publisher => "publisher",
            Self::Place => "place",
            Self::Note => "note",
            Self::Identifier => "identifier",
            Self::Classification => "classification",
            Self::CallNumber => "call-number",
            Self::Barcode => "barcode",
            Self::Inventory => "inventory",
            Self::Record => "record",
            Self::Host => "host",
        }
    }

    /// The field named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.name() == name)
    }

    /// Whether the field is searched as words, so the match mode applies (item 9).
    #[must_use]
    pub const fn is_words(self) -> bool {
        self.search_field().is_words()
    }

    /// Whether the "starts with" mode is offered (item 9).
    #[must_use]
    pub const fn has_start(self) -> bool {
        matches!(self, Self::Title | Self::Author)
    }

    /// Whether the "Browse" mode is offered: the fields whose headings can be browsed
    /// (item 58).
    #[must_use]
    pub const fn has_browse(self) -> bool {
        crate::browse::BrowseField::of(self).is_some()
    }

    /// Whether the "Exact field" mode is offered: the fields whose values are names or
    /// titles, kept whole (item 42).
    #[must_use]
    pub const fn has_exact(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Author
                | Self::Person
                | Self::Organization
                | Self::Meeting
                | Self::Subject
                | Self::Series
                | Self::Publisher
                | Self::Place
        )
    }

    /// Whether only the staff may search the field (item 8).
    #[must_use]
    pub const fn is_staff_only(self) -> bool {
        matches!(
            self,
            Self::Barcode | Self::Inventory | Self::Record | Self::Host
        )
    }

    /// The field the index searches for it.
    #[must_use]
    pub const fn search_field(self) -> SearchField {
        match self {
            Self::Any => SearchField::Any,
            Self::Title => SearchField::Title,
            Self::Author => SearchField::Contributor,
            Self::Person => SearchField::Person,
            Self::Organization => SearchField::Organization,
            Self::Meeting => SearchField::Meeting,
            Self::Subject => SearchField::Subject,
            Self::Series => SearchField::Series,
            Self::HostItem => SearchField::HostItem,
            Self::Publisher => SearchField::Publisher,
            Self::Place => SearchField::Place,
            Self::Note => SearchField::Note,
            Self::Identifier => SearchField::Identifier,
            Self::Classification => SearchField::Classification,
            Self::CallNumber => SearchField::CallNumber,
            Self::Barcode => SearchField::Barcode,
            Self::Inventory => SearchField::InventoryNumber,
            Self::Record => SearchField::Record,
            Self::Host => SearchField::Host,
        }
    }
}

/// How a row's words match (item 9).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Every word, completed as the search box completes them.
    #[default]
    All,
    /// The words together, in order.
    Phrase,
    /// At least one word.
    Any,
    /// The title or the main author starts with the text.
    Start,
    /// Each word allowed a typing error or two (item 43).
    Approximate,
    /// One value of the field is the text, whole (item 42).
    Exact,
    /// Row 1 only: the field's headings from the text on, instead of a search (item 58).
    Browse,
}

impl Mode {
    /// Every mode, in the order the panel lists them.
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Phrase,
        Self::Any,
        Self::Approximate,
        Self::Start,
        Self::Exact,
        Self::Browse,
    ];

    /// The name in the address (`m=phrase`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Phrase => "phrase",
            Self::Any => "any",
            Self::Start => "start",
            Self::Approximate => "approximate",
            Self::Exact => "exact",
            Self::Browse => "browse",
        }
    }

    /// The mode named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }
}

/// How a row joins everything above it (item 7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Operator {
    /// Both.
    #[default]
    And,
    /// Either.
    Or,
    /// What is above, without what the row finds.
    Not,
}

impl Operator {
    /// Every operator.
    pub const ALL: [Self; 3] = [Self::And, Self::Or, Self::Not];

    /// The name in the address (`op2=or`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
            Self::Not => "not",
        }
    }

    /// The operator named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|operator| operator.name() == name)
    }
}

/// One row: its operator (unused on row 1), field, mode and text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    /// How the row joins the rows above.
    pub operator: Operator,
    /// What it searches.
    pub field: RowField,
    /// How its words match.
    pub mode: Mode,
    /// The text, trimmed and cut to [`MAX_QUERY_CHARS`].
    pub text: String,
}

impl Row {
    /// Whether the row searches anything: its text has a letter or a digit (item 6).
    #[must_use]
    pub fn has_text(&self) -> bool {
        self.text.chars().any(char::is_alphanumeric)
    }

    /// The row's term. A mode that does not apply to the field reads as the default.
    fn term(&self) -> FieldTerm {
        let words = self.field.is_words();
        let matching = match self.mode {
            Mode::Start if self.field.has_start() => WordMatch::Start,
            Mode::Exact if self.field.has_exact() => WordMatch::Exact,
            Mode::Approximate if words => WordMatch::Approximate,
            Mode::Phrase if words => WordMatch::Phrase,
            Mode::Any if words => WordMatch::Any,
            _ => WordMatch::AllCompleted,
        };
        // A classification ending in `*` is a prefix; other codes are whole (item 8).
        let (text, truncation) = match self.text.strip_suffix('*') {
            Some(prefix) if self.field == RowField::Classification => {
                (prefix.trim_end().to_owned(), Truncation::Right)
            }
            _ => (self.text.clone(), Truncation::None),
        };
        FieldTerm {
            field: self.field.search_field(),
            matching,
            text,
            truncation,
        }
    }
}

/// The rows of a search: row 1 (the search box, possibly empty) and the later rows that
/// have text, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rows {
    /// Row 1: `q`, `in` and `m`.
    pub first: Row,
    /// Rows 2 to 8 with text, as `qn`, `inn`, `mn` and `opn`.
    pub later: Vec<Row>,
}

impl Rows {
    /// The rows in `pairs`, the last value of each name winning. Unknown fields, modes
    /// and operators read as the defaults; staff-only fields are kept only for `staff`.
    #[must_use]
    pub fn from_pairs(pairs: &[(String, String)], staff: bool) -> Self {
        let value = |name: &str| {
            pairs
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let row = |suffix: &str| {
            let field = value(&format!("in{suffix}"))
                .and_then(RowField::from_name)
                .filter(|field| staff || !field.is_staff_only())
                .unwrap_or_default();
            Row {
                operator: value(&format!("op{suffix}"))
                    .and_then(Operator::from_name)
                    .unwrap_or_default(),
                field,
                mode: value(&format!("m{suffix}"))
                    .and_then(Mode::from_name)
                    .unwrap_or_default(),
                text: value(&format!("q{suffix}"))
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(MAX_QUERY_CHARS)
                    .collect(),
            }
        };
        let mut first = row("");
        first.operator = Operator::And;
        Self {
            first,
            later: (2..=MAX_ROWS)
                .map(|n| row(&n.to_string()))
                .filter(Row::has_text)
                .collect(),
        }
    }

    /// Whether the rows are the plain search box: row 1 alone, any field, every word.
    #[must_use]
    pub fn is_box(&self) -> bool {
        self.later.is_empty() && self.first.field == RowField::Any && self.first.mode == Mode::All
    }

    /// The rows joined top to bottom, each operator joining its row with everything
    /// above (item 7); `None` when no row has text.
    #[must_use]
    pub fn query(&self) -> Option<FieldQuery> {
        let rows = std::iter::once(&self.first)
            .filter(|row| row.has_text())
            .chain(&self.later);
        let mut joined: Option<FieldQuery> = None;
        for row in rows {
            let term = Box::new(FieldQuery::Term(row.term()));
            joined = Some(match (joined, row.operator) {
                (None, Operator::Not) => FieldQuery::Not(Box::new(FieldQuery::Everything), term),
                (None, _) => *term,
                (Some(above), Operator::And) => FieldQuery::And(Box::new(above), term),
                (Some(above), Operator::Or) => FieldQuery::Or(Box::new(above), term),
                (Some(above), Operator::Not) => FieldQuery::Not(Box::new(above), term),
            });
        }
        joined
    }

    /// The address pairs of every row but row 1's text, which the search box carries:
    /// `in` and `m` when not the defaults, then rows 2 on, numbered again from 2.
    #[must_use]
    pub fn pairs(&self) -> Vec<(String, String)> {
        let mut pairs = choices(&self.first, "", false);
        for (n, row) in (2..).zip(&self.later) {
            let suffix = n.to_string();
            pairs.extend(choices(row, &suffix, true));
            pairs.push((format!("op{suffix}"), row.operator.name().to_owned()));
            pairs.push((format!("q{suffix}"), row.text.clone()));
        }
        pairs
    }
}

/// A row's field and mode as address pairs: `all`, or only those that are not defaults.
fn choices(row: &Row, suffix: &str, all: bool) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    if all || row.field != RowField::Any {
        pairs.push((format!("in{suffix}"), row.field.name().to_owned()));
    }
    if all || row.mode != Mode::All {
        pairs.push((format!("m{suffix}"), row.mode.name().to_owned()));
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn term(field: SearchField, matching: WordMatch, text: &str) -> FieldQuery {
        FieldQuery::Term(FieldTerm {
            field,
            matching,
            text: text.to_owned(),
            truncation: Truncation::None,
        })
    }

    #[test]
    fn rows_join_top_to_bottom_each_operator_taking_everything_above() {
        let rows = Rows::from_pairs(
            &pairs(&[
                ("q", "machado"),
                ("in", "author"),
                ("q2", "contos"),
                ("in2", "title"),
                ("m2", "phrase"),
                ("op2", "or"),
                ("q3", "teatro"),
                ("in3", "subject"),
                ("op3", "not"),
            ]),
            true,
        );
        let expected = FieldQuery::Not(
            Box::new(FieldQuery::Or(
                Box::new(term(
                    SearchField::Contributor,
                    WordMatch::AllCompleted,
                    "machado",
                )),
                Box::new(term(SearchField::Title, WordMatch::Phrase, "contos")),
            )),
            Box::new(term(
                SearchField::Subject,
                WordMatch::AllCompleted,
                "teatro",
            )),
        );
        assert_eq!(rows.query(), Some(expected));
        assert!(!rows.is_box());
    }

    #[test]
    fn empty_rows_are_skipped_and_a_leading_not_means_everything_but() {
        let rows = Rows::from_pairs(
            &pairs(&[
                ("q", "  "),
                ("q2", "--"),
                ("op2", "or"),
                ("q3", "teatro"),
                ("op3", "not"),
            ]),
            true,
        );
        assert_eq!(rows.later.len(), 1);
        assert_eq!(
            rows.query(),
            Some(FieldQuery::Not(
                Box::new(FieldQuery::Everything),
                Box::new(term(SearchField::Any, WordMatch::AllCompleted, "teatro")),
            ))
        );
        assert_eq!(Rows::from_pairs(&[], true).query(), None);
    }

    #[test]
    fn unknown_names_read_as_defaults_and_modes_fit_their_field() {
        let rows = Rows::from_pairs(
            &pairs(&[
                ("q", "x"),
                ("in", "shelf"),
                ("m", "fuzzy"),
                ("q2", "123"),
                ("in2", "barcode"),
                ("m2", "phrase"),
                ("op2", "xor"),
                ("q3", "dom"),
                ("in3", "subject"),
                ("m3", "start"),
                ("q4", "assis"),
                ("in4", "author"),
                ("m4", "start"),
            ]),
            true,
        );
        assert!(rows.later.len() == 3 && rows.first.field == RowField::Any);
        assert_eq!(rows.first.mode, Mode::All);
        assert_eq!(rows.later[0].operator, Operator::And);
        let terms: Vec<WordMatch> = rows.later.iter().map(|row| row.term().matching).collect();
        // A code ignores the mode; `start` is only for title and author.
        assert_eq!(
            terms,
            [
                WordMatch::AllCompleted,
                WordMatch::AllCompleted,
                WordMatch::Start
            ]
        );
    }

    #[test]
    fn exact_fits_name_and_title_fields_and_approximate_word_fields() {
        let rows = Rows::from_pairs(
            &pairs(&[
                ("q", "farol"),
                ("in", "title"),
                ("m", "exact"),
                ("q2", "lanterna"),
                ("in2", "series"),
                ("m2", "exact"),
                ("q3", "mapas"),
                ("in3", "note"),
                ("m3", "exact"),
                ("q4", "lanterma"),
                ("in4", "any"),
                ("m4", "approximate"),
                ("q5", "9786550000172"),
                ("in5", "identifier"),
                ("m5", "approximate"),
            ]),
            true,
        );
        let terms: Vec<WordMatch> = std::iter::once(&rows.first)
            .chain(&rows.later)
            .map(|row| row.term().matching)
            .collect();
        // A note has no whole value to equal; a code is never approximate.
        assert_eq!(
            terms,
            [
                WordMatch::Exact,
                WordMatch::Exact,
                WordMatch::AllCompleted,
                WordMatch::Approximate,
                WordMatch::AllCompleted
            ]
        );
        assert_eq!(rows.first.mode, Mode::Exact);
        assert!(!rows.is_box());
    }

    #[test]
    fn staff_only_fields_are_read_as_any_outside_the_staff() {
        let asked = pairs(&[("q", "0001"), ("in", "barcode")]);
        assert_eq!(
            Rows::from_pairs(&asked, true).first.field,
            RowField::Barcode
        );
        assert_eq!(Rows::from_pairs(&asked, false).first.field, RowField::Any);
    }

    #[test]
    fn a_classification_ending_in_a_star_is_a_prefix() {
        let rows = Rows::from_pairs(&pairs(&[("q", "869.3 *"), ("in", "classification")]), true);
        let term = rows.first.term();
        assert_eq!(
            (term.text.as_str(), term.truncation),
            ("869.3", Truncation::Right)
        );
    }

    #[test]
    fn text_is_trimmed_and_cut_and_the_last_value_wins() {
        let long = "a".repeat(300);
        let rows = Rows::from_pairs(
            &pairs(&[("q", "first"), ("q", &format!("  {long} "))]),
            true,
        );
        assert_eq!(rows.first.text.chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn the_pairs_write_the_rows_back_numbered_from_two() {
        let rows = Rows::from_pairs(
            &pairs(&[
                ("q", "machado"),
                ("in", "author"),
                ("q3", "contos"),
                ("op3", "or"),
            ]),
            true,
        );
        assert_eq!(
            rows.pairs(),
            pairs(&[
                ("in", "author"),
                ("in2", "any"),
                ("m2", "all"),
                ("op2", "or"),
                ("q2", "contos"),
            ])
        );
        assert!(
            Rows::from_pairs(&pairs(&[("q", "x")]), true)
                .pairs()
                .is_empty()
        );
        assert!(Rows::from_pairs(&pairs(&[("q", "x")]), true).is_box());
    }
}
