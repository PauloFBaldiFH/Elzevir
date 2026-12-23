// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the carousel's reader: sources, the fallback, and what it keeps.

use std::sync::Mutex;

use elzevir_domain::catalog::WorkId;

use super::*;
use crate::material::Material;
use crate::record_lists::{
    LibraryList, LibraryListCommand, LibraryListLine, LibraryListOutput, ListEntry,
};
use crate::search::{FacetCounts, IndexBatch, SearchQuery, SearchResults, SearchScope};
use crate::staff::StaffId;

/// What a pick asked, as owned values.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Newest(Vec<CoverOrigin>, usize),
    Among(Vec<i64>, Option<Sort>, usize),
    /// The words of the search asked.
    Matching(String, usize),
}

/// An index that answers each pick with the first `limit` of `shelf` (filtered by the
/// list when one is asked) and remembers what it was asked.
struct Shelf {
    cursor: Mutex<i64>,
    /// The last commit is written and searches do not see it yet: they find nothing.
    reloading: Mutex<bool>,
    titles: Vec<i64>,
    asked: Mutex<Vec<Asked>>,
}

impl Shelf {
    fn new(shelf: &[i64]) -> Self {
        Self {
            cursor: Mutex::new(1),
            reloading: Mutex::new(false),
            titles: shelf.to_vec(),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn commit(&self) {
        *self.cursor.lock().unwrap() += 1;
    }
}

fn hit(instance: i64) -> SearchHit {
    SearchHit {
        instance: InstanceId(instance),
        work: WorkId(instance),
        hub: None,
        score: 1.0,
        title: format!("Título {instance}"),
        main_contributor: None,
        date: None,
        material: Material::default(),
        call_number: None,
    }
}

impl SearchIndex for Shelf {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(*self.cursor.lock().unwrap())
    }

    fn searchable(&self) -> Result<i64, SearchError> {
        Ok(self.cursor()? - i64::from(*self.reloading.lock().unwrap()))
    }

    fn apply(&self, _: IndexBatch) -> Result<(), SearchError> {
        Ok(())
    }

    fn search(
        &self,
        _: &SearchQuery<'_>,
        _: SearchScope,
        _: usize,
        _: usize,
    ) -> Result<SearchResults, SearchError> {
        Ok(SearchResults {
            total: 0,
            hits: Vec::new(),
        })
    }

    fn among(
        &self,
        _: &[InstanceId],
        _: SearchScope,
        _: Option<Sort>,
        _: usize,
        _: usize,
    ) -> Result<SearchResults, SearchError> {
        Ok(SearchResults {
            total: 0,
            hits: Vec::new(),
        })
    }

    fn facets(&self, _: &SearchQuery<'_>, _: SearchScope) -> Result<FacetCounts, SearchError> {
        Ok(FacetCounts::default())
    }

    fn carousel(&self, pick: &CarouselPick<'_>) -> Result<Vec<SearchHit>, SearchError> {
        if *self.reloading.lock().unwrap() {
            return Ok(Vec::new());
        }
        let (asked, titles): (Asked, Vec<i64>) = match pick.titles {
            CarouselTitles::Newest => (
                Asked::Newest(pick.origins.to_vec(), pick.limit),
                self.titles.clone(),
            ),
            CarouselTitles::Among(instances, sort) => {
                let listed: Vec<i64> = instances.iter().map(|instance| instance.0).collect();
                (
                    Asked::Among(listed.clone(), sort, pick.limit),
                    listed
                        .into_iter()
                        .filter(|instance| self.titles.contains(instance))
                        .collect(),
                )
            }
            CarouselTitles::Matching(query) => (
                Asked::Matching(query.text.to_owned(), pick.limit),
                self.titles.clone(),
            ),
        };
        self.asked.lock().unwrap().push(asked);
        Ok(titles.into_iter().take(pick.limit).map(hit).collect())
    }
}

/// The library's lists: list 1 is published, sorted by title; list 2 is not published.
struct Lists {
    published: Mutex<bool>,
    changed_at: Mutex<Timestamp>,
}

impl Lists {
    fn new() -> Self {
        Self {
            published: Mutex::new(true),
            changed_at: Mutex::new(Timestamp::from_second(1_765_000_000).unwrap()),
        }
    }
}

impl LibraryLists for Lists {
    fn library_lists(&self) -> Result<Vec<LibraryListLine>, LibraryListsError> {
        Ok(Vec::new())
    }

    fn library_list(&self, id: ListId) -> Result<Option<LibraryList>, LibraryListsError> {
        let at = *self.changed_at.lock().unwrap();
        let entry = |instance| ListEntry {
            instance: InstanceId(instance),
            added_at: at,
        };
        Ok(match id.0 {
            1 => Some(LibraryList {
                id,
                name: "Leituras de verão".to_owned(),
                sort: ListSort::Title,
                published: *self.published.lock().unwrap(),
                created_at: at,
                changed_at: at,
                entries: [30, 10, 20].map(entry).to_vec(),
            }),
            2 => Some(LibraryList {
                id,
                name: "Rascunho".to_owned(),
                sort: ListSort::DateAdded,
                published: false,
                created_at: at,
                changed_at: at,
                entries: vec![entry(10)],
            }),
            _ => None,
        })
    }

    fn change_library_list(
        &self,
        _: StaffId,
        _: LibraryListCommand,
    ) -> Result<LibraryListOutput, LibraryListsError> {
        Err(LibraryListsError::Busy)
    }
}

fn settings(source: CarouselSource, count: u8) -> CarouselSettings {
    CarouselSettings {
        source,
        count: CarouselCount::new(count).unwrap(),
    }
}

fn instances(read: &CarouselRead) -> Vec<i64> {
    read.titles.iter().map(|hit| hit.instance.0).collect()
}

#[test]
fn the_count_stays_between_four_and_twenty_four_and_is_twelve_by_default() {
    assert_eq!(CarouselCount::default().get(), 12);
    assert_eq!(CarouselCount::new(4).map(CarouselCount::get), Some(4));
    assert_eq!(CarouselCount::new(24).map(CarouselCount::get), Some(24));
    assert_eq!(CarouselCount::new(3), None);
    assert_eq!(CarouselCount::new(25), None);
    assert_eq!(
        CarouselSettings::default().source,
        CarouselSource::NewTitles
    );
}

#[test]
fn kept_covers_always_count_and_an_address_only_while_its_source_is_on() {
    assert_eq!(CoverOrigin::shown(&[]), [CoverOrigin::Kept]);
    assert_eq!(
        CoverOrigin::shown(&[LinkSource::Amazon, LinkSource::Google]),
        [
            CoverOrigin::Kept,
            CoverOrigin::Link(LinkSource::Google),
            CoverOrigin::Link(LinkSource::Amazon),
        ]
    );
    for origin in CoverOrigin::shown(&[LinkSource::Google, LinkSource::Amazon]) {
        assert_eq!(CoverOrigin::from_code(origin.code()), Some(origin));
    }
    assert_eq!(CoverOrigin::from_code("open_library"), None);
}

#[test]
fn new_titles_ask_the_index_with_the_origins_turned_on_and_the_count() {
    let index = Shelf::new(&[9, 8, 7, 6, 5]);
    let carousel = Carousel::new(&[LinkSource::Google]);
    let read = carousel
        .read(
            settings(CarouselSource::NewTitles, 4),
            &index,
            &Lists::new(),
        )
        .unwrap();
    assert_eq!(read.source, ReadSource::NewTitles);
    assert_eq!(instances(&read), [9, 8, 7, 6]);
    assert!(read.shows_carousel());
    assert_eq!(
        index.asked(),
        [Asked::Newest(
            vec![CoverOrigin::Kept, CoverOrigin::Link(LinkSource::Google)],
            4
        )]
    );
}

#[test]
fn fewer_than_four_titles_leave_the_text_strip() {
    let index = Shelf::new(&[3, 2, 1]);
    let read = Carousel::new(&[])
        .read(CarouselSettings::default(), &index, &Lists::new())
        .unwrap();
    assert_eq!(instances(&read), [3, 2, 1]);
    assert!(!read.shows_carousel());
}

#[test]
fn a_published_list_is_read_in_its_sort_with_its_name() {
    let index = Shelf::new(&[10, 20, 30, 40]);
    let read = Carousel::new(&[])
        .read(
            settings(CarouselSource::List(ListId(1)), 12),
            &index,
            &Lists::new(),
        )
        .unwrap();
    assert_eq!(
        read.source,
        ReadSource::List(ListId(1), "Leituras de verão".to_owned())
    );
    assert_eq!(instances(&read), [30, 10, 20]);
    assert!(!read.shows_carousel());
    assert_eq!(
        index.asked(),
        [Asked::Among(vec![30, 10, 20], Some(Sort::Title), 12)]
    );
}

#[test]
fn an_unpublished_or_deleted_list_gives_way_to_new_titles() {
    let index = Shelf::new(&[9, 8, 7, 6]);
    let carousel = Carousel::new(&[]);
    let lists = Lists::new();
    for list in [2, 99] {
        let read = carousel
            .read(
                settings(CarouselSource::List(ListId(list)), 12),
                &index,
                &lists,
            )
            .unwrap();
        assert_eq!(read.source, ReadSource::ListGone(ListId(list)));
        assert_eq!(instances(&read), [9, 8, 7, 6]);
    }
}

#[test]
fn the_titles_are_kept_until_the_index_commits_or_what_they_depend_on_changes() {
    let index = Shelf::new(&[10, 20, 30]);
    let lists = Lists::new();
    let carousel = Carousel::new(&[]);
    let from_list = settings(CarouselSource::List(ListId(1)), 12);
    let read = |chosen| carousel.read(chosen, &index, &lists).unwrap();
    read(from_list);
    read(from_list);
    assert_eq!(
        index.asked().len(),
        1,
        "the second visit is served from memory"
    );
    index.commit();
    read(from_list);
    assert_eq!(index.asked().len(), 2, "a commit of the index reads again");
    read(settings(CarouselSource::List(ListId(1)), 4));
    assert_eq!(index.asked().len(), 3, "another count reads again");
    read(from_list);
    assert_eq!(index.asked().len(), 4);
    *lists.changed_at.lock().unwrap() = Timestamp::from_second(1_765_000_600).unwrap();
    read(from_list);
    assert_eq!(
        index.asked().len(),
        5,
        "a change of the list's entries reads again"
    );
    *lists.published.lock().unwrap() = false;
    assert_eq!(read(from_list).source, ReadSource::ListGone(ListId(1)));
    assert_eq!(index.asked().len(), 6, "unpublishing the list reads again");
}

#[test]
fn a_showcase_on_a_list_gone_or_private_shows_nothing() {
    // page-builder.md, edge case 18: no new titles stand in, unlike the home carousel.
    let index = Shelf::new(&[9, 8, 7, 6]);
    let carousel = Carousel::new(&[]);
    let lists = Lists::new();
    for list in [2, 99] {
        let read = carousel
            .showcase(
                settings(CarouselSource::List(ListId(list)), 12),
                &index,
                &lists,
            )
            .unwrap();
        assert_eq!(read.source, ReadSource::ListGone(ListId(list)));
        assert!(read.titles.is_empty());
    }
    let shown = carousel
        .showcase(settings(CarouselSource::NewTitles, 4), &index, &lists)
        .unwrap();
    assert_eq!(instances(&shown), [9, 8, 7, 6]);
}

#[test]
fn each_showcase_is_kept_until_the_index_commits() {
    let index = Shelf::new(&[10, 20, 30]);
    let lists = Lists::new();
    let carousel = Carousel::new(&[]);
    let read = |settings| carousel.showcase(settings, &index, &lists).unwrap();
    let new = settings(CarouselSource::NewTitles, 12);
    let from_list = settings(CarouselSource::List(ListId(1)), 12);
    read(new);
    read(from_list);
    read(new);
    read(from_list);
    assert_eq!(index.asked().len(), 2, "two Showcases are read once each");
    // The home carousel keeps its own read.
    carousel.read(new, &index, &lists).unwrap();
    assert_eq!(index.asked().len(), 3);
    index.commit();
    read(new);
    read(from_list);
    assert_eq!(
        index.asked().len(),
        5,
        "a commit of the index reads both again"
    );
}

#[test]
fn a_showcase_that_searches_is_kept_by_its_address_until_the_index_commits() {
    // page-builder.md, item 33: a digital collection or a saved search.
    let index = Shelf::new(&[10, 20, 30, 40, 50]);
    let carousel = Carousel::new(&[]);
    let count = CarouselCount::new(4).unwrap();
    let read = |address: &str, words: &str| {
        carousel
            .showcase_matching(address, &SearchQuery::words(words), count, &index)
            .unwrap()
            .iter()
            .map(|hit| hit.instance.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(read("q=poesia", "poesia"), [10, 20, 30, 40]);
    read("q=poesia", "poesia");
    read("q=contos", "contos");
    assert_eq!(
        index.asked(),
        [
            Asked::Matching("poesia".to_owned(), 4),
            Asked::Matching("contos".to_owned(), 4)
        ],
        "each address is read once"
    );
    index.commit();
    read("q=poesia", "poesia");
    assert_eq!(
        index.asked().len(),
        3,
        "a commit of the index reads it again"
    );
}

#[test]
fn a_visit_between_a_commit_and_its_searches_keeps_nothing_old() {
    let index = Shelf::new(&[10, 20, 30]);
    let lists = Lists::new();
    let carousel = Carousel::new(&[]);
    let new = settings(CarouselSource::NewTitles, 12);
    let count = CarouselCount::new(4).unwrap();
    let home = || carousel.read(new, &index, &lists).unwrap().titles.len();
    let showcase = || carousel.showcase(new, &index, &lists).unwrap().titles.len();
    let search = || {
        carousel
            .showcase_matching("q=poesia", &SearchQuery::words("poesia"), count, &index)
            .unwrap()
            .len()
    };
    index.commit();
    *index.reloading.lock().unwrap() = true;
    assert_eq!([home(), showcase(), search()], [0, 0, 0]);
    // The commit is the same one; now the searches see it.
    *index.reloading.lock().unwrap() = false;
    assert_eq!([home(), showcase(), search()], [3, 3, 3]);
}
