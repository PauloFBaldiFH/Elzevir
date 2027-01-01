// SPDX-License-Identifier: GPL-3.0-or-later
//! Search by field over the same index (docs/specs/opac/sru.md, items 9 and 10).

use std::sync::Arc;

use elzevir_app::browse::BrowseField;
use elzevir_app::field_search::{
    FieldQuery, FieldSearch, FieldTerm, SearchField, Truncation, WordMatch,
};
use elzevir_app::search::SearchDocument;
use elzevir_app::search::{
    SearchError, SearchResults, SearchScope, Sort, normalized_identifier, other_isbn,
};
use elzevir_domain::catalog::IdentifierKind;
use tantivy::Term;
use tantivy::query::{
    AllQuery, BooleanQuery, EmptyQuery, FuzzyTermQuery, Occur, Query, QueryParser, RegexQuery,
    TermQuery,
};
use tantivy::schema::{Field, IndexRecordOption};
use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, TextAnalyzer};

use crate::words::{Words, joined};
use crate::{TantivyIndex, spelling};

impl FieldSearch for TantivyIndex {
    fn search_fields(
        &self,
        query: &FieldQuery,
        scope: SearchScope,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        let seen = self.seen(scope)?;
        let built = self.scoped(self.tree(query), &seen);
        self.run(&*built, Sort::Relevance, offset, limit)
    }
}

impl TantivyIndex {
    pub(crate) fn tree(&self, query: &FieldQuery) -> Box<dyn Query> {
        let both = |occur: Occur, left: &FieldQuery, right: &FieldQuery| -> Box<dyn Query> {
            Box::new(BooleanQuery::new(vec![
                (Occur::Must, self.tree(left)),
                (occur, self.tree(right)),
            ]))
        };
        match query {
            FieldQuery::Term(term) => self.term(term),
            FieldQuery::Everything => Box::new(AllQuery),
            FieldQuery::And(left, right) => both(Occur::Must, left, right),
            FieldQuery::Not(left, right) => both(Occur::MustNot, left, right),
            FieldQuery::Or(left, right) => Box::new(BooleanQuery::new(vec![
                (Occur::Should, self.tree(left)),
                (Occur::Should, self.tree(right)),
            ])),
        }
    }

    /// The index fields a word field searches; empty for the search box and for codes.
    fn word_fields(&self, field: SearchField) -> Vec<Field> {
        let f = &self.fields;
        match field {
            SearchField::Title => vec![f.title, f.work_title, f.other_title],
            SearchField::Contributor => vec![f.contributor],
            SearchField::Subject => vec![f.subject],
            SearchField::Series => vec![f.series],
            SearchField::HostItem => vec![f.host_item],
            SearchField::Person => vec![f.person],
            SearchField::Organization => vec![f.organization],
            SearchField::Meeting => vec![f.meeting],
            SearchField::Publisher => vec![f.publisher],
            SearchField::Place => vec![f.place],
            SearchField::Note => vec![f.summary, f.note, f.detail],
            SearchField::Any
            | SearchField::Identifier
            | SearchField::Classification
            | SearchField::Year
            | SearchField::Language
            | SearchField::Barcode
            | SearchField::CallNumber
            | SearchField::InventoryNumber
            | SearchField::Record
            | SearchField::Host => Vec::new(),
        }
    }

    fn term(&self, term: &FieldTerm) -> Box<dyn Query> {
        let f = &self.fields;
        let words = plain(&term.text);
        let (matching, truncation) = match (term.matching, term.field) {
            // Rows of an advanced search complete their words as the search box does
            // (docs/specs/catalog/advanced-search.md, item 9).
            (WordMatch::AllCompleted, field) if self.complete_words && field.is_words() => {
                (WordMatch::All, Truncation::Right)
            }
            (WordMatch::Start, SearchField::Title) => {
                return exact(f.title_start, &start_key(&term.text), Truncation::Right);
            }
            (WordMatch::Start, SearchField::Contributor) => {
                return exact(f.author_start, &start_key(&term.text), Truncation::Right);
            }
            (WordMatch::Exact, field) => match exact_name(field) {
                Some(name) => {
                    let key = start_key(&term.text);
                    if key.is_empty() {
                        return Box::new(EmptyQuery);
                    }
                    return exact(f.exact_key, &format!("{name}:{key}"), Truncation::None);
                }
                None => (WordMatch::All, term.truncation),
            },
            (WordMatch::Approximate, SearchField::Any) => {
                return self.approximate(SearchField::Any, &self.any_word_fields(), &words);
            }
            (WordMatch::Approximate, field) if field.is_words() => {
                return self.approximate(field, &self.word_fields(field), &words);
            }
            (WordMatch::AllCompleted | WordMatch::Start | WordMatch::Approximate, _) => {
                (WordMatch::All, term.truncation)
            }
            (matching, _) => (matching, term.truncation),
        };
        match term.field {
            // A term of every field truncated on the right is the search box with each
            // word completed, codes included (docs/specs/catalog/search.md, item 5a).
            SearchField::Any if truncation == Truncation::Right && matching != WordMatch::Any => {
                self.query(&term.text, false, true)
            }
            SearchField::Any if truncation != Truncation::None => {
                self.truncated_words(&self.any_word_fields(), matching, &words, truncation)
            }
            SearchField::Any => match matching {
                WordMatch::Any => any_of(
                    words
                        .split_whitespace()
                        .map(|word| self.query(word, false, false)),
                ),
                // Every word or the phrase: `AllCompleted` and `Start` were read as `All`
                // above.
                _ if words.trim().is_empty() => Box::new(EmptyQuery),
                _ => self.query(&term.text, false, false),
            },
            SearchField::Title
            | SearchField::Contributor
            | SearchField::Subject
            | SearchField::Series
            | SearchField::HostItem
            | SearchField::Person
            | SearchField::Organization
            | SearchField::Meeting
            | SearchField::Publisher
            | SearchField::Place
            | SearchField::Note => {
                self.truncated_words(&self.word_fields(term.field), matching, &words, truncation)
            }
            SearchField::Identifier => {
                let typed = term.text.trim();
                // The other form of the same ISBN: the record may have either (search.md,
                // item 5). The start of a number has no other form.
                let other = (truncation == Truncation::None)
                    .then(|| other_isbn(typed))
                    .flatten();
                any_of(
                    [
                        normalized_identifier(IdentifierKind::Isbn, typed),
                        normalized_identifier(IdentifierKind::Issn, typed),
                        typed.to_owned(),
                        other.unwrap_or_default(),
                    ]
                    .into_iter()
                    .filter(|value| !value.is_empty())
                    .map(|value| exact(f.identifier, &value, truncation)),
                )
            }
            SearchField::Classification => exact(f.classification, term.text.trim(), truncation),
            SearchField::InventoryNumber => exact(f.inventory_number, term.text.trim(), truncation),
            SearchField::Year => exact(f.year, term.text.trim(), truncation),
            SearchField::Language => {
                exact(f.language, &term.text.trim().to_lowercase(), truncation)
            }
            SearchField::Barcode => exact(f.barcode, term.text.trim(), truncation),
            SearchField::CallNumber => exact(
                f.call_number_key,
                &term.text.trim().to_lowercase(),
                truncation,
            ),
            SearchField::Record => number(f.instance, &term.text),
            SearchField::Host => number(f.host, &term.text),
        }
    }

    /// The word fields a term of every field searches when it is not the search box.
    pub(crate) fn any_word_fields(&self) -> Vec<Field> {
        let f = &self.fields;
        vec![
            f.title,
            f.work_title,
            f.other_title,
            f.contributor,
            f.subject,
            f.publisher,
            f.place,
            f.summary,
            f.note,
            f.detail,
            f.host_item,
        ]
    }

    /// Every word of `words` in one of `fields`, each allowed typing errors as it is longer
    /// (docs/specs/catalog/advanced-search.md, item 43): the word is read as the index
    /// keeps it (folded and stemmed), and a stored word within that many edits matches. So
    /// does one near it whole, as the spellings keep it: an error at the end of a word
    /// stops the stemmer, and the two stems were further apart than the words.
    fn approximate(&self, field: SearchField, fields: &[Field], words: &str) -> Box<dyn Query> {
        let Some(mut analyzer) = self.index.tokenizers().get(crate::schema::FOLDED) else {
            return Box::new(EmptyQuery);
        };
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        for word in words.split_whitespace() {
            let edits = typing_errors(word);
            let mut stream = analyzer.token_stream(word);
            let mut alternatives: Vec<Box<dyn Query>> = Vec::new();
            while let Some(token) = stream.next() {
                for field in fields {
                    let term = Term::from_field_text(*field, &token.text);
                    alternatives.push(Box::new(FuzzyTermQuery::new(term, edits, true)));
                }
            }
            if let Some(term) = spelling::whole_word(field, word) {
                let term = Term::from_field_text(self.fields.spelling, &term);
                alternatives.push(Box::new(FuzzyTermQuery::new(term, edits, true)));
            }
            if !alternatives.is_empty() {
                clauses.push((Occur::Must, any_of(alternatives.into_iter())));
            }
        }
        if clauses.is_empty() {
            return Box::new(EmptyQuery);
        }
        Box::new(BooleanQuery::new(clauses))
    }

    /// `words` in `fields`, each truncated as asked: a truncated word finds the indexed
    /// words it starts (right), ends (left) or is inside (both), besides its own stem,
    /// since the index keeps stems. With truncation, a phrase asks for all the words.
    pub(crate) fn truncated_words(
        &self,
        fields: &[Field],
        matching: WordMatch,
        words: &str,
        truncation: Truncation,
    ) -> Box<dyn Query> {
        if truncation == Truncation::None {
            return self.words(fields, matching, words);
        }
        let occur = if matching == WordMatch::Any {
            Occur::Should
        } else {
            Occur::Must
        };
        let clauses: Vec<(Occur, Box<dyn Query>)> = words
            .split_whitespace()
            .map(|word| {
                let folded = fold(word);
                let stem = self.words(fields, WordMatch::All, word);
                let starts = exact_in(fields, &folded, truncation);
                (occur, any_of(std::iter::once(stem).chain(starts)))
            })
            .collect();
        if clauses.is_empty() {
            return Box::new(EmptyQuery);
        }
        Box::new(BooleanQuery::new(clauses))
    }

    /// `words` in `fields`: all of them, any of them, or as a phrase.
    pub(crate) fn words(
        &self,
        fields: &[Field],
        matching: WordMatch,
        words: &str,
    ) -> Box<dyn Query> {
        if words.trim().is_empty() {
            return Box::new(EmptyQuery);
        }
        // `fields` choose where the words go, and `plain` text names no field, so the
        // schema with the digital collection names is safe for the catalog's fields too.
        let mut parser = QueryParser::new(
            self.repository_query_schema.clone(),
            fields.to_vec(),
            self.index.tokenizers().clone(),
        );
        if matching == WordMatch::All {
            parser.set_conjunction_by_default();
        }
        let text = if matching == WordMatch::Phrase {
            format!("\"{words}\"")
        } else {
            words.to_owned()
        };
        // `plain` left only letters, digits and spaces, so nothing is dropped here.
        let (query, _ignored) = parser.parse_query_lenient(&text);
        query
    }
}

/// `word` lower-cased and without accents, as the index keeps its words before the stem.
pub(crate) fn fold(word: &str) -> String {
    let mut analyzer = TextAnalyzer::builder(Words::default())
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build();
    let mut stream = analyzer.token_stream(word);
    let mut folded = String::new();
    while let Some(token) = stream.next() {
        folded.push_str(&token.text);
    }
    folded
}

/// How many typing errors a word of the "Approximate" mode allows (item 43): none up to
/// three letters, one up to seven, two from eight, so a short word does not match every
/// other short word.
pub(crate) fn typing_errors(word: &str) -> u8 {
    match word.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// The name a row field's whole values carry in the exact key, if the field has them
/// (docs/specs/catalog/advanced-search.md, item 42).
pub(crate) const fn exact_name(field: SearchField) -> Option<&'static str> {
    match field {
        SearchField::Title => Some("title"),
        SearchField::Contributor => Some("author"),
        SearchField::Person => Some("person"),
        SearchField::Organization => Some("organization"),
        SearchField::Meeting => Some("meeting"),
        SearchField::Subject => Some("subject"),
        SearchField::Series => Some("series"),
        SearchField::Publisher => Some("publisher"),
        SearchField::Place => Some("place"),
        _ => None,
    }
}

/// The exact keys of a document: each title, name, subject, series, publisher and place
/// whole and folded, after its field's name (item 42). The series count among the titles,
/// as the title field searches them.
pub(crate) fn exact_keys(source: &SearchDocument) -> Vec<String> {
    let mut keys: Vec<String> = named_values(source)
        .into_iter()
        .filter_map(|(name, value)| {
            let key = start_key(value);
            (!key.is_empty()).then(|| format!("{name}:{key}"))
        })
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The browse terms of a document: each heading of a browsed field, after its field's
/// name and folded key, with the form the record gives, its spaces collapsed
/// (docs/specs/catalog/advanced-search.md, item 59). The keys are the exact keys, so a
/// heading's count is what its exact search finds.
pub(crate) fn browse_terms(source: &SearchDocument) -> Vec<String> {
    let browsed = BrowseField::ALL.map(BrowseField::name);
    let mut terms: Vec<String> = named_values(source)
        .into_iter()
        .filter(|(name, _)| browsed.contains(name))
        .filter_map(|(name, value)| {
            let key = start_key(value);
            let form = value.split_whitespace().collect::<Vec<_>>().join(" ");
            (!key.is_empty())
                .then(|| format!("{name}{BROWSE_SEPARATOR}{key}{BROWSE_SEPARATOR}{form}"))
        })
        .collect();
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// What separates a browse term's field, key and form: below every character a key or a
/// form holds, so a key sorts before every longer key it starts.
pub(crate) const BROWSE_SEPARATOR: char = '\u{1f}';

/// Each title, name, subject, series, publisher and place of a document with the name its
/// field carries in the exact keys.
pub(crate) fn named_values(source: &SearchDocument) -> Vec<(&'static str, &String)> {
    let mut named: Vec<(&'static str, &String)> =
        vec![("title", &source.title), ("title", &source.work_title)];
    let lists: [(&'static str, &Vec<String>); 8] = [
        ("title", &source.other_titles),
        ("author", &source.contributors),
        ("person", &source.persons),
        ("organization", &source.organizations),
        ("meeting", &source.meetings),
        ("subject", &source.subjects),
        ("series", &source.series),
        ("series", &source.series_headings),
    ];
    for (name, values) in lists {
        named.extend(values.iter().map(|value| (name, value)));
    }
    for (name, value) in [("publisher", &source.publisher), ("place", &source.place)] {
        named.extend(value.iter().map(|value| (name, value)));
    }
    named
}

/// `text` as its "starts with" key: its words lower-cased and without accents, joined by
/// one space, so punctuation and spacing do not count (docs/specs/catalog/advanced-search.md,
/// item 9).
pub(crate) fn start_key(text: &str) -> String {
    let mut analyzer = TextAnalyzer::builder(Words::default())
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build();
    let mut stream = analyzer.token_stream(text);
    let mut words: Vec<String> = Vec::new();
    while let Some(token) = stream.next() {
        words.push(token.text.clone());
    }
    words.join(" ")
}

/// The text with every character that is not a letter or a digit made a space, so the
/// query parser reads words and nothing else.
pub(crate) fn plain(text: &str) -> String {
    joined(text)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect()
}

/// `value` whole in `field`, or as its start, end or inside with `truncation`.
/// The documents whose `field` holds the number `text`; none when it is not a number.
fn number(field: Field, text: &str) -> Box<dyn Query> {
    match text.trim().parse::<u64>() {
        Ok(number) => Box::new(TermQuery::new(
            Term::from_field_u64(field, number),
            IndexRecordOption::Basic,
        )),
        Err(_) => Box::new(EmptyQuery),
    }
}

fn exact(field: Field, value: &str, truncation: Truncation) -> Box<dyn Query> {
    exact_in(&[field], value, truncation)
        .pop()
        .unwrap_or_else(|| Box::new(EmptyQuery))
}

/// [`exact`] in each of `fields`, in their order. The pattern of a truncated value is
/// compiled once for all of them: compiling it for each of the fields a completed word is
/// looked up in was most of the time of a search without facet counts
/// (docs/performance/2026-12-otimizacao.md, step 5).
fn exact_in(fields: &[Field], value: &str, truncation: Truncation) -> Vec<Box<dyn Query>> {
    let nothing = || -> Box<dyn Query> { Box::new(EmptyQuery) };
    if value.is_empty() {
        return fields.iter().map(|_| nothing()).collect();
    }
    let escaped = escape(value);
    let pattern = match truncation {
        Truncation::None => {
            let whole = |field: &Field| -> Box<dyn Query> {
                Box::new(TermQuery::new(
                    Term::from_field_text(*field, value),
                    IndexRecordOption::Basic,
                ))
            };
            return fields.iter().map(whole).collect();
        }
        Truncation::Right => format!("{escaped}.*"),
        Truncation::Left => format!(".*{escaped}"),
        Truncation::Both => format!(".*{escaped}.*"),
    };
    // The pattern is the escaped term with fixed wildcards, so it always compiles; if
    // the regex engine refused it anyway, nothing would match rather than everything.
    let Ok(regex) = tantivy_fst::Regex::new(&pattern) else {
        return fields.iter().map(|_| nothing()).collect();
    };
    let regex = Arc::new(regex);
    fields
        .iter()
        .map(|field| -> Box<dyn Query> {
            Box::new(RegexQuery::from_regex(Arc::clone(&regex), *field))
        })
        .collect()
}

/// `value` with every character the regex syntax reads specially escaped.
pub(crate) fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() * 2);
    for c in value.chars() {
        if "\\.+*?()|[]{}^$#&-~\"".contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

fn any_of(queries: impl Iterator<Item = Box<dyn Query>>) -> Box<dyn Query> {
    let clauses: Vec<(Occur, Box<dyn Query>)> =
        queries.map(|query| (Occur::Should, query)).collect();
    if clauses.is_empty() {
        return Box::new(EmptyQuery);
    }
    Box::new(BooleanQuery::new(clauses))
}

/// `82*` or `869.3*` (digits and dots before a final `*`) asks for a classification prefix.
pub(crate) fn classification_prefix(typed: &str) -> Option<String> {
    let prefix = typed.strip_suffix('*')?;
    (!prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        .then(|| prefix.replace('.', "\\."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_prefixes_are_digits_and_dots() {
        assert_eq!(classification_prefix("82*").as_deref(), Some("82"));
        assert_eq!(classification_prefix("869.3*").as_deref(), Some("869\\.3"));
        assert_eq!(classification_prefix("82"), None);
        assert_eq!(classification_prefix("*"), None);
        assert_eq!(classification_prefix("dom*"), None);
    }
}
