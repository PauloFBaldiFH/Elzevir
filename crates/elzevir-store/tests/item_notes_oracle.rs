// SPDX-License-Identifier: GPL-3.0-or-later
//! The batch change of Item notes against Koha's, recorded on the oracle
//! (docs/specs/catalog/item-batches.md, item 21, part a3): the same fictional records,
//! exported by Koha with their Items, are imported here; each scenario's change of the
//! public and the staff note is applied to its Items, and the Items changed and the notes
//! they end with must be Koha's. The recording comes from
//! `tools/koha-parity/item_batch_notes.pl`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marcxml};
use elzevir_app::item_list::{ItemListChange, ItemResult, ListSet};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::item_note::NoteEdit;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const RECORDING: &str = include_str!("data/koha-item-notes-oracle.tsv");

/// The Item whose public note Koha holds as an empty text, which the import leaves out.
const EMPTY_NOTE: &str = "FICT-L03";

/// One scenario of the recording.
#[derive(Default)]
struct Scenario {
    name: String,
    /// Each note's change: Koha's column, `set`, `clear` or `append`, and the text.
    changes: Vec<(String, String, String)>,
    /// Each Item: barcode, whether Koha counted it modified, and its public and staff
    /// note after.
    items: Vec<(String, bool, [Option<String>; 2])>,
    /// How many columns Koha counted as modified, over every Item.
    modified_fields: usize,
}

/// A recorded note: `\N` is NULL and `\n` a line break.
fn note(text: &str) -> Option<String> {
    (text != "\\N").then(|| text.replace("\\n", "\n"))
}

/// The scenario named `name`.
fn named<'a>(scenarios: &'a mut [Scenario], name: &str) -> &'a mut Scenario {
    scenarios
        .iter_mut()
        .find(|scenario| scenario.name == name)
        .unwrap()
}

/// The records as Koha exported them, and the scenarios in recording order.
fn recording() -> (String, Vec<Scenario>) {
    let mut records = String::from(r#"<collection xmlns="http://www.loc.gov/MARC21/slim">"#);
    let mut scenarios: Vec<Scenario> = Vec::new();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["marcxml", record] => records.push_str(record.trim()),
            ["change", name, column, kind, text] => {
                if !scenarios.iter().any(|scenario| scenario.name == *name) {
                    scenarios.push(Scenario {
                        name: (*name).to_owned(),
                        ..Scenario::default()
                    });
                }
                named(&mut scenarios, name).changes.push((
                    (*column).to_owned(),
                    (*kind).to_owned(),
                    (*text).to_owned(),
                ));
            }
            ["item", name, barcode, modified, public, staff] => {
                named(&mut scenarios, name).items.push((
                    (*barcode).to_owned(),
                    *modified == "1",
                    [note(public), note(staff)],
                ));
            }
            ["result", name, fields, errors] => {
                assert_eq!(*errors, "0", "Koha refused an Item in {name}");
                named(&mut scenarios, name).modified_fields = fields.parse().unwrap();
            }
            _ => panic!("unexpected line {line}"),
        }
    }
    records.push_str("</collection>");
    (records, scenarios)
}

fn run(store: &ElzevirStore, command: CatalogCommand) -> CatalogOutput {
    let output = store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(output) = output else {
        panic!("unexpected output {output:?}");
    };
    output
}

/// A store holding Koha's fictional records, their codes named as Koha wrote them.
fn imported(dir: &tempfile::TempDir, records: &str) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code) in [(CodeTable::Branch, "FICA"), (CodeTable::ItemType, "FICL")] {
        run(
            &store,
            CatalogCommand::NameCodes(vec![NamedCode {
                table,
                name: code.to_owned(),
                code: code.to_owned(),
            }]),
        );
    }
    let report = import_marcxml(records.as_bytes(), &store, &ImportOptions::default()).unwrap();
    assert!(
        report.failures.is_empty() && report.item_failures.is_empty(),
        "{report:?}"
    );
    assert_eq!((report.imported, report.items), (3, 11));
    store
}

/// The Item with `barcode`.
fn item(store: &ElzevirStore, barcode: &str) -> ItemId {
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
}

/// The public and the staff note of `barcode`: the first untyped note and the first
/// "internal" one.
fn stored(store: &ElzevirStore, barcode: &str) -> [Option<String>; 2] {
    let first = |typed: &str| -> Option<String> {
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT s.label FROM statements s
                     JOIN items i ON i.id = s.subject_id AND s.subject_kind = 4
                     JOIN ontology_names p ON p.id = s.property AND p.name = 'note'
                     LEFT JOIN statements t ON t.parent = s.id
                     WHERE i.barcode = ?1 AND coalesce(t.literal, '') = ?2
                     ORDER BY s.position LIMIT 1",
                    [barcode, typed],
                    |row| row.get(0),
                )
                .or_else(|error| match error {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    other => Err(other),
                })
            })
            .unwrap()
    };
    [first(""), first("internal")]
}

/// Koha's change of one note as the list change makes it.
fn set((column, kind, text): &(String, String, String)) -> ListSet {
    let edit = match kind.as_str() {
        "set" => NoteEdit::Set(text.clone()),
        "clear" => NoteEdit::Clear,
        "append" => NoteEdit::Append(text.clone()),
        other => panic!("unexpected change {other}"),
    };
    match column.as_str() {
        "itemnotes" => ListSet::PublicNote(edit),
        "itemnotes_nonpublic" => ListSet::StaffNote(edit),
        other => panic!("unexpected column {other}"),
    }
}

/// A note as the Elzevir keeps it: trimmed, and none when nothing is left.
fn kept(note: Option<&str>) -> Option<String> {
    note.map(str::trim)
        .filter(|note| !note.is_empty())
        .map(str::to_owned)
}

#[test]
fn the_notes_change_as_koha_changes_them() {
    let (records, scenarios) = recording();
    assert_eq!(scenarios.len(), 3);
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir, &records);
    let moment: jiff::Zoned = "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    for scenario in &scenarios {
        let name = &scenario.name;
        let items = scenario
            .items
            .iter()
            .map(|(barcode, ..)| item(&store, barcode))
            .collect();
        let change = ItemListChange::new(
            items,
            scenario.changes.iter().map(set).collect(),
            moment.clone(),
        )
        .unwrap();
        let CatalogOutput::ItemListChanged(outcomes) =
            run(&store, CatalogCommand::ChangeItemList(Box::new(change)))
        else {
            panic!("{name}: not a list change");
        };
        let mut columns_changed = 0;
        for (barcode, modified, after) in &scenario.items {
            // Each note ends as Koha's, but trimmed: Koha keeps the line break after the
            // added text (item-batches.md, section 5).
            assert_eq!(
                stored(&store, barcode),
                [kept(after[0].as_deref()), kept(after[1].as_deref())],
                "{name}: {barcode}"
            );
            let outcome = outcomes.iter().find(|outcome| outcome.label == *barcode);
            let changed = match outcome.map(|outcome| &outcome.result) {
                Some(ItemResult::Changed { columns, .. }) => {
                    columns_changed += columns.len();
                    true
                }
                Some(ItemResult::Unchanged) => false,
                other => panic!("{name}: {barcode} {other:?}"),
            };
            // Section 5: Koha tells an empty note from none, so clearing it modifies the
            // Item; the Elzevir has no empty note, so that Item is unchanged.
            let koha = *modified && *barcode != EMPTY_NOTE;
            assert_eq!(changed, koha, "{name}: {barcode} modified");
        }
        let deviation = usize::from(scenario.items.iter().any(|(b, ..)| b == EMPTY_NOTE));
        assert_eq!(
            columns_changed + deviation,
            scenario.modified_fields,
            "{name}: modified columns"
        );
    }
}
