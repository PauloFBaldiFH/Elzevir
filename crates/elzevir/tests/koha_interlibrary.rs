// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's requests to other libraries through the whole switch
//! (docs/specs/circulation/interlibrary-loan.md, section 10), with fictional data.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('ILLModule','1'),
  ('ILLHiddenRequestStatuses','DONE_THERE'),
  ('ILLModuleDisclaimerByType','all:\\n text: <p>Paga o correio?</p>\\n av_category_code: YES_NO\\narticle:\\n bypass: 1\\n');
CREATE TABLE `letter` (`id` int, `module` varchar(20), `code` varchar(20),
  `branchcode` varchar(10), `is_html` tinyint(1), `title` varchar(200), `content` mediumtext,
  `message_transport_type` varchar(20), `lang` varchar(25));
INSERT INTO `letter` VALUES (1,'ill','ILL_PICKUP_READY','',0,'Chegou',
  'O pedido [% illrequest.illrequest_id %] chegou.','email','default');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text, `branchillemail` text);
INSERT INTO `branches` VALUES ('FICTRA','Central','pedidos@example.org');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto'),('IL','Interlibrary Loan');
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'ILL_STATUS_ALIAS','MAIL','No correio','A caminho'),
  (2,'YES_NO','1','Sim',NULL),(3,'YES_NO','0','Não',NULL);
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `firstname` text, `email` text, `branchcode` varchar(10), `categorycode` varchar(10),
  `userid` varchar(75), `password` varchar(72), `flags` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','Ana',NULL,'FICTRA','ADU',NULL,NULL,NULL),
  (5,'X5','Fictício','Caio',NULL,'FICTRA','ADU','caio',NULL,1),
  (2,'BR-UM','Biblioteca Fictícia Um',NULL,'um@example.org','FICTRA','IL',NULL,NULL,NULL),
  (3,'BR-DOIS','Biblioteca Fictícia Dois',NULL,'dois@example.org','FICTRA','IL',NULL,NULL,NULL),
  (4,'BR-TRES','Biblioteca Fictícia Um',NULL,NULL,'FICTRA','IL',NULL,NULL,NULL);
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text);
INSERT INTO `itemtypes` VALUES ('FICTLONG','Longo');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `ccode` varchar(80), `location` varchar(80), `homebranch` varchar(10),
  `holdingbranch` varchar(10));
INSERT INTO `items` VALUES (1,1,'ILL-15','FICTLONG',NULL,NULL,'FICTRA','FICTRA'),
  (2,2,'NOSSO','FICTLONG',NULL,NULL,'FICTRA','FICTRA');
CREATE TABLE `issues` (`issue_id` int, `borrowernumber` int, `itemnumber` int,
  `date_due` datetime, `branchcode` varchar(10), `issuedate` datetime);
INSERT INTO `issues` VALUES (1,1,1,'2026-12-20 23:59:00','FICTRA','2026-12-01 10:00:00'),
  (2,3,2,'2026-12-20 23:59:00','FICTRA','2026-12-01 10:00:00');
CREATE TABLE `illbatches` (`ill_batch_id` int, `name` varchar(100), `backend` varchar(20),
  `patron_id` int, `library_id` varchar(10), `status_code` varchar(20));
INSERT INTO `illbatches` VALUES (7,'Lote fictício','Standard',1,'FICTRA','IN_PROGRESS'),
  (8,'','Standard',NULL,NULL,'NEW'),(9,'Lote fictício.','Standard',1,'FICTRA','NEW'),
  (10,'De ninguém','Standard',NULL,NULL,'NEW'),(12,'De outra','Standard',1,'SUMIU','GONE');
CREATE TABLE `illbatch_statuses` (`id` int, `name` varchar(100), `code` varchar(20),
  `is_system` tinyint(1));
INSERT INTO `illbatch_statuses` VALUES (1,'New','NEW',1),(2,'In progress','IN_PROGRESS',1);
CREATE TABLE `illrequests` (`illrequest_id` bigint, `borrowernumber` int, `biblio_id` int,
  `due_date` datetime, `branchcode` varchar(50), `status` varchar(50),
  `status_alias` varchar(80), `placed` date, `updated` timestamp, `completed` date,
  `medium` varchar(30), `accessurl` varchar(500), `cost` varchar(20), `price_paid` varchar(20),
  `notesopac` mediumtext, `notesstaff` mediumtext, `orderid` varchar(50),
  `backend` varchar(20), `batch_id` int);
INSERT INTO `illrequests` VALUES
  (11,1,NULL,NULL,'FICTRA','NEW',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,'Do leitor','Da equipe',NULL,'Standard',7),
  (12,1,NULL,NULL,'FICTRA','QUEUED',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',8),
  (13,1,NULL,NULL,'FICTRA','GENREQ',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'article',NULL,'12.50','caro',NULL,NULL,'L-9','Standard',NULL),
  (14,1,NULL,NULL,'FICTRA','REQ','MAIL','2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',NULL),
  (15,1,1,'2026-12-20 00:00:00','FICTRA','CHK',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',NULL),
  (16,1,NULL,NULL,'FICTRA','COMP','GONE','2026-11-01','2026-11-02 10:00:00','2026-11-20','book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',NULL),
  (17,2,NULL,NULL,'FICTRA','REQ',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',NULL),
  (18,99,NULL,NULL,'FICTRA','CANCREQ',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',NULL),
  (19,NULL,NULL,NULL,'FICTRA','DONE_THERE',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'chapter',NULL,NULL,NULL,NULL,NULL,NULL,'Fictional',NULL),
  (20,1,NULL,NULL,'FICTRA','WAITING_THERE',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Fictional',NULL),
  (21,1,NULL,NULL,'SUMIU','NEW',NULL,'2026-11-01','2026-11-02 10:00:00',NULL,'book',NULL,NULL,NULL,NULL,NULL,NULL,'Standard',NULL);
CREATE TABLE `illrequestattributes` (`illrequest_id` bigint, `backend` varchar(80),
  `type` varchar(200), `value` mediumtext, `readonly` tinyint(1));
INSERT INTO `illrequestattributes` VALUES (11,'Standard','title','Livro raro',1),
  (11,'Standard','author','Autora Fictícia',1),(11,'Standard','isbn','9780306406157',1),
  (11,'Standard','issn','0000-0000',1),
  (13,'Standard','title','Revista Fictícia',1),(13,'Standard','article_title','Um artigo',1),
  (13,'Standard','pages','10-12',1),(13,'Standard','cor','azul',1),
  (13,'Standard','requested_partners','um@example.org; dois@example.org; fora@example.org',1),
  (15,'Standard','title','Livro emprestado',1);
CREATE TABLE `illcomments` (`illcomment_id` int, `illrequest_id` bigint, `borrowernumber` int,
  `comment` text, `timestamp` timestamp);
INSERT INTO `illcomments` VALUES (1,11,5,'Liguei para lá','2026-11-03 09:00:00');
";

fn record(number: usize) -> String {
    format!(
        "INSERT INTO `biblio_metadata` VALUES ({number},{number},'marcxml','MARC21','<record \
         xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>\
         <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Livro {number}\
         </subfield></datafield><datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield \
         code=\"c\">{number}</subfield><subfield code=\"d\">{number}</subfield></datafield>\
         </record>');\n"
    )
}
fn switch(dump: &str, dir: &Path) -> Output {
    let sql = dir.join("koha.sql");
    std::fs::write(&sql, dump).unwrap();
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["switch-from-koha", "--rehearsal", "--data-dir"])
        .args([dir.join("data"), sql])
        .env_remove("ELZEVIR_SERIAL")
        .env("TZ", "UTC")
        .output()
        .unwrap()
}

fn rows(dir: &Path, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(dir.join("data/elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The report of the switch of `dump`.
fn switched(dump: &str, dir: &Path) -> String {
    let output = switch(dump, dir);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn partners_and_requests_come_where_koha_left_them() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(&format!("{DUMP}{}{}", record(1), record(2)), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT name || '|' || code || '|' || email || '|' || in_use
             FROM partner_libraries ORDER BY id"
        ),
        [
            "Biblioteca Fictícia Um|BR-UM|um@example.org|1",
            "Biblioteca Fictícia Dois|BR-DOIS|dois@example.org|1",
            "Biblioteca Fictícia Um (BR-TRES)|BR-TRES||1",
            "Koha|Koha||0",
        ]
    );
    // One partner has a loan, so it stays a patron as well.
    assert_eq!(
        rows(dir, "SELECT cardnumber FROM patrons ORDER BY cardnumber"),
        ["BR-DOIS", "X1", "X5"]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT r.id || '|' || r.direction || '|' || r.kind || '|' || r.state || '|' ||
                    coalesce(p.cardnumber, '-') || '|' || coalesce(l.code, '-') || '|' ||
                    r.over_limit || '|' || coalesce(r.cancel_asked_on, '-') || '|' ||
                    coalesce(r.finished_on, '-') || '|' || r.title
             FROM interlibrary_requests r LEFT JOIN patrons p ON p.id = r.patron_id
             LEFT JOIN partner_libraries l ON l.id = r.partner_id ORDER BY r.id"
        ),
        [
            "11|ours|loan|asked|X1|-|0|-|-|Livro raro",
            "12|ours|loan|asked|X1|-|1|-|-|Koha 12",
            "13|ours|copy|sent|X1|Koha|0|-|-|Um artigo",
            "14|ours|loan|sent|X1|Koha|0|-|-|Koha 14",
            "15|ours|loan|received|X1|Koha|0|-|-|Livro emprestado",
            "16|ours|loan|sent_back|X1|Koha|0|-|2026-11-20|Koha 16",
            "17|theirs|loan|approved|-|BR-UM|0|-|-|Koha 17",
            "18|ours|loan|approved|-|-|0|2026-11-01|-|Koha 18",
            "19|ours|copy|delivered|-|-|0|-|2026-11-02|Koha 19",
            "20|ours|loan|approved|X1|-|0|-|-|Koha 20",
        ]
    );
    // Whom it was asked of, and what each answered, as far as Koha says.
    assert_eq!(
        rows(
            dir,
            "SELECT a.request_id || '|' || l.code || '|' || coalesce(a.accepted, '-')
             FROM interlibrary_asks a JOIN partner_libraries l ON l.id = a.partner_id
             ORDER BY a.request_id, a.position"
        ),
        [
            "13|BR-UM|-",
            "13|BR-DOIS|-",
            "13|Koha|-",
            "14|Koha|-",
            "15|Koha|1",
            "16|Koha|1",
        ]
    );
    for line in [
        "requests to other libraries: 10 brought; partner libraries: 3; batches of requests: 3",
        "the module of the interlibrary loans is on",
        "books of partners that are here, which are told from the library's own: 1",
        "requests whose patron did not come, which name nobody: 1",
        "requests of a branch that did not come, left out: 1",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
    assert!(!report.contains("Fictícia"), "a name in the report");
}

#[test]
fn what_was_asked_and_what_has_no_field_here_come_too() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    switched(&format!("{DUMP}{}{}", record(1), record(2)), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT r.author || '|' || r.number || '|' || r.note || '|' || r.reference || '|' ||
                    r.container || '|' || r.pages || '|' || coalesce(r.cost, '-') || '|' ||
                    coalesce(r.paid, '-')
             FROM interlibrary_requests r WHERE r.id IN (11, 13) ORDER BY r.id"
        ),
        [
            "Autora Fictícia|9780306406157|Do leitor||||-|-",
            "|||L-9|Revista Fictícia|10-12|1250|-",
        ]
    );
    // What has no field here is in the comments, and nothing is lost.
    assert_eq!(
        rows(
            dir,
            "SELECT c.request_id || ' ' || c.said_on || ' ' || coalesce(a.login || ': ', '') || c.text
             FROM interlibrary_comments c LEFT JOIN staff_accounts a ON a.id = c.said_by
             WHERE c.request_id IN (11, 13, 14) ORDER BY c.id"
        ),
        [
            "11 2026-11-02 Koha: NEW\nbackend: Standard\nmedium: book\n\
             notesstaff: Da equipe\nissn: 0000-0000",
            "11 2026-11-03 caio: Liguei para lá",
            "13 2026-11-02 Koha: GENREQ\nbackend: Standard\nmedium: article\n\
             price_paid: caro\ncor: azul\n\
             requested_partners: um@example.org; dois@example.org; fora@example.org",
            "14 2026-11-02 Koha: REQ\nbackend: Standard\nmedium: book",
        ]
    );
}

#[test]
fn the_terms_and_the_texts_of_koha_come() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(&format!("{DUMP}{}{}", record(1), record(2)), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT coalesce(loan_terms, '-') || '|' || coalesce(loan_terms_answers, '-') ||
                    '|' || coalesce(copy_terms, '-')
             FROM opac_account_settings"
        ),
        ["Paga o correio?|Não\nSim|-"]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT subject || '|' || body FROM notice_texts WHERE kind = 'ILL_PICKUP_READY'"
        ),
        ["Chegou|O pedido {number} chegou."]
    );
    for line in [
        "policy choices: opac.interlibrary.loan_terms brought",
        "types of request with other terms in Koha, which take here those of the books or of \
         the copies: chapter, conference",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
}

#[test]
fn the_names_of_the_library_and_the_address_of_the_branch_come() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(&format!("{DUMP}{}{}", record(1), record(2)), dir);
    assert!(report.contains("policy choices: opac.interlibrary.status_names brought"));
    assert_eq!(
        rows(
            dir,
            "SELECT status_names FROM opac_account_settings
             UNION ALL SELECT requests_email FROM branches WHERE name = 'Central'
             UNION ALL SELECT id || '|' || label || '|' || public_label
                 FROM interlibrary_requests WHERE label <> ''"
        ),
        [
            "No correio | A caminho",
            "pedidos@example.org",
            "14|No correio|A caminho"
        ]
    );
    // A name that left the list is one Koha does not show either; it is not lost.
    assert_eq!(
        rows(
            dir,
            "SELECT text FROM interlibrary_comments WHERE request_id = 16"
        ),
        ["Koha: COMP\nstatus_alias: GONE\nbackend: Standard\nmedium: book"]
    );
}

#[test]
fn the_book_of_a_partner_is_told_from_ours_and_the_next_request_has_a_new_number() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    switched(&format!("{DUMP}{}{}", record(1), record(2)), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT a.request_id || '|' || i.barcode || '|' || a.wanted_back || '|' ||
                    n.opac_hidden
             FROM interlibrary_arrivals a JOIN items i ON i.id = a.item_id
             JOIN instances n ON n.id = a.instance_id"
        ),
        ["15|ILL-15|2026-12-20|1"]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT i.barcode FROM items i JOIN instances n ON n.id = i.instance_id
             WHERE n.opac_hidden = 0"
        ),
        ["NOSSO"]
    );
    assert_eq!(
        rows(
            dir,
            "SELECT CAST(seq AS TEXT) FROM sqlite_sequence WHERE name = 'interlibrary_requests'"
        ),
        ["20"]
    );
    // The log counts them and names nobody.
    assert_eq!(
        rows(
            dir,
            "SELECT CAST(count(*) AS TEXT) FROM audit_log
             WHERE kind = 'koha.bring_interlibrary' AND command LIKE '%Livro raro%'"
        ),
        ["0"]
    );
}

#[test]
fn a_koha_with_the_module_off_keeps_it_off() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let dump =
        format!("{DUMP}{}{}", record(1), record(2)).replace("'ILLModule','1'", "'ILLModule','0'");
    let report = switched(&dump, dir);
    assert!(
        report.contains("the module of the interlibrary loans is off, as in Koha"),
        "{report}"
    );
    assert!(report.contains("requests to other libraries: 10 brought"));
    assert!(
        rows(
            dir,
            "SELECT module FROM module_settings
             WHERE module = 'interlibrary_loan' AND is_on = 1"
        )
        .is_empty()
    );
}

#[test]
fn the_batches_come_with_their_requests() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let report = switched(&format!("{DUMP}{}{}", record(1), record(2)), dir);
    assert_eq!(
        rows(
            dir,
            "SELECT g.id || '|' || g.name || '|' || b.name || '|' || g.note || '|' ||
                    coalesce((SELECT group_concat(r.id) FROM interlibrary_requests r
                              WHERE r.batch_id = g.id), '-')
             FROM interlibrary_batches g JOIN branches b ON b.id = g.branch_id ORDER BY g.id"
        ),
        [
            "7|Lote fictício|Central|Koha: In progress|11",
            // Of no branch, so of the one of its request.
            "8|Koha 8|Central||12",
            "9|Lote fictício. (Koha 9)|Central||-",
        ]
    );
    for line in [
        "batches of requests of no branch that came, left out: 2",
        "batches of requests of a patron and with no request, whose patron is not said here: 2",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
}
