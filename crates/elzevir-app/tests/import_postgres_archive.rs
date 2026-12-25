// SPDX-License-Identifier: GPL-3.0-or-later
//! Every reader of a text COPY dump reads the same rows from `pg_dump`'s
//! custom archive (ADR 0036, step 5c; spec `universal-import-v4.md`,
//! "`PostgreSQL` custom archive"). `consumers.dump` holds the rows of
//! `native-relational-copy.sql` and `movements-copy.sql`, written by
//! `pg_dump` 17.10.
use elzevir_app::import::independent::{CatalogMember, source_digest};
use elzevir_app::import::postgres::{RecordColumn, inventory};
use elzevir_app::import::{joint_catalog, movements};
use elzevir_app::koha_types::TypeTranslations;
use serde_json::{Value, json};

const ARCHIVE: &[u8] = include_bytes!("data/pgdmp/consumers.dump");
const CATALOG: &str =
    include_str!("../../elzevir-store/tests/data/import-v4/native-relational-copy.sql");
const MOVEMENTS: &str = include_str!("../../elzevir-store/tests/data/import-v4/movements-copy.sql");

/// The text fixture with the schema that `pg_dump` always writes.
fn qualified(text: &str) -> String {
    text.replace("COPY ", "COPY public.")
}

#[test]
fn records_are_read_alike() {
    let column = RecordColumn::parse(br#"{"table":"public.headings","column":"payload"}"#).unwrap();
    let text = column.read(qualified(CATALOG).as_bytes(), 10).unwrap();
    assert_eq!(text.len(), 2);
    assert_eq!(column.read(ARCHIVE, 10).unwrap(), text);
    let missing = RecordColumn::parse(br#"{"table":"public.other","column":"x"}"#).unwrap();
    assert!(missing.read(ARCHIVE, 10).is_err());
}

#[test]
fn descriptions_and_items_are_read_alike() {
    let plan = json!({"copy": {
        "descriptions": {"table": "public.editions", "key": "eid", "xml": "payload"},
        "items": {"table": "public.copies", "key": "cid", "parent": "edition",
            "barcode": "label", "home": "owner", "holding": "location", "policy": "kind"}
    }});
    let read = |source: &[u8]| {
        let digest = source_digest(source);
        let member = CatalogMember::select(Some(digest), Some(plan.to_string().as_bytes()))
            .unwrap()
            .unwrap();
        joint_catalog::project_units(
            source,
            member.binding(),
            "archive",
            TypeTranslations::default(),
        )
        .unwrap()
    };
    let (text, archive) = (read(qualified(CATALOG).as_bytes()), read(ARCHIVE));
    assert_eq!((text.len(), archive.len()), (1, 1));
    assert_eq!(archive[0].record, text[0].record);
    let keys = |unit: &joint_catalog::Unit| {
        let keys = unit.keys.as_ref().unwrap();
        (keys.description.clone(), keys.items.clone())
    };
    assert_eq!(keys(&archive[0]), keys(&text[0]));
}

fn movement_plan(source: &[u8]) -> Value {
    json!({
        "version": 1, "source_sha256": source_digest(source),
        "loan_agency": "desk", "patron_agency": "reader-register", "item_system": "accession",
        "branch": 1, "return_branch": 1, "open_status": "lent", "returned_status": "back",
        "copy": {"table": "public.loans_archive",
            "columns": ["event", "reader", "copy", "state", "checkout", "due", "checkin",
                "renewals", "renewed", "on_site", "private_note"]},
        "columns": ["loan", "patron", "item", "status", "issued", "due", "returned",
            "renewals", "renewed", "on_site", "omit"]
    })
}

#[test]
fn circulation_is_read_alike_and_bound_to_the_whole_archive() {
    let read = |source: &[u8], plan: &Value| {
        let plan = movements::Plan::parse(plan.to_string().as_bytes()).unwrap();
        movements::prepare(source, plan)
    };
    let text = qualified(MOVEMENTS);
    let text = read(text.as_bytes(), &movement_plan(text.as_bytes())).unwrap();
    let plan = movement_plan(ARCHIVE);
    let archive = read(ARCHIVE, &plan).unwrap();
    assert_eq!(archive.rows().len(), 3);
    assert_eq!(archive.rows(), text.rows());
    // The digest covers bytes that hold no row, such as the archive's date.
    let mut changed = ARCHIVE.to_vec();
    changed[17] ^= 1;
    assert_eq!(inventory(&changed[..]).unwrap().tables.len(), 7);
    assert!(read(&changed, &plan).is_err());
}
