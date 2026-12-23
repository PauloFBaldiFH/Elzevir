// SPDX-License-Identifier: GPL-3.0-or-later
//! Part c of the advanced search against Koha's (docs/specs/catalog/advanced-search.md,
//! item 62): acquisition date ranges and orders, call number order, item statuses and
//! Koha's search addresses, over a fictional catalog with Items, recorded from the oracle
//! by `tools/advanced-search-recorder/record_c.pl`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_app::advanced_search::Rows;
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::koha_addresses::koha_search;
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::search::{
    DayRange, Filter, IndexOptions, SearchIndex, SearchQuery, SearchScope, Sort, YearRange,
    index_pending,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

/// The fictional catalog, written by `tools/advanced-search-recorder/fictional_c.py`.
const FICTIONAL: &[u8] = include_bytes!("data/advanced-search-fictional-c.mrc");
/// The queries: name, kind, Koha's parameters, Elzevir's parameters.
const QUERIES: &str = include_str!("../../../tools/advanced-search-recorder/queries-c.tsv");
/// What Koha found: name, positions in the file from 1 (in Koha's order for `order`).
const RECORDED: &str = include_str!("data/koha-advanced-extras.tsv");

/// Where the two find different records on purpose: name, only Koha, only Elzevir.
const KNOWN_DIFFERENCES: &[(&str, &[i64], &[i64])] = &[
    // Koha's two `acqdate` limits each hold for some Item of the record, which may be two
    // Items (one acquired after the start, another before the end); Elzevir asks for one
    // Item acquired inside the range (item 47). Each of these records has two Items on
    // either side of the range.
    ("acquired between", &[6, 26, 60, 79], &[]),
    ("acquired on one day", &[6, 26, 37, 40, 57, 60, 78, 79], &[]),
];

/// The fictional codes, named as a library would name them.
const CODES: [(CodeTable, &str, &str); 3] = [
    (CodeTable::Branch, "FICB", "Biblioteca Fictícia"),
    (CodeTable::ItemType, "FICL", "Livro"),
    (CodeTable::Location, "FICA", "Acervo geral"),
];

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// The catalog imported and indexed, and each Item with `952 $q` lent, as Koha shows it
/// on loan.
fn catalog() -> (tempfile::TempDir, ElzevirStore, TantivyIndex) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let named = CODES
        .iter()
        .map(|(table, code, name)| NamedCode {
            table: *table,
            code: (*code).to_owned(),
            name: (*name).to_owned(),
        })
        .collect();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(named)),
    );
    let report = import_marc21(FICTIONAL, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 80);
    lend(&store);
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    (dir, store, index)
}

/// Lends every Item with `952 $q` to one fictional reader.
fn lend(store: &ElzevirStore) {
    let branch = BranchId(
        store
            .readers()
            .read(|connection| {
                connection.query_row(
                    "SELECT local_id FROM koha_codes WHERE kind = 1 AND code = 'FICB'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap(),
    );
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "FIC0001".to_owned(),
            surname: "Leitora".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    let rules = [("maxissueqty", "500"), ("issuelength", "30")]
        .iter()
        .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
        .collect();
    submit(
        store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: rules,
        })),
    );
    for barcode in lent(FICTIONAL) {
        submit(
            store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode,
                desk: branch,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: "2026-11-30T10:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
            })),
        );
    }
}

/// A number written in ASCII digits at `range` of `bytes`.
fn number(bytes: &[u8], range: std::ops::Range<usize>) -> usize {
    std::str::from_utf8(bytes.get(range).unwrap())
        .unwrap()
        .parse()
        .unwrap()
}

/// Each record's Items (`952`) in file order, each as its subfields (code, value).
fn items(file: &[u8]) -> Vec<Vec<Vec<(char, String)>>> {
    let mut records = Vec::new();
    for record in file
        .split(|byte| *byte == 0x1d)
        .filter(|record| record.len() > 24)
    {
        let base = number(record, 12..17);
        let mut items = Vec::new();
        for entry in record.get(24..base - 1).unwrap().chunks(12) {
            if entry.get(..3) != Some(b"952".as_slice()) {
                continue;
            }
            let length = number(entry, 3..7);
            let start = number(entry, 7..12);
            let body = record.get(base + start..base + start + length - 1).unwrap();
            let subfields = std::str::from_utf8(body)
                .unwrap()
                .split('\u{1f}')
                .skip(1)
                .filter_map(|subfield| {
                    let mut chars = subfield.chars();
                    Some((chars.next()?, chars.as_str().to_owned()))
                })
                .collect();
            items.push(subfields);
        }
        records.push(items);
    }
    records
}

/// The value of subfield `code` of an Item, if any.
fn subfield(item: &[(char, String)], code: char) -> Option<&str> {
    item.iter()
        .find(|(each, _)| *each == code)
        .map(|(_, value)| value.as_str())
}

/// The barcodes (`952 $p`) of the Items with a due date (`952 $q`).
fn lent(file: &[u8]) -> Vec<String> {
    items(file)
        .iter()
        .flatten()
        .filter(|item| subfield(item, 'q').is_some())
        .map(|item| subfield(item, 'p').unwrap().to_owned())
        .collect()
}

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

/// The Instances one search finds, in its order.
fn listed(
    index: &TantivyIndex,
    rows: &Rows,
    filters: &[Filter],
    limits: (Option<YearRange>, Option<DayRange>, Option<Sort>),
    scope: SearchScope,
) -> Vec<i64> {
    let advanced = if rows.is_box() { None } else { rows.query() };
    let (years, acquired, sort) = limits;
    let query = SearchQuery {
        text: if advanced.is_some() {
            ""
        } else {
            &rows.first.text
        },
        rows: advanced.as_ref(),
        filters,
        years,
        acquired,
        sort,
        within: None,
    };
    index
        .search(&query, scope, 0, 200)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance.0)
        .collect()
}

/// The Instances Elzevir finds for `parameters`, as the staff listing reads them.
fn found(index: &TantivyIndex, parameters: &str) -> Vec<i64> {
    let pairs = pairs(parameters);
    let filters = Filter::parse(
        pairs
            .iter()
            .filter(|(name, _)| name == "f")
            .filter_map(|(_, value)| value.split_once(':')),
    );
    let limits = (
        YearRange::parse(last(&pairs, "year_from"), last(&pairs, "year_to")),
        DayRange::parse(last(&pairs, "acquired_from"), last(&pairs, "acquired_to")),
        last(&pairs, "sort").and_then(Sort::from_name),
    );
    listed(
        index,
        &Rows::from_pairs(&pairs, true),
        &filters,
        limits,
        SearchScope::Staff,
    )
}

/// The Instances of the OPAC search a Koha OPAC address leads to (step c3).
fn addressed(store: &ElzevirStore, index: &TantivyIndex, koha: &str) -> Vec<i64> {
    let places = store.koha_places().unwrap();
    let search = koha_search(&pairs(koha), &places, false);
    listed(
        index,
        &search.rows,
        &search.filters,
        (search.years, None, search.sort),
        SearchScope::Public,
    )
}

/// The ids in `ids` sorted by `key`, going up or down; the dates here are all different.
fn sorted_by(ids: &[i64], key: impl Fn(i64) -> String, descending: bool) -> Vec<i64> {
    let mut sorted = ids.to_vec();
    sorted.sort_by_key(|id| key(*id));
    if descending {
        sorted.reverse();
    }
    sorted
}

/// Whether the two orders differ only as item 62 says they do. Koha sorts by the
/// acquisition date of a record's first Item (Zebra's sort register keeps the first
/// value), Elzevir by the oldest Item going up and the newest going down (item 49). Koha
/// lists the records without a call number first going up and last going down, as an
/// empty key; Elzevir lists them last both ways, in Instance order.
fn explained(name: &str, koha: &[i64], ours: &[i64]) -> bool {
    let records = items(FICTIONAL);
    let days = |id: i64| -> Vec<String> {
        let record = records.get(usize::try_from(id - 1).unwrap()).unwrap();
        record
            .iter()
            .map(|item| subfield(item, 'd').unwrap().to_owned())
            .collect()
    };
    let first = |id: i64| days(id).first().unwrap().clone();
    let oldest = |id: i64| days(id).into_iter().min().unwrap();
    let newest = |id: i64| days(id).into_iter().max().unwrap();
    let shelved = |id: &i64| {
        records
            .get(usize::try_from(id - 1).unwrap())
            .unwrap()
            .iter()
            .any(|item| subfield(item, 'o').is_some())
    };
    let (with, mut without): (Vec<i64>, Vec<i64>) = koha.iter().partition(|id| shelved(id));
    match name {
        "acquired order" => {
            koha == sorted_by(koha, first, false) && ours == sorted_by(koha, oldest, false)
        }
        "acquired order descending" | "acquired range in order" => {
            koha == sorted_by(koha, first, true) && ours == sorted_by(koha, newest, true)
        }
        "call number order" | "call number order descending" => {
            let going_up = name == "call number order";
            let koha_without = if going_up {
                koha.get(..without.len())
            } else {
                koha.get(with.len()..)
            };
            without.sort_unstable();
            let mut expected = with;
            expected.extend(&without);
            koha_without.is_some_and(|part| part.iter().all(|id| !shelved(id))) && ours == expected
        }
        _ => false,
    }
}

/// One difference between Koha and Elzevir that item 62 does not explain, or none.
fn compared(name: &str, ordered: bool, koha: &[i64], ours: &[i64]) -> Option<String> {
    if ordered {
        return (koha != ours && !explained(name, koha, ours))
            .then(|| format!("{name}: Koha {koha:?}, Elzevir {ours:?}"));
    }
    let expected = KNOWN_DIFFERENCES
        .iter()
        .find(|(known, _, _)| *known == name)
        .map_or((&[][..], &[][..]), |(_, koha, ours)| (*koha, *ours));
    let koha: BTreeSet<i64> = koha.iter().copied().collect();
    let ours: BTreeSet<i64> = ours.iter().copied().collect();
    let only_koha: Vec<i64> = koha.difference(&ours).copied().collect();
    let only_ours: Vec<i64> = ours.difference(&koha).copied().collect();
    ((only_koha.as_slice(), only_ours.as_slice()) != expected)
        .then(|| format!("{name}: only Koha {only_koha:?}, only Elzevir {only_ours:?}"))
}

#[test]
fn part_c_queries_find_what_koha_finds() {
    let (_dir, store, index) = catalog();
    let queries: Vec<[&str; 4]> = QUERIES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let Ok(columns) = <[&str; 4]>::try_from(line.split('\t').collect::<Vec<_>>()) else {
                panic!("bad query {line:?}");
            };
            columns
        })
        .collect();
    assert_eq!(queries.len(), 22);
    assert_eq!(RECORDED.lines().count(), 22);
    let mut differences = Vec::new();
    for line in RECORDED.lines() {
        let Some((name, koha)) = line.split_once('\t') else {
            panic!("bad line {line:?}");
        };
        let [_, kind, koha_parameters, ours] =
            *queries.iter().find(|query| query[0] == name).unwrap();
        // Instance ids follow the file, as Koha's positions do.
        let koha: Vec<i64> = koha
            .split(',')
            .filter(|id| !id.is_empty())
            .map(|id| id.parse().unwrap())
            .collect();
        let ours = if kind == "address" {
            addressed(&store, &index, koha_parameters)
        } else {
            found(&index, ours)
        };
        differences.extend(compared(name, kind == "order", &koha, &ours));
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
