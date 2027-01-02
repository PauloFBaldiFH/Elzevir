// SPDX-License-Identifier: GPL-3.0-or-later
//! An authority unlinked from a Work of the 200 imported records: the MARC export loses
//! its heading, the main entry goes with the `245` first indicator, and search follows
//! (docs/specs/catalog/authorities.md, items 20 to 26).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_unlink::{AuthorityUnlink, LinkedAuthority, UnlinkedWork};
use elzevir_app::catalog::{CatalogOutput, CatalogReader};
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId, WorkId};
use elzevir_marc::{Limits, MarcReader};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;

use common::imported;

/// The raw fields of the exported record with this tag.
fn fields(store: &ElzevirStore, instance: InstanceId, tag: &str) -> Vec<String> {
    let bytes = export_record(store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let record = reader.next_record().unwrap().unwrap();
    record
        .fields()
        .filter(|field| field.tag().to_string() == tag)
        .map(|field| String::from_utf8_lossy(field.raw()).into_owned())
        .collect()
}

type Candidate = (InstanceId, WorkId, AgentId, SubjectId, String);

/// An Instance, its Work's main agent and one of its topical subjects, in a Work with no
/// Hub, whose record has a `100` and a `245` that is an added entry.
fn record(store: &ElzevirStore) -> Candidate {
    let candidates: Vec<Candidate> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT i.id, i.work_id, k.agent_id, s.id, s.heading FROM instances i
                 JOIN works w ON w.id = i.work_id AND w.hub_id IS NULL
                 JOIN contributions k ON k.work_id = i.work_id AND k.is_primary = 1
                 JOIN work_subjects ws ON ws.work_id = i.work_id
                 JOIN subjects s ON s.id = ws.subject_id AND s.kind = 1
                 ORDER BY i.id",
            )?;
            statement
                .query_map([], |row| {
                    Ok((
                        InstanceId(row.get(0)?),
                        WorkId(row.get(1)?),
                        AgentId(row.get(2)?),
                        SubjectId(row.get(3)?),
                        row.get(4)?,
                    ))
                })?
                .collect()
        })
        .unwrap();
    candidates
        .into_iter()
        .find(|(instance, ..)| {
            fields(store, *instance, "100").len() == 1
                && fields(store, *instance, "240").is_empty()
                && fields(store, *instance, "245")
                    .first()
                    .is_some_and(|field| field.starts_with('1'))
        })
        .unwrap()
}

fn unlink(store: &ElzevirStore, authority: LinkedAuthority, work: WorkId) {
    let shown = store.unlinking(authority, &[work]).unwrap().unwrap();
    let version = shown.works.first().unwrap().version;
    let output = store
        .apply(
            StaffId(7),
            Edit::Unlink(Box::new(AuthorityUnlink {
                authority,
                works: vec![UnlinkedWork { work, version }],
                editions: Vec::new(),
            })),
        )
        .unwrap();
    assert_eq!(
        output,
        CatalogOutput::AuthorityUnlinked {
            works: vec![work],
            editions: Vec::new()
        }
    );
}

#[test]
fn an_unlinked_authority_leaves_the_exported_record_and_the_index() {
    let (_dir, store) = imported();
    let (instance, work, agent, subject, heading) = record(&store);
    assert!(fields(&store, instance, "240").is_empty());
    let main = ["100", "110", "111"]
        .iter()
        .flat_map(|tag| fields(&store, instance, tag))
        .count();
    assert_eq!(main, 1);
    let shown = store
        .unlinking(LinkedAuthority::Agent(agent), &[work])
        .unwrap()
        .unwrap();
    assert!(shown.works.first().unwrap().main);

    // The subject's 650 goes; the other subjects stay.
    let subjects_before = fields(&store, instance, "650").len();
    assert!(
        fields(&store, instance, "650")
            .iter()
            .any(|field| field.contains(&heading))
    );
    unlink(&store, LinkedAuthority::Subject(subject), work);
    let subjects = fields(&store, instance, "650");
    assert_eq!(subjects.len(), subjects_before - 1);
    assert!(!subjects.iter().any(|field| field.contains(&heading)));

    // The main entry goes, and with it the title as added entry (item 26).
    unlink(&store, LinkedAuthority::Agent(agent), work);
    let main = ["100", "110", "111"]
        .iter()
        .flat_map(|tag| fields(&store, instance, tag))
        .count();
    assert_eq!(main, 0);
    assert!(
        fields(&store, instance, "245")
            .first()
            .unwrap()
            .starts_with('0')
    );

    // Item 22: the Instance was queued again and is found without a main contributor.
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    let title = store.instance(instance).unwrap().unwrap().title;
    let hit = index
        .search(&SearchQuery::words(&title), SearchScope::Staff, 0, 50)
        .unwrap()
        .hits
        .into_iter()
        .find(|hit| hit.instance == instance)
        .unwrap();
    assert_eq!(hit.main_contributor, None);
}
