// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label batches read from a dump (labels.md, items 67 to 69), with fictional rows.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `creator_batches` (`label_id` int, `batch_id` int, `description` mediumtext,
  `item_number` int, `borrower_number` int, `timestamp` timestamp, `branch_code` varchar(10),
  `creator` char(15));
";

fn read(rows: &str) -> KohaPlan {
    plan(
        format!("{TABLES}{rows}").as_bytes(),
        date(2026, 12, 12),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn at(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_second()
}

#[test]
fn rows_come_grouped_by_batch_in_label_order_with_the_last_description() {
    let plan = read(
        "INSERT INTO `creator_batches` VALUES
  (12,7,'Lombadas novas',301,NULL,'2026-03-02 10:00:00','CENTRAL','Labels'),
  (10,7,'Lombadas',300,NULL,'2026-03-01 09:00:00','CENTRAL','Labels'),
  (11,7,NULL,300,NULL,'2026-03-05 18:30:00','NORTE','Labels'),
  (5,2,'Doações',400,NULL,'2026-01-10 08:00:00','CENTRAL','Labels'),
  (13,7,'Lombadas finais',302,NULL,'2026-03-03 11:00:00','CENTRAL','Labels');",
    );
    assert_eq!(
        plan.label_batches,
        vec![
            KohaLabelBatch {
                koha_id: 2,
                description: Some("Doações".into()),
                created_at: Some(at("2026-01-10T08:00:00Z")),
                changed_at: Some(at("2026-01-10T08:00:00Z")),
                items: vec![400],
                numberless: 0,
            },
            KohaLabelBatch {
                koha_id: 7,
                description: Some("Lombadas finais".into()),
                created_at: Some(at("2026-03-01T09:00:00Z")),
                changed_at: Some(at("2026-03-05T18:30:00Z")),
                items: vec![300, 300, 301, 302],
                numberless: 0,
            },
        ]
    );
    assert_eq!(plan.label_batches_read.batches, 2);
    assert_eq!(plan.label_batches_read.entries, 5);
}

#[test]
fn the_last_rows_empty_description_leaves_the_batch_without_one() {
    // Koha's `retrieve` keeps the last row's description, even an empty one.
    let plan = read(
        "INSERT INTO `creator_batches` VALUES
  (1,3,'Primeira',300,NULL,'2026-03-01 09:00:00','CENTRAL','Labels'),
  (2,3,'  ',301,NULL,'2026-03-01 09:00:00','CENTRAL','Labels');",
    );
    assert_eq!(plan.label_batches[0].description, None);
}

#[test]
fn card_rows_numberless_entries_and_broken_rows_are_counted() {
    let plan = read(
        "INSERT INTO `creator_batches` VALUES
  (1,4,NULL,NULL,NULL,'2026-03-01 09:00:00','CENTRAL','Labels'),
  (2,4,NULL,300,NULL,'0000-00-00 00:00:00','CENTRAL','Labels'),
  (3,5,NULL,NULL,9,'2026-03-01 09:00:00','CENTRAL','Patroncards'),
  (NULL,4,NULL,301,NULL,'2026-03-01 09:00:00','CENTRAL','Labels'),
  (4,0,NULL,302,NULL,'2026-03-01 09:00:00','CENTRAL','Labels'),
  (5,6,NULL,NULL,NULL,NULL,'CENTRAL',NULL);",
    );
    let batches = &plan.label_batches;
    assert_eq!(batches.len(), 2);
    assert_eq!((batches[0].koha_id, &batches[0].items), (4, &vec![300]));
    assert_eq!(batches[0].numberless, 1);
    assert_eq!(batches[0].created_at, Some(at("2026-03-01T09:00:00Z")));
    // A batch with no Item at all still comes to the writer, which reports it.
    assert_eq!((batches[1].koha_id, batches[1].items.len()), (6, 0));
    assert_eq!((batches[1].created_at, batches[1].changed_at), (None, None));
    let read = &plan.label_batches_read;
    assert_eq!(
        (read.batches, read.entries, read.numberless),
        (2, 3, 2),
        "{read:?}"
    );
    assert_eq!((read.card_rows, read.rows_left), (1, 2));
}

#[test]
fn a_long_description_is_cut_to_the_batch_limit() {
    let long = format!("{} fim", "é".repeat(MAX_DESCRIPTION - 1));
    let plan = read(&format!(
        "INSERT INTO `creator_batches` VALUES
  (1,8,'{long}',300,NULL,'2026-03-01 09:00:00','CENTRAL','Labels');"
    ));
    let description = plan.label_batches[0].description.clone().unwrap();
    // The cut falls after the space, which goes too.
    assert_eq!(description.chars().count(), MAX_DESCRIPTION - 1);
    assert_eq!(plan.label_batches_read.descriptions_cut, 1);
}

#[test]
fn a_dump_without_the_table_brings_no_batch() {
    let plan = read("");
    assert!(plan.label_batches.is_empty());
    assert_eq!(plan.label_batches_read, LabelBatchesRead::default());
}
