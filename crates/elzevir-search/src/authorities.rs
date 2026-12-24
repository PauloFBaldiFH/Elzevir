// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities' search index, beside the catalog's, with Tantivy
//! (docs/specs/catalog/editing.md, items 61 to 63): one document per controlled agent or
//! subject, found by the start of any word of its heading or variant forms. Like the
//! catalog's, it owns its only writer and one shared reader, and each commit stores the
//! outbox cursor it reaches as its payload.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::authority_search::{
    AuthorityBatch, AuthorityClass, AuthorityDocument, AuthorityIndex, FoundAuthority, FoundPage,
    NamedAuthority,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::search::SearchError;
use elzevir_app::system_health::IndexedDocuments;
use elzevir_domain::catalog::{AgentId, SubjectId};
use tantivy::collector::sort_key::SortByStaticFastValue;
use tantivy::collector::{Count, TopDocs};
use tantivy::directory::MmapDirectory;
use tantivy::query::{BooleanQuery, EmptyQuery, Occur, Query, RegexQuery, TermQuery};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
    TextOptions, Value,
};
use tantivy::tokenizer::{
    AsciiFoldingFilter, LowerCaser, RemoveLongFilter, SimpleTokenizer, TextAnalyzer, TokenStream,
};
use tantivy::{
    DocAddress, Index, IndexReader, IndexSettings, IndexWriter, Order, ReloadPolicy, Searcher,
    TantivyDocument, Term,
};

use crate::fields::escape;
use crate::{error, id};

/// Tantivy's smallest writer budget is plenty for headings.
const WRITER_MEMORY: usize = 15 * 1024 * 1024;

/// Words lower-cased and without accents, unstemmed: a name is found by how it starts,
/// and a stem would hide the end of a word typed in full.
const WORDS: &str = "elzevir_authority_words";

/// The fields of the authorities' schema.
struct Fields {
    /// `agent` or `subject`.
    class: Field,
    /// `agent:{id}` or `subject:{id}`, to replace one document.
    key: Field,
    /// The authority's id within its class.
    id: Field,
    /// The heading's and the variant forms' words.
    words: Field,
    /// The heading's words joined by one space, to tell the headings that begin with the
    /// text typed.
    start: Field,
    /// The heading, whole, as [`whole`] writes a name.
    adopted: Field,
    /// Each variant form with a word the heading does not have, whole.
    see_from: Field,
    /// How many Works name it.
    works: Field,
}

fn schema() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let words = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(WORDS)
            .set_index_option(IndexRecordOption::Basic),
    );
    let fields = Fields {
        class: builder.add_text_field("class", STRING),
        key: builder.add_text_field("key", STRING),
        id: builder.add_u64_field("id", INDEXED | STORED),
        words: builder.add_text_field("words", words),
        start: builder.add_text_field("start", STRING),
        adopted: builder.add_text_field("adopted", STRING),
        see_from: builder.add_text_field("see_from", STRING),
        works: builder.add_u64_field("works", FAST),
    };
    (builder.build(), fields)
}

/// The authorities' search index.
pub struct TantivyAuthorities {
    index: Index,
    fields: Fields,
    writer: Mutex<IndexWriter>,
    reader: IndexReader,
}

impl TantivyAuthorities {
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
        // Tokenizers are not saved in the index, so every open registers it again.
        index.tokenizers().register(
            WORDS,
            TextAnalyzer::builder(SimpleTokenizer::default())
                .filter(RemoveLongFilter::limit(40))
                .filter(LowerCaser)
                .filter(AsciiFoldingFilter)
                .build(),
        );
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

    /// The words of `text` as the index keeps them.
    fn words(&self, text: &str) -> Vec<String> {
        // `start` registers the tokenizer before anything else touches the index.
        let Some(mut analyzer) = self.index.tokenizers().get(WORDS) else {
            return Vec::new();
        };
        let mut stream = analyzer.token_stream(text);
        let mut words = Vec::new();
        while stream.advance() {
            words.push(stream.token().text.clone());
        }
        words
    }

    fn document(&self, source: &AuthorityDocument) -> TantivyDocument {
        let fields = &self.fields;
        let (class, number) = parts(source.authority);
        let mut document = TantivyDocument::default();
        document.add_text(fields.class, class);
        document.add_text(fields.key, key(source.authority));
        document.add_u64(fields.id, id(number));
        document.add_text(fields.words, &source.heading);
        for variant in &source.variants {
            document.add_text(fields.words, variant);
        }
        let heading = self.words(&source.heading);
        document.add_text(fields.start, heading.join(" "));
        for name in whole(&heading) {
            document.add_text(fields.adopted, name);
        }
        for variant in &source.variants {
            let words = self.words(variant);
            if undated(&words).any(|word| !heading.contains(word)) {
                for name in whole(&words) {
                    document.add_text(fields.see_from, name);
                }
            }
        }
        document.add_u64(fields.works, source.works);
        document
    }

    /// `query` within `class`.
    fn of_class(&self, class: AuthorityClass, query: Box<dyn Query>) -> BooleanQuery {
        BooleanQuery::new(vec![
            (
                Occur::Must,
                Box::new(TermQuery::new(
                    Term::from_field_text(self.fields.class, class_name(class)),
                    IndexRecordOption::Basic,
                )) as Box<dyn Query>,
            ),
            (Occur::Must, query),
        ])
    }

    // Whoever asks more than one question passes the same searcher to all of them: the
    // indexer commits in between, and two searchers may see two states of the index.

    /// How many authorities of `class` match `query`.
    fn count(
        &self,
        searcher: &Searcher,
        class: AuthorityClass,
        query: Box<dyn Query>,
    ) -> Result<usize, SearchError> {
        searcher
            .search(&self.of_class(class, query), &Count)
            .map_err(error)
    }

    /// Up to `limit` authorities of `class` matching `query`, most used first.
    fn top(
        &self,
        searcher: &Searcher,
        class: AuthorityClass,
        query: Box<dyn Query>,
        limit: usize,
    ) -> Result<Vec<LinkedAuthority>, SearchError> {
        self.top_after(searcher, class, query, 0, limit)
    }

    /// Up to `limit` authorities of `class` matching `query`, most used first, after the
    /// first `skip`.
    fn top_after(
        &self,
        searcher: &Searcher,
        class: AuthorityClass,
        query: Box<dyn Query>,
        skip: usize,
        limit: usize,
    ) -> Result<Vec<LinkedAuthority>, SearchError> {
        let query = self.of_class(class, query);
        let top = TopDocs::with_limit(limit.max(1))
            .and_offset(skip)
            .order_by((
                SortByStaticFastValue::<u64>::for_field("works"),
                Order::Desc,
            ));
        let found = searcher.search(&query, &top).map_err(error)?;
        let mut authorities = Vec::with_capacity(found.len());
        for (_, address) in found {
            if let Some(authority) = self.authority(searcher, address, class)? {
                authorities.push(authority);
            }
        }
        Ok(authorities)
    }

    fn authority(
        &self,
        searcher: &Searcher,
        address: DocAddress,
        class: AuthorityClass,
    ) -> Result<Option<LinkedAuthority>, SearchError> {
        let document: TantivyDocument = searcher.doc(address).map_err(error)?;
        let number = document
            .get_first(self.fields.id)
            .and_then(|value| value.as_u64())
            .and_then(|value| i64::try_from(value).ok());
        Ok(number.map(|number| match class {
            AuthorityClass::Agent => LinkedAuthority::Agent(AgentId(number)),
            AuthorityClass::Subject => LinkedAuthority::Subject(SubjectId(number)),
        }))
    }
}

impl IndexedDocuments for TantivyAuthorities {
    fn last_change(&self) -> Result<i64, SearchError> {
        self.cursor()
    }

    fn documents(&self) -> Result<u64, SearchError> {
        Ok(self.reader.searcher().num_docs())
    }
}

impl AuthorityIndex for TantivyAuthorities {
    fn cursor(&self) -> Result<i64, SearchError> {
        let metas = self.index.load_metas().map_err(error)?;
        metas.payload.map_or(Ok(0), |payload| {
            payload
                .parse()
                .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
        })
    }

    fn apply(&self, batch: AuthorityBatch) -> Result<(), SearchError> {
        // A poisoned lock means an earlier apply panicked; Tantivy discards uncommitted
        // work on the next commit, so the writer is still usable.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = batch
            .upserts
            .iter()
            .map(|document| document.authority)
            .chain(batch.removals.iter().copied());
        for authority in replaced {
            writer.delete_term(Term::from_field_text(self.fields.key, &key(authority)));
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

    fn find(
        &self,
        class: AuthorityClass,
        text: &str,
        limit: usize,
    ) -> Result<Vec<FoundAuthority>, SearchError> {
        let words = self.words(text);
        if words.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let beginning = prefix(self.fields.start, &words.join(" "));
        let every_word: Vec<(Occur, Box<dyn Query>)> = words
            .iter()
            .map(|word| (Occur::Must, prefix(self.fields.words, word)))
            .collect();
        let searcher = self.reader.searcher();
        let mut found: Vec<FoundAuthority> = self
            .top(&searcher, class, beginning, limit)?
            .into_iter()
            .map(|authority| FoundAuthority {
                authority,
                begins: true,
            })
            .collect();
        if found.len() < limit {
            for authority in self.top(
                &searcher,
                class,
                Box::new(BooleanQuery::new(every_word)),
                limit,
            )? {
                if found.len() == limit {
                    break;
                }
                if !found.iter().any(|known| known.authority == authority) {
                    found.push(FoundAuthority {
                        authority,
                        begins: false,
                    });
                }
            }
        }
        Ok(found)
    }

    fn page(
        &self,
        class: Option<AuthorityClass>,
        text: &str,
        skip: usize,
        limit: usize,
    ) -> Result<FoundPage, SearchError> {
        let words = self.words(text);
        if words.is_empty() {
            return Ok(FoundPage {
                class: AuthorityClass::opened(class, 0, 0),
                found: Vec::new(),
                agents: 0,
                subjects: 0,
            });
        }
        let beginning = || prefix(self.fields.start, &words.join(" "));
        // A heading that begins with the text has every word of it at the start of one of
        // its words, so the second part is the first query without the first part.
        let every_word = || {
            let mut parts: Vec<(Occur, Box<dyn Query>)> = words
                .iter()
                .map(|word| (Occur::Must, prefix(self.fields.words, word)))
                .collect();
            parts.push((Occur::MustNot, beginning()));
            Box::new(BooleanQuery::new(parts)) as Box<dyn Query>
        };
        let searcher = self.reader.searcher();
        // How many headings of a class begin with the text, and how many match in all.
        let matches = |class| -> Result<(usize, usize), SearchError> {
            let begin = self.count(&searcher, class, beginning())?;
            let others = self.count(&searcher, class, every_word())?;
            Ok((begin, begin.saturating_add(others)))
        };
        let of_agents = matches(AuthorityClass::Agent)?;
        let of_subjects = matches(AuthorityClass::Subject)?;
        let (agents, subjects) = (as_u64(of_agents.1), as_u64(of_subjects.1));
        let class = AuthorityClass::opened(class, agents, subjects);
        let (begin, total) = match class {
            AuthorityClass::Agent => of_agents,
            AuthorityClass::Subject => of_subjects,
        };
        let mut found = Vec::new();
        if limit > 0 && skip < begin {
            found.extend(
                self.top_after(&searcher, class, beginning(), skip, limit.min(begin - skip))?
                    .into_iter()
                    .map(|authority| FoundAuthority {
                        authority,
                        begins: true,
                    }),
            );
        }
        let left = limit.saturating_sub(found.len());
        if left > 0 && total > begin.max(skip) {
            found.extend(
                self.top_after(
                    &searcher,
                    class,
                    every_word(),
                    skip.saturating_sub(begin),
                    left,
                )?
                .into_iter()
                .map(|authority| FoundAuthority {
                    authority,
                    begins: false,
                }),
            );
        }
        Ok(FoundPage {
            class,
            found,
            agents,
            subjects,
        })
    }

    fn named(
        &self,
        class: AuthorityClass,
        text: &str,
        limit: usize,
    ) -> Result<Vec<NamedAuthority>, SearchError> {
        let mut words = self.words(text);
        if words.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        words.sort_unstable();
        let typed = words.join(" ");
        let searcher = self.reader.searcher();
        let mut named = Vec::new();
        for (field, adopted) in [(self.fields.adopted, true), (self.fields.see_from, false)] {
            let query = TermQuery::new(
                Term::from_field_text(field, &typed),
                IndexRecordOption::Basic,
            );
            named.extend(
                self.top(&searcher, class, Box::new(query), limit)?
                    .into_iter()
                    .map(|authority| NamedAuthority { authority, adopted }),
            );
        }
        Ok(named)
    }
}

/// The words of a name without the years of its dates; all of them when it has only years.
fn undated(words: &[String]) -> impl Iterator<Item = &String> {
    let year = |word: &String| word.len() == 4 && word.bytes().all(|byte| byte.is_ascii_digit());
    let only_years = words.iter().all(year);
    words.iter().filter(move |word| only_years || !year(word))
}

/// The ways to type a whole name: its words in alphabetical order, so that "Lia Ribeiro"
/// is "Ribeiro, Lia", and the same without its years when it has any.
fn whole(words: &[String]) -> Vec<String> {
    let joined = |mut words: Vec<&str>| {
        words.sort_unstable();
        words.join(" ")
    };
    let mut names = vec![
        joined(words.iter().map(String::as_str).collect()),
        joined(undated(words).map(String::as_str).collect()),
    ];
    names.dedup();
    names.retain(|name| !name.is_empty());
    names
}

fn as_u64(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// Terms of `field` that begin with `start`.
fn prefix(field: Field, start: &str) -> Box<dyn Query> {
    // The pattern is the escaped text with a fixed wildcard, so it always compiles; if
    // the regex engine refused it anyway, nothing would match rather than everything.
    RegexQuery::from_pattern(&format!("{}.*", escape(start)), field).map_or_else(
        |_| Box::new(EmptyQuery) as Box<dyn Query>,
        |query| Box::new(query),
    )
}

const fn class_name(class: AuthorityClass) -> &'static str {
    match class {
        AuthorityClass::Agent => "agent",
        AuthorityClass::Subject => "subject",
    }
}

const fn parts(authority: LinkedAuthority) -> (&'static str, i64) {
    match authority {
        LinkedAuthority::Agent(agent) => ("agent", agent.0),
        LinkedAuthority::Subject(subject) => ("subject", subject.0),
    }
}

fn key(authority: LinkedAuthority) -> String {
    let (class, number) = parts(authority);
    format!("{class}:{number}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: i64, heading: &str, variants: &[&str], works: u64) -> AuthorityDocument {
        AuthorityDocument {
            authority: LinkedAuthority::Agent(AgentId(id)),
            heading: heading.to_owned(),
            variants: variants
                .iter()
                .map(|variant| (*variant).to_owned())
                .collect(),
            works,
        }
    }

    fn found(index: &TantivyAuthorities, class: AuthorityClass, text: &str) -> Vec<(i64, bool)> {
        index
            .find(class, text, 10)
            .unwrap()
            .into_iter()
            .map(|found| (parts(found.authority).1, found.begins))
            .collect()
    }

    fn agents(index: &TantivyAuthorities, text: &str) -> Vec<(i64, bool)> {
        found(index, AuthorityClass::Agent, text)
    }

    fn catalog() -> TantivyAuthorities {
        let index = TantivyAuthorities::in_memory().unwrap();
        index
            .apply(AuthorityBatch {
                upserts: vec![
                    agent(1, "Assis, Machado de, 1839-1908", &["Machado de Assis"], 3),
                    agent(2, "Ribeyro, Lía", &[], 1),
                    agent(3, "Lima, Ana", &[], 0),
                    agent(4, "Liar, Teodoro", &[], 9),
                    AuthorityDocument {
                        authority: LinkedAuthority::Subject(SubjectId(1)),
                        heading: "Hortas urbanas".to_owned(),
                        variants: Vec::new(),
                        works: 2,
                    },
                ],
                removals: Vec::new(),
                cursor: 5,
            })
            .unwrap();
        index
    }

    #[test]
    fn every_word_typed_starts_a_word_of_the_heading_or_a_variant() {
        let index = catalog();
        assert_eq!(index.cursor().unwrap(), 5);
        assert_eq!(agents(&index, "mach assis"), [(1, false)]);
        assert_eq!(agents(&index, "ASSIS, MACH"), [(1, true)]);
        assert_eq!(agents(&index, "machado de a"), [(1, false)]);
        assert_eq!(agents(&index, "1839"), [(1, false)]);
        assert_eq!(agents(&index, "achado"), []);
        assert_eq!(agents(&index, "assis lima"), []);
        assert_eq!(agents(&index, " ,; "), []);
        assert_eq!(
            found(&index, AuthorityClass::Subject, "hortas urb"),
            [(1, true)]
        );
        // Agents and subjects never mix, though agent 1 and subject 1 share an id.
        assert_eq!(found(&index, AuthorityClass::Subject, "assis"), []);
    }

    #[test]
    fn headings_that_begin_with_the_text_come_first_then_the_most_used() {
        let index = catalog();
        // "Lima" and "Liar" begin with it, most used first; "Lía" (accent ignored) and
        // its 1 Work come after.
        assert_eq!(agents(&index, "li"), [(4, true), (3, true), (2, false)]);
        assert_eq!(agents(&index, "lia"), [(4, true), (2, false)]);
        let one = index.find(AuthorityClass::Agent, "li", 1).unwrap();
        assert_eq!(one.len(), 1);
    }

    fn paged(
        index: &TantivyAuthorities,
        text: &str,
        skip: usize,
        limit: usize,
    ) -> (Vec<(i64, bool)>, u64) {
        let page = index
            .page(Some(AuthorityClass::Agent), text, skip, limit)
            .unwrap();
        let found = page
            .found
            .into_iter()
            .map(|found| (parts(found.authority).1, found.begins))
            .collect();
        (found, page.agents)
    }

    #[test]
    fn a_page_counts_every_match_and_continues_where_the_last_one_ended() {
        let index = catalog();
        // Heading starts first (4, 3), then a word that starts with it (2), in pages of 2.
        assert_eq!(paged(&index, "li", 0, 2), (vec![(4, true), (3, true)], 3));
        assert_eq!(paged(&index, "li", 2, 2), (vec![(2, false)], 3));
        assert_eq!(paged(&index, "li", 1, 2), (vec![(3, true), (2, false)], 3));
        assert_eq!(paged(&index, "li", 6, 2), (vec![], 3));
        // Accents ignored either way; a variant form alone finds its authority.
        assert_eq!(
            paged(&index, "LÍA", 0, 10),
            (vec![(4, true), (2, false)], 2)
        );
        assert_eq!(paged(&index, "machado de", 0, 10), (vec![(1, false)], 1));
        assert_eq!(paged(&index, "assis", 0, 10), (vec![(1, true)], 1));
        assert_eq!(paged(&index, "achado", 0, 10), (vec![], 0));
        assert_eq!(paged(&index, " ,; ", 0, 10), (vec![], 0));
        // The count is the class's own.
        let subjects = index.page(None, "hor", 0, 0).unwrap();
        assert_eq!(subjects.class, AuthorityClass::Subject);
        assert_eq!(
            (subjects.found.len(), subjects.agents, subjects.subjects),
            (0, 0, 1)
        );
    }

    #[test]
    fn a_page_agrees_with_its_count_while_the_index_changes() {
        let index = TantivyAuthorities::in_memory().unwrap();
        let everyone = || -> Vec<AuthorityDocument> {
            (1..=5)
                .map(|id| agent(id, &format!("Zanetti, Autora {id}"), &[], 1))
                .collect()
        };
        std::thread::scope(|threads| {
            let indexer = threads.spawn(|| {
                // Every commit has all five or none, as when the indexer catches up.
                for cursor in 0..200 {
                    let gone = cursor % 2 == 1;
                    let batch = AuthorityBatch {
                        upserts: if gone { Vec::new() } else { everyone() },
                        removals: everyone()
                            .into_iter()
                            .filter(|_| gone)
                            .map(|document| document.authority)
                            .collect(),
                        cursor,
                    };
                    index.apply(batch).unwrap();
                }
            });
            while !indexer.is_finished() {
                let (found, total) = paged(&index, "zan", 0, 10);
                assert_eq!(u64::try_from(found.len()).unwrap(), total);
            }
        });
    }

    #[test]
    fn a_changed_authority_is_found_by_its_new_heading_and_a_removed_one_is_gone() {
        let index = catalog();
        index
            .apply(AuthorityBatch {
                upserts: vec![agent(2, "Ribeiro, Lia", &["Ribeyro, Lía"], 1)],
                removals: vec![LinkedAuthority::Agent(AgentId(1))],
                cursor: 8,
            })
            .unwrap();
        assert_eq!(index.cursor().unwrap(), 8);
        assert_eq!(agents(&index, "assis"), []);
        assert_eq!(agents(&index, "ribeiro"), [(2, true)]);
        assert_eq!(agents(&index, "ribeyro"), [(2, false)]);
    }

    #[test]
    fn a_whole_variant_form_names_its_heading_and_a_part_or_the_heading_does_not() {
        let index = TantivyAuthorities::in_memory().unwrap();
        index
            .apply(AuthorityBatch {
                upserts: vec![
                    agent(
                        1,
                        "Serra, Alba da, 1901-1977",
                        &["Peixoto, Alba, 1901-", "Serra, Alba"],
                        3,
                    ),
                    agent(2, "Peixoto, Alba", &["Lúcio, Alba"], 1),
                    agent(3, "Lucio, Alba", &["Alba"], 2),
                    agent(4, "1984", &["Mil novecentos"], 1),
                ],
                removals: vec![],
                cursor: 1,
            })
            .unwrap();
        let named = |text: &str| -> Vec<(i64, bool)> {
            index
                .named(AuthorityClass::Agent, text, 5)
                .unwrap()
                .into_iter()
                .map(|named| (parts(named.authority).1, named.adopted))
                .collect()
        };
        // In any order, with or without accents and the years; the heading that is the
        // same text comes first.
        for text in ["Peixoto, Alba", "alba peixoto", "ÁLBA PEIXOTO"] {
            assert_eq!(named(text), [(2, true), (1, false)], "{text}");
        }
        assert_eq!(named("Peixoto, Alba, 1901-"), [(1, false)]);
        assert_eq!(named("lucio alba"), [(3, true), (2, false)]);
        // A form whose words the heading all has refers nobody.
        assert_eq!(named("Serra, Alba"), []);
        assert_eq!(named("Alba"), []);
        assert_eq!(named("alba da serra"), [(1, true)]);
        // Part of a form, more than it, and no words.
        for text in ["Peixoto", "Alba Peixoto poeta", " ,; ", ""] {
            assert_eq!(named(text), [], "{text}");
        }
        assert_eq!(named("1984"), [(4, true)]);
        assert_eq!(
            index
                .named(AuthorityClass::Subject, "Peixoto, Alba", 5)
                .unwrap(),
            []
        );
    }

    #[test]
    fn an_index_with_another_schema_is_rebuilt() {
        let directory = tempfile::tempdir().unwrap();
        Index::create_in_dir(directory.path(), Schema::builder().build()).unwrap();
        let index = TantivyAuthorities::open(directory.path()).unwrap();
        assert_eq!(index.cursor().unwrap(), 0);
    }
}
