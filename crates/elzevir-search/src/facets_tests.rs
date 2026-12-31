// SPDX-License-Identifier: GPL-3.0-or-later
//! The facet counts of a fixed catalog, value by value, against counts made straight from
//! the catalog's documents with sets (docs/performance/2026-12-otimizacao.md, step 2: the
//! counting may change how it counts, never what it answers).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::search::{
    AVAILABLE, FACET_VALUES, Facet, Filter, Finders, ITEM_STATUSES, IndexBatch, SearchDocument,
    SearchIndex, SearchQuery, SearchScope,
};
use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};

use crate::tests::document;
use crate::{Parallelism, TantivyIndex};

/// A repeatable sequence of numbers: the catalog is the same in every run.
struct Sequence(u64);

impl Sequence {
    fn next(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }

    /// A number below `below`, the low ones far more often: a few values get most of the
    /// documents and many get one or two, so the twentieth place has ties.
    fn skewed(&mut self, below: u64) -> u64 {
        let first = self.next(below);
        let second = self.next(below);
        first.min(second).min(self.next(below))
    }
}

const LANGUAGES: [&str; 5] = ["por", "eng", "spa", "fre", "ger"];
const BRANCHES: [&str; 4] = ["1", "2", "3", "4"];

/// The fixed catalog's Instance `number`: one in three belongs to one of 60 Hubs, one in
/// seven shares a Work outside any Hub, and the rest are alone in their family.
fn instance(number: i64, sequence: &mut Sequence) -> SearchDocument {
    let hub = (number % 3 == 0).then(|| (number / 3) % 60 + 1);
    let work = if number % 7 == 1 {
        10_000 + number % 40
    } else {
        number
    };
    let mut made = document(number, work, hub, &[], &[]);
    let pick = |from: &[&str], sequence: &mut Sequence| {
        let at = usize::try_from(sequence.next(from.len() as u64)).unwrap();
        from[at].to_owned()
    };
    made.languages = (0..=sequence.next(2))
        .map(|_| pick(&LANGUAGES, sequence))
        .collect();
    made.branches = (0..sequence.next(3))
        .map(|_| pick(&BRANCHES, sequence))
        .collect();
    made.subjects = (0..sequence.next(4))
        .map(|_| format!("Assunto {:03}", sequence.skewed(150)))
        .collect();
    made.contributors = (0..sequence.next(3))
        .map(|_| format!("Autora {:02}", sequence.skewed(80)))
        .collect();
    made.series_headings = (0..sequence.next(2))
        .map(|_| format!("Série {:02}", sequence.next(30)))
        .collect();
    made.genres = (0..sequence.next(2))
        .map(|_| format!("Gênero {}", sequence.next(6)))
        .collect();
    // One value once in a document: the store can repeat a heading (one agent with two
    // roles), and that case has its own test below.
    for values in [
        &mut made.languages,
        &mut made.branches,
        &mut made.subjects,
        &mut made.contributors,
        &mut made.series_headings,
        &mut made.genres,
    ] {
        let mut seen = BTreeSet::new();
        values.retain(|value| seen.insert(value.clone()));
    }
    made.year = (sequence.next(10) > 0).then(|| (1950 + sequence.skewed(60)).to_string());
    made.available = sequence.next(2) == 0;
    made.finders = Finders::of(number % 11 == 0);
    made.item_statuses = ITEM_STATUSES
        .into_iter()
        .filter(|_| sequence.next(6) == 0)
        .collect();
    made.item_sources = ItemSource::ALL
        .into_iter()
        .filter(|_| sequence.next(4) == 0)
        .map(ItemSource::as_str)
        .collect();
    if number % 5 == 0 {
        made.title = format!("Livro raro {number}");
    }
    made
}

/// The fixed catalog: 900 Instances written in four commits, then 40 removed and 30
/// written again with other values, so the index has several segments, deleted documents
/// and families spread over segments. Returns the index and the documents it holds.
fn catalog() -> (TantivyIndex, Vec<SearchDocument>) {
    let mut sequence = Sequence(2026);
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let mut held: BTreeMap<i64, SearchDocument> = BTreeMap::new();
    let mut cursor = 0;
    let mut write = |upserts: Vec<SearchDocument>, removals: Vec<InstanceId>| {
        cursor += 1;
        index
            .apply(IndexBatch {
                upserts,
                removals,
                cursor,
                unread: Vec::new(),
            })
            .unwrap();
    };
    for batch in 0..4 {
        let documents: Vec<SearchDocument> = (1..=225)
            .map(|at| instance(batch * 225 + at, &mut sequence))
            .collect();
        for document in &documents {
            held.insert(document.instance.0, document.clone());
        }
        write(documents, Vec::new());
    }
    let removed: Vec<i64> = (1..=40).map(|at| at * 21).collect();
    for number in &removed {
        held.remove(number);
    }
    let again: Vec<SearchDocument> = (1..=30)
        .map(|at| instance(at * 29, &mut sequence))
        .collect();
    for document in &again {
        held.insert(document.instance.0, document.clone());
    }
    write(again, removed.into_iter().map(InstanceId).collect());
    (index, held.into_values().collect())
}

/// The values `document` has in `facet`, as the index holds them.
fn values_of(document: &SearchDocument, facet: Facet) -> Vec<String> {
    match facet {
        Facet::Language => document.languages.clone(),
        Facet::Branch => document.branches.clone(),
        Facet::BranchNow => document.branches_now.clone(),
        Facet::Subject => document.subjects.clone(),
        Facet::Author => document.contributors.clone(),
        Facet::Series => document.series_headings.clone(),
        Facet::Genre => document.genres.clone(),
        Facet::Year => document.year.iter().cloned().collect(),
        Facet::Availability => document
            .available
            .then(|| AVAILABLE.to_owned())
            .into_iter()
            .collect(),
        Facet::ItemStatus => document
            .item_statuses
            .iter()
            .map(|status| (*status).to_owned())
            .collect(),
        Facet::ItemSource => document
            .item_sources
            .iter()
            .map(|source| (*source).to_owned())
            .collect(),
        _ => Vec::new(),
    }
}

/// The family of `document`: its Hub, or its Work outside any Hub.
fn family(document: &SearchDocument) -> (bool, i64) {
    document
        .hub
        .map_or((false, document.work.0), |HubId(hub)| (true, hub))
}

/// What a search asks of the fixed catalog.
struct Asked {
    /// Whether only the Instances titled "raro" are wanted.
    rare: bool,
    filters: Vec<Filter>,
    scope: SearchScope,
}

/// Whether `facet` is read in `scope`: the OPAC never reads a staff facet.
fn read(facet: Facet, scope: SearchScope) -> bool {
    scope == SearchScope::Staff || !Facet::STAFF.contains(&facet)
}

/// Whether `document` is found by `asked`, with only the filters `keep` accepts.
fn found(document: &SearchDocument, asked: &Asked, keep: impl Fn(Facet) -> bool) -> bool {
    if asked.scope != SearchScope::Staff && document.finders != Finders::Everyone {
        return false;
    }
    if asked.rare && !document.title.contains("raro") {
        return false;
    }
    Facet::EVERY
        .into_iter()
        .filter(|&facet| read(facet, asked.scope) && keep(facet))
        .all(|facet| {
            let chosen: Vec<&str> = asked
                .filters
                .iter()
                .filter(|filter| filter.facet == facet)
                .map(|filter| filter.value.as_str())
                .collect();
            let has = values_of(document, facet);
            chosen.is_empty() || chosen.iter().any(|value| has.iter().any(|v| v == value))
        })
}

/// The families of each value of `facet` among `documents`, most families first, ties
/// by value.
fn ranked(documents: &[&SearchDocument], facet: Facet) -> Vec<(String, usize)> {
    let mut families: BTreeMap<String, BTreeSet<(bool, i64)>> = BTreeMap::new();
    for document in documents {
        for value in values_of(document, facet) {
            families.entry(value).or_default().insert(family(document));
        }
    }
    let mut ranked: Vec<(String, usize)> = families
        .into_iter()
        .map(|(value, families)| (value, families.len()))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    ranked
}

/// Each facet with its values and their families, in the order shown.
type Counted = Vec<(Facet, Vec<(String, usize)>)>;

/// The counts facets.md asks for (items 2 and 3), made with sets from the documents.
fn expected(documents: &[SearchDocument], asked: &Asked) -> (usize, Counted) {
    let matching: Vec<&SearchDocument> = documents
        .iter()
        .filter(|document| found(document, asked, |_| true))
        .collect();
    let families: BTreeSet<(bool, i64)> = matching.iter().map(|d| family(d)).collect();
    let mut facets = Vec::new();
    for facet in Facet::EVERY {
        if !read(facet, asked.scope) {
            continue;
        }
        let chosen: Vec<&str> = asked
            .filters
            .iter()
            .filter(|filter| filter.facet == facet)
            .map(|filter| filter.value.as_str())
            .collect();
        // A facet with chosen values counts without them.
        let counted: Vec<&SearchDocument> = if chosen.is_empty() {
            matching.clone()
        } else {
            documents
                .iter()
                .filter(|document| found(document, asked, |other| other != facet))
                .collect()
        };
        let all = ranked(&counted, facet);
        let mut shown: Vec<(String, usize)> = all.iter().take(FACET_VALUES).cloned().collect();
        shown.extend(
            all.iter()
                .skip(FACET_VALUES)
                .filter(|(value, _)| chosen.contains(&value.as_str()))
                .cloned(),
        );
        for value in &chosen {
            if !shown.iter().any(|(shown, _)| shown == value) {
                shown.push(((*value).to_owned(), 0));
            }
        }
        if !shown.is_empty() {
            facets.push((facet, shown));
        }
    }
    (families.len(), facets)
}

fn filter(facet: Facet, value: &str) -> Filter {
    Filter {
        facet,
        value: value.to_owned(),
    }
}

/// The searches compared: with no filter, with one, with alternatives in one facet, with
/// several facets, with a value outside the twenty shown, with a value nothing has, with
/// words, and with the staff's own facet.
fn searches() -> Vec<(bool, Vec<Filter>)> {
    vec![
        (false, vec![]),
        (true, vec![]),
        (false, vec![filter(Facet::Language, "por")]),
        (
            false,
            vec![
                filter(Facet::Language, "por"),
                filter(Facet::Language, "ger"),
            ],
        ),
        (false, vec![filter(Facet::Subject, "Assunto 097")]),
        (
            false,
            vec![
                filter(Facet::Subject, "Assunto 003"),
                filter(Facet::Year, "1955"),
            ],
        ),
        (
            false,
            vec![
                filter(Facet::Branch, "2"),
                filter(Facet::Availability, AVAILABLE),
                filter(Facet::Author, "Autora 61"),
            ],
        ),
        (false, vec![filter(Facet::Language, "zzz")]),
        (
            true,
            vec![
                filter(Facet::Genre, "Gênero 4"),
                filter(Facet::Series, "Série 07"),
                filter(Facet::Series, "Série 19"),
            ],
        ),
        (false, vec![filter(Facet::ItemStatus, "lost")]),
        (
            true,
            vec![
                filter(Facet::ItemStatus, "on_loan"),
                filter(Facet::ItemStatus, "damaged"),
                filter(Facet::Year, "1950"),
            ],
        ),
    ]
}

#[test]
fn the_fixed_catalog_counts_what_its_documents_say_value_by_value() {
    let (index, documents) = catalog();
    // The catalog must exercise what the counting treats apart.
    assert!(index.reader.searcher().segment_readers().len() > 1);
    let mut compared = 0;
    for scope in [SearchScope::Public, SearchScope::Staff] {
        for (rare, filters) in searches() {
            let asked = Asked {
                rare,
                filters,
                scope,
            };
            let query = SearchQuery {
                filters: &asked.filters,
                ..SearchQuery::words(if rare { "raro" } else { "" })
            };
            let counts = index.facets(&query, scope).unwrap();
            let got: Counted = counts
                .facets
                .iter()
                .map(|(facet, values)| {
                    let values = values
                        .iter()
                        .map(|value| (value.value.clone(), value.families))
                        .collect();
                    (*facet, values)
                })
                .collect();
            let (families, facets) = expected(&documents, &asked);
            let case = format!("rare {rare}, filters {:?}, {scope:?}", asked.filters);
            assert_eq!(counts.families, families, "{case}");
            assert_eq!(got, facets, "{case}");
            compared += got.iter().map(|(_, values)| values.len()).sum::<usize>();
        }
    }
    // Enough values to mean something: subjects alone pass the twenty shown.
    assert!(compared > 1_000, "{compared}");
}

#[test]
fn the_fixed_catalog_has_shared_families_ties_and_more_values_than_shown() {
    let (_, documents) = catalog();
    let all: Vec<&SearchDocument> = documents.iter().collect();
    let subjects = ranked(&all, Facet::Subject);
    assert!(subjects.len() > 3 * FACET_VALUES);
    // The last place shown is tied with the first one left out.
    assert_eq!(
        subjects
            .get(FACET_VALUES - 1)
            .map(|(_, families)| *families),
        subjects.get(FACET_VALUES).map(|(_, families)| *families)
    );
    let mut instances: BTreeMap<(bool, i64), usize> = BTreeMap::new();
    for document in &documents {
        *instances.entry(family(document)).or_default() += 1;
    }
    assert!(instances.values().filter(|&&count| count > 1).count() > 50);
    assert!(instances.values().filter(|&&count| count == 1).count() > 300);
    assert!(
        documents
            .iter()
            .any(|document| document.work == WorkId(10_001))
    );
}

/// A heading written twice in one document (one agent with two roles in a Work) counts
/// its family once (docs/specs/catalog/facets.md, item 2).
#[test]
fn a_heading_written_twice_in_one_document_counts_once() {
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let mut twice = document(1, 1, None, &[], &[]);
    twice.contributors = vec!["Autora 01".to_owned(), "Autora 01".to_owned()];
    index
        .apply(IndexBatch {
            upserts: vec![twice],
            removals: Vec::new(),
            cursor: 1,
            unread: Vec::new(),
        })
        .unwrap();
    let counts = index
        .facets(&SearchQuery::words(""), SearchScope::Staff)
        .unwrap();
    let authors: Vec<(&str, usize)> = counts
        .facets
        .iter()
        .filter(|(facet, _)| *facet == Facet::Author)
        .flat_map(|(_, values)| values.iter().map(|v| (v.value.as_str(), v.families)))
        .collect();
    assert_eq!(authors, [("Autora 01", 1)]);
}
