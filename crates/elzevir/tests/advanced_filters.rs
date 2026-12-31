// SPDX-License-Identifier: GPL-3.0-or-later
//! Part b of the advanced search against Koha's (docs/specs/catalog/advanced-search.md,
//! item 44): name and series rows, audience, form, supplementary content, the language of
//! the original, shelving locations, collections, "available now" and the exact mode, over
//! a fictional catalog with Items, recorded from the oracle's OPAC by
//! `tools/advanced-search-recorder`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_app::advanced_search::Rows;
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::search::{
    Filter, IndexOptions, SearchIndex, SearchQuery, SearchScope, YearRange, index_pending,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

/// The fictional catalog, written by `tools/advanced-search-recorder/fictional_b.py`.
const FICTIONAL: &[u8] = include_bytes!("data/advanced-search-fictional-b.mrc");
/// The queries: name, Koha's parameters, Elzevir's parameters.
const QUERIES: &str = include_str!("../../../tools/advanced-search-recorder/queries-b.tsv");
/// What Koha found: name, positions in the file from 1.
const RECORDED: &str = include_str!("data/koha-advanced-filters.tsv");

/// Where the two differ on purpose: name, only Koha, only Elzevir, and why in a comment.
const KNOWN_DIFFERENCES: &[(&str, &[i64], &[i64])] = &[
    // "Available now" (item 33): Koha's `limit=available` keeps a record with one Item not
    // on loan and one Item not lost, which may be two Items, and counts a damaged,
    // withdrawn or not-for-loan Item as available (33 records here; in 2 more one Item is on
    // loan and the other lost). Elzevir asks for one Item on the shelf, which none of these
    // records has.
    (
        "available",
        &[
            4, 11, 12, 14, 21, 24, 27, 32, 33, 34, 39, 44, 45, 48, 56, 66, 70, 71, 74, 76, 77, 78,
            83, 86, 88, 92, 97, 98, 99, 101, 102, 105, 106, 113, 116,
        ],
        &[],
    ),
    ("available and person", &[27, 34, 48, 78, 83, 92, 101], &[]),
    (
        "available location years",
        &[4, 24, 27, 39, 71, 77, 86, 98, 99, 105, 116],
        &[],
    ),
];

/// The fictional codes, named as a library would name them.
const CODES: [(CodeTable, &str, &str); 7] = [
    (CodeTable::Branch, "FICB", "Biblioteca Fictícia"),
    (CodeTable::ItemType, "FICL", "Livro"),
    (CodeTable::Location, "FICA", "Acervo geral"),
    (CodeTable::Location, "FICI", "Estante infantil"),
    (CodeTable::Location, "FICR", "Referência"),
    (CodeTable::Collection, "FICX", "Coleção Memória"),
    (CodeTable::Collection, "FICY", "Coleção Infantojuvenil"),
];

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// The catalog imported, and each Item with `952 $q` lent, as Koha shows it on loan.
fn catalog() -> (tempfile::TempDir, ElzevirStore) {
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
    assert_eq!(report.imported, 120);
    let branch = BranchId(coded(&store, "branches", 1, "FICB"));
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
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
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: rules,
        })),
    );
    for barcode in lent(FICTIONAL) {
        submit(
            &store,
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
    (dir, store)
}

/// The local number of the place a Koha code was imported as.
fn coded(store: &ElzevirStore, table: &str, kind: i64, code: &str) -> i64 {
    // `table` is one of the test's constants, never data.
    let sql = format!(
        "SELECT p.id FROM {table} p JOIN koha_codes k ON k.kind = ?1 AND k.local_id = p.id
         WHERE k.code = ?2 ORDER BY p.id LIMIT 1"
    );
    store
        .readers()
        .read(|connection| {
            connection.query_row(&sql, rusqlite::params![kind, code], |row| row.get(0))
        })
        .unwrap()
}

/// A number written in ASCII digits at `range` of `bytes`.
fn number(bytes: &[u8], range: std::ops::Range<usize>) -> usize {
    std::str::from_utf8(bytes.get(range).unwrap())
        .unwrap()
        .parse()
        .unwrap()
}

/// The barcodes (`952 $p`) of the Items with a due date (`952 $q`).
fn lent(file: &[u8]) -> Vec<String> {
    let mut barcodes = Vec::new();
    for record in file
        .split(|byte| *byte == 0x1d)
        .filter(|record| record.len() > 24)
    {
        let base = number(record, 12..17);
        for entry in record.get(24..base - 1).unwrap().chunks(12) {
            if entry.get(..3) != Some(b"952".as_slice()) {
                continue;
            }
            let length = number(entry, 3..7);
            let start = number(entry, 7..12);
            let body = record.get(base + start..base + start + length - 1).unwrap();
            let body = std::str::from_utf8(body).unwrap();
            let subfields: Vec<&str> = body.split('\u{1f}').skip(1).collect();
            if subfields.iter().any(|subfield| subfield.starts_with('q')) {
                let barcode = subfields
                    .iter()
                    .find_map(|subfield| subfield.strip_prefix('p'));
                barcodes.push(barcode.unwrap().to_owned());
            }
        }
    }
    barcodes
}

/// `{location:CODE}` and `{collection:CODE}` become the place's number.
fn placed(store: &ElzevirStore, parameters: &str) -> String {
    let mut out = parameters.to_owned();
    for (table, kind, name) in [
        ("sublocations", 2, "location"),
        ("collections", 3, "collection"),
    ] {
        for (_, code, _) in CODES {
            let mark = format!("{{{name}:{code}}}");
            if out.contains(&mark) {
                out = out.replace(&mark, &coded(store, table, kind, code).to_string());
            }
        }
    }
    out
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

#[test]
fn part_b_queries_find_what_koha_finds() {
    let (_dir, store) = catalog();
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
    assert_eq!(queries.len(), 33);
    assert_eq!(RECORDED.lines().count(), 33);
    let mut differences = Vec::new();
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
        let ours = found(&index, &placed(&store, parameters));
        let only_koha: Vec<i64> = koha.difference(&ours).copied().collect();
        let only_ours: Vec<i64> = ours.difference(&koha).copied().collect();
        let expected = KNOWN_DIFFERENCES
            .iter()
            .find(|(known, _, _)| *known == name)
            .map_or((&[][..], &[][..]), |(_, koha, ours)| (*koha, *ours));
        if (only_koha.as_slice(), only_ours.as_slice()) != expected {
            differences.push(format!(
                "{name}: only Koha {only_koha:?}, only Elzevir {only_ours:?}"
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn the_item_status_filter_follows_circulation() {
    // docs/specs/catalog/advanced-search.md, items 45 and 46.
    let (_dir, store) = catalog();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    let barcodes = lent(FICTIONAL);
    let holder =
        |barcode: &str| -> BTreeSet<i64> { found(&index, &format!("q={barcode}&in=barcode")) };
    let lent_instances: BTreeSet<i64> = barcodes.iter().flat_map(|code| holder(code)).collect();
    assert!(!lent_instances.is_empty());
    assert_eq!(found(&index, "q=&f=item_status:on_loan"), lent_instances);
    // Two statuses are alternatives (item 1).
    let either = found(&index, "q=&f=item_status:on_loan&f=item_status:lost");
    assert!(either.is_superset(&lent_instances));
    // A check-in reaches the index through the next batch, as availability does: an
    // Instance with one Item lent leaves the filter when it comes back.
    let alone = |code: &String| -> Option<(String, i64)> {
        let instance = *holder(code).first()?;
        let lent_too = barcodes
            .iter()
            .filter(|other| *other != code)
            .any(|other| holder(other).contains(&instance));
        (!lent_too).then(|| (code.clone(), instance))
    };
    let (barcode, instance) = barcodes.iter().find_map(alone).unwrap();
    let branch = BranchId(coded(&store, "branches", 1, "FICB"));
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode,
            desk: branch,
            at: "2026-12-01T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    );
    index_pending(&store, &store, &index, &options).unwrap();
    let after = found(&index, "q=&f=item_status:on_loan");
    assert!(!after.contains(&instance));
    assert_eq!(after.len(), lent_instances.len() - 1);
}
