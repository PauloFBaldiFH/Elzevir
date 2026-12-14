// SPDX-License-Identifier: GPL-3.0-or-later
//! The summary holdings of a journal's subscriptions in the staff's MARC21 exports
//! (docs/specs/serials/history-and-alerts.md, item 32): one `852` and one `866` per
//! subscription with a received list, linked by `$8`; none in UNIMARC or in the public
//! reading of the record. The RDF export gives each its own `bf:Item`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::export::{RecordFormat, export_record, export_selection, marc_record};
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf, read_turtle, records_from};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput,
    Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId, SublocationId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_marc::{Field, Limits, Record, RecordRef};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const LIBRARIAN: StaffId = StaffId(1);
const JOURNAL: InstanceId = InstanceId(10);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Bairro');
         INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Hemeroteca');
         INSERT INTO works (id, title) VALUES (1, 'Revista ficticia');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Revista ficticia');",
    )
    .unwrap();
    (dir, store, db)
}

/// A monthly subscription of the journal at `branch`, with its history's lists and notes.
fn subscribe(
    store: &ElzevirStore,
    db: &rusqlite::Connection,
    branch: i64,
    shelved: bool,
    history: (&str, &str, &str),
) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance: JOURNAL,
        branch: BranchId(branch),
        sublocation: shelved.then_some(SublocationId(1)),
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: shelved.then(|| "050 R454".to_owned()),
            note: None,
            staff_note: None,
        },
        history: HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    let SubscriptionOutput::Saved { id, .. } =
        Subscriptions::change(store, LIBRARIAN, command).unwrap()
    else {
        panic!("no subscription");
    };
    set_history(db, id, history);
    id
}

/// The history's received list, public note and staff note, as the history form keeps
/// them.
fn set_history(db: &rusqlite::Connection, id: SubscriptionId, history: (&str, &str, &str)) {
    let (received, public_note, staff_note) = history;
    db.execute(
        "INSERT INTO subscription_history (subscription_id, received, public_note, staff_note)
         VALUES (?4, ?1, nullif(?2, ''), nullif(?3, ''))
         ON CONFLICT (subscription_id) DO UPDATE SET received = ?1,
             public_note = nullif(?2, ''), staff_note = nullif(?3, '')",
        rusqlite::params![received, public_note, staff_note, id.0],
    )
    .unwrap();
}

/// The `852` and `866` fields of `record`, as tag, indicators and subfields.
fn holdings(record: &Record) -> Vec<String> {
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data {
                tag,
                indicators,
                subfields,
            } if matches!(tag.as_bytes(), b"852" | b"866") => {
                let mut line = format!(
                    "{} {}",
                    String::from_utf8_lossy(tag.as_bytes()),
                    String::from_utf8_lossy(indicators)
                );
                for subfield in subfields {
                    line.push_str(" $");
                    line.push(char::from(subfield.code));
                    line.push_str(&String::from_utf8_lossy(&subfield.value));
                }
                Some(line)
            }
            _ => None,
        })
        .collect()
}

fn exported(store: &ElzevirStore, format: RecordFormat) -> Vec<u8> {
    export_record(store, JOURNAL, format, &Limits::default())
        .unwrap()
        .unwrap()
}

fn read(bytes: &[u8]) -> Record {
    Record::from_ref(&RecordRef::parse(bytes, &Limits::default()).unwrap())
}

#[test]
fn each_subscription_with_a_received_list_exports_a_linked_pair() {
    let (_dir, store, db) = institution();
    subscribe(
        &store,
        &db,
        1,
        true,
        ("No. 1-No. 12", "Falta o No. 3", "Doacao"),
    );
    // Nothing received yet: no pair.
    subscribe(&store, &db, 2, false, ("", "", ""));
    subscribe(&store, &db, 2, false, ("v. 1", "", ""));
    let expected = [
        "852    $81 $bCentral $cHemeroteca $h050 R454",
        "852    $82 $bBairro",
        "866  0 $81.1 $aNo. 1-No. 12 $zFalta o No. 3 $xDoacao",
        "866  0 $82.1 $av. 1",
    ];
    assert_eq!(
        holdings(&read(&exported(&store, RecordFormat::Marc21))),
        expected
    );
    let xml = String::from_utf8(exported(&store, RecordFormat::MarcXml)).unwrap();
    assert!(
        xml.contains(r#"<datafield tag="866" ind1=" " ind2="0">"#),
        "{xml}"
    );
    assert!(xml.contains("No. 1-No. 12"), "{xml}");
    let selection =
        export_selection(&store, &[JOURNAL], RecordFormat::Marc21, &Limits::default()).unwrap();
    assert_eq!(holdings(&read(&selection.bytes)), expected);
}

#[test]
fn unimarc_and_the_public_reading_carry_no_holdings() {
    let (_dir, store, db) = institution();
    subscribe(&store, &db, 1, true, ("No. 1", "", "So para a equipe"));
    let unimarc = exported(&store, RecordFormat::Unimarc);
    assert_eq!(holdings(&read(&unimarc)), Vec::<String>::new());
    // OAI-PMH, citations and OPAC lists read the record this way: no staff note.
    let public = marc_record(&store, JOURNAL, &Limits::default())
        .unwrap()
        .unwrap();
    assert_eq!(holdings(&public), Vec::<String>::new());
}

#[test]
fn a_subscription_with_nothing_received_leaves_the_bytes_as_they_were() {
    let (_dir, store, db) = institution();
    let id = subscribe(&store, &db, 1, true, ("  ", "Nota", "Nota"));
    let blank = exported(&store, RecordFormat::Marc21);
    assert_eq!(holdings(&read(&blank)), Vec::<String>::new());
    set_history(&db, id, ("No. 1", "", ""));
    assert_ne!(exported(&store, RecordFormat::Marc21), blank);
    set_history(&db, id, ("", "", ""));
    assert_eq!(exported(&store, RecordFormat::Marc21), blank);
}

#[test]
fn the_rdf_export_gives_each_summary_an_item_that_is_not_read_back() {
    let (_dir, store, db) = institution();
    let base = IriBase::new("https://biblioteca.example/bf");
    let turtle = || {
        export_rdf(&store, JOURNAL, RdfFormat::Turtle, &base)
            .unwrap()
            .unwrap()
    };
    let id = subscribe(&store, &db, 1, true, ("", "", ""));
    let without = turtle();
    assert!(!without.contains("/holdings>"), "{without}");
    set_history(&db, id, ("No. 1-No. 12", "Falta o No. 3", "Doacao"));
    let with = turtle();
    let item = format!(
        "<https://biblioteca.example/bf/subscriptions/{}/holdings>",
        id.0
    );
    assert!(with.contains(&format!("bf:hasItem {item}")), "{with}");
    for text in [
        "bf:heldBy <https://biblioteca.example/bf/organizations/1>",
        "rdfs:label \"Hemeroteca\"",
        "rdfs:label \"050 R454\"",
        "rdfs:label \"No. 1-No. 12\"",
        "rdfs:label \"Falta o No. 3\"",
        "bf:noteType \"internal\"",
    ] {
        assert!(with.contains(text), "{text} in {with}");
    }
    let xml = export_rdf(&store, JOURNAL, RdfFormat::RdfXml, &base)
        .unwrap()
        .unwrap();
    assert!(xml.contains("No. 1-No. 12"), "{xml}");
    assert_eq!(
        records_from(&read_turtle(&with).unwrap(), &base),
        records_from(&read_turtle(&without).unwrap(), &base)
    );
}
