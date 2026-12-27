// SPDX-License-Identifier: GPL-3.0-or-later

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::super::plan;
use super::*;

const TABLES: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `email` text, `categorycode` varchar(10), `branchcode` varchar(10));
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('A','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('PARC','Parceiras'),('IL','Outra');
CREATE TABLE `illrequests` (`illrequest_id` bigint, `borrowernumber` int, `branchcode` varchar(50),
  `status` varchar(50), `placed` date, `completed` date, `medium` varchar(30),
  `cost` varchar(20), `notesopac` mediumtext);
CREATE TABLE `illrequestattributes` (`illrequest_id` bigint, `type` varchar(200),
  `value` mediumtext);
";

fn read(rows: &str) -> KohaPlan {
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    plan(
        format!("{TABLES}{rows}").as_bytes(),
        date(2026, 12, 1),
        &zone,
    )
    .unwrap()
}

#[test]
fn each_status_of_koha_has_a_state_on_both_sides() {
    use RequestKind::{Copy, Loan};
    use RequestState::{Approved, Asked, CameBack, Delivered, Received, Sent, SentBack};
    for (status, ours, ours_copy, theirs) in [
        ("NEW", Asked, Asked, Asked),
        ("QUEUED", Asked, Asked, Asked),
        ("REQREV", Approved, Approved, Approved),
        ("CANCREQ", Approved, Approved, Approved),
        ("REQ", Sent, Sent, Approved),
        ("GENREQ", Sent, Sent, Approved),
        ("CHK", Received, Delivered, Approved),
        ("RET", Received, Delivered, Approved),
        ("COMP", SentBack, Delivered, CameBack),
    ] {
        assert_eq!(state_of(status, false, Loan), Some(ours), "{status}");
        assert_eq!(state_of(status, false, Copy), Some(ours_copy), "{status}");
        assert_eq!(state_of(status, true, Loan), Some(theirs), "{status}");
    }
    assert_eq!(state_of("COMP", true, Copy), Some(Delivered));
    assert_eq!(state_of("WAITING_THERE", false, Loan), None);
}

#[test]
fn the_partners_are_of_the_category_the_library_chose_and_leave_the_patrons() {
    let plan = read(
        "INSERT INTO `systempreferences` VALUES ('ILLPartnerCode','PARC');
INSERT INTO `borrowers` VALUES (1,'P1','Um','Biblioteca','sem arroba','PARC','A'),
  (2,'P2','Dois',NULL,NULL,'IL','A');
",
    );
    let read = &plan.interlibrary;
    assert!(!read.used, "no preference is off");
    let names: Vec<_> = read.partners.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Biblioteca Um"]);
    assert_eq!(read.partners[0].email, "", "what is no address is left out");
    let patrons: Vec<_> = plan.patrons.iter().map(|one| one.borrowernumber).collect();
    assert_eq!(patrons, [2]);
}

#[test]
fn what_is_too_long_is_cut_and_what_is_no_request_is_counted() {
    let long = "x".repeat(RequestField::Title.most() + 1);
    let plan = read(&format!(
        "INSERT INTO `illrequests` VALUES (1,NULL,'A','NEW','2026-11-01',NULL,'book','-3','a\\r\\nb'),
  (2,NULL,NULL,'NEW','2026-11-01',NULL,'book',NULL,NULL),
  (3,NULL,'A','NEW',NULL,NULL,'book',NULL,NULL);
INSERT INTO `illrequestattributes` VALUES (1,'title','{long}');
"
    ));
    let read = &plan.interlibrary;
    assert_eq!((read.requests.len(), read.requests_left), (1, 2));
    let request = &read.requests[0];
    assert_eq!(
        request.work.title.chars().count(),
        RequestField::Title.most()
    );
    assert_eq!(request.note, "a\nb");
    assert_eq!(request.cost, None);
    // The whole of what was cut, and the amount below zero, are in the comment.
    let said = &request.comments[0].text;
    assert!(said.contains(&long) && said.contains("cost: -3"), "{said}");
    assert_eq!(read.cut, 1);
}
