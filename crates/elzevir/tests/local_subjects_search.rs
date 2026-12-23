// SPDX-License-Identifier: GPL-3.0-or-later
//! Subject searches over local subjects (`690`) and uncontrolled terms (`653`) against
//! Koha's (docs/specs/catalog/local-subjects.md, item 15): queries over a fictional
//! catalog, recorded from the oracle's OPAC by `tools/local-subjects-recorder`. The same
//! catalog exports byte for byte (item 16).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_app::advanced_search::Rows;
use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{
    Filter, IndexOptions, SearchIndex, SearchQuery, SearchScope, YearRange, index_pending,
};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// The fictional catalog, written by `tools/local-subjects-recorder/fictional.py`.
const FICTIONAL: &[u8] = include_bytes!("data/local-subjects-fictional.mrc");
/// The queries: name, Koha's parameters, Elzevir's parameters.
const QUERIES: &str = include_str!("../../../tools/local-subjects-recorder/queries.tsv");
/// What Koha found: name, positions in the file from 1.
const RECORDED: &str = include_str!("data/koha-local-subjects.tsv");

/// Where the two differ on purpose: name, only Koha, only Elzevir, and why in a comment.
const KNOWN_DIFFERENCES: &[(&str, &[i64], &[i64])] = &[];

fn pairs(parameters: &str) -> Vec<(String, String)> {
    parameters
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

fn last<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// The Instances Elzevir finds for `parameters`, as the staff listing reads them.
fn found(index: &TantivyIndex, parameters: &str) -> BTreeSet<i64> {
    let pairs = pairs(parameters);
    let rows = Rows::from_pairs(&pairs, true);
    let advanced = if rows.is_box() { None } else { rows.query() };
    let filters = Filter::parse(
        pairs
            .iter()
            .filter(|(name, _)| name == "f")
            .filter_map(|(_, value)| value.split_once(':')),
    );
    let query = SearchQuery {
        text: if advanced.is_some() {
            ""
        } else {
            &rows.first.text
        },
        rows: advanced.as_ref(),
        filters: &filters,
        years: YearRange::parse(last(&pairs, "year_from"), last(&pairs, "year_to")),
        sort: None,
        acquired: None,
        within: None,
    };
    index
        .search(&query, SearchScope::Staff, 0, 200)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance.0)
        .collect()
}

fn imported() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(FICTIONAL, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 24);
    (dir, store)
}

#[test]
fn subject_searches_find_what_koha_finds() {
    let (_dir, store) = imported();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    let queries: Vec<(&str, &str)> = QUERIES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let [name, _koha, ours] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("bad query {line:?}");
            };
            (name, ours)
        })
        .collect();
    assert_eq!(RECORDED.lines().count(), queries.len());
    for line in RECORDED.lines() {
        let [name, koha] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("bad line {line:?}");
        };
        let (_, parameters) = queries.iter().find(|(query, _)| *query == name).unwrap();
        // Instance ids follow the file, as Koha's positions do.
        let koha: BTreeSet<i64> = koha
            .split(',')
            .filter(|id| !id.is_empty())
            .map(|id| id.parse().unwrap())
            .collect();
        let ours = found(&index, parameters);
        let only_koha: Vec<i64> = koha.difference(&ours).copied().collect();
        let only_ours: Vec<i64> = ours.difference(&koha).copied().collect();
        let expected = KNOWN_DIFFERENCES
            .iter()
            .find(|(known, _, _)| *known == name)
            .map_or((&[][..], &[][..]), |(_, koha, ours)| (*koha, *ours));
        assert_eq!(
            (only_koha.as_slice(), only_ours.as_slice()),
            expected,
            "query {name:?}: (only Koha, only Elzevir)"
        );
    }
}

#[test]
fn the_fictional_catalog_exports_byte_for_byte() {
    let (_dir, store) = imported();
    let mut bytes = Vec::new();
    export_marc21(&store, &mut bytes, &ExportOptions::default()).unwrap();
    assert_eq!(bytes, FICTIONAL);
}
