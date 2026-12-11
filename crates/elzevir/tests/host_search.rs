// SPDX-License-Identifier: GPL-3.0-or-later
//! A part found by its hosts through the whole loop: import, the outbox, the indexer and
//! the staff search, and a host's new title reaching its parts' documents
//! (docs/specs/catalog/parts-and-host.md, item 25).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_app::advanced_search::Rows;
use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"0 ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn record(number: &str, title: &str, host: Option<Field>) -> Record {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: number.as_bytes().to_vec(),
        },
        Field::Control {
            tag: Tag::new(*b"003"),
            value: b"XX-Ficticia".to_vec(),
        },
        data(*b"245", &[(b'a', title)]),
    ];
    fields.extend(host);
    Record {
        leader: *b"00000naa a2200000 i 4500",
        fields,
    }
}

/// A journal issue, two articles linked to it by `$w`, and one whose host is not in the
/// catalog.
fn catalog() -> Vec<u8> {
    let records = [
        record("h1", "Boletim de Faróis Inventados", None),
        record(
            "a1",
            "Lanternas do sul",
            Some(data(*b"773", &[(b'w', "(XX-Ficticia)h1"), (b'g', "v. 1")])),
        ),
        record(
            "a2",
            "Sinais de neblina",
            Some(data(*b"773", &[(b'w', "h1"), (b'g', "v. 2")])),
        ),
        record(
            "a3",
            "Torres de pedra",
            Some(data(*b"773", &[(b't', "Anais de Marinha Fictícia")])),
        ),
    ];
    let mut file = Vec::new();
    for record in records {
        record.write_iso2709(&mut file).unwrap();
    }
    file
}

fn indexed(store: &ElzevirStore, index: &TantivyIndex) {
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(64).unwrap(),
    };
    index_pending(store, store, index, &options).unwrap();
}

/// The Instances the staff finds for the address `parameters`.
fn found(index: &TantivyIndex, parameters: &[(&str, &str)]) -> BTreeSet<i64> {
    let pairs: Vec<(String, String)> = parameters
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let rows = Rows::from_pairs(&pairs, true);
    let advanced = if rows.is_box() { None } else { rows.query() };
    let query = SearchQuery {
        text: if advanced.is_some() {
            ""
        } else {
            &rows.first.text
        },
        rows: advanced.as_ref(),
        filters: &[],
        years: None,
        sort: None,
        acquired: None,
    };
    index
        .search(&query, SearchScope::Staff, 0, 50)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance.0)
        .collect()
}

#[test]
fn parts_are_found_by_their_hosts_and_follow_a_host_s_new_title() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(catalog().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 4);
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    indexed(&store, &index);
    // Instance numbers follow the file.
    let host = "1";
    let set = |ids: &[i64]| ids.iter().copied().collect::<BTreeSet<i64>>();
    assert_eq!(found(&index, &[("q", host), ("in", "host")]), set(&[2, 3]));
    assert_eq!(
        found(&index, &[("q", "faróis inventados"), ("in", "host-item")]),
        set(&[2, 3])
    );
    assert_eq!(
        found(&index, &[("q", "marinha"), ("in", "host-item")]),
        set(&[4])
    );
    // The search box finds the host by its title and its parts by theirs.
    assert_eq!(
        found(&index, &[("q", "faróis inventados")]),
        set(&[1, 2, 3])
    );
    // A new title for the host reaches its parts once the indexer runs.
    let view = store.instance(InstanceId(1)).unwrap().unwrap();
    let command = CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
        instance: InstanceId(1),
        row_version: view.version,
        changes: vec![InstanceChange::Title("Gazeta das Luzes".to_owned())],
    }));
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
    indexed(&store, &index);
    assert_eq!(
        found(&index, &[("q", "gazeta luzes"), ("in", "host-item")]),
        set(&[2, 3])
    );
    assert!(found(&index, &[("q", "faróis inventados"), ("in", "host-item")]).is_empty());
}
