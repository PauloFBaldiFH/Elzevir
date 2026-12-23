// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold queue of two records that become one, and that are two again
//! (docs/specs/catalog/record-merge.md, items 6, 15 to 17). Fictional patrons.

use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::record_merge::{Standing, UnmergeRefusal};

use crate::library::Library;
use crate::merge_refusals::refusal;

/// Three patrons with holds on both records, the Items free of what else names them.
pub(crate) fn library() -> Library {
    let library = Library::new();
    library.write(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (50, 'Leitor fictício', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT n.value, 'FICT-' || n.value, 'Fictícia', i.home_branch, 50, '2026-01-01',
                    '2099-01-01'
             FROM items i, json_each('[51, 52, 53]') n WHERE i.id = {item};",
    );
    hold(&library, 501, 51, "{other}", 1, "2026-11-10");
    hold(&library, 502, 52, "{other}", 2, "2026-11-01");
    hold(&library, 503, 53, "{instance}", 1, "2026-11-05");
    hold(&library, 504, 51, "{instance}", 2, "2026-11-01");
    library
}

fn hold(library: &Library, id: i64, patron: i64, record: &str, priority: i64, placed: &str) {
    library.write(&format!(
        "INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
         SELECT {id}, {patron}, {record}, home_branch, {priority}, '{placed}', '{placed}'
         FROM items WHERE id = {{item}};"
    ));
}

/// The holds of `record` in the order of the queue, each with its priority.
pub(crate) fn queue(library: &Library, record: i64) -> Vec<(i64, i64)> {
    library
        .connection()
        .prepare("SELECT id, priority FROM holds WHERE instance_id = ?1 ORDER BY priority, id")
        .unwrap()
        .query_map([record], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_queue_follows_the_date_of_placing_and_goes_back_as_it_was() {
    let library = library();
    let staff = library.merger();
    let full = library.full;
    let merged = library.merge(staff, library.merging(full.other, full.instance));
    assert_eq!(merged.holds, 2);
    assert_eq!(
        queue(&library, full.other),
        [(502, 1), (504, 2), (503, 3), (501, 4)],
        "by date, then by the order of placing; one patron keeps both"
    );

    // One ends and two come since, one of them for an Item that goes back.
    library.write("DELETE FROM holds WHERE id = 504;");
    hold(&library, 505, 52, "{other}", 5, "2026-12-01");
    hold(&library, 506, 53, "{other}", 6, "2026-12-02");
    library.write("UPDATE holds SET item_id = {plain}, item_level = 1 WHERE id = 506;");
    library.unmerge(staff, merged.batch);
    assert_eq!(queue(&library, full.other), [(501, 1), (502, 2), (505, 3)]);
    assert_eq!(queue(&library, full.instance), [(503, 1), (506, 2)]);
}

#[test]
fn a_hold_waiting_stays_out_of_the_count_and_one_with_the_other_s_item_stands_in_the_way() {
    let library = library();
    let staff = library.merger();
    let full = library.full;
    library.write(
        "UPDATE holds SET found = 'W', priority = 0, item_id = {plain}, waiting_since = '2026-11-20'
             WHERE id = 503;
         UPDATE holds SET priority = 1 WHERE id = 504;",
    );
    let merged = library.merge(staff, library.merging(full.other, full.instance));
    assert_eq!(
        queue(&library, full.other),
        [(503, 0), (502, 1), (504, 2), (501, 3)]
    );
    assert_eq!(
        library.number_of("SELECT item_id FROM holds WHERE id = 503 AND found = 'W'"),
        full.plain
    );

    // Set aside since, with an Item of the record that would come back.
    library.write("UPDATE holds SET found = 'T', priority = 0, item_id = {item} WHERE id = 501;");
    assert_eq!(
        refusal(library.try_unmerge(staff, merged.batch)),
        CatalogRefusal::Unmerge(UnmergeRefusal::Kept(vec![Standing::Hold(501)]))
    );
    library.write("DELETE FROM holds WHERE id = 501;");
    library.unmerge(staff, merged.batch);
    assert_eq!(queue(&library, full.instance), [(503, 0), (504, 1)]);
    assert_eq!(queue(&library, full.other), [(502, 1)]);
}

/// Koha's queue after each merge, recorded on the oracle by
/// `tools/koha-parity/merge_holds.pl`, which says how a hold is written.
const RECORDING: &str = include_str!("koha-merge-holds.tsv");

/// The cases where Koha makes a mistake that Elzevir does not repeat, and the queue here.
const CORRECTED: &[(&str, &str)] = &[
    // DEV-0017: Koha passes the first patron to the end and gives two holds one place.
    ("one patron on both, same day", "1A 2B 3A2 4C"),
    // DEV-0018: Koha undoes the order the staff gave to a queue that gained no hold.
    ("nothing on the absorbed one", "1B 2A"),
];

/// The queue after Elzevir merges two records with `queues`, written as the recording does.
fn merged_queue([kept, absorbed]: [&str; 2]) -> String {
    let library = Library::new();
    let staff = library.merger();
    library.write(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (50, 'Leitor fictício', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 50 + n.value, 'FICT-' || n.value, 'Fictícia', i.home_branch, 50, '2026-01-01',
                    '2099-01-01'
             FROM items i, json_each('[1, 2, 3, 4, 5, 6]') n WHERE i.id = {item};",
    );
    let mut names = Vec::new();
    for (record, item, queue) in [
        (
            "{other}",
            "(SELECT min(id) FROM items WHERE instance_id = {other})",
            kept,
        ),
        ("{instance}", "{item}", absorbed),
    ] {
        for written in queue.split(' ').filter(|written| *written != "-") {
            let (place, flag) = written.split_once(':').unwrap_or((written, ""));
            let (place, day) = place.split_once('@').unwrap();
            let (priority, name) = place.split_at(1);
            let patron = 51 + i64::from(name.bytes().next().unwrap() - b'A');
            // Elzevir has no state of processing: such a hold is in transit.
            let found = match flag {
                "W" => "'W'",
                "T" | "P" => "'T'",
                _ => "NULL",
            };
            let asked = i64::from(flag == "i");
            let item = if found != "NULL" || asked == 1 {
                item
            } else {
                "NULL"
            };
            names.push(name.to_owned());
            library.write(&format!(
                "INSERT INTO holds (id, patron_id, instance_id, item_id, item_level, pickup_id,
                                    priority, placed_on, created_at, found, suspended)
                 SELECT {id}, {patron}, {record}, {item}, {asked}, home_branch, {priority},
                        '2026-01-0{day}', '2026-01-0{day}', {found}, {suspended}
                 FROM items WHERE id = {{item}};",
                id = names.len(),
                suspended = i64::from(flag == "s"),
            ));
        }
    }
    let full = library.full;
    library.merge(staff, library.merging(full.other, full.instance));
    let queue: Vec<String> = queue(&library, full.other)
        .into_iter()
        .map(|(hold, priority)| {
            let name = names.get(usize::try_from(hold).unwrap() - 1).unwrap();
            format!("{priority}{name}")
        })
        .collect();
    queue.join(" ")
}

#[test]
fn the_queue_is_koha_s_but_for_the_two_mistakes_corrected() {
    let mut corrected = 0;
    for line in RECORDING.lines().filter(|line| !line.starts_with('#')) {
        let [case, kept, absorbed, koha, _] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("a line without its five columns: {line}")
        };
        let expected = CORRECTED.iter().find(|(name, _)| *name == case);
        corrected += usize::from(expected.is_some_and(|(_, queue)| *queue != koha));
        assert_eq!(
            merged_queue([kept, absorbed]),
            expected.map_or(koha, |(_, queue)| queue),
            "{case}"
        );
    }
    assert_eq!(corrected, CORRECTED.len());
}
