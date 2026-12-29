// SPDX-License-Identifier: GPL-3.0-or-later
//! The summary holdings of a journal's subscriptions in the staff's MARC21 exports
//! (docs/specs/serials/history-and-alerts.md, item 32): one `852` and one `866` per
//! subscription with a received list, linked by `$8`; none in UNIMARC or in the public
//! reading of the record. The RDF export gives each its own `bf:Item`. An imported pair
//! attaches to the subscription of its branch, and a round trip through an empty library
//! gives the same fields.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::export::{
    ExportOptions, RecordFormat, export_marc21, export_record, export_selection, marc_record,
};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::matching::{Matching, OnMatch};
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf, read_turtle, records_from};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput,
    Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId, MatchRule, SublocationId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};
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
    subscribe_to(store, db, JOURNAL, branch, shelved, history)
}

/// [`subscribe`] to `instance`.
fn subscribe_to(
    store: &ElzevirStore,
    db: &rusqlite::Connection,
    instance: InstanceId,
    branch: i64,
    shelved: bool,
    history: (&str, &str, &str),
) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance,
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

/// An issue lost after it arrived is no longer declared (receiving.md, item 9.6; audit of
/// rules, ACQ-8), unless staff keep the list by hand.
#[test]
fn an_issue_lost_since_leaves_the_exported_list() {
    let (_dir, store, db) = institution();
    let id = subscribe(&store, &db, 1, false, ("No. 0; No. 1; No. 2", "", ""));
    db.execute_batch(
        "UPDATE serial_issues SET number = 'No. 1', status = 'arrived';
         INSERT INTO serial_issues (subscription_id, status, value_x, value_y, value_z, number)
             SELECT id, 'missing_lost', 2, 0, 0, 'No. 2' FROM subscriptions;",
    )
    .unwrap();
    let list = || holdings(&read(&exported(&store, RecordFormat::Marc21)));
    assert_eq!(
        list(),
        ["852    $81 $bCentral", "866  0 $81.1 $aNo. 0; No. 1"]
    );
    let history = store.subscription_history(id).unwrap().unwrap();
    assert_eq!(history.held, "No. 0; No. 1");
    // The list the history form edits is the one kept.
    assert_eq!(history.lists.received, "No. 0; No. 1; No. 2");
    db.execute("UPDATE subscriptions SET manual_history = 1", [])
        .unwrap();
    assert_eq!(list()[1], "866  0 $81.1 $aNo. 0; No. 1; No. 2");
    // Nothing of the list is here: there is no pair.
    db.execute_batch(
        "UPDATE subscriptions SET manual_history = 0;
         UPDATE subscription_history SET received = 'No. 2';",
    )
    .unwrap();
    assert!(list().is_empty());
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

#[test]
fn a_round_trip_through_an_empty_library_gives_the_same_fields() {
    let (_dir, store, db) = institution();
    subscribe(
        &store,
        &db,
        1,
        true,
        ("No. 1-No. 12", "Falta o No. 3", "Doacao"),
    );
    subscribe(&store, &db, 2, false, ("v. 1", "", ""));
    let first = exported(&store, RecordFormat::Marc21);
    assert_eq!(holdings(&read(&first)).len(), 4);
    let empty_dir = tempfile::tempdir().unwrap();
    let empty = ElzevirStore::open(
        &empty_dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(first.as_slice(), &empty, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
    let mut again = Vec::new();
    export_marc21(&empty, &mut again, &ExportOptions::default()).unwrap();
    // No subscription took the pairs, so the record keeps them as its own.
    assert_eq!(read(&again).fields, read(&first).fields);
}

const ISSN: &str = "0317-8471";

/// Records from one known source, which a replacement requires.
fn origin() -> ImportOptions {
    ImportOptions {
        origin: Some("fictional-library".into()),
        ..ImportOptions::default()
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

/// The journal's record with `holdings` after its title.
fn journal_record(holdings: Vec<Field>) -> Vec<u8> {
    let mut fields = vec![
        data(*b"022", *b"  ", &[(b'a', ISSN)]),
        data(*b"245", *b"00", &[(b'a', "Revista importada")]),
    ];
    fields.extend(holdings);
    let mut bytes = Vec::new();
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut bytes)
    .unwrap();
    bytes
}

/// Imports `file`, replacing the record it matches by ISSN after a reviewed preview.
fn import_replacing(store: &ElzevirStore, file: &[u8]) {
    let mut options = ImportOptions {
        matching: Some(Matching {
            on_match: OnMatch::Replace,
            ..Matching::new(MatchRule::Issn)
        }),
        ..origin()
    };
    options.reviewed = store
        .readers()
        .preview_import(file, options.clone())
        .unwrap()
        .scopes
        .into_iter()
        .map(|(_, scope)| scope)
        .collect();
    let report = import_marc21(file, store, &options).unwrap();
    assert_eq!(report.replaced, 1, "{report:?}");
}

fn history_of(
    db: &rusqlite::Connection,
    id: SubscriptionId,
) -> (String, Option<String>, Option<String>) {
    db.query_row(
        "SELECT received, public_note, staff_note FROM subscription_history
         WHERE subscription_id = ?1",
        [id.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .unwrap()
}

#[test]
fn an_imported_pair_attaches_to_the_subscription_of_its_branch() {
    let (_dir, store, db) = institution();
    import_marc21(journal_record(Vec::new()).as_slice(), &store, &origin()).unwrap();
    let journal = InstanceId(
        db.query_row("SELECT max(id) FROM instances", [], |row| row.get(0))
            .unwrap(),
    );
    let central = subscribe_to(&store, &db, journal, 1, true, ("No. 1", "", ""));
    let bairro = subscribe_to(&store, &db, journal, 2, false, ("v. 1", "", ""));
    db.execute(
        "UPDATE subscriptions SET manual_history = 1 WHERE id = ?1",
        [central.0],
    )
    .unwrap();
    import_replacing(
        &store,
        &journal_record(vec![
            data(
                *b"852",
                *b"  ",
                &[
                    (b'8', "1"),
                    (b'b', "Central"),
                    (b'c', "Hemeroteca"),
                    (b'h', "050 R454"),
                ],
            ),
            data(*b"852", *b"  ", &[(b'8', "2"), (b'b', "Bairro")]),
            // No subscription at this branch: the record keeps the pair.
            data(*b"852", *b"  ", &[(b'8', "3"), (b'b', "Anexo")]),
            data(
                *b"866",
                *b" 0",
                &[
                    (b'8', "1.1"),
                    (b'a', "No. 1-No. 5"),
                    (b'z', "Falta o No. 3"),
                    (b'x', "Doacao"),
                ],
            ),
            data(*b"866", *b" 0", &[(b'8', "2.1"), (b'a', "v. 1-v. 2")]),
            data(*b"866", *b" 0", &[(b'8', "3.1"), (b'a', "No. 9")]),
        ]),
    );
    assert_eq!(
        history_of(&db, central),
        (
            "No. 1-No. 5".to_owned(),
            Some("Falta o No. 3".to_owned()),
            Some("Doacao".to_owned())
        )
    );
    // Manual history off: receiving keeps the list.
    assert_eq!(history_of(&db, bairro), ("v. 1".to_owned(), None, None));
    let record = read(
        &export_record(&store, journal, RecordFormat::Marc21, &Limits::default())
            .unwrap()
            .unwrap(),
    );
    assert_eq!(
        holdings(&record),
        [
            "852    $83 $bAnexo",
            "852    $84 $bCentral $cHemeroteca $h050 R454",
            "852    $85 $bBairro",
            "866  0 $83.1 $aNo. 9",
            "866  0 $84.1 $aNo. 1-No. 5 $zFalta o No. 3 $xDoacao",
            "866  0 $85.1 $av. 1",
        ]
    );
    // Importing the export again changes nothing: the pairs attach once more.
    let bytes = export_record(&store, journal, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    import_replacing(&store, &bytes);
    let again = read(
        &export_record(&store, journal, RecordFormat::Marc21, &Limits::default())
            .unwrap()
            .unwrap(),
    );
    assert_eq!(holdings(&again), holdings(&record));
}
