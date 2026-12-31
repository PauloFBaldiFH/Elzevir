// SPDX-License-Identifier: GPL-3.0-or-later
//! The public and the staff note of an Item, and its parts: brought by the import from `952$z`, `$x` and `$3`,
//! kept as `bf:note` statements of the Item, written back by the export, replaced by an
//! import that replaces Items, and read from the source records by the migration for
//! Items stored before, and changed by a list change (docs/specs/catalog/item-batches.md,
//! items 19 to 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, PropertyEdit, PropertyStatements};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_list::{ItemListChange, ItemResult, ListColumn, ListSet};
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::matching::{ItemAction, Matching};
use elzevir_domain::catalog::{ItemId, MatchRule};
use elzevir_domain::item_note::NoteEdit;
use elzevir_domain::pieces::{PIECES_PROPERTY, Piece, parts_with};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// One `952`: its barcode, call number and note subfields.
type ItemField<'a> = (&'a str, &'a str, &'a [(u8, &'a str)]);

/// A fictional record whose `952`s carry the given barcode, call number and notes.
fn record(items: &[ItemField<'_>]) -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9600301".to_vec(),
        },
        data(*b"245", &[(b'a', "Livro fictício das notas")]),
        data(*b"999", &[(b'c', "9600301")]),
    ];
    for (barcode, call_number, notes) in items {
        let mut subfields = vec![
            (b'a', "FICB"),
            (b'b', "FICB"),
            (b'o', *call_number),
            (b'p', *barcode),
            (b'y', "FICL"),
        ];
        subfields.extend_from_slice(notes);
        fields.push(data(*b"952", &subfields));
    }
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A store with the fictional branch and item type of [`record`].
fn ready(path: &Path) -> ElzevirStore {
    let store = open(path);
    for (table, code) in [(CodeTable::Branch, "FICB"), (CodeTable::ItemType, "FICL")] {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.to_owned(),
                    code: code.to_owned(),
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    store
}

fn import(store: &ElzevirStore, file: &[u8], matching: Option<Matching>) {
    let mut options = ImportOptions {
        origin: Some("test-koha".into()),
        matching,
        ..ImportOptions::default()
    };
    if matching.is_some() {
        options.reviewed = store
            .readers()
            .preview_import(file, options.clone())
            .unwrap()
            .scopes
            .into_iter()
            .map(|(_, scope)| scope)
            .collect();
    }
    let report = import_marc21(file, store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert!(
        report.item_failures.is_empty(),
        "{:?}",
        report.item_failures
    );
}

/// `(barcode, label, note type)` of every Item note statement, in Item and statement order.
fn stored_notes(store: &ElzevirStore) -> Vec<(String, String, Option<String>)> {
    store
        .readers()
        .read(|c| {
            let mut query = c.prepare(
                "SELECT i.barcode, s.label, t.literal FROM statements s
                 JOIN items i ON i.id = s.subject_id
                 JOIN ontology_names p ON p.id = s.property AND p.name = 'note'
                 LEFT JOIN statements t ON t.parent = s.id
                 WHERE s.subject_kind = 4 ORDER BY i.id, s.position",
            )?;
            query
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect()
        })
        .unwrap()
}

/// `(barcode, $z, $x)` of every `952` of the exported catalog.
fn exported_notes(store: &ElzevirStore) -> Vec<(String, Option<String>, Option<String>)> {
    let mut out = Vec::new();
    export_marc21(store, &mut out, &ExportOptions::default()).unwrap();
    let raw = RecordRef::parse(&out, &Limits::default()).unwrap();
    Record::from_ref(&raw)
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data { tag, subfields, .. } if tag.as_bytes() == b"952" => {
                let value = |code| {
                    subfields
                        .iter()
                        .find(|subfield| subfield.code == code)
                        .map(|subfield| String::from_utf8(subfield.value.clone()).unwrap())
                };
                Some((value(b'p').unwrap(), value(b'z'), value(b'x')))
            }
            _ => None,
        })
        .collect()
}

fn text(value: &str) -> String {
    value.to_owned()
}

const NOTED: &[(u8, &str)] = &[(b'z', "Autografado"), (b'x', "Doação de 2025")];

#[test]
fn the_import_keeps_both_notes_as_statements_of_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(
        &store,
        &record(&[("FICT-N1", "869 F1", NOTED), ("FICT-N2", "869 F2", &[])]),
        None,
    );
    assert_eq!(
        stored_notes(&store),
        [
            (text("FICT-N1"), text("Autografado"), None),
            (
                text("FICT-N1"),
                text("Doação de 2025"),
                Some(text("internal"))
            ),
        ]
    );
    assert_eq!(
        exported_notes(&store),
        [
            (
                text("FICT-N1"),
                Some(text("Autografado")),
                Some(text("Doação de 2025"))
            ),
            (text("FICT-N2"), None, None),
        ]
    );
}

#[test]
fn replacing_items_sets_the_notes_brought_and_keeps_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(
        &store,
        &record(&[("FICT-N1", "869 F1", NOTED), ("FICT-N2", "869 F2", &[])]),
        None,
    );
    let matching = Matching {
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    import(
        &store,
        &record(&[
            ("FICT-N1", "869 F1a", &[(b'z', "Dedicatória do autor")]),
            ("FICT-N2", "869 F2a", &[(b'x', "Capa solta")]),
        ]),
        Some(matching),
    );
    // The changed call numbers make the export write each `952` from the store, so the
    // notes it writes are the stored ones.
    assert_eq!(
        exported_notes(&store),
        [
            (
                text("FICT-N1"),
                Some(text("Dedicatória do autor")),
                Some(text("Doação de 2025"))
            ),
            (text("FICT-N2"), None, Some(text("Capa solta"))),
        ]
    );
}

#[test]
fn the_migration_reads_the_notes_of_items_stored_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(
        &store,
        &record(&[
            ("FICT-N1", "869 F1", NOTED),
            ("FICT-N2", "869 F2", &[(b'z', "Exemplar de consulta")]),
        ]),
        None,
    );
    let expected = stored_notes(&store);
    assert_eq!(expected.len(), 3);
    drop(store);
    // The first Item lost its notes; the note changed on the second one stays as it is.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "DELETE FROM statements WHERE subject_kind = 4
               AND subject_id = (SELECT id FROM items WHERE barcode = 'FICT-N1');
             UPDATE statements SET label = 'Só a da equipe'
               WHERE subject_kind = 4
                 AND subject_id = (SELECT id FROM items WHERE barcode = 'FICT-N2');
             DROP TABLE serial_alerts; ALTER TABLE subscriptions DROP COLUMN offers_alerts; ALTER TABLE subscriptions DROP COLUMN manual_history; ALTER TABLE subscriptions DROP COLUMN staff_issue_count; ALTER TABLE subscriptions DROP COLUMN opac_issue_count;
             ALTER TABLE subscription_history DROP COLUMN start_date; ALTER TABLE subscription_history DROP COLUMN end_date; ALTER TABLE subscription_history DROP COLUMN staff_note; ALTER TABLE subscription_history DROP COLUMN public_note;
             DROP TRIGGER appearance_carousel_list_deleted; ALTER TABLE appearance DROP COLUMN carousel_model; ALTER TABLE appearance DROP COLUMN carousel_list_id; ALTER TABLE appearance DROP COLUMN carousel_count; ALTER TABLE appearance DROP COLUMN carousel_moves; DROP TRIGGER cover_index_added; DROP TRIGGER cover_index_removed; DROP TRIGGER cover_index_moved; DROP TRIGGER cover_index_link_added; DROP TRIGGER cover_index_link_removed; DROP TRIGGER cover_index_link_changed; DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees;
             ALTER TABLE serial_issues DROP COLUMN claims; ALTER TABLE serial_issues DROP COLUMN claimed_on; DELETE FROM staff_permissions WHERE permission = 'claim_issues'; DELETE FROM staff_profile_permissions WHERE permission = 'claim_issues';
             ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors;
             DROP TRIGGER koha_active_hold_ended;
             PRAGMA user_version = 156;",
        )
        .unwrap();
    let store = open(dir.path());
    assert_eq!(
        stored_notes(&store),
        [
            (text("FICT-N1"), text("Autografado"), None),
            (
                text("FICT-N1"),
                text("Doação de 2025"),
                Some(text("internal"))
            ),
            (text("FICT-N2"), text("Só a da equipe"), None),
        ]
    );
}

/// `(label, note type)` of the notes of the Items, in order.
fn labels(store: &ElzevirStore) -> Vec<(String, Option<String>)> {
    (stored_notes(store).into_iter())
        .map(|(_, label, kind)| (label, kind))
        .collect()
}

/// The parts come from `952$3` and go back to it; the migration that brought them reads them
/// for the Items stored before it, and gives back no note the library took off since.
#[test]
fn the_parts_of_an_item_come_from_koha_and_go_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    let subfields: &[(u8, &str)] = &[(b'z', "Autografado"), (b'3', "2 discos e 1 livreto")];
    import(&store, &record(&[("FICT-N1", "869 F1", subfields)]), None);
    let parts = (
        text("2 discos e 1 livreto"),
        Some(text("accompanying material")),
    );
    assert_eq!(labels(&store), [(text("Autografado"), None), parts.clone()]);
    let exported = |store: &ElzevirStore| {
        let mut out = Vec::new();
        export_marc21(store, &mut out, &ExportOptions::default()).unwrap();
        let raw = RecordRef::parse(&out, &Limits::default()).unwrap();
        (Record::from_ref(&raw).fields.into_iter())
            .filter_map(|field| match field {
                Field::Data { tag, subfields, .. } if tag.as_bytes() == b"952" => Some(subfields),
                _ => None,
            })
            .flatten()
            .filter(|subfield| subfield.code == b'3')
            .map(|subfield| String::from_utf8(subfield.value).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(exported(&store), ["2 discos e 1 livreto"]);
    drop(store);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("DELETE FROM statements WHERE subject_kind = 4; PRAGMA user_version = 472;")
        .unwrap();
    let store = open(dir.path());
    assert_eq!(labels(&store), [parts]);
    // Written from the store now, for the public note is gone.
    assert_eq!(exported(&store), ["2 discos e 1 livreto"]);
}

/// The Items with these barcodes, in that order.
fn items(store: &ElzevirStore, barcodes: &[&str]) -> Vec<ItemId> {
    barcodes
        .iter()
        .map(|barcode| {
            store
                .readers()
                .read(|c| {
                    c.query_row(
                        "SELECT id FROM items WHERE barcode = ?1",
                        [barcode],
                        |row| row.get(0),
                    )
                })
                .map(ItemId)
                .unwrap()
        })
        .collect()
}

/// What a list change did to each Item.
fn batch(store: &ElzevirStore, items: &[ItemId], set: Vec<ListSet>) -> Vec<ItemResult> {
    let moment = "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    let change = ItemListChange::new(items.to_vec(), set, moment).unwrap();
    let output = store
        .submit(WriteCommand::Catalog(CatalogCommand::ChangeItemList(
            Box::new(change),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(CatalogOutput::ItemListChanged(outcomes)) = output else {
        panic!("not a list change: {output:?}");
    };
    outcomes.into_iter().map(|outcome| outcome.result).collect()
}

fn changed(columns: &[ListColumn]) -> ItemResult {
    ItemResult::Changed {
        columns: columns.to_vec(),
        circulation: elzevir_app::item_status::ItemStatusChanged::default(),
        returned: false,
    }
}

#[test]
fn a_list_change_sets_clears_and_adds_to_the_notes() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(
        &store,
        &record(&[
            ("FICT-N1", "869 F1", NOTED),
            ("FICT-N2", "869 F2", &[]),
            ("FICT-N3", "869 F3", &[(b'z', "0")]),
        ]),
        None,
    );
    let listed = items(&store, &["FICT-N1", "FICT-N2", "FICT-N3"]);
    // "Add to the end" leaves a missing note and a note "0" as they are, as Koha's
    // regular expression does; "Clear" of a missing note changes nothing.
    assert_eq!(
        batch(
            &store,
            &listed,
            vec![
                ListSet::PublicNote(NoteEdit::Append("pelo autor".to_owned())),
                ListSet::StaffNote(NoteEdit::Clear),
            ],
        ),
        [
            changed(&[ListColumn::PublicNote, ListColumn::StaffNote]),
            ItemResult::Unchanged,
            ItemResult::Unchanged,
        ]
    );
    assert_eq!(
        stored_notes(&store),
        [
            (text("FICT-N1"), text("Autografado pelo autor"), None),
            (text("FICT-N3"), text("0"), None),
        ]
    );
    assert_eq!(
        batch(
            &store,
            &listed,
            vec![ListSet::StaffNote(NoteEdit::Set(
                "Conferir lombada".to_owned()
            ))],
        ),
        [
            changed(&[ListColumn::StaffNote]),
            changed(&[ListColumn::StaffNote]),
            changed(&[ListColumn::StaffNote]),
        ]
    );
    let staff = Some(text("Conferir lombada"));
    assert_eq!(
        exported_notes(&store),
        [
            (
                text("FICT-N1"),
                Some(text("Autografado pelo autor")),
                staff.clone()
            ),
            (text("FICT-N2"), None, staff.clone()),
            (text("FICT-N3"), Some(text("0")), staff),
        ]
    );
}

/// The pieces of a kit go out as its `$3` and come back without becoming a note; a note of the
/// library's own goes out in their place (docs/specs/circulation/kits.md, item 4).
#[test]
fn a_kit_without_a_note_exports_its_pieces_and_takes_them_back_as_pieces() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(&store, &record(&[("FICT-N1", "869 F1", &[])]), None);
    let pieces = [Piece {
        name: text("cartas"),
        count: 24,
    }];
    let (item, row_version) = store
        .readers()
        .read(|c| {
            c.query_row("SELECT id, row_version FROM items", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        })
        .unwrap();
    let edit = PropertyEdit {
        subject: EntityRef {
            entity: EntityKind::Item,
            id: item,
        },
        row_version,
        changes: vec![PropertyStatements {
            property: PIECES_PROPERTY.to_owned(),
            statements: parts_with(&[], &pieces),
        }],
    };
    store
        .submit(WriteCommand::Catalog(CatalogCommand::EditStatements(
            Box::new(edit),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let exported = || {
        let mut out = Vec::new();
        export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    };
    assert!(exported().contains("\u{1f}324 cartas"), "{}", exported());
    let matching = Matching {
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    let back = |parts: &str| {
        let notes = [(b'3', parts)];
        import(
            &store,
            &record(&[("FICT-N1", "869 F1", &notes)]),
            Some(matching),
        );
    };
    back("24 cartas");
    assert!(stored_notes(&store).is_empty());
    back("Caixa azul");
    assert_eq!(stored_notes(&store).len(), 1);
    assert!(exported().contains("\u{1f}3Caixa azul"), "{}", exported());
    let kit = store.item_pieces(ItemId(item)).unwrap().unwrap();
    assert_eq!(kit.pieces(), pieces);
}
