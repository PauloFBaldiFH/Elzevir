// SPDX-License-Identifier: GPL-3.0-or-later
//! The proof of parts and hosts against the Koha oracle
//! (docs/specs/catalog/parts-and-host.md, item 28): the fictional catalog of
//! `tools/parts-host-recorder/fictional.py` was stored in Koha, and Koha's host of each
//! record (`get_marc_host`) and component list of each host (`get_marc_components`, with
//! `UseControlNumber` off and on) were recorded in `koha-parts-host.tsv`. Elzevir must link
//! the same hosts and list the same parts, but for the differences that section 3 of the
//! specification names, which are listed here one by one.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error, and the recording's columns are known"
)]

use std::collections::BTreeSet;

use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::host_view::{HostReader, ShownHost};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const CATALOG: &[u8] = include_bytes!("data/parts-host-fictional.mrc");
const RECORDING: &str = include_str!("data/koha-parts-host.tsv");

/// Records of the fictional catalog; Instance numbers follow the file from 1.
const RECORDS: i64 = 8;

/// Where Elzevir's host of a record differs from Koha's: `(record, Elzevir's host, its
/// place)`. Record 8 is named by its host's `774`, which `get_marc_host` does not read
/// (item 12).
const HOST_DIFFERENCES: &[(i64, i64, &str)] = &[(8, 7, "p. 9-30")];

/// Where Elzevir's parts of a host differ from Koha's component list:
/// `(UseControlNumber, host, only Koha's, only Elzevir's)`.
const COMPONENT_DIFFERENCES: &[(u8, i64, &[i64], &[i64])] = &[
    // Off, Koha searches the host's title: it finds record 5, which names another host by
    // number, and misses record 4, which names the journal by number without a title.
    (0, 1, &[5], &[4]),
    // Koha's component search does not read a host's `774`.
    (0, 7, &[], &[8]),
    // On, Koha keeps only component parts (`bib-level` a or b): record 6 is a monograph.
    (1, 1, &[], &[6]),
    (1, 7, &[], &[8]),
];

fn store(dir: &std::path::Path) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(CATALOG, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, u64::try_from(RECORDS).unwrap());
    store
}

/// The recorded lines whose first column is `kind`, without it.
fn recorded(kind: &str) -> Vec<Vec<&'static str>> {
    RECORDING
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|columns| columns[0] == kind)
        .map(|columns| columns[1..].to_vec())
        .collect()
}

fn numbers(list: &str) -> BTreeSet<i64> {
    list.split(',')
        .filter(|number| !number.is_empty())
        .map(|number| number.parse().unwrap())
        .collect()
}

#[test]
fn each_record_links_to_the_host_koha_finds() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let ids: Vec<InstanceId> = (1..=RECORDS).map(InstanceId).collect();
    let hosts = store.hosts_of(&ids).unwrap();
    let lines = recorded("host");
    assert_eq!(lines.len(), ids.len());
    for line in lines {
        let record: i64 = line[0].parse().unwrap();
        let mut koha = (line[1].parse::<i64>().unwrap(), line[2].to_owned());
        if let Some(&(_, host, place)) = HOST_DIFFERENCES.iter().find(|d| d.0 == record) {
            koha = (host, place.to_owned());
        }
        // The first entry, as `get_marc_host` reads the first `773`; 0 when it only
        // describes its host or when there is none.
        let ours = hosts
            .get(&InstanceId(record))
            .and_then(|found| found.entries.first())
            .map_or((0, String::new()), |entry| {
                let host = match &entry.host {
                    ShownHost::Linked(host) => host.instance.0,
                    ShownHost::Described(_) => 0,
                };
                (host, entry.place.clone().unwrap_or_default())
            });
        assert_eq!(ours, koha, "record {record}");
    }
}

#[test]
fn each_host_lists_the_parts_of_koha_s_component_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let lines = recorded("components");
    assert_eq!(lines.len(), COMPONENT_DIFFERENCES.len());
    for line in lines {
        let mode: u8 = line[0].parse().unwrap();
        let host: i64 = line[1].parse().unwrap();
        // The search found nothing outside the fictional catalog.
        assert_eq!(line[3], "0");
        let &(_, _, only_koha, only_ours) = COMPONENT_DIFFERENCES
            .iter()
            .find(|d| d.0 == mode && d.1 == host)
            .unwrap();
        let mut expected = numbers(line[2]);
        for number in only_koha {
            assert!(expected.remove(number), "{number} is not in Koha's list");
        }
        expected.extend(only_ours.iter().copied());
        let parts = store.parts_of(InstanceId(host)).unwrap().unwrap();
        let ours: BTreeSet<i64> = parts
            .parts
            .iter()
            .map(|part| part.part.instance.0)
            .collect();
        assert_eq!(ours, expected, "UseControlNumber {mode}, host {host}");
        assert_eq!(parts.total, ours.len());
    }
}

#[test]
fn the_fictional_catalog_exports_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, CATALOG);
}
