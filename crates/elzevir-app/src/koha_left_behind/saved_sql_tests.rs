// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements here are fictional, written for these tests in the shapes people save in
//! Koha. None is a report of a library.

use std::collections::BTreeSet;

use super::*;
use crate::reports::model::EntityId;
use crate::reports::ready::Ready;

fn ready(name: &str) -> Destination {
    Destination::Ready(name.to_owned())
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn assemble(entities: &[&str], without: &[&str]) -> Destination {
    Destination::Assemble {
        entities: owned(entities),
        without: owned(without),
    }
}

/// One statement for each entry of the acceptance corpus, in its order
/// (docs/specs/operations/report-acceptance-corpus.md, section 2).
#[expect(clippy::too_many_lines, reason = "one statement for each entry")]
fn corpus() -> [(&'static str, Destination); 28] {
    [
        (
            "SELECT items.barcode, biblio.title, IFNULL(items.itemcallnumber, \
             ExtractValue(m.metadata, '//datafield')) AS shelf, \
             IF(issues.issue_id IS NULL, 'No', 'Yes') AS lent \
             FROM items JOIN biblio ON items.biblionumber = biblio.biblionumber \
             LEFT JOIN biblio_metadata m ON m.biblionumber = biblio.biblionumber \
             LEFT JOIN itemtypes ON itemtypes.itemtype = items.itype \
             LEFT JOIN issues ON issues.itemnumber = items.itemnumber \
             ORDER BY items.dateaccessioned DESC",
            ready("items"),
        ),
        (
            "SELECT b.biblionumber, b.title FROM biblio b LEFT JOIN biblioitems USING \
             (biblionumber) WHERE b.biblionumber BETWEEN <<First number>> AND <<Last number>>",
            ready("works-by-number"),
        ),
        (
            "SELECT p.surname, a.attribute, i.date_due, v.lib FROM issues i JOIN borrowers p \
             USING (borrowernumber) LEFT JOIN borrower_attributes a ON a.borrowernumber = \
             p.borrowernumber AND a.code = 'EXAMPLE' JOIN items t USING (itemnumber) LEFT JOIN \
             authorised_values v ON v.category = 'WITHDRAWN' ORDER BY i.issuedate DESC",
            ready("open-loans-with-field"),
        ),
        (
            "SELECT surname, email FROM borrowers ORDER BY dateenrolled DESC",
            ready("patrons-by-enrolment"),
        ),
        (
            "SELECT p.surname, DATEDIFF(CURDATE(), i.date_due) AS `Days late` FROM issues i \
             JOIN borrowers p USING (borrowernumber) WHERE i.date_due < CURDATE() AND \
             i.returndate IS NULL ORDER BY `Days late` DESC",
            ready("overdue-loans"),
        ),
        (
            "SELECT p.surname, b.title FROM reserves r JOIN borrowers p USING (borrowernumber) \
             JOIN biblio b USING (biblionumber) WHERE EXISTS (SELECT 1 FROM action_logs l \
             WHERE l.user = r.borrowernumber AND l.interface = 'opac') -- only from the OPAC\n \
             AND r.cancellationdate IS NULL",
            ready("holds-from-patrons"),
        ),
        (
            "SELECT b.title, h.branchname, c.branchname FROM items i JOIN biblio b USING \
             (biblionumber) LEFT JOIN branches h ON h.branchcode = i.homebranch LEFT JOIN \
             branches c ON c.branchcode = i.holdingbranch WHERE i.withdrawn = 1",
            ready("withdrawn-items"),
        ),
        (
            "SELECT b.title, COUNT(*) AS times FROM biblio AS b JOIN items i USING \
             (biblionumber) JOIN old_issues AS o USING (itemnumber) GROUP BY b.title ORDER BY \
             times DESC; -- all of them",
            ready("titles-by-loans"),
        ),
        (
            "SELECT b.title, p.surname, o.returndate FROM old_issues o LEFT JOIN items i USING \
             (itemnumber) LEFT JOIN biblio b USING (biblionumber) LEFT JOIN borrowers p USING \
             (borrowernumber) ORDER BY o.returndate DESC",
            ready("returned-loans"),
        ),
        (
            "SELECT s.datetime, b.title FROM statistics s LEFT JOIN items i USING (itemnumber) \
             LEFT JOIN biblio b USING (biblionumber) WHERE s.type = 'renew' ORDER BY \
             s.datetime DESC LIMIT 200",
            ready("latest-renewals"),
        ),
        (
            "SELECT p.surname, (SELECT branchname FROM branches WHERE branchcode = \
             i.branchcode), 'OPEN' FROM issues i JOIN borrowers p USING (borrowernumber) UNION \
             ALL SELECT p.surname, NULL, 'CLOSED' FROM old_issues o JOIN borrowers p USING \
             (borrowernumber) ORDER BY 1",
            ready("loan-history"),
        ),
        (
            "SELECT p.surname, COUNT(o.issue_id) AS n FROM borrowers p JOIN old_issues o ON \
             o.borrowernumber = p.borrowernumber GROUP BY p.borrowernumber ORDER BY n DESC \
             LIMIT 10",
            ready("patrons-by-loans"),
        ),
        (
            "SELECT title, itemcallnumber FROM items LEFT JOIN biblio USING (biblionumber) \
             WHERE barcode IS NULL OR barcode = '' ORDER BY itemcallnumber",
            ready("items-without-barcode"),
        ),
        (
            "SELECT barcode FROM items WHERE datelastseen < '2026-01-01' OR datelastseen IS \
             NULL",
            ready("items-not-seen"),
        ),
        (
            "SELECT s.datetime, p.surname FROM statistics s LEFT JOIN borrowers p USING \
             (borrowernumber) WHERE s.type = 'login' AND s.datetime > DATE_SUB(NOW(), INTERVAL \
             30 DAY)",
            Destination::NoSource(NoSource::SignIns),
        ),
        (
            "SELECT author, COUNT(*) FROM biblio WHERE author IS NOT NULL AND author <> '' \
             GROUP BY author ORDER BY author",
            ready("authors"),
        ),
        (
            "SELECT i.barcode, i.replacementprice, i.itemnotes_nonpublic, i.renewals, b.title \
             FROM items i LEFT JOIN biblio b ON (i.biblionumber = b.biblionumber) LEFT JOIN \
             biblioitems n ON (i.biblioitemnumber = n.biblioitemnumber)",
            ready("items-in-full"),
        ),
        (
            "SELECT biblionumber FROM biblio_metadata WHERE metadata NOT LIKE '%tag=\"001\"%'",
            Destination::NoSource(NoSource::MarcRecord),
        ),
        (
            "SELECT DATE(issuedate) AS day, COUNT(*) FROM old_issues WHERE issuedate BETWEEN \
             <<From|date>> AND <<To|date>> AND DAYOFWEEK(issuedate) NOT IN (1,7) GROUP BY \
             DATE(issuedate)",
            ready("checkouts-by-day"),
        ),
        (
            "SELECT b.title, COUNT(*) n FROM issues i JOIN items USING (itemnumber) JOIN \
             biblio b USING (biblionumber) GROUP BY b.biblionumber ORDER BY n DESC LIMIT 20",
            ready("titles-on-loan"),
        ),
        (
            "SELECT b.title, i.barcode FROM biblio b JOIN items i USING (biblionumber) WHERE \
             i.itemcallnumber BETWEEN <<From>> AND <<To>>",
            ready("items-on-the-shelf"),
        ),
        (
            "SELECT p.surname, SUM(a.amountoutstanding) owed FROM borrowers p JOIN \
             accountlines a USING (borrowernumber) GROUP BY p.borrowernumber HAVING \
             SUM(a.amountoutstanding) > 0 ORDER BY owed DESC LIMIT 50",
            ready("patrons-who-owe"),
        ),
        (
            "SELECT title, copyrightdate FROM biblio WHERE copyrightdate BETWEEN <<From>> AND \
             <<To>>",
            ready("publication-years"),
        ),
        (
            "SELECT publishercode, COUNT(*) FROM biblioitems WHERE publishercode IS NOT NULL \
             AND publishercode != '' GROUP BY publishercode LIMIT 50",
            ready("publishers"),
        ),
        (
            "SELECT p.surname, b.title FROM issues i JOIN borrowers p USING (borrowernumber) \
             JOIN items USING (itemnumber) JOIN biblio b USING (biblionumber) WHERE \
             DATE(i.date_due) = CURDATE() AND i.returndate IS NULL",
            ready("due-today"),
        ),
        (
            "SELECT b.title, b.author, COUNT(i.issue_id) FROM issues i JOIN items USING \
             (itemnumber) JOIN biblio b USING (biblionumber) GROUP BY b.biblionumber, b.author",
            ready("titles-on-loan-with-author"),
        ),
        (
            "SELECT p.surname FROM issues i JOIN borrowers p USING (borrowernumber) WHERE \
             DATE(i.issuedate) = CURDATE()",
            ready("lent-today"),
        ),
        (
            "SELECT p.surname FROM issues i JOIN borrowers p USING (borrowernumber) JOIN items \
             t USING (itemnumber) WHERE DATE(i.issuedate) = CURDATE() AND t.itype = 'EX'",
            ready("lent-today-by-material"),
        ),
    ]
}

#[test]
fn each_entry_of_the_corpus_has_one_destination() {
    for (at, (sql, goes)) in corpus().into_iter().enumerate() {
        assert_eq!(destination(sql), goes, "C-{:02}", at + 1);
    }
}

#[test]
fn a_ready_report_is_one_elzevir_brings() {
    for (_, goes) in corpus() {
        if let Destination::Ready(name) = goes {
            assert!(Ready::by_name(&name).is_some(), "{name}");
        }
    }
}

#[test]
fn a_condition_the_ready_report_does_not_have_makes_it_one_to_assemble() {
    for (sql, entities) in [
        // The same words, asking something else.
        (
            "SELECT barcode FROM items WHERE withdrawn = 0",
            &["item"][..],
        ),
        (
            "SELECT barcode FROM items WHERE barcode IS NOT NULL",
            &["item"],
        ),
        (
            "SELECT barcode FROM items WHERE datelastseen > '2026-01-01'",
            &["item"],
        ),
        ("SELECT 1 FROM issues WHERE date_due > CURDATE()", &["loan"]),
        (
            "SELECT 1 FROM issues WHERE date_due < '2026-01-01'",
            &["loan"],
        ),
        // One condition more.
        (
            "SELECT 1 FROM issues WHERE date_due < CURDATE() AND branchcode = 'EX'",
            &["loan"],
        ),
        (
            "SELECT surname FROM borrowers WHERE categorycode = 'EX'",
            &["patron"],
        ),
        (
            "SELECT author, COUNT(*) FROM biblio WHERE datecreated > '2026-01-01' GROUP BY \
             author",
            &["work"],
        ),
        // One table more.
        (
            "SELECT i.barcode FROM items i JOIN aqorders_items a USING (itemnumber)",
            &["item", "order_line"],
        ),
        // Counted by something else.
        (
            "SELECT itype, COUNT(*) FROM items GROUP BY itype",
            &["item"],
        ),
        (
            "SELECT branchcode, COUNT(*) FROM old_issues GROUP BY branchcode",
            &["loan"],
        ),
    ] {
        assert_eq!(destination(sql), assemble(entities, &[]), "{sql}");
    }
}

#[test]
fn withdrawn_is_written_in_more_than_one_way() {
    for condition in [
        "withdrawn = 1",
        "withdrawn <> 0",
        "withdrawn != 0",
        "withdrawn > 0",
    ] {
        let sql = format!("SELECT barcode FROM items WHERE {condition}");
        assert_eq!(destination(&sql), ready("withdrawn-items"), "{condition}");
    }
}

#[test]
fn what_no_entity_stands_for_is_named() {
    assert_eq!(
        destination("SELECT * FROM borrowers JOIN example_plugin_table USING (borrowernumber)"),
        assemble(&["patron"], &["example_plugin_table"])
    );
    assert_eq!(
        destination("SELECT * FROM club_enrollments, clubs c WHERE c.id = club_id"),
        Destination::NoSource(NoSource::Tables(owned(&["club_enrollments", "clubs"])))
    );
    assert_eq!(
        destination("SELECT type, SUM(value) FROM statistics WHERE type IN ('payment','issue')"),
        assemble(&["movement", "account_line"], &[])
    );
    assert_eq!(
        destination("SELECT title, metadata FROM biblio JOIN biblio_metadata USING (biblionumber)"),
        assemble(&["work"], &["biblio_metadata"])
    );
}

#[test]
fn a_text_that_names_no_table_is_not_guessed() {
    for sql in [
        "",
        "SELECT 1",
        "-- FROM items",
        "/* SELECT * FROM items",
        "SELECT 'FROM items'",
        "SELECT `never closed FROM items",
        "FROM",
        "JOIN (",
        "SELECT EXTRACT(YEAR FROM day)",
    ] {
        assert_eq!(
            destination(sql),
            Destination::NoSource(NoSource::Unread),
            "{sql}"
        );
    }
}

#[test]
fn names_are_read_however_they_are_written() {
    for sql in [
        "select BARCODE from koha.`items` where WITHDRAWN = 1",
        "SELECT barcode\nFROM\n  items -- the Items\n# all\nWHERE /* only */ withdrawn = 1;",
        "SELECT 'it''s', \"a \\\" b\" FROM items AS i WHERE i.withdrawn = 1",
    ] {
        assert_eq!(destination(sql), ready("withdrawn-items"), "{sql}");
    }
}

#[test]
fn a_text_too_long_to_read_whole_is_never_said_to_be_ready() {
    let long = format!(
        "SELECT barcode FROM items {} WHERE withdrawn = 1",
        "é".repeat(MAX_TEXT)
    );
    assert_eq!(destination(&long), assemble(&["item"], &[]));
}

#[test]
fn every_table_with_a_source_is_one_of_koha_and_every_entity_one_of_the_model() {
    let koha: serde_json::Value =
        serde_json::from_str(include_str!("../../../../data/koha-26.05/tables.json")).unwrap();
    let koha: BTreeSet<&str> = (koha["tables"].as_array().unwrap().iter())
        .map(|name| name.as_str().unwrap())
        .collect();
    let model: BTreeSet<&str> = (EntityId::ALL.into_iter())
        .map(|id| id.entity().name)
        .collect();
    // The names between quotes of the list itself, so that a wrong one cannot hide.
    let code = include_str!("saved_sql.rs");
    let (_, list) = code.split_once("Some(match table {").unwrap();
    let (list, _) = list.split_once("_ => return None").unwrap();
    for name in list.split('"').skip(1).step_by(2) {
        assert!(koha.contains(name) || model.contains(name), "{name}");
    }
    let mut stands = 0;
    for table in koha {
        if let Some(Source::Entities(names)) = source(table) {
            stands += 1;
            assert!(names.iter().all(|name| model.contains(name)), "{table}");
        }
    }
    assert!(stands > 20);
}
