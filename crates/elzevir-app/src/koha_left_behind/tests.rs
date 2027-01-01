// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::tables::{Place, Table, place};
use super::*;
use crate::koha_migration::dump::kept_columns;

/// Every table a fresh Koha 26.05 creates (`tools/koha-extractor`).
fn koha_tables() -> BTreeSet<String> {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../../../../data/koha-26.05/tables.json")).unwrap();
    json["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn every_table_of_koha_has_a_place() {
    let homeless: Vec<String> = koha_tables()
        .into_iter()
        .filter(|table| place(table).is_none())
        .collect();
    assert_eq!(
        homeless,
        Vec::<String>::new(),
        "say in tables.rs where the rows of these tables go"
    );
}

/// Every column of every table of a fresh Koha 26.05, in small letters as a dump is read.
fn koha_columns() -> Vec<(String, String)> {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../../../../data/koha-26.05/columns.json")).unwrap();
    json["tables"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(table, columns)| {
            columns
                .as_array()
                .unwrap()
                .iter()
                .map(|column| (table.clone(), column.as_str().unwrap().to_ascii_lowercase()))
        })
        .collect()
}

#[test]
fn every_column_of_a_table_the_switch_reads_has_a_place() {
    let homeless: Vec<String> = koha_columns()
        .into_iter()
        .filter(|(table, column)| {
            kept_columns(table).is_some_and(|kept| {
                !kept.contains(&column.as_str()) && columns::fate(table, column).is_none()
            })
        })
        .map(|(table, column)| format!("{table}.{column}"))
        .collect();
    assert_eq!(
        homeless,
        Vec::<String>::new(),
        "say in columns.rs where these columns go"
    );
}

#[test]
fn every_column_named_is_one_of_koha_that_no_step_keeps() {
    let koha: BTreeSet<(String, String)> = koha_columns().into_iter().collect();
    let mut seen = BTreeSet::new();
    let mut wrong = Vec::new();
    for (table, _, names) in columns::COLUMNS {
        for column in *names {
            let known = koha.contains(&((*table).to_owned(), (*column).to_owned()));
            let kept = kept_columns(table).is_some_and(|kept| kept.contains(column));
            if !known || kept || !seen.insert((table, column)) {
                wrong.push(format!("{table}.{column}"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// KOH-8: 277 columns stayed in Koha and nothing said so.
#[test]
fn a_column_that_stays_is_counted_by_the_rows_that_say_something() {
    let left = left(
        "CREATE TABLE `itemtypes` (\n  `itemtype` varchar(10),\n  `notforloan` tinyint(1),\n  \
         `checkinmsg` varchar(255),\n  `checkinmsgtype` char(16),\n  `hideinopac` tinyint(1)\n\
         ) ENGINE=InnoDB;\n\
         INSERT INTO `itemtypes` VALUES ('A',1,'Confira o CD','message',0),\
         ('B',0,NULL,'message',1),('C',0,'','alert',1);\n",
    );
    assert_eq!(
        left.lines,
        [
            // The message has a subject of its own (item 6a), and is not told twice.
            counted(Topic::ItemTypesCheckinMessage, 1),
            LeftLine::Column {
                table: "itemtypes".to_owned(),
                column: "checkinmsgtype".to_owned(),
                rows: 1,
            },
            LeftLine::Column {
                table: "itemtypes".to_owned(),
                column: "hideinopac".to_owned(),
                rows: 2,
            },
        ]
    );
}

#[test]
fn every_table_named_is_one_of_koha() {
    let koha = koha_tables();
    let source = include_str!("tables.rs");
    let (_, names) = source.split_once("Some(match table {").unwrap();
    let invented: Vec<&str> = names
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|name| !koha.contains(*name))
        .collect();
    assert_eq!(invented, Vec::<&str>::new());
}

#[test]
fn every_subject_is_counted_by_a_table() {
    let mut counted: BTreeSet<Topic> = koha_tables()
        .iter()
        .filter_map(|table| match place(table) {
            Some(Place::Counted(topic)) => Some(topic),
            _ => None,
        })
        .collect();
    // Counted row by row, by what a column says.
    counted.extend([
        Topic::ChargeTypes,
        Topic::AccountNotes,
        Topic::RecordSources,
        Topic::OverlayRules,
        Topic::UnsentNotices,
        Topic::SentNotices,
        Topic::ResolvedReturnClaims,
        Topic::PatronConsents,
        Topic::Statistics,
        Topic::EndedTransfers,
        Topic::LoanNotes,
        Topic::HoldsKeptLast,
        Topic::CategoriesExpired,
        Topic::CategoriesPreviousLoan,
        Topic::CategoriesHistory,
        Topic::CategoriesPasswords,
        Topic::ItemTypesPreviousLoan,
        Topic::ItemTypesCheckinMessage,
        Topic::ItemTypesReturnedAlone,
        Topic::BranchesReplyTo,
    ]);
    assert_eq!(counted, Topic::ALL.iter().copied().collect());
}

/// A whole database declares each of its tables, and none stops the reading. Two tables read
/// as one would: the reader refuses a second declaration of a table.
#[test]
fn a_dump_with_every_table_of_koha_is_read() {
    let mut sql = String::new();
    for table in koha_tables() {
        writeln!(
            sql,
            "CREATE TABLE `{table}` (`id` int);\nINSERT INTO `{table}` VALUES (1);"
        )
        .unwrap();
    }
    assert!(!left(&sql).lines.is_empty());
}

/// A dump with these tables, in the shape `mysqldump` writes.
fn left(sql: &str) -> LeftBehind {
    read_left_behind(sql.as_bytes()).unwrap()
}

fn counted(topic: Topic, count: u64) -> LeftLine {
    LeftLine::Counted { topic, count }
}

#[test]
fn an_empty_library_leaves_nothing() {
    assert_eq!(
        left("CREATE TABLE `borrowers` (`borrowernumber` int);"),
        LeftBehind::default()
    );
}

#[test]
fn reports_come_by_last_run_and_without_their_sql() {
    let left = left(
        "CREATE TABLE `saved_sql` (`id` int, `savedsql` mediumtext, `last_run` datetime, \
         `report_name` varchar(255));\n\
         INSERT INTO `saved_sql` VALUES (1,'SELECT secret FROM borrowers',NULL,'Never run'),\
         (2,'SELECT 1','2025-03-04 10:00:00','Old one'),\
         (3,'SELECT 1','2026-12-01 08:30:00','Loans of the month');",
    );
    let names: Vec<_> = left
        .group(Group::SqlReports)
        .map(|line| match line {
            LeftLine::Report { name, last_run, .. } => {
                (name.as_str(), last_run.map(|day| day.to_string()))
            }
            other => panic!("not a report: {other:?}"),
        })
        .collect();
    assert_eq!(
        names,
        [
            ("Loans of the month", Some("2026-12-01".to_owned())),
            ("Old one", Some("2025-03-04".to_owned())),
            ("Never run", None),
        ]
    );
    assert!(!serde_json::to_string(&left).unwrap().contains("secret"));
}

#[test]
fn a_list_of_values_the_switch_reads_is_not_left() {
    let left = left(
        "CREATE TABLE `authorised_values` (`id` int, `category` varchar(32), \
         `authorised_value` varchar(80));\n\
         INSERT INTO `authorised_values` VALUES (1,'LOST','1'),(2,'BAIRRO','C'),\
         (3,'BAIRRO','N'),(4,'CCODE','FIC'),(5,'SCHOOL','A'),(6,'LOC','EST'),\
         (7,'REPORT_GROUP','C'),(8,'REPORT_SUBGROUP','W');\n\
         CREATE TABLE `borrower_attribute_types` (`code` varchar(64), \
         `authorised_value_category` varchar(32));\n\
         INSERT INTO `borrower_attribute_types` VALUES ('SCHOOL','SCHOOL'),('NOTE',NULL);",
    );
    let list = |category: &str, values| LeftLine::ValueList {
        category: category.to_owned(),
        values,
    };
    assert_eq!(left.lines, [list("BAIRRO", 2)]);
}

#[test]
fn notices_say_what_elzevir_has_in_their_place() {
    let left = left(
        "CREATE TABLE `letter` (`id` int, `module` varchar(20), `code` varchar(20), \
         `content` mediumtext);\n\
         INSERT INTO `letter` VALUES (1,'circulation','ODUE','a'),(2,'circulation','ODUE','b'),\
         (3,'circulation','ISSUESLIP','c'),(4,'members','DISCHARGE','d'),\
         (5,'orderacquisition','ACQORDER','read by the switch');",
    );
    let notice = |module: &str, code: &str, texts, counterpart| LeftLine::Notice {
        module: module.to_owned(),
        code: code.to_owned(),
        texts,
        counterpart,
    };
    assert_eq!(
        left.lines,
        [
            notice("circulation", "ISSUESLIP", 1, NoticeCounterpart::Written),
            notice("circulation", "ODUE", 2, NoticeCounterpart::Editable),
            notice("members", "DISCHARGE", 1, NoticeCounterpart::None),
        ]
    );
}

#[test]
fn additional_fields_say_how_many_records_fill_them() {
    let left = left(
        "CREATE TABLE `additional_fields` (`id` int, `tablename` varchar(255), `name` \
         varchar(255));\n\
         INSERT INTO `additional_fields` VALUES (1,'subscription','Shelf'),\
         (2,'aqorders','Room'),(3,'aqbasket','Process number');\n\
         CREATE TABLE `additional_field_values` (`id` int, `field_id` int, `value` \
         varchar(255));\n\
         INSERT INTO `additional_field_values` VALUES (1,2,'hidden'),(2,2,'hidden');",
    );
    // The basket's field comes, so it is not left behind.
    let field = |table: &str, name: &str, values| LeftLine::AdditionalField {
        table: table.to_owned(),
        name: name.to_owned(),
        values,
    };
    assert_eq!(
        left.lines,
        [
            field("aqorders", "Room", 2),
            field("subscription", "Shelf", 0)
        ]
    );
    assert!(!serde_json::to_string(&left).unwrap().contains("hidden"));
}

#[test]
fn frameworks_say_what_they_require() {
    let left = left(
        "CREATE TABLE `biblio_framework` (`frameworkcode` varchar(4), `frameworktext` \
         varchar(255));\n\
         INSERT INTO `biblio_framework` VALUES ('BK','Books');\n\
         CREATE TABLE `marc_tag_structure` (`tagfield` varchar(3), `mandatory` tinyint, \
         `frameworkcode` varchar(4));\n\
         INSERT INTO `marc_tag_structure` VALUES ('245',1,''),('500',0,''),('082',1,'BK');\n\
         CREATE TABLE `marc_subfield_structure` (`tagfield` varchar(3), `tagsubfield` \
         varchar(1), `mandatory` tinyint, `frameworkcode` varchar(4));\n\
         INSERT INTO `marc_subfield_structure` VALUES ('245','a',1,''),('500','a',0,''),\
         ('082','a',1,'BK');",
    );
    let framework = |code: &str, name: &str, required: [&str; 2]| LeftLine::Framework {
        code: code.to_owned(),
        name: name.to_owned(),
        required: required.map(str::to_owned).to_vec(),
    };
    assert_eq!(
        left.lines,
        [
            framework("", "", ["245", "245$a"]),
            framework("BK", "Books", ["082", "082$a"]),
        ]
    );
}

#[test]
fn rows_are_told_apart_by_what_they_say() {
    let left = left(
        "CREATE TABLE `message_queue` (`message_id` int, `content` mediumtext, `status` \
         varchar(10));\n\
         INSERT INTO `message_queue` VALUES (1,'x','sent'),(2,'x','pending'),(3,'x','failed');\n\
         CREATE TABLE `return_claims` (`id` int, `resolution` varchar(80));\n\
         INSERT INTO `return_claims` VALUES (1,NULL),(2,'FOUND');\n\
         CREATE TABLE `patron_consent` (`id` int, `type` tinytext);\n\
         INSERT INTO `patron_consent` VALUES (1,'GDPR_PROCESSING'),(2,'NEWSLETTER');\n\
         CREATE TABLE `statistics` (`type` varchar(16));\n\
         INSERT INTO `statistics` VALUES ('issue'),('localuse'),('return');\n\
         CREATE TABLE `branchtransfers` (`branchtransfer_id` int, `datearrived` datetime, \
         `datecancelled` datetime);\n\
         INSERT INTO `branchtransfers` VALUES (1,NULL,NULL),(2,'2026-01-02 00:00:00',NULL);\n\
         CREATE TABLE `account_debit_types` (`code` varchar(80), `is_system` tinyint);\n\
         INSERT INTO `account_debit_types` VALUES ('OVERDUE',1),('PHOTOCOPY',0);\n\
         CREATE TABLE `account_credit_types` (`code` varchar(80), `is_system` tinyint);\n\
         INSERT INTO `account_credit_types` VALUES ('PAYMENT',1),('RAFFLE',0);",
    );
    assert_eq!(
        left.lines,
        [
            counted(Topic::UnsentNotices, 1),
            counted(Topic::ChargeTypes, 2),
            counted(Topic::ResolvedReturnClaims, 1),
            counted(Topic::SentNotices, 2),
            counted(Topic::Statistics, 2),
            counted(Topic::EndedTransfers, 1),
            counted(Topic::PatronConsents, 1),
        ]
    );
}

/// docs/specs/migration/koha-left-behind.md, item 6a.
#[test]
fn the_options_koha_had_and_the_switch_does_not_bring_are_counted() {
    let left = left(
        "CREATE TABLE `categories` (`categorycode` varchar(10), `BlockExpiredPatronOpacActions` \
         varchar(128), `checkprevcheckout` varchar(8), `default_privacy` varchar(8), \
         `reset_password` tinyint, `min_password_length` smallint);\n\
         INSERT INTO `categories` VALUES ('ADU','follow_syspref_BlockExpiredPatronOpacActions',\
         'inherit','default',NULL,NULL),('EST','renew','yes','never',NULL,12),\
         ('INF','','no','forever',0,NULL);\n\
         CREATE TABLE `itemtypes` (`itemtype` varchar(10), `checkinmsg` varchar(255), \
         `automatic_checkin` tinyint, `checkprevcheckout` varchar(8));\n\
         INSERT INTO `itemtypes` VALUES ('LIV',NULL,0,'inherit'),('KIT','Count the hidden pieces',\
         0,'yes'),('EBK','',1,'inherit');\n\
         CREATE TABLE `issues` (`issue_id` int, `note` longtext);\n\
         INSERT INTO `issues` VALUES (1,NULL),(2,'the hidden page is torn'),(3,'');\n\
         CREATE TABLE `reserves` (`reserve_id` int, `lowestPriority` tinyint);\n\
         INSERT INTO `reserves` VALUES (1,0),(2,1);\n\
         CREATE TABLE `branches` (`branchcode` varchar(10), `branchreplyto` longtext);\n\
         INSERT INTO `branches` VALUES ('CTR',NULL),('ANX','hidden@example.org');",
    );
    assert_eq!(
        left.lines,
        [
            counted(Topic::LoanNotes, 1),
            counted(Topic::HoldsKeptLast, 1),
            counted(Topic::CategoriesExpired, 1),
            counted(Topic::CategoriesPreviousLoan, 2),
            counted(Topic::CategoriesHistory, 1),
            counted(Topic::CategoriesPasswords, 2),
            counted(Topic::ItemTypesPreviousLoan, 1),
            counted(Topic::ItemTypesCheckinMessage, 1),
            counted(Topic::ItemTypesReturnedAlone, 1),
            counted(Topic::BranchesReplyTo, 1),
        ]
    );
    // Only that there is one, never what it says.
    assert!(!serde_json::to_string(&left).unwrap().contains("hidden"));
}

/// Elzevir always offers "claims returned" (return-claims.md, item 3), so a library that did
/// not use it is told.
#[test]
fn a_library_that_did_not_use_claims_returned_is_told_that_it_is_on() {
    let with = |value: &str| {
        left(&format!(
            "CREATE TABLE `systempreferences` (`variable` varchar(50), `value` mediumtext);\n\
             INSERT INTO `systempreferences` VALUES ('ClaimReturnedLostValue',{value});"
        ))
        .lines
    };
    assert_eq!(with("''"), [LeftLine::ReturnClaimsOn]);
    assert_eq!(with("NULL"), [LeftLine::ReturnClaimsOn]);
    assert_eq!(with("'0'"), [LeftLine::ReturnClaimsOn]);
    assert_eq!(with("'3'"), []);
}

#[test]
fn a_plugin_and_its_tables_are_named() {
    let left = left(
        "CREATE TABLE `plugin_data` (`plugin_class` varchar(255), `plugin_key` varchar(255), \
         `plugin_value` mediumtext);\n\
         INSERT INTO `plugin_data` VALUES ('Koha::Plugin::Fictional','__ENABLED__','1'),\
         ('Koha::Plugin::Fictional','key','secret');\n\
         CREATE TABLE `plugin_methods` (`plugin_class` varchar(255), `plugin_method` \
         varchar(255));\n\
         INSERT INTO `plugin_methods` VALUES ('Koha::Plugin::Fictional','install');\n\
         CREATE TABLE `fictional_things` (`id` int);\n\
         INSERT INTO `fictional_things` VALUES (1),(2),(3);\n\
         CREATE TABLE `fictional_empty` (`id` int);\n\
         CREATE TABLE `smtp_servers` (`id` int);\n\
         INSERT INTO `smtp_servers` VALUES (1),(2);",
    );
    assert_eq!(
        left.lines,
        [
            counted(Topic::MailServers, 2),
            LeftLine::Plugin {
                class: "Koha::Plugin::Fictional".to_owned()
            },
            LeftLine::OtherTable {
                table: "fictional_things".to_owned(),
                rows: 3
            },
        ]
    );
}

#[test]
fn an_older_koha_without_a_column_still_reads() {
    let left = left(
        "CREATE TABLE `saved_sql` (`id` int, `report_name` varchar(255));\n\
         INSERT INTO `saved_sql` VALUES (1,'From an older Koha');",
    );
    assert_eq!(
        left.lines,
        [LeftLine::Report {
            name: "From an older Koha".to_owned(),
            last_run: None,
            number: 1,
            destination: Some(Destination::NoSource(NoSource::Unread)),
        }]
    );
}

#[test]
fn what_the_switch_reads_in_part_is_read_here_too() {
    for table in [
        "authorised_values",
        "letter",
        "statistics",
        "patron_consent",
        "branchtransfers",
        "branches",
        "categories",
        "itemtypes",
        "issues",
        "reserves",
        "systempreferences",
    ] {
        assert!(matches!(place(table), Some(Place::Read(_))), "{table}");
    }
    assert_eq!(place("saved_sql"), Some(Place::Read(Table::Reports)));
}
