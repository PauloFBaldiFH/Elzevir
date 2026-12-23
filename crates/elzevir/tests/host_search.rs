// SPDX-License-Identifier: GPL-3.0-or-later
//! A part found by its hosts through the whole loop: import, the outbox, the indexer and
//! the staff and guided public searches, and a host's new title reaching its parts' documents
//! (docs/specs/catalog/parts-and-host.md, item 25).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;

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
    search(index, &rows, SearchScope::Staff)
}

fn search(index: &TantivyIndex, rows: &Rows, scope: SearchScope) -> BTreeSet<i64> {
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
        within: None,
    };
    index
        .search(&query, scope, 0, 50)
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

#[test]
fn guided_discovery_finds_public_parts_by_linked_and_described_host_titles() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    import_marc21(catalog().as_slice(), &store, &ImportOptions::default()).unwrap();
    let store = Arc::new(store);
    let mut index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    index.follow_visibility(Arc::clone(&store) as _);
    indexed(&store, &index);

    let guided = |text| {
        let plan = elzevir_app::discovery::interpret(text).unwrap();
        search(&index, &plan.rows, SearchScope::Public)
    };
    let manual = Rows::from_pairs(
        &[
            ("in".into(), "host-item".into()),
            ("q".into(), "faróis inventados".into()),
        ],
        false,
    );
    let request = "na obra principal “faróis inventados”";
    assert_eq!(
        guided(request),
        search(&index, &manual, SearchScope::Public)
    );
    assert_eq!(guided(request), BTreeSet::from([2, 3]));
    assert_eq!(
        guided(r#"titled "Lanternas" in the host "Faróis""#),
        BTreeSet::from([2])
    );
    assert_eq!(guided(r#"host title "Marinha""#), BTreeSet::from([4]));
    assert!(guided(r#"titled "Torres" except host item "Marinha""#).is_empty());

    let hide = CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
        instance: InstanceId(2),
        row_version: store.instance(InstanceId(2)).unwrap().unwrap().version,
        changes: vec![InstanceChange::OpacHidden(true)],
    }));
    store
        .submit(WriteCommand::Catalog(hide))
        .unwrap()
        .wait()
        .unwrap();
    // The public search must stop finding the part even before reindexing.
    assert_eq!(guided(request), BTreeSet::from([3]));
    indexed(&store, &index);
    assert_eq!(guided(request), BTreeSet::from([3]));
    assert_eq!(
        search(&index, &manual, SearchScope::Staff),
        BTreeSet::from([2, 3])
    );
}
