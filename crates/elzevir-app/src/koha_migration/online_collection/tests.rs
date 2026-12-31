// SPDX-License-Identifier: GPL-3.0-or-later
//! What the recording of the oracle does not have; the whole switch is in
//! `crates/elzevir/tests/koha_online.rs`.

use jiff::civil::date;
use jiff::tz::TimeZone;

use elzevir_domain::acquisitions::agreement::{AgreementState, RenewalIntent};
use elzevir_domain::acquisitions::kbart::PartialDay;

use super::super::plan;
use super::*;

const TABLES: &str = "\
CREATE TABLE `borrowers` (`borrowernumber` int);
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'ERM_AGREEMENT_STATUS','trial','Em teste');
CREATE TABLE `erm_agreements` (`agreement_id` int, `name` varchar(255), `status` varchar(80),
  `closure_reason` varchar(80), `renewal_priority` varchar(80));
CREATE TABLE `erm_agreement_relationships` (`agreement_id` int, `related_agreement_id` int,
  `relationship` varchar(80), `notes` mediumtext);
CREATE TABLE `erm_licenses` (`license_id` int, `name` varchar(255), `type` varchar(80),
  `status` varchar(80));
CREATE TABLE `erm_agreement_licenses` (`agreement_id` int, `license_id` int,
  `status` varchar(80), `uri` varchar(255));
CREATE TABLE `erm_documents` (`document_id` int, `agreement_id` int, `license_id` int,
  `file_name` varchar(255), `file_content` longblob, `physical_location` varchar(255));
CREATE TABLE `erm_eholdings_packages` (`package_id` int, `name` varchar(255),
  `content_type` varchar(80));
CREATE TABLE `erm_eholdings_titles` (`title_id` int, `biblio_id` int,
  `publication_title` mediumtext, `publication_type` varchar(80), `title_url` varchar(255));
CREATE TABLE `erm_eholdings_resources` (`title_id` int, `package_id` int, `started_on` date,
  `ended_on` date);
CREATE TABLE `erm_usage_data_providers` (`erm_usage_data_provider_id` int, `name` varchar(80),
  `service_url` varchar(80));
CREATE TABLE `erm_counter_files` (`erm_counter_files_id` int, `usage_data_provider_id` int,
  `file_content` longblob);
";

fn read(rows: &str) -> KohaOnline {
    let dump = format!("{TABLES}{rows}");
    plan(dump.as_bytes(), date(2026, 12, 1), &TimeZone::UTC)
        .unwrap()
        .online
}

#[test]
fn a_word_of_the_library_goes_to_the_note_and_the_dates_still_warn() {
    let online = read(
        "INSERT INTO `erm_agreements` VALUES (1,'Um','trial','expired','someday'),
  (2,'um','closed',NULL,'for_review');\n",
    );
    let [first, second] = online.agreements.as_slice() else {
        panic!("{online:?}")
    };
    assert_eq!(first.details.state, AgreementState::Active);
    assert_eq!(first.details.intent, RenewalIntent::Unsaid);
    // The reason has no field in an agreement that is not closed.
    assert_eq!(first.details.closed_because, "");
    assert_eq!(first.details.note, "Em teste\nexpired\nsomeday");
    assert_eq!(online.left.own_words, 2);
    assert_eq!(second.details.name, "um (2)");
    assert_eq!(second.details.intent, RenewalIntent::Review);
    assert!(!online.used, "no preference is off");
}

#[test]
fn each_relation_is_said_once_from_the_side_that_has_the_word() {
    let online = read(
        "INSERT INTO `erm_agreements` VALUES (1,'A','active',NULL,NULL),(2,'B','active',NULL,NULL),
  (3,'C','active',NULL,NULL),(4,'D','active',NULL,NULL);
INSERT INTO `erm_agreement_relationships` VALUES (1,2,'has_backfile_in',NULL),
  (2,1,'has_frontfile_in',NULL),(1,3,'related_to','Ver'),(3,1,'related_to','Ver'),
  (1,4,'has-post-cancellation-access-in',NULL),(1,9,'supersedes',NULL);\n",
    );
    let said: Vec<_> = (online.relations.iter())
        .map(|one| (one.of, one.to, one.kind))
        .collect();
    assert_eq!(
        said,
        [
            (2, 1, RelationKind::BackfilesOf),
            (1, 3, RelationKind::Related),
            (4, 1, RelationKind::AccessAfter),
        ]
    );
    assert_eq!(online.agreements[0].details.note, "Ver");
    assert_eq!(online.agreements[2].details.note, "");
}

#[test]
fn a_license_of_no_agreement_is_named_and_a_document_of_one_goes_to_its_agreement() {
    let online = read(
        "INSERT INTO `erm_agreements` VALUES (1,'A','active',NULL,NULL);
INSERT INTO `erm_licenses` VALUES (1,'Usada','local','active'),(2,'Solta','local','active');
INSERT INTO `erm_agreement_licenses` VALUES (1,1,'controlling','gaveta 3');
INSERT INTO `erm_documents` VALUES (1,NULL,1,'licenca.txt','texto',NULL),
  (2,1,NULL,NULL,NULL,'Pasta 3'),(3,1,NULL,'sumido.txt',NULL,NULL);\n",
    );
    assert_eq!(online.left.licenses, ["Solta"]);
    let details = &online.agreements[0].details;
    assert_eq!(
        details.terms[0].address, "",
        "what is no address is said in the note"
    );
    assert_eq!(details.terms[0].note, "gaveta 3");
    assert_eq!(details.note, "Pasta 3\nsumido.txt");
    assert_eq!(online.left.unread, 1);
    let [file] = online.files.as_slice() else {
        panic!("{online:?}")
    };
    assert_eq!((file.agreement, file.name.as_str()), (1, "licenca.txt"));
}

#[test]
fn a_title_is_read_as_the_row_of_a_file() {
    let online = read(
        "INSERT INTO `erm_eholdings_packages` VALUES (1,'P','EBook'),(2,'p','Cassetes');
INSERT INTO `erm_eholdings_titles` VALUES (1,7,'\"O rio\"\\tcheio','ebook','sem endereco'),
  (2,NULL,'Sem pacote','journal',NULL);
INSERT INTO `erm_eholdings_resources` VALUES (1,1,'2020-02-01',NULL),(1,2,NULL,NULL);\n",
    );
    assert_eq!(online.packages[1].details.name, "p (2)");
    assert_eq!(online.packages[1].details.note, "Cassetes");
    assert_eq!(
        (online.left.titles_in_no_package, online.left.odd_titles),
        (1, 2)
    );
    let [first, second] = online.titles.as_slice() else {
        panic!("{online:?}")
    };
    let title = &first.titles[0].title;
    assert_eq!(title.title, "\"O rio\" cheio");
    assert!(title.is_book);
    assert_eq!(title.address, "");
    // The day typed in the package, for the title says none.
    assert_eq!(title.first.day, Some(PartialDay::Day(date(2020, 2, 1))));
    assert_eq!(second.titles[0].title.first.day, None);
    assert_eq!(first.ties[0].biblionumber, 7);
    assert_eq!(second.ties[0].package, 2);
}

#[test]
fn a_service_without_an_address_leaves_its_reports() {
    let online = read(
        "INSERT INTO `erm_usage_data_providers` VALUES (1,'Com','https://uso.example'),
  (2,'Sem','');
INSERT INTO `erm_counter_files` VALUES (2,1,'segundo'),(1,1,'primeiro'),(3,2,'outro'),
  (4,1,NULL);\n",
    );
    assert_eq!(online.platforms.len(), 1);
    assert!(!online.platforms[0].details.in_use);
    assert_eq!(online.left.providers, ["Sem"]);
    assert_eq!(online.left.unread, 1);
    let read: Vec<_> = online
        .usage
        .iter()
        .map(|file| file.bytes.as_slice())
        .collect();
    assert_eq!(
        read,
        [&b"primeiro"[..], b"segundo"],
        "in the order they were sent"
    );
}
