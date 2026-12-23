// SPDX-License-Identifier: GPL-3.0-or-later
//! The reads behind the OPAC family canvas: a Hub's public members, and a family with
//! only some of its Works (docs/specs/opac/search-and-record.md, item 21).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::listing::{CatalogListing, FamilyHead};
use elzevir_app::opac_rules::OpacSight;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::params;

/// Three volumes that share `240 $aDiary of a wimpy kid`, so the import makes one Hub.
fn source() -> Vec<u8> {
    let mut out = Vec::new();
    for title in [
        "um romance em quadrinhos",
        "Rodrick é o cara",
        "a gota d'água",
    ] {
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields: vec![
                Field::Control {
                    tag: Tag::new(*b"008"),
                    value: b"200101s2008    bl            000 1 por d".to_vec(),
                },
                data(*b"100", &[(b'a', "Kinney, Jeff,")]),
                data(
                    *b"240",
                    &[(b'a', "Diary of a wimpy kid."), (b'l', "Português")],
                ),
                data(*b"245", &[(b'a', "Diário de um banana :"), (b'b', title)]),
            ],
        }
        .write_iso2709(&mut out)
        .unwrap();
    }
    out
}

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"10",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// The store, its Hub, and the Hub's Works with their Instance, in listing order.
fn imported(dir: &tempfile::TempDir) -> (ElzevirStore, HubId, Vec<(WorkId, InstanceId)>) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    import_marc21(source().as_slice(), &store, &ImportOptions::default()).unwrap();
    let (hub, members) = store
        .readers()
        .read(|c| {
            let hub: i64 = c.query_row("SELECT id FROM hubs", [], |row| row.get(0))?;
            let mut statement = c.prepare(
                "SELECT works.id, instances.id FROM works
                 JOIN instances ON instances.work_id = works.id
                 WHERE works.hub_id = ?1 ORDER BY works.id",
            )?;
            let members = statement
                .query_map(params![hub], |row| {
                    Ok((WorkId(row.get(0)?), InstanceId(row.get(1)?)))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok::<_, rusqlite::Error>((HubId(hub), members))
        })
        .unwrap();
    assert_eq!(members.len(), 3);
    (store, hub, members)
}

fn hide(store: &ElzevirStore, instance: InstanceId) {
    let version = store.instance(instance).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version: version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

#[test]
fn the_members_seen_leave_out_hidden_instances_but_keep_their_work() {
    let dir = tempfile::tempdir().unwrap();
    let (store, hub, members) = imported(&dir);
    hide(&store, members[1].1);
    let read = store.members_seen(hub, OpacSight::Public).unwrap();
    assert_eq!(
        read,
        vec![
            (members[0].0, vec![members[0].1]),
            (members[1].0, Vec::new()),
            (members[2].0, vec![members[2].1]),
        ]
    );
    assert!(
        store
            .members_seen(HubId(999), OpacSight::Public)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_family_with_some_works_reads_only_those() {
    let dir = tempfile::tempdir().unwrap();
    let (store, hub, members) = imported(&dir);
    let chosen = [members[2].0, members[0].0];
    let family = store
        .family_with(FamilyHead::Hub(hub), &chosen)
        .unwrap()
        .unwrap();
    assert_eq!(family.hub_title.as_deref(), Some("Diary of a wimpy kid"));
    // In listing order, whatever order they were asked in.
    let works: Vec<WorkId> = family.works.iter().map(|work| work.id).collect();
    assert_eq!(works, vec![members[0].0, members[2].0]);
    assert_eq!(family.works[1].instances[0].id, members[2].1);
    // The whole family reads the same Works as before.
    let whole = store.families(&[FamilyHead::Hub(hub)]).unwrap();
    assert_eq!(whole[0].works.len(), 3);
    assert!(
        store
            .family_with(FamilyHead::Hub(HubId(999)), &chosen)
            .unwrap()
            .is_none()
    );
}
