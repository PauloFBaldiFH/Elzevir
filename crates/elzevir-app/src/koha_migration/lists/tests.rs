// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's lists read from a dump (lists.md, items 30 to 36), with fictional lists.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `virtualshelves` (`shelfnumber` int, `shelfname` varchar(255), `owner` int,
  `public` tinyint(1), `sortfield` varchar(16), `lastmodified` timestamp,
  `created_on` datetime, `allow_change_from_owner` tinyint(1),
  `allow_change_from_others` tinyint(1), `allow_change_from_staff` tinyint(1),
  `allow_change_from_permitted_staff` tinyint(1));
CREATE TABLE `virtualshelfcontents` (`shelfnumber` int, `biblionumber` int,
  `dateadded` timestamp, `borrowernumber` int);
CREATE TABLE `virtualshelfshares` (`id` int, `shelfnumber` int, `borrowernumber` int,
  `invitekey` varchar(10), `sharedate` datetime);
";

fn rows() -> String {
    let long = "x".repeat(MAX_NAME + 5);
    format!(
        "
INSERT INTO `virtualshelves` VALUES
  (3,'Clube de leitura',7,0,'author','2026-03-01 15:00:00','2026-02-01 10:00:00',1,1,0,0),
  (1,'Novidades',2,1,'dateadded','2026-01-02 12:00:00','2026-01-01 09:00:00',1,1,1,1),
  (4,NULL,7,0,'title','2026-03-01 15:00:00','2026-02-01 10:00:00',1,0,0,0),
  (5,'Sem dono',NULL,0,'title','2026-03-01 15:00:00','2026-02-01 10:00:00',1,0,0,0),
  (6,'{long}',8,0,'shelving','2026-03-01 15:00:00','2026-02-01 10:00:00',1,0,0,0);
INSERT INTO `virtualshelfcontents` VALUES
  (3,10,'2026-02-02 13:00:00',7),
  (3,20,'2026-02-03 13:00:00',NULL),
  (3,10,'2026-02-04 13:00:00',8),
  (1,30,'2026-01-05 08:00:00',2),
  (5,10,'2026-02-02 13:00:00',NULL),
  (99,10,'2026-02-02 13:00:00',NULL);
INSERT INTO `virtualshelfshares` VALUES
  (21,3,8,NULL,'2026-02-10 18:30:00'),
  (20,3,NULL,'ab12cd34ef','2026-02-09 18:30:00'),
  (22,3,8,NULL,'2026-02-11 18:30:00'),
  (23,3,7,NULL,'2026-02-11 18:30:00'),
  (24,1,8,NULL,'2026-02-11 18:30:00'),
  (25,5,8,NULL,'2026-02-11 18:30:00');
"
    )
}

fn read() -> KohaPlan {
    plan(
        format!("{TABLES}{}", rows()).as_bytes(),
        date(2026, 12, 11),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn seconds(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_second()
}

#[test]
fn public_lists_go_to_the_library_and_private_ones_to_their_owner() {
    let plan = read();
    let numbers: Vec<u64> = plan.lists.iter().map(|list| list.koha_id).collect();
    assert_eq!(numbers, [1, 3, 6]);
    let public = &plan.lists[0];
    assert_eq!(public.owner, KohaListOwner::Library);
    assert_eq!(public.sort, ListSort::DateAdded);
    // Staff flags say nothing here, and a public list has no sharees.
    assert!(!public.sharees_change);
    assert!(public.shares.is_empty());
    let club = &plan.lists[1];
    assert_eq!(club.owner, KohaListOwner::Patron(7));
    assert_eq!(club.name.as_str(), "Clube de leitura");
    assert_eq!(club.sort, ListSort::Author);
    assert_eq!(koha_sort("copyrightdate"), Some(ListSort::PublicationDate));
    assert_eq!(koha_sort("itemcallnumber"), Some(ListSort::CallNumber));
    assert!(club.sharees_change);
    // `created_on` is the library's time; `lastmodified` is UTC in the dump.
    assert_eq!(club.created_at, Some(seconds("2026-02-01T13:00:00Z")));
    assert_eq!(club.changed_at, Some(seconds("2026-03-01T15:00:00Z")));
    let long = &plan.lists[2];
    assert_eq!(long.name.as_str().chars().count(), MAX_NAME);
    assert_eq!(long.sort, ListSort::Title);
    assert_eq!(
        plan.lists_read,
        ListsRead {
            lists: 5,
            public: 1,
            ownerless: 1,
            nameless: 1,
            names_cut: 1,
            sorts_unknown: 1,
            entries: 6,
            entries_left: 3,
            shares: 6,
            invitations: 1,
            public_shares: 1,
            shares_left: 3,
        }
    );
}

#[test]
fn titles_come_once_with_who_added_them() {
    let plan = read();
    let club = &plan.lists[1];
    assert_eq!(
        club.entries,
        [
            KohaListEntry {
                biblionumber: 10,
                added_at: Some(seconds("2026-02-02T13:00:00Z")),
                added_by: Some(7),
            },
            KohaListEntry {
                biblionumber: 20,
                added_at: Some(seconds("2026-02-03T13:00:00Z")),
                added_by: None,
            },
        ]
    );
    assert_eq!(plan.lists[0].entries.len(), 1);
}

#[test]
fn only_accepted_shares_come_once_and_never_to_the_owner() {
    let plan = read();
    assert_eq!(
        plan.lists[1].shares,
        [KohaListShare {
            borrowernumber: 8,
            accepted_at: Some(seconds("2026-02-10T21:30:00Z")),
        }]
    );
}
