// SPDX-License-Identifier: GPL-3.0-or-later
//! A Hub whose Works are volumes of a series becomes a `bf:Series`
//! (docs/specs/catalog/series.md, items 7 to 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::{ExportOptions, RecordFormat, export_marc21, export_record};
use elzevir_app::hub_series::{HubToSeries, SeriesHub, SeriesVolume};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_marc::{Field, Limits, MarcReader, Record, RecordRef, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::params;

/// The Hub the import makes of the volumes' shared `240 $aDiary of a wimpy kid`.
const WIMPY_KID: &str = "Diary of a wimpy kid";

/// Three volumes catalogued as Koha has them: each with its own title proper, all with
/// the series title as a uniform title in one language; and one record with no `240`.
fn source() -> Vec<u8> {
    let volumes = [
        (
            "9788576831302",
            "Diário de um banana :",
            "um romance em quadrinhos /",
        ),
        (
            "9788576833932",
            "Diário de um banana :",
            "Rodrick é o cara /",
        ),
        ("9788576834083", "Diário de um banana :", "a gota d'água /"),
    ];
    let mut out = Vec::new();
    for (isbn, title, rest) in volumes {
        record(&[
            data(*b"020", *b"  ", &[(b'a', isbn)]),
            data(*b"100", *b"1 ", &[(b'a', "Kinney, Jeff,"), (b'd', "1971-")]),
            data(
                *b"240",
                *b"10",
                &[(b'a', "Diary of a wimpy kid."), (b'l', "Português")],
            ),
            data(
                *b"245",
                *b"10",
                &[(b'a', title), (b'b', rest), (b'c', "Jeff Kinney.")],
            ),
        ])
        .write_iso2709(&mut out)
        .unwrap();
    }
    record(&[
        data(
            *b"100",
            *b"1 ",
            &[(b'a', "Assis, Machado de,"), (b'd', "1839-1908.")],
        ),
        data(
            *b"245",
            *b"10",
            &[(b'a', "Dom Casmurro /"), (b'c', "Machado de Assis.")],
        ),
    ])
    .write_iso2709(&mut out)
    .unwrap();
    out
}

fn record(fields: &[Field]) -> Record {
    let mut all = vec![Field::Control {
        tag: Tag::new(*b"008"),
        value: b"200101s2008    bl            000 1 por d".to_vec(),
    }];
    all.extend_from_slice(fields);
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: all,
    }
}

fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn imported(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(source().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 4);
    store
}

fn wimpy_kid(store: &ElzevirStore) -> SeriesHub {
    let hub: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM hubs WHERE title = ?1",
                params![WIMPY_KID],
                |row| row.get(0),
            )
        })
        .unwrap();
    store.series_hub(HubId(hub)).unwrap().unwrap()
}

/// The command with the Hub as read and the Works numbered 1, 2, …
fn numbered(hub: &SeriesHub) -> HubToSeries {
    HubToSeries {
        hub: hub.hub,
        version: hub.version,
        title: "Diário de um banana".to_owned(),
        volumes: (1..)
            .zip(&hub.works)
            .map(|(number, work)| SeriesVolume {
                work: work.work,
                version: work.version,
                enumeration: Some(number.to_string()),
            })
            .collect(),
    }
}

fn submit(
    store: &ElzevirStore,
    change: HubToSeries,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store
        .submit(WriteCommand::Catalog(CatalogCommand::HubToSeries(
            Box::new(change),
        )))
        .unwrap()
        .wait()
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

fn instances_of(store: &ElzevirStore, work: WorkId) -> Vec<(InstanceId, i64)> {
    store
        .readers()
        .read(|c| {
            let mut query =
                c.prepare("SELECT id, row_version FROM instances WHERE work_id = ?1 ORDER BY id")?;
            query
                .query_map(params![work.0], |row| {
                    Ok((InstanceId(row.get(0)?), row.get(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap()
}

fn marc(store: &ElzevirStore, instance: InstanceId) -> Record {
    let bytes = export_record(store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    Record::from_ref(&RecordRef::parse(&bytes, &Limits::default()).unwrap())
}

/// `$code` values of every `tag` field of the record.
fn subfields(record: &Record, tag: [u8; 3]) -> Vec<Vec<(char, String)>> {
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data {
                tag: t, subfields, ..
            } if *t.as_bytes() == tag => Some(
                subfields
                    .iter()
                    .map(|s| {
                        (
                            char::from(s.code),
                            String::from_utf8_lossy(&s.value).into_owned(),
                        )
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

#[test]
fn the_volumes_leave_the_hub_and_each_names_the_series_with_its_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let hub = wimpy_kid(&store);
    assert_eq!(hub.works.len(), 3, "the import put the volumes in one Hub");
    let before: Vec<Vec<(InstanceId, i64)>> = hub
        .works
        .iter()
        .map(|work| instances_of(&store, work.work))
        .collect();

    let output = submit(&store, numbered(&hub)).unwrap();
    let WriteOutput::Catalog(CatalogOutput::HubTurnedSeries { hub: gone, works }) = output else {
        panic!("{output:?}");
    };
    assert_eq!(gone, hub.hub);
    assert_eq!(
        works,
        hub.works.iter().map(|work| work.work).collect::<Vec<_>>()
    );
    assert!(store.series_hub(hub.hub).unwrap().is_none());

    for ((number, work), instances) in (1..).zip(&hub.works).zip(&before) {
        let (hub_id, version): (Option<i64>, i64) = store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT hub_id, row_version FROM works WHERE id = ?1",
                    params![work.work.0],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })
            .unwrap();
        assert_eq!(hub_id, None);
        assert_eq!(version, work.version + 1);
        // Every Instance gets a new version, for the OPAC cache and the index.
        let after = instances_of(&store, work.work);
        assert_eq!(after.len(), instances.len());
        for ((instance, old), (same, new)) in instances.iter().zip(&after) {
            assert_eq!(instance, same);
            assert_eq!(*new, old + 1);
        }
        // The record loses the Hub's uniform title and names the series with its number.
        let record = marc(&store, instances[0].0);
        assert!(subfields(&record, *b"240").is_empty(), "{record:?}");
        assert!(subfields(&record, *b"130").is_empty());
        assert_eq!(
            subfields(&record, *b"440"),
            vec![vec![
                ('a', "Diário de um banana".to_owned()),
                ('v', number.to_string()),
            ]]
        );
        assert_eq!(subfields(&record, *b"245").len(), 1);
    }
}

#[test]
fn only_the_records_of_the_volumes_change_in_the_export() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let hub = wimpy_kid(&store);
    let changed: usize = hub
        .works
        .iter()
        .map(|work| instances_of(&store, work.work).len())
        .sum();
    submit(&store, numbered(&hub)).unwrap();

    let mut out = Vec::new();
    let options = ExportOptions {
        batch: NonZeroUsize::new(64).unwrap(),
        ..ExportOptions::default()
    };
    let report = export_marc21(&store, &mut out, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let records = |bytes: &[u8]| {
        let mut reader = MarcReader::new(bytes, Limits::default());
        let mut all = Vec::new();
        while let Some(record) = reader.next_record() {
            all.push(Record::from_ref(&record.unwrap()));
        }
        all
    };
    let source = records(&source());
    let exported = records(&out);
    assert_eq!(source.len(), exported.len());
    let different = source.iter().zip(&exported).filter(|(a, b)| a != b).count();
    assert_eq!(different, changed);
}

#[test]
fn refusals_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let hub = wimpy_kid(&store);

    let mut stale = numbered(&hub);
    stale.version += 1;
    assert!(matches!(
        refusal(submit(&store, stale)),
        CatalogRefusal::Stale { .. }
    ));

    let mut stale_work = numbered(&hub);
    stale_work.volumes[0].version += 1;
    assert!(matches!(
        refusal(submit(&store, stale_work)),
        CatalogRefusal::Stale { .. }
    ));

    let mut missing = numbered(&hub);
    missing.volumes.pop();
    assert_eq!(
        refusal(submit(&store, missing)),
        CatalogRefusal::HubWorksChanged(hub.hub)
    );

    let mut twice = numbered(&hub);
    let first = twice.volumes[0].clone();
    twice.volumes.push(first);
    assert_eq!(
        refusal(submit(&store, twice)),
        CatalogRefusal::HubWorksChanged(hub.hub)
    );

    let mut unknown = numbered(&hub);
    unknown.hub = HubId(i64::MAX);
    assert_eq!(
        refusal(submit(&store, unknown)),
        CatalogRefusal::UnknownHub(HubId(i64::MAX))
    );

    // The last refusal comes after the first Work was already rewritten: the transaction
    // rolls it back.
    let mut late = numbered(&hub);
    late.volumes.last_mut().unwrap().version += 1;
    assert!(matches!(
        refusal(submit(&store, late)),
        CatalogRefusal::Stale { .. }
    ));

    assert_eq!(store.series_hub(hub.hub).unwrap(), Some(hub.clone()));
    let relations: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM statements s JOIN ontology_names p ON p.id = s.property
                 WHERE p.name = 'seriesEnumeration'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(relations, 0);
}
