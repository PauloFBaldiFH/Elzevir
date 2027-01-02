// SPDX-License-Identifier: GPL-3.0-or-later
//! Nothing is left out in silence (record-bin.md, item 5): every table that refers to an
//! entity has a declared destination, and an entity with every column and every property
//! filled comes back row by row.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::instance_move::{EmptiedWork, InstanceMove};
use elzevir_app::record_bin::Restored;
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::EntityKind;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension};

use crate::library::{Library, at};

/// What becomes of the rows of a table that refer to a deleted Hub, Work, Instance or Item.
enum Fate {
    /// In the image: every row comes back equal, and every column is filled in the test.
    Image(&'static str),
    /// Rows of another module that name the entity: they name it again.
    Link(&'static str),
    /// Computed from the rest: equal after the return, with nothing in the image.
    Computed(&'static str),
    /// Not brought back, and why that loses nothing.
    Elsewhere(&'static str),
}

use Fate::{Computed, Elsewhere, Image, Link};

const ITEMS: &str = "(SELECT id FROM items WHERE instance_id = {instance})";

/// The fate of each table. `{items}` stands for the Items of the full record, and the other
/// names for its numbers.
const FATES: &[(&str, Fate)] = &[
    ("hubs", Image("SELECT * FROM hubs WHERE id = {hub}")),
    ("works", Image("SELECT * FROM works WHERE id = {work}")),
    (
        "instances",
        Image("SELECT * FROM instances WHERE id = {instance}"),
    ),
    (
        "items",
        Image("SELECT * FROM items WHERE instance_id = {instance} ORDER BY id"),
    ),
    (
        "contributions",
        Image("SELECT * FROM contributions WHERE work_id = {work} ORDER BY position"),
    ),
    (
        "contribution_identifiers",
        Image("SELECT * FROM contribution_identifiers WHERE work_id = {work} ORDER BY 2, 3"),
    ),
    (
        "work_languages",
        Image("SELECT * FROM work_languages WHERE work_id = {work} ORDER BY position"),
    ),
    (
        "work_relations",
        Image("SELECT * FROM work_relations WHERE work_id = {work} ORDER BY position"),
    ),
    (
        "work_subjects",
        Image("SELECT * FROM work_subjects WHERE work_id = {work} ORDER BY position"),
    ),
    (
        "subject_identifiers",
        Image("SELECT * FROM subject_identifiers WHERE work_id = {work} ORDER BY 2, 3"),
    ),
    (
        "instance_identifiers",
        Image("SELECT * FROM instance_identifiers WHERE instance_id = {instance} ORDER BY 2"),
    ),
    (
        "instance_contributions",
        Image("SELECT * FROM instance_contributions WHERE instance_id = {instance} ORDER BY 2"),
    ),
    (
        "instance_contribution_identifiers",
        Image(
            "SELECT * FROM instance_contribution_identifiers
             WHERE instance_id = {instance} ORDER BY 2, 3",
        ),
    ),
    (
        "instance_places",
        Image("SELECT * FROM instance_places WHERE instance_id = {instance} ORDER BY 2"),
    ),
    (
        "instance_place_identifiers",
        Image(
            "SELECT * FROM instance_place_identifiers
             WHERE instance_id = {instance} ORDER BY 2, 3",
        ),
    ),
    (
        "instance_notes",
        Image("SELECT * FROM instance_notes WHERE instance_id = {instance} ORDER BY 2"),
    ),
    (
        "note_visibility",
        Image("SELECT * FROM note_visibility WHERE instance_id = {instance} ORDER BY 2"),
    ),
    // The number of a row is the store's own; where it hangs is the path.
    (
        "statements",
        Image(
            "WITH RECURSIVE tree (id, path) AS (
                 SELECT id, printf('%d.%d/%04d', subject_kind, subject_id, position)
                 FROM statements
                 WHERE (subject_kind = 1 AND subject_id = {hub})
                    OR (subject_kind = 2 AND subject_id = {work})
                    OR (subject_kind = 3 AND subject_id = {instance})
                    OR (subject_kind = 4 AND subject_id IN {items})
                 UNION ALL
                 SELECT s.id, t.path || printf('/%04d', s.position)
                 FROM statements s JOIN tree t ON s.parent = t.id)
             SELECT t.path, s.subject_kind, s.subject_id, s.position, s.property, s.literal,
                    s.language, s.concept, s.entity_kind, s.entity_id, s.iri, s.class, s.label
             FROM tree t JOIN statements s ON s.id = t.id ORDER BY t.path",
        ),
    ),
    (
        "entity_classes",
        Image(
            "SELECT * FROM entity_classes
             WHERE (subject_kind = 1 AND subject_id = {hub})
                OR (subject_kind = 2 AND subject_id = {work})
                OR (subject_kind = 3 AND subject_id = {instance})
                OR (subject_kind = 4 AND subject_id IN {items})
             ORDER BY subject_kind, subject_id, position",
        ),
    ),
    (
        "match_keys",
        Image("SELECT * FROM match_keys WHERE instance_id = {instance} ORDER BY 1, 2"),
    ),
    (
        "instance_origins",
        Image("SELECT * FROM instance_origins WHERE instance_id = {instance} ORDER BY 2"),
    ),
    (
        "import_identities",
        Image("SELECT * FROM import_identities WHERE instance_id = {instance}"),
    ),
    // The import is compared by what it says: the store deletes the row of one that ended
    // when its last source row goes, and writes it again.
    (
        "import_source_rows",
        Image(
            "SELECT r.origin, r.system, r.external_id, r.instance_id, r.row_sha256, r.preserved,
                    a.batch, a.selection, a.kind, a.origin AS named, a.member_sha256,
                    a.recipe_sha256, a.engine, a.staff_id, a.started_at, a.ended_at
             FROM import_source_rows r JOIN import_activities a ON a.id = r.activity_id
             WHERE r.instance_id = {instance}",
        ),
    ),
    (
        "source_records",
        Image("SELECT * FROM source_records WHERE instance_id = {instance}"),
    ),
    (
        "original_records",
        Image("SELECT * FROM original_records WHERE instance_id = {instance}"),
    ),
    (
        "covers",
        Image("SELECT * FROM covers WHERE instance_id = {instance} ORDER BY position"),
    ),
    (
        "cover_links",
        Image("SELECT * FROM cover_links WHERE instance_id = {instance}"),
    ),
    (
        "cover_lookups",
        Image("SELECT * FROM cover_lookups WHERE instance_id = {instance}"),
    ),
    (
        "cover_searches",
        Image("SELECT * FROM cover_searches WHERE instance_id = {instance}"),
    ),
    (
        "saved_list_families",
        Image(
            "SELECT * FROM saved_list_families WHERE head IN ('h{hub}', 'w{work}') ORDER BY 1, 2",
        ),
    ),
    (
        "record_list_entries",
        Image("SELECT * FROM record_list_entries WHERE instance_id = {instance}"),
    ),
    (
        "course_entries",
        Image(
            "SELECT * FROM course_entries WHERE instance_id = {instance} OR work_id = {work}
             ORDER BY id",
        ),
    ),
    (
        "item_issues",
        Image("SELECT * FROM item_issues WHERE item_id IN {items} ORDER BY item_id"),
    ),
    (
        "item_origins",
        Image("SELECT * FROM item_origins WHERE item_id IN {items}"),
    ),
    (
        "items_in_passing",
        Image("SELECT * FROM items_in_passing WHERE item_id IN {items}"),
    ),
    (
        "course_item_rules",
        Image("SELECT * FROM course_item_rules WHERE item_id IN {items} ORDER BY item_id"),
    ),
    (
        "item_temporary_places",
        Image("SELECT * FROM item_temporary_places WHERE item_id IN {items} ORDER BY id"),
    ),
    (
        "label_batch_entries",
        Image("SELECT * FROM label_batch_entries WHERE item_id IN {items} ORDER BY position"),
    ),
    (
        "serial_items",
        Image("SELECT * FROM serial_items WHERE item_id IN {items}"),
    ),
    (
        "order_line_items",
        Image("SELECT * FROM order_line_items WHERE item_id IN {items} ORDER BY item_id"),
    ),
    (
        "item_sources",
        Image("SELECT * FROM item_sources WHERE item_id IN {items} ORDER BY item_id"),
    ),
    (
        "gift_titles",
        Link("SELECT * FROM gift_titles WHERE instance_id = {instance}"),
    ),
    (
        "online_titles",
        Link("SELECT * FROM online_titles WHERE instance_id = {instance}"),
    ),
    (
        "order_lines",
        Link("SELECT * FROM order_lines WHERE instance_id = {instance}"),
    ),
    (
        "suggestions",
        Link("SELECT * FROM suggestions WHERE instance_id = {instance}"),
    ),
    (
        "control_numbers",
        Computed("SELECT * FROM control_numbers WHERE instance_id = {instance}"),
    ),
    (
        "host_keys",
        Computed("SELECT * FROM host_keys WHERE part_id = {instance} ORDER BY 2, 3"),
    ),
    (
        "part_keys",
        Computed("SELECT * FROM part_keys WHERE host_id = {instance} ORDER BY 2, 3"),
    ),
    (
        "work_link_keys",
        Computed("SELECT * FROM work_link_keys WHERE owner_id = {work} ORDER BY 2, 3"),
    ),
    (
        "instance_link_keys",
        Computed("SELECT * FROM instance_link_keys WHERE owner_id = {instance} ORDER BY 2, 3"),
    ),
    (
        "instance_hosts",
        Elsewhere("a record with a host in the catalog is not deleted"),
    ),
    (
        "instance_parts",
        Elsewhere("a record with parts in the catalog is not deleted"),
    ),
    (
        "subscriptions",
        Elsewhere("a record with a subscription is not deleted"),
    ),
    (
        "repo_deposits",
        Elsewhere("a record with a deposit is not deleted"),
    ),
    ("loans", Elsewhere("an Item on loan is not deleted")),
    (
        "holds",
        Elsewhere("an Item with holds is not deleted, and a record's are cancelled for good"),
    ),
    (
        "loan_notes",
        Elsewhere("what a patron said of an ended loan, which goes with the Item"),
    ),
    (
        "record_reports",
        Elsewhere("what the public said of the record, which goes with it"),
    ),
    (
        "hold_requests",
        Elsewhere("a request ends with its holds, and a Work with editions is not deleted"),
    ),
    (
        "hold_request_exclusions",
        Elsewhere("an edition the patron does not want, which goes with the request"),
    ),
    ("ended_holds", Elsewhere("history, which keeps the number")),
    (
        "bookings",
        Elsewhere("an Item with a booking is not deleted (bookings.md, item 9a)"),
    ),
    (
        "ended_bookings",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "kit_items",
        Elsewhere("neither a kit nor an Item kept in one is deleted (kits.md, item 20)"),
    ),
    (
        "booking_items",
        Elsewhere(
            "an Item that comes back is for booking as its policy says (bookings.md, item 9a)",
        ),
    ),
    (
        "article_copies",
        Elsewhere(
            "an open request keeps the record, and an ended one keeps its title \
             (article-copies.md, item 24)",
        ),
    ),
    (
        "rotation_items",
        Elsewhere(
            "an Item that leaves its rotation does not come back to it (rotation.md, item 18)",
        ),
    ),
    (
        "returned_loans",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "item_last_borrowers",
        Elsewhere("names of patrons, which an image never holds, and which go with the Item"),
    ),
    (
        "loan_renewals",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "return_claims",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "offline_lines",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "desk_exceptions",
        Elsewhere("history, which keeps the number"),
    ),
    ("local_uses", Elsewhere("history, which keeps the number")),
    ("transfers", Elsewhere("history, which keeps the number")),
    (
        "interlibrary_arrivals",
        Elsewhere(
            "the loan of a partner, whose record leaves by its request and comes back as any other",
        ),
    ),
    (
        "interlibrary_sendings",
        Elsewhere("the loan to a partner, whose book is not deleted while it is away"),
    ),
    (
        "shipment_items",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "items_not_found",
        Elsewhere("a note of the shelf the Item was not on, which ends with it"),
    ),
    (
        "missing_pieces",
        Elsewhere("what the last count of a kit missed, which keeps the number (kits.md, item 13)"),
    ),
    (
        "inventory_readings",
        Elsewhere("history, which keeps the number"),
    ),
    (
        "account_lines",
        Elsewhere("the patron's account, which keeps the number"),
    ),
    (
        "notice_items",
        Elsewhere("notices already sent, which keep the number"),
    ),
    (
        "capture_confirmations",
        Elsewhere("history, which keeps the numbers"),
    ),
    (
        "audit_entities",
        Elsewhere("the audit log, which keeps the numbers"),
    ),
    (
        "instance_datestamps",
        Elsewhere("the date of the last change, which is that of the return"),
    ),
    (
        "availability_changes",
        Elsewhere("records waiting for the index, emptied by it"),
    ),
    (
        "quality_misses",
        Computed("SELECT * FROM quality_misses WHERE instance_id = {instance}"),
    ),
    (
        "online_open_instances",
        Elsewhere("what the search was told can be read online, told again within the hour"),
    ),
    (
        "instances_to_catalog",
        Elsewhere("the cataloger's list, which a record back from the bin does not enter"),
    ),
    (
        "designation_changes",
        Elsewhere("titles whose holds the command assigns again, emptied when it ends"),
    ),
    (
        "opac_copy_changes",
        Elsewhere("records waiting for the index, emptied by it"),
    ),
    (
        "lone_work_changes",
        Elsewhere("Works the command touched, emptied when it ends"),
    ),
    (
        "opac_record_changes",
        Elsewhere("records losing an Item in the command, emptied when it ends"),
    ),
    (
        "oai_set_records",
        Elsewhere("the sets it was in, read again from the search of each (oai-pmh.md, item 11c)"),
    ),
    (
        "authority_nodes",
        Elsewhere("its subject is an authority, not an entity"),
    ),
    (
        "subject_variants",
        Elsewhere("its subject is an authority, not an entity"),
    ),
    (
        "subject_search_terms",
        Elsewhere("its subject is an authority, not an entity"),
    ),
    (
        "subject_own_identifiers",
        Elsewhere("its subject is an authority, not an entity"),
    ),
    (
        "subject_notes",
        Elsewhere("its subject is an authority, not an entity"),
    ),
    ("deleted_instances", Elsewhere("the bin itself")),
    ("deleted_items", Elsewhere("the bin itself")),
    ("deleted_instance_files", Elsewhere("the bin itself")),
    (
        "record_merges",
        Elsewhere("which record went into which, by number (record-merge.md, item 13)"),
    ),
    (
        "record_batch_rows",
        Elsewhere(
            "what a batch did to the record, by the number of the batch (record-batches.md, item 22)",
        ),
    ),
    (
        "kept_call_numbers",
        Elsewhere(
            "the number the library keeps, by the Item's own number, until the Item goes for good (call-number.md, section 44)",
        ),
    ),
    (
        "spine_labels",
        Elsewhere(
            "the label to replace, by the Item's own number, until the Item goes for good (call-number.md, section 46)",
        ),
    ),
    (
        "call_batch_rows",
        Elsewhere(
            "what a batch did to the Item's call number, by the number of the batch (call-number.md, section 43)",
        ),
    ),
    (
        "import_batch_rows",
        Elsewhere(
            "what an import did to it, by the number of the import (undoing-an-import.md, item 7)",
        ),
    ),
    (
        "records_apart",
        Elsewhere("what was told of its number, which waits for it (record-merge.md, item 48)"),
    ),
    (
        "authority_merge_works",
        Elsewhere("what a merge of authorities changed in it (authority-merge.md, item 58)"),
    ),
    (
        "authority_merge_instances",
        Elsewhere("what a merge of authorities changed in it (authority-merge.md, item 58)"),
    ),
    (
        "last_saves",
        Elsewhere("the last save, which a deleted block no longer has (undo.md, item 4)"),
    ),
    (
        "instance_form_templates",
        Elsewhere(
            "the form chosen for it, a reminder of the screen (record-templates.md, item 1c)",
        ),
    ),
];

/// The columns that do not come back equal, and why.
const VARIES: &[(&str, &str, &str)] = &[
    ("hubs", "row_version", "goes up: see `versions`"),
    ("works", "row_version", "goes up: see `versions`"),
    ("instances", "row_version", "goes up: see `versions`"),
    ("items", "row_version", "goes up: see `versions`"),
    (
        "covers",
        "id",
        "the store's own number, which nothing names",
    ),
    (
        "label_batch_entries",
        "id",
        "the store's own number, which nothing names",
    ),
    (
        "item_temporary_places",
        "id",
        "the store's own number, which nothing names",
    ),
    (
        "item_temporary_places",
        "in_search",
        "the search is told again of what came back",
    ),
    (
        "record_list_entries",
        "id",
        "the store's own number, which nothing names",
    ),
    (
        "record_list_entries",
        "added_by",
        "a patron, whose data an image never holds",
    ),
    (
        "order_lines",
        "deleted_instance_id",
        "filled only while the record is in the bin",
    ),
];

pub(crate) fn strings(connection: &Connection, sql: &str) -> Vec<String> {
    connection
        .prepare(sql)
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Every table of the schema that refers to an entity: by a foreign key, or by a column with
/// the name of one.
fn referring(connection: &Connection) -> BTreeSet<String> {
    strings(
        connection,
        "SELECT DISTINCT t.name FROM sqlite_schema t
         WHERE t.type = 'table' AND (
             t.name IN ('hubs', 'works', 'instances', 'items')
             OR EXISTS (SELECT 1 FROM pragma_foreign_key_list(t.name) f
                        WHERE f.\"table\" IN ('hubs', 'works', 'instances', 'items'))
             OR EXISTS (SELECT 1 FROM pragma_table_info(t.name) c
                        WHERE c.name IN ('subject_id', 'entity_id', 'head')
                           OR c.name GLOB '*hub_id' OR c.name GLOB '*work_id'
                           OR c.name GLOB '*instance_id' OR c.name GLOB '*item_id'
                           OR c.name IN ('kept_id', 'absorbed_id')))",
    )
    .into_iter()
    .collect()
}

#[test]
fn every_table_that_refers_to_an_entity_has_a_fate() {
    let library = Library::new();
    let declared: BTreeSet<String> = FATES.iter().map(|(table, _)| (*table).to_owned()).collect();
    assert_eq!(declared.len(), FATES.len(), "a table is declared twice");
    assert_eq!(
        referring(&library.connection()),
        declared,
        "a table refers to a Hub, Work, Instance or Item and this test does not say what \
         becomes of its rows when the entity is deleted and restored: put them in the image \
         (`elzevir_app::entity_image`), or declare here why they stay out"
    );
    for (table, fate) in FATES {
        if let Elsewhere(why) = fate {
            assert!(!why.is_empty(), "{table}");
        }
    }
}

pub(crate) type Rows = Vec<BTreeMap<String, Value>>;

/// The rows of every table that comes back, without the columns of [`VARIES`].
pub(crate) fn snapshot(library: &Library) -> BTreeMap<&'static str, Rows> {
    let connection = library.connection();
    FATES
        .iter()
        .filter_map(|(table, fate)| match fate {
            Image(sql) | Link(sql) | Computed(sql) => Some((*table, *sql)),
            Elsewhere(_) => None,
        })
        .map(|(table, sql)| {
            let sql = library.numbered(&sql.replace("{items}", ITEMS));
            let mut query = connection
                .prepare(&sql)
                .unwrap_or_else(|error| panic!("{table}: {error}"));
            let columns: Vec<String> = query.column_names().map(ToOwned::to_owned).collect();
            let rows = query
                .query_map([], |row| {
                    columns
                        .iter()
                        .enumerate()
                        .filter(|(_, column)| {
                            !VARIES
                                .iter()
                                .any(|(of, name, _)| *of == table && name == column)
                        })
                        .map(|(at, column)| Ok((column.clone(), row.get(at)?)))
                        .collect()
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (table, rows)
        })
        .collect()
}

/// Whether a value says something the database does not put there by itself.
fn filled(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Integer(number) => *number != 0,
        Value::Real(number) => *number != 0.0,
        Value::Text(text) => !text.is_empty() && text != "[]",
        Value::Blob(bytes) => !bytes.is_empty(),
    }
}

/// Every column of every image table is filled in some row, so that one the image forgets
/// comes back different.
fn assert_filled(rows: &BTreeMap<&'static str, Rows>) {
    let empty: Vec<String> = FATES
        .iter()
        .filter_map(|(table, fate)| match fate {
            Image(_) => Some((table, true)),
            Link(_) | Computed(_) => Some((table, false)),
            Elsewhere(_) => None,
        })
        .flat_map(|(table, every_column)| {
            let rows = &rows[table];
            let Some(first) = rows.first() else {
                return vec![(*table).to_owned()];
            };
            first
                .keys()
                .filter(|column| {
                    every_column && !rows.iter().any(|row| filled(&row[column.as_str()]))
                })
                .map(|column| format!("{table}.{column}"))
                .collect()
        })
        .collect();
    assert_eq!(
        empty,
        Vec::<String>::new(),
        "the full record leaves these empty: fill them in `full_record.sql`"
    );
}

/// The version of each entity of the full record that is in the catalog.
fn versions(library: &Library) -> BTreeMap<&'static str, i64> {
    let connection = library.connection();
    [
        ("hub", "SELECT row_version FROM hubs WHERE id = {hub}"),
        ("work", "SELECT row_version FROM works WHERE id = {work}"),
        (
            "instance",
            "SELECT row_version FROM instances WHERE id = {instance}",
        ),
        ("item", "SELECT row_version FROM items WHERE id = {item}"),
        ("plain", "SELECT row_version FROM items WHERE id = {plain}"),
    ]
    .into_iter()
    .filter_map(|(entity, sql)| {
        connection
            .query_row(&library.numbered(sql), [], |row| row.get(0))
            .optional()
            .unwrap()
            .map(|version| (entity, version))
    })
    .collect()
}

/// A page or form read before the deletion never passes for the current one.
fn assert_newer(
    after: &BTreeMap<&'static str, i64>,
    before: &BTreeMap<&'static str, i64>,
    entities: &[&str],
) {
    for entity in entities {
        assert!(after[entity] > before[entity], "{entity}");
    }
}

pub(crate) fn assert_same(
    after: &BTreeMap<&'static str, Rows>,
    before: &BTreeMap<&'static str, Rows>,
) {
    for (table, rows) in before {
        assert_eq!(&after[table], rows, "{table}");
    }
}

#[test]
fn a_record_with_everything_filled_comes_back_row_by_row() {
    let library = Library::new();
    let full = library.full;
    let before = snapshot(&library);
    let read = versions(&library);
    assert_filled(&before);

    library.delete_full();
    let gone = snapshot(&library);
    for table in ["works", "instances", "items", "covers", "statements"] {
        assert!(
            gone[table].len() < before[table].len(),
            "{table} kept its rows"
        );
    }

    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(
        restored,
        Restored {
            hubs: Vec::new(),
            works: vec![WorkId(full.work)],
            instances: vec![InstanceId(full.instance)],
            records: Vec::new(),
            items: vec![ItemId(full.item), ItemId(full.plain)],
            unfit: Vec::new(),
        }
    );
    assert_same(&snapshot(&library), &before);
    assert_newer(
        &versions(&library),
        &read,
        &["work", "instance", "item", "plain"],
    );
    // It left the bin, with its files.
    for table in [
        "deleted_hubs",
        "deleted_works",
        "deleted_instances",
        "deleted_items",
        "deleted_instance_files",
    ] {
        assert_eq!(
            library.number_of(&format!("SELECT count(*) FROM {table}")),
            0,
            "{table}"
        );
    }
}

/// The acceptance of `W3-02`, from the block's own deletion: the same number, the same
/// authorities, the same place in the family.
#[test]
fn a_block_deleted_with_its_family_comes_back_row_by_row() {
    let library = Library::new();
    let full = library.full;
    // The subscription and the order line keep the record, and stay in its place.
    library.write(
        "DELETE FROM serial_items; DELETE FROM subscriptions;
         UPDATE order_lines SET status = 'cancelled';",
    );
    let before = snapshot(&library);
    let read = versions(&library);
    let instance = at(EntityKind::Instance, full.instance);
    let preview = library.store.deletion_preview(instance).unwrap().unwrap();
    assert_eq!(preview.obstacles, []);
    assert_eq!((preview.items, preview.emptied.len()), (2, 2));
    library
        .run(CatalogCommand::DeleteBlock(BlockDeletion {
            block: instance,
            read: preview.read,
            with_items: true,
            emptied: Some(EmptiedAbove::Hub),
        }))
        .unwrap();
    assert!(snapshot(&library)["hubs"].is_empty());

    let restored = library.restore(instance);
    assert_eq!(restored.hubs, [HubId(full.hub)]);
    assert_eq!(restored.unfit, []);
    assert_same(&snapshot(&library), &before);
    assert_newer(
        &versions(&library),
        &read,
        &["hub", "work", "instance", "item", "plain"],
    );
}

#[test]
fn a_work_emptied_by_a_move_comes_back_with_its_hub() {
    let library = Library::new();
    let full = library.full;
    let before = snapshot(&library);
    let read = versions(&library);
    let version = library.number_of(&format!(
        "SELECT row_version FROM instances WHERE id = {}",
        full.instance
    ));
    library
        .run(CatalogCommand::MoveInstance(InstanceMove {
            instance: InstanceId(full.instance),
            version,
            to: WorkId(full.other_work),
            emptied: EmptiedWork::Remove,
        }))
        .unwrap();
    assert!(snapshot(&library)["hubs"].is_empty());

    let restored = library.restore(at(EntityKind::Work, full.work));
    assert_eq!(
        restored,
        Restored {
            hubs: vec![HubId(full.hub)],
            works: vec![WorkId(full.work)],
            ..Restored::default()
        }
    );
    let after = snapshot(&library);
    assert_newer(&versions(&library), &read, &["hub", "work"]);
    for table in [
        "hubs",
        "works",
        "contributions",
        "contribution_identifiers",
        "work_languages",
        "work_relations",
        "work_subjects",
        "subject_identifiers",
        "statements",
        "entity_classes",
        "saved_list_families",
    ] {
        assert_eq!(after[table], before[table], "{table}");
    }
    // The Instance stays where the move put it.
    assert_eq!(
        library.number_of(&format!(
            "SELECT work_id FROM instances WHERE id = {}",
            full.instance
        )),
        full.other_work
    );
}

#[test]
fn an_item_deleted_alone_comes_back_alone() {
    let library = Library::new();
    let full = library.full;
    let before = snapshot(&library);
    let read = versions(&library);
    library.delete(&[full.item]);
    let without = versions(&library);
    let restored = library.restore(at(EntityKind::Item, full.item));
    assert_eq!(
        restored,
        Restored {
            records: vec![InstanceId(full.instance)],
            items: vec![ItemId(full.item)],
            ..Restored::default()
        }
    );
    let after = snapshot(&library);
    for table in [
        "items",
        "item_issues",
        "item_origins",
        "items_in_passing",
        "course_item_rules",
        "item_temporary_places",
        "label_batch_entries",
        "serial_items",
        "order_line_items",
        "item_sources",
        "statements",
        "entity_classes",
    ] {
        assert_eq!(after[table], before[table], "{table}");
    }
    let back = versions(&library);
    assert_newer(&back, &read, &["item"]);
    // What the record shows changed twice: the Item went, and came back.
    assert!(without["instance"] > read["instance"]);
    assert!(back["instance"] > without["instance"]);
}
