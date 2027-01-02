// SPDX-License-Identifier: GPL-3.0-or-later
//! No reference is left to an absorbed record in silence, and a merge undone leaves both
//! records row by row as they were (docs/specs/catalog/record-merge.md, items 5, 7, 15).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::entity_image::EntityImage;
use rusqlite::Connection;

use crate::library::{Full, Library};
use crate::whole::{Rows, assert_same, snapshot, strings};

/// What a merge does with the rows of a table that name the absorbed Instance.
enum Merging {
    /// They name the kept one. The condition of the ones that do not is in the text.
    Moves,
    /// What they say is in the kept one's description, and their own goes to the bin.
    Union,
    /// They go to the bin with the record, and why the kept one does not take them.
    Bin(&'static str),
    /// They keep the number, and why.
    Keeps(&'static str),
}

use Merging::{Bin, Keeps, Moves, Union};

const HISTORY: &str = "history, which keeps the number";

const FATES: &[(&str, Merging)] = &[
    ("instances", Union),
    ("instance_identifiers", Union),
    ("instance_contributions", Union),
    ("instance_contribution_identifiers", Union),
    ("instance_places", Union),
    ("instance_place_identifiers", Union),
    ("instance_notes", Union),
    ("note_visibility", Union),
    ("items", Moves),
    ("holds", Moves),
    ("bookings", Moves),
    ("subscriptions", Moves),
    ("order_lines", Moves),
    ("suggestions", Moves),
    ("record_reports", Moves),
    ("gift_titles", Moves),
    ("online_titles", Moves),
    ("article_copies", Moves),
    ("record_list_entries", Moves),
    ("course_entries", Moves),
    ("covers", Moves),
    ("cover_links", Moves),
    ("repo_deposits", Moves),
    ("import_identities", Moves),
    ("import_source_rows", Moves),
    ("match_keys", Moves),
    ("instance_origins", Moves),
    ("instance_hosts", Moves),
    ("instance_parts", Moves),
    (
        "control_numbers",
        Bin("the kept one has its own; `record_merges` keeps this one"),
    ),
    ("source_records", Bin("the kept one has its own")),
    ("original_records", Bin("the kept one has its own")),
    (
        "cover_lookups",
        Bin("the search of a cover for a record that is gone"),
    ),
    (
        "cover_searches",
        Bin("the search of a cover for a record that is gone"),
    ),
    (
        "quality_misses",
        Bin("what the kept one misses is read again, with what it received"),
    ),
    (
        "online_open_instances",
        Bin("what the search was told can be read online: the kept one is told within the hour"),
    ),
    (
        "instances_to_catalog",
        Bin("the cataloger's list: whoever merged has just handled the record"),
    ),
    (
        "instance_form_templates",
        Bin("the form chosen for the absorbed record: the kept one opens as it did"),
    ),
    (
        "interlibrary_arrivals",
        Keeps("the book of a partner, whose record is never merged"),
    ),
    ("ended_holds", Keeps(HISTORY)),
    ("ended_bookings", Keeps(HISTORY)),
    (
        "hold_request_exclusions",
        Keeps("the edition the patron does not want, if the merge is undone"),
    ),
    ("capture_confirmations", Keeps(HISTORY)),
    (
        "import_batch_rows",
        Keeps("what an import did to the absorbed record, which is listed when it is undone"),
    ),
    (
        "deleted_items",
        Keeps("the bin: an Item that comes back goes to the kept one"),
    ),
    ("deleted_instance_files", Keeps("the bin itself")),
    (
        "authority_merge_instances",
        Keeps("what a merge of authorities changed in the absorbed record"),
    ),
    (
        "instance_datestamps",
        Keeps("the date it left the catalog, for the harvesters"),
    ),
    (
        "oai_set_records",
        Keeps("the sets it was in, for the harvesters: the next reading tells it left them"),
    ),
    (
        "records_apart",
        Keeps("read through the merge, so it holds for the kept one while the merge stands"),
    ),
    (
        "availability_changes",
        Keeps("records waiting for the index, emptied by it"),
    ),
    (
        "designation_changes",
        Keeps("titles whose holds the command assigns again, emptied when it ends"),
    ),
    (
        "opac_copy_changes",
        Keeps("records waiting for the index, emptied by it"),
    ),
    (
        "opac_record_changes",
        Keeps("records losing their Items in the command, emptied when it ends"),
    ),
];

/// The columns of each table that name an Instance.
fn columns(connection: &Connection) -> BTreeMap<String, Vec<String>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    found.insert("instances".to_owned(), vec!["id".to_owned()]);
    for line in strings(
        connection,
        "SELECT t.name || '.' || c.name FROM sqlite_schema t, pragma_table_info(t.name) c
         WHERE t.type = 'table' AND (
             c.name GLOB '*instance_id'
             OR EXISTS (SELECT 1 FROM pragma_foreign_key_list(t.name) f
                        WHERE f.\"table\" = 'instances' AND f.\"from\" = c.name))",
    ) {
        let (table, column) = line.split_once('.').unwrap();
        found
            .entry(table.to_owned())
            .or_default()
            .push(column.to_owned());
    }
    // An order line cancelled by a deletion keeps the number apart.
    found
        .get_mut("order_lines")
        .unwrap()
        .retain(|column| column != "deleted_instance_id");
    // The index of the entries is by who holds them.
    found.insert("host_keys".to_owned(), vec!["part_id".to_owned()]);
    found.insert("part_keys".to_owned(), vec!["host_id".to_owned()]);
    found
}

#[test]
fn every_table_that_refers_to_an_instance_says_what_a_merge_does() {
    let library = Library::new();
    let mut declared: BTreeSet<String> =
        FATES.iter().map(|(table, _)| (*table).to_owned()).collect();
    assert_eq!(declared.len(), FATES.len(), "a table is declared twice");
    // They only index the statements.
    declared.extend(["host_keys", "part_keys", "instance_link_keys"].map(str::to_owned));
    let referring: BTreeSet<String> = columns(&library.connection()).into_keys().collect();
    assert_eq!(
        referring, declared,
        "a table refers to an Instance and this test does not say what a merge does with its \
         rows: move them in `record_merge/moving.rs`, or declare here why they stay"
    );
    for (table, fate) in FATES {
        if let Bin(why) | Keeps(why) = fate {
            assert!(!why.is_empty(), "{table}");
        }
    }
}

/// Everything else that may name the absorbed record: a loan, holds, a subscription of its
/// own, a deposit, a part that names it, and a list with both.
pub(crate) fn surrounded() -> Library {
    let library = Library::new();
    library.write(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (50, 'Leitor fictício', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 51, 'FICT-51', 'Fictícia', home_branch, 50, '2026-01-01', '2099-01-01'
             FROM items WHERE id = {item};
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT 7, id, 51, home_branch, '2026-12-01', '2026-12-15', 0
             FROM items WHERE id = {plain};
         INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
             SELECT 501, 51, {instance}, home_branch, 1, '2026-12-01', '2026-12-01'
             FROM items WHERE id = {item};
         INSERT INTO bookings (id, patron_id, instance_id, item_id, pickup_id, starts, ends, made_at)
             SELECT 601, 51, {instance}, id, home_branch, '2027-01-04', '2027-01-08', '2026-12-01'
             FROM items WHERE id = {item};
         INSERT INTO interlibrary_requests
             (id, direction, kind, state, patron_id, branch_id, title, searched, asked_on, shelf)
             SELECT 701, 'ours', 'copy', 'asked', 51, home_branch, 'Artigo fictício',
                    'artigo ficticio', '2026-12-01', 1
             FROM items WHERE id = {item};
         INSERT INTO article_copies (request_id, instance_id, title, format)
             VALUES (701, {instance}, 'Periódico fictício', 'paper');
         UPDATE subscriptions SET instance_id = {instance};
         UPDATE order_lines SET status = 'ordered';
         INSERT INTO record_reports (id, instance_id, note, patron_id, reported_at)
             VALUES (5, {instance}, 'O autor é outro.', 51, 1);
         INSERT INTO repo_deposits (id, instance_id, state, created_at)
             VALUES (x'000000000000000000000000000000AB', {instance}, 'draft', 1);
         INSERT INTO record_lists (id, name, sort, created_at, changed_at)
             VALUES (2, 'Lista com os dois', 'title', 1, 1);
         INSERT INTO record_list_entries (list_id, instance_id, added_at)
             VALUES (2, {instance}, 1700000008), (2, {other}, 1700000009);
         INSERT INTO course_entries (id, offering_id, position, instance_id, title, had_record)
             VALUES (3, 1, 2, {other}, 'O outro registro', 1);",
    );
    library.import(&crate::library::part_record(
        "9664001",
        "Parte do inteiro",
        "(XX-Ficticia)9660001",
    ));
    library
}

/// The rows of every table that names either record.
pub(crate) fn both(library: &mut Library) -> [BTreeMap<&'static str, Rows>; 3] {
    let full = library.full;
    let own = snapshot(library);
    library.full = Full {
        work: full.other_work,
        instance: full.other,
        other_work: full.work,
        other: full.instance,
        ..full
    };
    let neighbour = snapshot(library);
    library.full = full;
    let connection = library.connection();
    let whole = [
        "holds",
        "bookings",
        "loans",
        "subscriptions",
        "order_lines",
        "suggestions",
        "record_reports",
        "gift_titles",
        "online_titles",
        "article_copies",
        "item_sources",
        "repo_deposits",
        "record_list_entries",
        "course_entries",
        "saved_list_families",
        "work_relations",
        "control_numbers",
        "instance_hosts",
        "instance_parts",
        "deleted_instances",
        "deleted_works",
        "deleted_hubs",
        "deleted_items",
    ]
    .into_iter()
    .map(|table| {
        let mut query = connection
            .prepare(&match table {
                // The number of a row is the store's own, which nothing names.
                "record_list_entries" => {
                    "SELECT list_id, instance_id, added_at, added_by FROM record_list_entries
                     ORDER BY 1, 2"
                        .to_owned()
                }
                table => format!("SELECT * FROM {table} ORDER BY 1, 2"),
            })
            .unwrap();
        let names: Vec<String> = query.column_names().map(ToOwned::to_owned).collect();
        let rows = query
            .query_map([], |row| {
                names
                    .iter()
                    .enumerate()
                    .map(|(at, name)| Ok((name.clone(), row.get(at)?)))
                    .collect()
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        (table, rows)
    })
    .collect();
    [own, neighbour, whole].map(|mut tables: BTreeMap<&'static str, Rows>| {
        // The versions only go up.
        for row in tables.values_mut().flatten() {
            row.remove("row_version");
        }
        tables
    })
}

#[test]
fn a_merge_leaves_no_reference_and_its_undoing_leaves_everything_as_it_was() {
    let mut library = surrounded();
    let staff = library.merger();
    let full = library.full;
    let before = both(&mut library);
    assert_eq!(before[2]["instance_hosts"].len(), 1);

    let merged = library.merge(staff, library.merging(full.other, full.instance));
    {
        let connection = library.connection();
        let columns = columns(&connection);
        for (table, fate) in FATES {
            if matches!(fate, Keeps(_)) {
                continue;
            }
            for column in &columns[*table] {
                assert_eq!(
                    library.number_of(&format!(
                        "SELECT count(*) FROM {table} WHERE {column} = {}",
                        full.instance
                    )),
                    0,
                    "{table}.{column} still names the absorbed record"
                );
            }
        }
        let named = "SELECT count(*) FROM statements WHERE entity_kind = 3 AND entity_id = ";
        assert_eq!(library.number_of(&format!("{named}{}", full.instance)), 0);
        for (table, rows) in [
            ("items", 3),
            ("holds", 1),
            ("bookings", 1),
            ("subscriptions", 1),
            ("order_lines", 1),
            ("suggestions", 1),
            ("record_reports", 1),
            ("gift_titles", 1),
            ("online_titles", 1),
            ("article_copies", 1),
            ("record_list_entries", 2),
            // Twice in the same list, until the staff takes one out.
            ("course_entries", 2),
            ("covers", 3),
            ("cover_links", 1),
            ("repo_deposits", 1),
        ] {
            assert_eq!(
                library.number_of(&format!(
                    "SELECT count(*) FROM {table} WHERE instance_id = {}",
                    full.other
                )),
                rows,
                "{table}"
            );
        }
        assert_eq!(
            library.number_of("SELECT max(host_id) FROM instance_hosts"),
            full.other
        );
        // What is kept to undo it reads back, and says nothing of a patron.
        let manifest: String = connection
            .query_row("SELECT manifest FROM record_merges", [], |row| row.get(0))
            .unwrap();
        assert!(!manifest.contains("patron") && !manifest.contains("FICT-51"));
        let image: String = connection
            .query_row("SELECT image FROM deleted_instances", [], |row| row.get(0))
            .unwrap();
        assert!(EntityImage::decode(&image).is_ok());
    }

    let undone = library.unmerge(staff, merged.batch);
    assert_eq!(undone.unfit, []);
    let after = both(&mut library);
    for (after, before) in after.iter().zip(&before) {
        assert_same(after, before);
    }
}
