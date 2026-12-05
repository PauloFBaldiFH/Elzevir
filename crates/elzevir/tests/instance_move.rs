// SPDX-License-Identifier: GPL-3.0-or-later
//! An Instance moved to another Work on the 200 imported records: the destination Work is
//! found by the dialog's rule, the MARC export and the search follow the Work
//! (docs/specs/catalog/moving.md, items 16, 22 and 24).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogOutput, CatalogReader};
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::instance_move::{EmptiedWork, InstanceMove, Removed, destination};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_marc::{Limits, MarcReader};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;

use common::imported;

/// The raw fields of one exported record with this tag.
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

/// Two Instances, each the only one of its Work, whose Works have different main agents,
/// and a barcode of the second.
fn two_works(store: &ElzevirStore) -> (InstanceId, InstanceId, String) {
    let rows: Vec<(i64, i64, String)> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT i.id, i.work_id, a.heading FROM instances i
                 JOIN contributions k ON k.work_id = i.work_id AND k.is_primary = 1
                 JOIN agents a ON a.id = k.agent_id
                 WHERE (SELECT count(*) FROM instances o WHERE o.work_id = i.work_id) = 1
                   AND EXISTS (SELECT 1 FROM items WHERE instance_id = i.id
                               AND barcode IS NOT NULL)
                 ORDER BY i.id",
            )?;
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    let first = rows.first().unwrap().clone();
    let second = rows.iter().find(|row| row.2 != first.2).unwrap().0;
    let barcode = store
        .items(InstanceId(second))
        .unwrap()
        .into_iter()
        .find_map(|item| item.barcode)
        .unwrap();
    (InstanceId(first.0), InstanceId(second), barcode)
}

/// The subfields of the main entry, whatever kind of agent it names. Indicators are left
/// out: the moved record writes the model's (a `110` in direct order is `2`), where the
/// destination's own record may keep what its source wrote.
fn main_entry(store: &ElzevirStore, instance: InstanceId) -> Vec<String> {
    ["100", "110", "111"]
        .iter()
        .flat_map(|tag| fields(store, instance, tag))
        .map(|field| field.chars().skip(2).collect())
        .collect()
}

fn found(index: &TantivyIndex, text: &str) -> Vec<InstanceId> {
    index
        .search(&SearchQuery::words(text), SearchScope::Staff, 0, 50)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance)
        .collect()
}

#[test]
fn a_moved_instance_exports_and_is_found_under_its_new_work() {
    let (_dir, store) = imported();
    let (moved, other, barcode) = two_works(&store);
    let to = store.instance(other).unwrap().unwrap().work;
    let from = store.instance(moved).unwrap().unwrap().work;

    // The dialog's rule: a Work number, or what names one of its Instances.
    assert_eq!(destination(&store, &store, &barcode).unwrap(), Some(to));
    assert_eq!(
        destination(&store, &store, &format!("bf:Work/{}", to.0)).unwrap(),
        Some(to)
    );
    assert_eq!(
        destination(&store, &store, &other.0.to_string()).unwrap(),
        Some(to)
    );
    assert_eq!(destination(&store, &store, "bf:Work/x").unwrap(), None);
    assert_eq!(destination(&store, &store, "no such code").unwrap(), None);

    let moving = store.moving_instance(moved).unwrap().unwrap();
    assert!(moving.last);
    assert_eq!(moving.from.id, from);
    let title = fields(&store, moved, "245");
    let destination_agent = main_entry(&store, other);
    assert!(!destination_agent.is_empty());
    assert_ne!(main_entry(&store, moved), destination_agent);

    let output = store
        .apply(
            StaffId(7),
            Edit::MoveInstance(InstanceMove {
                instance: moved,
                version: moving.version,
                to,
                emptied: EmptiedWork::Remove,
            }),
        )
        .unwrap();
    assert_eq!(
        output,
        CatalogOutput::InstanceMoved {
            instance: moved,
            from,
            to,
            removed: Removed::Work,
        }
    );
    assert_eq!(store.work_title(from).unwrap(), None::<String>);
    assert!(store.work_title(WorkId(to.0)).unwrap().is_some());

    // Item 22: the destination Work's main entry, the Instance's own title.
    assert_eq!(main_entry(&store, moved), destination_agent);
    assert_eq!(fields(&store, moved, "245"), title);

    // Item 16: the moved Instance was queued again and is found by its new Work's agent.
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    let agent = store
        .moving_instance(other)
        .unwrap()
        .unwrap()
        .from
        .agent
        .unwrap();
    let surname = agent.split(',').next().unwrap();
    assert!(found(&index, surname).contains(&moved), "{surname}");
}
