// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;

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
  `orderid` varchar(50),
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
        "INSERT INTO `illrequests` VALUES (1,NULL,'A','NEW','2026-11-01',NULL,'book',NULL,'-3','a\\r\\nb'),
  (2,NULL,NULL,'NEW','2026-11-01',NULL,'book',NULL,NULL,NULL),
  (3,NULL,'A','NEW',NULL,NULL,'book',NULL,NULL,NULL);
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

/// What Koha keeps of each type of request and after each step, as recorded on the oracle by
/// `tools/koha-parity/interlibrary_switch.pl`.
const RECORDED: &str =
    include_str!("../../../../elzevir-domain/tests/data/koha-interlibrary-switch-oracle.tsv");

/// The recording as a dump, and the case of each request in the order of their numbers.
fn recorded() -> (KohaPlan, Vec<&'static str>) {
    let mut cases = Vec::new();
    let mut rows = "INSERT INTO `borrowers` VALUES
  (1,'P1','Um',NULL,'um@example.org','IL','A'),(2,'P2','Dois',NULL,'dois@example.org','IL','A');
"
    .to_owned();
    for line in RECORDED.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        match fields[..] {
            [
                "made",
                case,
                _,
                status,
                medium,
                order,
                placed,
                completed,
                ..,
            ] => {
                cases.push(case);
                let id = cases.len();
                let or_null = |given: bool, value: &str| {
                    if given {
                        format!("'{value}'")
                    } else {
                        "NULL".to_owned()
                    }
                };
                writeln!(
                    rows,
                    "INSERT INTO `illrequests` VALUES ({id},NULL,'A','{status}',{},{},{},{},NULL,'note');",
                    or_null(placed == "yes", "2026-11-01"),
                    or_null(completed == "yes", "2026-11-20"),
                    or_null(medium != "-", medium),
                    or_null(order != "-", &id.to_string()),
                )
                .unwrap();
            }
            ["said", _, name, value] => {
                writeln!(
                    rows,
                    "INSERT INTO `illrequestattributes` VALUES ({},'{name}','{value}');",
                    cases.len()
                )
                .unwrap();
            }
            _ => panic!("{line}"),
        }
    }
    (read(&rows), cases)
}

#[test]
fn each_type_koha_offers_says_what_was_asked_for() {
    let (plan, cases) = recorded();
    let said = |case: &str| {
        let at = cases.iter().position(|one| *one == case).unwrap();
        let request = &plan.interlibrary.requests[at];
        let work = &request.work;
        let fields = [
            &work.title,
            &work.author,
            &work.container,
            &work.number,
            &work.year,
            &work.edition,
            &work.pages,
        ];
        let of = format!(" of {case}");
        let fields = fields.map(|field| field.replace(&of, ""));
        format!("{:?} {}", request.kind, fields.join("|"))
    };
    for (case, expected) in [
        (
            "article",
            "Copy article_title|article_author|title|issn|published_date||pages",
        ),
        ("book", "Loan title|author||isbn|year|part_edition|"),
        (
            "chapter",
            "Copy chapter|chapter_author|title|isbn|year|part_edition|pages",
        ),
        (
            "conference",
            "Copy paper_title|paper_author|title|isbn||part_edition|",
        ),
        ("dvd", "Loan title|author|||year||"),
        ("journal", "Loan title|||issn|||"),
        ("other", "Loan title||||||"),
        ("thesis", "Loan title|author||doi|published_date||"),
    ] {
        assert_eq!(said(case), expected, "{case}");
    }
}

#[test]
fn nothing_koha_keeps_of_a_request_is_lost() {
    let (plan, cases) = recorded();
    for (request, case) in plan.interlibrary.requests.iter().zip(&cases) {
        let here = format!("{request:?}");
        for line in RECORDED.lines() {
            if let Some(kept) = line.strip_prefix(&format!("said\t{case}\t")) {
                let (name, value) = kept.split_once('\t').unwrap();
                let known = name == "requested_partners" && request.asked.len() == 2;
                assert!(known || here.contains(value), "{case}: {kept}\n{here}");
            }
        }
    }
}

#[test]
fn each_step_of_a_book_is_where_koha_left_it() {
    let (plan, cases) = recorded();
    let steps: Vec<_> = (plan.interlibrary.requests.iter().zip(&cases))
        .skip_while(|(_, case)| **case != "sent by hand")
        .map(|(request, case)| {
            assert_eq!(request.reference, "", "its own number is no partner's");
            let asked: Vec<_> = (request.asked.iter())
                .map(|code| code.as_deref().unwrap_or("?"))
                .collect();
            (*case, request.state, asked.join(","))
        })
        .collect();
    let step = |case, state, asked: &str| (case, state, asked.to_owned());
    assert_eq!(
        steps,
        [
            step("sent by hand", RequestState::Sent, "?"),
            step("reverted", RequestState::Approved, ""),
            step("asked of partners", RequestState::Sent, "P1,P2"),
            step("lent", RequestState::Received, "P1,P2"),
            step("returned", RequestState::Received, "P1,P2"),
            step("completed", RequestState::SentBack, "P1,P2"),
        ]
    );
}
