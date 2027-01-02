// SPDX-License-Identifier: GPL-3.0-or-later
//! The switch from Koha says what was applied, stored without effect and not brought, on
//! the terminal and on Administration > Switch from Koha
//! (docs/specs/migration/koha-preferences.md, items 10 to 12; koha-cutover.md, item 11a;
//! task W1-3).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use elzevir_app::circulation_settings::ChoiceKey;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::koha_switch_report::{Outcome, SwitchReportReader};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

mod koha_switch_acceptance;

/// Unknown names, enough to fill more than one page of "not brought".
const LOCAL_PREFERENCES: usize = 55;

/// What no step of the switch reads (docs/specs/migration/koha-left-behind.md).
const LEFT_TABLES: &str = "\
CREATE TABLE `saved_sql` (`id` int(11) NOT NULL, `savedsql` mediumtext, `last_run` datetime, \
`report_name` varchar(255) NOT NULL);
INSERT INTO `saved_sql` VALUES (1,'SELECT example_column FROM items JOIN aqorders_items USING (itemnumber)',NULL,'Shelf check'),\
(2,'SELECT example_column FROM issues','2026-11-30 08:00:00','Loans of the month');
CREATE TABLE `smtp_servers` (`id` int(11) NOT NULL, `host` varchar(255));
INSERT INTO `smtp_servers` VALUES (1,'server.example'),(2,'other.example');
CREATE TABLE `letter` (`id` int(11) NOT NULL, `module` varchar(20) NOT NULL, `code` varchar(20) NOT NULL, \
`branchcode` varchar(10) NOT NULL, `is_html` tinyint(1), `title` varchar(200), `content` mediumtext, \
`message_transport_type` varchar(20) NOT NULL, `lang` varchar(25) NOT NULL);
INSERT INTO `letter` VALUES (1,'circulation','ODUE','',0,'Late','An example text','email','default'),\
(2,'circulation','ODUE','',0,'Late','An example text','print','default'),\
(3,'members','LOCAL_CARD','',0,'Card','An example text','email','default');
CREATE TABLE `borrower_files` (`file_id` int(11) NOT NULL, `file_name` varchar(255));
INSERT INTO `borrower_files` VALUES (1,'example-patron.pdf');
CREATE TABLE `koha_plugin_example_table` (`id` int(11) NOT NULL);
INSERT INTO `koha_plugin_example_table` VALUES (1),(2),(3);";

/// The servers records are copied from (docs/specs/catalog/copy-cataloging.md, item 9).
const SERVER_TABLES: &str = "\
CREATE TABLE `z3950servers` (`id` int(11) NOT NULL, `host` varchar(255) NOT NULL, `port` int(11), \
`db` varchar(255), `userid` varchar(255), `password` varchar(255), `servername` longtext NOT NULL, \
`checked` smallint(6), `rank` int(11), `syntax` varchar(80) NOT NULL, `timeout` int(11) NOT NULL, \
`servertype` enum('zed','sru') NOT NULL, `encoding` mediumtext NOT NULL, \
`recordtype` enum('authority','biblio') NOT NULL, `add_xslt` longtext);
INSERT INTO `z3950servers` VALUES \
(1,'z.example.org',210,'books','example-user','example-secret','Members only',1,2,'USMARC',0,'zed','utf8','biblio',NULL),\
(2,'z.example.org',210,'open',NULL,NULL,'Open to all',1,1,'USMARC',0,'zed','utf8','biblio','Example.xsl'),\
(3,'pica.example.org',210,'open',NULL,NULL,'Another format',1,3,'PICAMARC',0,'zed','utf8','biblio',NULL);
CREATE TABLE `z3950servers_branches` (`server_id` int(11) NOT NULL, `branchcode` varchar(10) NOT NULL);
INSERT INTO `z3950servers_branches` VALUES (2,'CTR');";

/// The identity providers (docs/specs/operations/institutional-login.md, item 45).
const PROVIDER_TABLES: &str = "\
CREATE TABLE `identity_providers` (`identity_provider_id` int(11) NOT NULL, `code` varchar(20) NOT NULL, \
`description` varchar(255) NOT NULL, `protocol` enum('OAuth','OIDC','LDAP','CAS') NOT NULL, \
`config` longtext NOT NULL, `mapping` longtext NOT NULL, \
`matchpoint` enum('email','userid','cardnumber') NOT NULL, `icon_url` varchar(255));
INSERT INTO `identity_providers` VALUES \
(1,'campus','Example University','OIDC','{\\\"key\\\":\\\"example-library\\\",\\\"secret\\\":\\\"example-hidden\\\",\\\"well_known_url\\\":\\\"https://login.example.org/.well-known/openid-configuration\\\"}','{}','cardnumber',NULL),\
(2,'old','Older protocol','OAuth','{\\\"key\\\":\\\"k\\\",\\\"secret\\\":\\\"example-hidden\\\"}','{}','email',NULL);
CREATE TABLE `identity_provider_domains` (`identity_provider_domain_id` int(11) NOT NULL, \
`identity_provider_id` int(11) NOT NULL, `domain` varchar(100), `update_on_auth` tinyint(1) NOT NULL, \
`default_library_id` varchar(10), `default_category_id` varchar(10), `allow_opac` tinyint(1) NOT NULL, \
`allow_staff` tinyint(1) NOT NULL, `auto_register_opac` tinyint(1) NOT NULL, `auto_register_staff` tinyint(1) NOT NULL);
INSERT INTO `identity_provider_domains` VALUES (1,1,NULL,0,NULL,NULL,1,1,0,0);";

/// The OAI-PMH sets (docs/specs/opac/oai-pmh.md, item 11j).
const SET_TABLES: &str = "\
CREATE TABLE `oai_sets` (`id` int(11) NOT NULL, `spec` varchar(80) NOT NULL, `name` varchar(80) NOT NULL);
INSERT INTO `oai_sets` VALUES (1,'central','Central books'),(2,'sea','About the sea'),(3,'empty','No rule yet'),\
(4,'a b','Not a code');
CREATE TABLE `oai_sets_descriptions` (`set_id` int(11) NOT NULL, `description` varchar(255) NOT NULL);
INSERT INTO `oai_sets_descriptions` VALUES (1,'What the branch has.'),(1,'Every week.');
CREATE TABLE `oai_sets_mappings` (`set_id` int(11) NOT NULL, `rule_order` int(11), `rule_operator` varchar(3), \
`marcfield` char(3) NOT NULL, `marcsubfield` char(1) NOT NULL, `operator` varchar(8) NOT NULL, `marcvalue` varchar(80) NOT NULL);
INSERT INTO `oai_sets_mappings` VALUES (1,0,NULL,'952','a','equal','CTR'),(2,1,'and','952','a','notequal','CTR'),\
(2,0,NULL,'650','a','equal','Sea'),(4,0,NULL,'952','a','equal','CTR');
CREATE TABLE `oai_sets_biblios` (`biblionumber` int(11) NOT NULL, `set_id` int(11) NOT NULL);
INSERT INTO `oai_sets_biblios` VALUES (1,1);";

/// The repositories to harvest (docs/specs/catalog/oai-harvesting.md, item 21).
const HARVEST_TABLES: &str = "\
CREATE TABLE `oai_servers` (`oai_server_id` int(11) NOT NULL, `endpoint` varchar(255) NOT NULL, `oai_set` varchar(255), \
`servername` longtext NOT NULL, `dataformat` enum('oai_dc','marc-xml','marcxml') NOT NULL, \
`recordtype` enum('authority','biblio') NOT NULL, `add_xslt` longtext);
INSERT INTO `oai_servers` VALUES (1,'https://network.example/oai','books','The network','marcxml','biblio',NULL),\
(2,'journals.example/oai',NULL,'The network','oai_dc','biblio','Example.xsl'),\
(3,'https://names.example/oai',NULL,'Names','marcxml','authority',NULL);";

/// When the overdue notices go out (docs/specs/migration/koha-cutover.md, item 7d).
const OVERDUE_TABLES: &str = "\
CREATE TABLE `overduerules` (`overduerules_id` int(11) NOT NULL, `branchcode` varchar(10), \
`categorycode` varchar(10), `delay1` int(4), `letter1` varchar(20), `debarred1` tinyint(1), \
`delay2` int(4), `letter2` varchar(20), `debarred2` tinyint(1), `delay3` int(4), \
`letter3` varchar(20), `debarred3` tinyint(1));
INSERT INTO `overduerules` VALUES (1,'','ADU',7,'ODUE',0,15,'ODUE2',1,NULL,NULL,0),\
(2,'','EST',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),(3,'CTR','EST',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0);
CREATE TABLE `overduerules_transport_types` (`id` int(11) NOT NULL, `letternumber` int(1), \
`message_transport_type` varchar(20), `overduerules_id` int(11));
INSERT INTO `overduerules_transport_types` VALUES (1,1,'email',1),(2,2,'print',1),(3,2,'sms',1);";

/// The fictional library: Koha's patron fixture, one record, preferences that cover the
/// three lists, and one rule of each fate.
fn dump() -> String {
    let patrons = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../elzevir-app/tests/data/koha-patrons.sql"
    ))
    .unwrap();
    let locals: Vec<String> = (1..=LOCAL_PREFERENCES)
        .map(|n| format!("('LocalPreference{n:02}','x')"))
        .collect();
    let record = |biblionumber: u32, title: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\\n<record xmlns=\"http://www.loc.gov/MARC21/slim\">\
             <leader>00000nam a2200000 a 4500</leader>\
             <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">{title}</subfield></datafield>\
             <datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{biblionumber}</subfield>\
             <subfield code=\"d\">{biblionumber}</subfield></datafield></record>"
        )
    };
    // Only the first category asks for overdue notices.
    let patrons = patrons
        .replace(
            "`category_type` varchar(1)",
            "`overduenoticerequired` tinyint(1), `category_type` varchar(1)",
        )
        .replace("NULL,0.000000,'A'", "NULL,0.000000,1,'A'")
        .replace("'2027-12-31',NULL,'C'", "'2027-12-31',NULL,0,'C'")
        .replace("NULL,NULL,NULL,NULL,'I'", "NULL,NULL,NULL,NULL,NULL,'I'");
    patrons.replace(
        "-- Dump completed",
        &format!(
            "CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL, \
             `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);\n\
             INSERT INTO `biblio_metadata` VALUES (1,10,'marcxml','MARC21','{first}'),\
             (2,11,'marcxml','MARC21','{second}');\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);\n\
             INSERT INTO `systempreferences` VALUES ('ExpireReservesMaxPickUpDelay','1'),\
             ('PatronAnonymizeDelay','three years'),('SMSSendPassword','fictional'),\
             ('virtualshelves','0'),('SMSSendDriver','Fictional'),('MARCOrgCode','XX-Fic'),\
             ('maxoutstanding','5'),('useDaysMode','Days'),('ReservesMaxPickUpDelay','3'),('ReturnBeforeExpiry','1'),{locals};\n\
             CREATE TABLE `circulation_rules` (`id` int(11) NOT NULL, `branchcode` varchar(10), \
             `categorycode` varchar(10), `itemtype` varchar(10), `rule_name` varchar(32) NOT NULL, \
             `rule_value` varchar(32) NOT NULL);\n\
             INSERT INTO `circulation_rules` VALUES (1,NULL,NULL,NULL,'issuelength','21'),\
             (2,'CTR','ADU',NULL,'note','Fictional note'),(3,NULL,NULL,NULL,'rentaldiscount','10'),\
             (4,NULL,'ADU',NULL,'unseen_renewals_allowed','2'),(5,'LUA',NULL,NULL,'issuelength','7'),\
             (6,NULL,NULL,NULL,'no_such_rule','1'),(7,NULL,NULL,NULL,'fine','0.75'),\
             (8,'CTR',NULL,NULL,'daysmode','');\n\
             CREATE TABLE `itemtypes` (`itemtype` varchar(10) NOT NULL, `description` longtext, \
             `rentalcharge` decimal(28,6), `rentalcharge_daily` decimal(28,6), \
             `rentalcharge_daily_calendar` tinyint(1) NOT NULL DEFAULT 1);\n\
             INSERT INTO `itemtypes` VALUES ('FLM','Filmes',2.500000,0.750000,0);\n\
             {left}\n{OVERDUE_TABLES}\n{SERVER_TABLES}\n{PROVIDER_TABLES}\n{SET_TABLES}\n{HARVEST_TABLES}\n-- Dump completed",
            left = LEFT_TABLES,
            locals = locals.join(","),
            first = record(10, "O cortiço"),
            second = record(11, "Dom Casmurro"),
        ),
    )
}

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The server, stopped when the test ends.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn after<'a>(text: &'a str, start: &str, end: char) -> &'a str {
    text.split_once(start).unwrap().1.split_once(end).unwrap().0
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = format!(
        "elzevir_login_csrf={}",
        after(&page, "elzevir_login_csrf=", ';')
    );
    let csrf = after(&page, "name=\"csrf\" value=\"", '"');
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!("login={login}&password=synthetic-password&csrf={csrf}"),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!(
        "Cookie: elzevir_session={}\r\n",
        after(&signed, "elzevir_session=", ';')
    )
}

fn open_store(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A staff account with one permission besides the staff interface.
fn account(store: &ElzevirStore, login: &str, permission: Permission) {
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out([Permission::StaffInterface, permission].into()),
        }))
        .unwrap()
        .wait()
        .unwrap();
}

/// An account that sees this page and the Report Studio.
fn studio(store: &ElzevirStore, login: &str) {
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::System,
                Permission::ReportStudio,
            ]
            .into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
}

fn recorded_entries(data: &Path) -> i64 {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'koha.switch_reported'",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn oversized_fees_are_named_in_the_switch_report_and_never_applied() {
    use elzevir_app::circulation_rules::RuleBook;
    use elzevir_data::RuleKind;

    let dir = tempfile::tempdir().unwrap();
    let sql = dir.path().join("library.sql");
    let source = dump()
        .replace("NULL,0.000000,1,'A'", "NULL,9223372036854775808,1,'A'")
        .replace("2.500000,0.750000,0", "92233720368547758.075,0.750000,0")
        .replace(
            "('useDaysMode','Days')",
            "('ExpireReservesMaxPickUpDelayCharge','9223372036854775808')",
        )
        .replace("'issuelength','21'", "'issuelength','two'")
        .replace("'rentaldiscount','10'", "'hold_fee','9223372036854775808'");
    std::fs::write(&sql, source).unwrap();
    let data = dir.path().join("data");
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        data.to_str().unwrap(),
        sql.to_str().unwrap(),
    ]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    assert!(!report.contains("ExpireReservesMaxPickUpDelayCharge: read by the switch"));
    for field in [
        "id 3",
        "enrolment_fee",
        "rental_fee (",
        "expire_reserves_charge",
    ] {
        assert!(
            report
                .lines()
                .any(|line| line.contains(field) && line.contains("amount is too large")),
            "{field}"
        );
    }
    let store = open_store(&data);
    let stored = store.latest_switch_report().unwrap().unwrap().report;
    let left: Vec<_> = stored
        .rules
        .iter()
        .filter(|line| line.fate.outcome() == Outcome::NotBrought)
        .collect();
    assert_eq!(left.len(), 7);
    let rules = RuleBook::rules(&store).unwrap();
    assert!(
        rules
            .iter()
            .any(|r| r.kind == RuleKind::Issuelength && r.value == "two")
    );
    assert!(
        rules
            .iter()
            .any(|r| r.kind == RuleKind::RentalFeeDaily && r.value == "0.75")
    );
    assert!(!rules.iter().any(|r| matches!(
        r.kind,
        RuleKind::EnrolmentFee
            | RuleKind::RentalFee
            | RuleKind::HoldFee
            | RuleKind::ExpireReservesCharge
    )));
    account(&store, "adm", Permission::System);
    store.shutdown().unwrap();

    let (_server, address) = start(&data);
    let adm = sign_in(address, "adm");
    let page = request(
        address,
        "GET",
        "/equipe/admin/troca-koha?lista=nao-trazido&pagina=2",
        &adm,
        "",
    );
    assert_eq!(
        page.matches("amount is too large to store in cents")
            .count(),
        4
    );
    assert!(page.contains("category ADU") && page.contains("circulation policy FLM"));
    assert!(!page.contains("9223372036854775808"));
}

#[test]
fn the_switch_lists_what_was_applied_stored_and_not_brought() {
    let dir = tempfile::tempdir().unwrap();
    let sql = dir.path().join("library.sql");
    std::fs::write(&sql, dump()).unwrap();
    let data = dir.path().join("data");
    let data_arg = data.to_str().unwrap();
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        data_arg,
        sql.to_str().unwrap(),
    ]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    for line in [
        "applied (5):",
        "  ReturnBeforeExpiry: policy choice circulation.due_date.return_before_expiry, saved by switch-from-koha",
        "policy choices: circulation.due_date.return_before_expiry = yes from ReturnBeforeExpiry",
        "  ExpireReservesMaxPickUpDelay: policy choice circulation.holds.expire_waiting_holds, saved by switch-from-koha",
        "policy choices: circulation.holds.expire_waiting_holds = yes from ExpireReservesMaxPickUpDelay",
        "  MARCOrgCode: policy choice staff.catalog.organization_code, saved by switch-from-koha",
        "policy choices: staff.catalog.organization_code = XX-Fic from MARCOrgCode",
        "stored without effect, in [koha_legacy] (1):",
        "  SMSSendDriver: Elzevir does not have the setting for it yet",
        "not brought (58):",
        "  LocalPreference01: not a Koha 26.05 preference",
        "  PatronAnonymizeDelay: [privacy] anonymize_expired_days does not take this value; until the library sets it: Blank: kept forever",
        "  SMSSendPassword: a password or a key, not copied",
        "  virtualshelves: Elzevir behaves one fixed way",
        "  useDaysMode: read by the switch: the circulation rule for any branch, category and item type",
        "circulation rules: 5 set, 3 left out",
        "circulation rule made of a preference: daysmode = \"Days\" for any branch, category and item type",
        "circulation rule made of a preference: holds_pickup_period = \"3\" for any branch, category and item type",
        "circulation rule made of an item type: rental_fee = \"2.50\" for itemtype FLM, any branch and category",
        "circulation rule made of an item type: rental_fee_daily = \"0.75\" for itemtype FLM, any branch and category",
        "loan fees by day or hour: the closed days are charged, as every item type with such a fee did",
        "circulation rules applied (4):",
        "  id 8: daysmode = \"Days\" (branch CTR, category any, item type any)",
        "  id 1: issuelength = \"21\" (branch any, category any, item type any)",
        "  id 2: note = \"Fictional note\" (branch CTR, category ADU, item type any): the note of the rule line",
        "  id 3: rentaldiscount = \"10\" (branch any, category any, item type any)",
        "circulation rules stored without effect (1):",
        "  id 4: unseen_renewals_allowed = \"2\" (branch any, category ADU, item type any): unseen renewals, which this version does not count",
        "circulation rules not brought (3):",
        "  id 5: issuelength = \"7\" (branch LUA, category any, item type any): branchcode not in the Elzevir",
        "  id 6: a rule_name Koha 26.05 does not have",
        "  id 7: fine = \"0.75\" (branch any, category any, item type any): finesMode is not production, so Koha charges no fines",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    // The preference at Koha's default is in no list, and no value leaves the dump.
    assert!(!report.contains("maxoutstanding:"), "{report}");
    assert!(!report.contains("three years"));
    assert!(!report.contains("fictional"), "{report}");
    the_report_names_the_overdue_notice_rules(&report);
    the_report_ends_with_what_stays_in_koha(&report);
    the_servers_come_and_the_report_names_what_needs_attention(&data, &report);
    the_institutions_logins_come_without_their_secrets(&data, &report);
    the_sets_a_search_says_come_and_the_others_are_named(&data, &report);
    the_repositories_come_paused(&data, &report);

    // The audit log keeps the same lists, rule values included.
    let store = open_store(&data);
    let recorded = store.latest_switch_report().unwrap().unwrap();
    assert!(recorded.actor.is_none());
    assert!(recorded.at.is_some());
    assert_eq!(recorded.report.counts(), [9, 2, 3 + LOCAL_PREFERENCES + 3]);
    // The choice is saved in the institution row and decides the next loans.
    let policy = elzevir_app::policy::CirculationPolicies::circulation_policy(&store).unwrap();
    assert!(policy.return_before_expiry().value);
    // The only item type with a fee by time charged its closed days (item 7e).
    assert!(!policy.rental_skips_closed_days().value);
    assert!(matches!(
        policy.return_before_expiry().source,
        elzevir_domain::policy::Source::Institution { .. }
    ));
    assert_eq!(
        recorded.report.lines(Outcome::StoredWithoutEffect).count(),
        2
    );
    account(&store, "adm", Permission::System);
    account(&store, "cir", Permission::OperateDesk);
    store.shutdown().unwrap();

    // The switch records its lists twice: before it writes, for a switch that stops halfway,
    // and at the end, with what the writer left out (koha-cutover.md, item 11c). A second
    // switch on the same directory is refused and records nothing.
    assert_eq!(recorded_entries(&data), 2);
    let again = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        data_arg,
        sql.to_str().unwrap(),
    ]);
    assert!(!again.status.success());
    assert_eq!(recorded_entries(&data), 2);
    rules_answer_as_koha_did(&data, sql.to_str().unwrap());

    the_page_shows_the_lists(&data);
}

/// docs/specs/migration/koha-cutover.md, item 7d.
fn the_report_names_the_overdue_notice_rules(report: &str) {
    for line in [
        "overdue notice rules: 1 set, 2 left out",
        "  overduerules id 2: the patron category has overdue notices turned off in Koha",
        "  overduerules id 3: its branch keeps one rule that does nothing, so that it does not start to use the rules of any branch",
        "  overduerules id 1, second notice: Koha sends it to the phone, which Elzevir's overdue notices do not use; choose e-mail or paper in Administration > Notices",
        "  text of the first notice: Koha's letters ODUE do not come; write it in Administration > Notices",
        "  the overdue notices of today are Koha's: Elzevir's start tomorrow",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
}

/// Koha's preferences about whose rules decide, each away from its default.
const CHOSEN: [(&str, &str, ChoiceKey); 11] = [
    ("CircControl", "PickupLibrary", ChoiceKey::LoanRulesOf),
    ("HomeOrHoldingBranch", "homebranch", ChoiceKey::ItemBranch),
    (
        "ReservesControlBranch",
        "ItemHomeLibrary",
        ChoiceKey::HoldRulesOf,
    ),
    ("AllowReturnToBranch", "homebranch", ChoiceKey::ReturnAt),
    (
        "CircControlReturnsBranch",
        "CheckInLibrary",
        ChoiceKey::ReturnRulesOf,
    ),
    ("AutomaticItemReturn", "0", ChoiceKey::SendBackAtOnce),
    (
        "LostChargesControl",
        "PatronLibrary",
        ChoiceKey::LossRulesOf,
    ),
    (
        "RefundLostOnReturnControl",
        "ItemHomeBranch",
        ChoiceKey::RefundRulesOf,
    ),
    (
        "OpacRenewalBranch",
        "patronhomebranch",
        ChoiceKey::OpacRenewalsFor,
    ),
    (
        "RESTAPIRenewalBranch",
        "checkoutbranch",
        ChoiceKey::ApiRenewalsFor,
    ),
    (
        "canreservefromotherbranches",
        "0",
        ChoiceKey::HoldOtherBranches,
    ),
];

/// The library of [`dump`] with those preferences and three patron categories: one with a
/// debt limit, one with zero, which leaves the preference to decide, and one with none.
fn network() -> String {
    let mut changed: Vec<String> = CHOSEN
        .iter()
        .map(|(name, value, _)| format!("('{name}','{value}')"))
        .collect();
    changed.push("('noissuescharge','20')".to_owned());
    dump()
        .replace(
            "`category_type` varchar(1)",
            "`noissuescharge` int(11), `category_type` varchar(1)",
        )
        .replace("NULL,0.000000,1,'A'", "NULL,0.000000,1,50,'A'")
        .replace("'2027-12-31',NULL,0,'C'", "'2027-12-31',NULL,0,0,'C'")
        .replace(
            "NULL,NULL,NULL,NULL,NULL,'I'",
            "NULL,NULL,NULL,NULL,NULL,NULL,'I'",
        )
        .replace(
            "('ReturnBeforeExpiry','1')",
            &format!("('ReturnBeforeExpiry','1'),{}", changed.join(",")),
        )
}

/// A network of branches keeps its choices in the switch: the eleven preferences about whose
/// rules decide, and the debt limit that Koha keeps in the patron category, which becomes an
/// exception (docs/specs/circulation/branch-rules.md, item 15; policy-choices.md, item 113).
#[test]
fn a_network_keeps_its_choices_and_the_limits_of_its_categories() {
    use elzevir_app::circulation_settings::{
        ChoiceValue, CirculationSettingsStore, MoneyLimit, PolicyLevel, in_force,
    };
    use elzevir_app::patrons::PatronDesk;

    let dir = tempfile::tempdir().unwrap();
    let sql = dir.path().join("library.sql");
    std::fs::write(&sql, network()).unwrap();
    let data = dir.path().join("data");
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        data.to_str().unwrap(),
        sql.to_str().unwrap(),
    ]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    for (name, _, choice) in CHOSEN {
        let line = format!(
            "  {name}: policy choice {}, saved by switch-from-koha",
            choice.key()
        );
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
    assert!(
        report.contains("patron categories with a debt limit of their own at the checkout: 1\n"),
        "{report}"
    );

    let store = open_store(&data);
    let policies = store.policies_in_force().unwrap();
    for (name, value, choice) in CHOSEN {
        let saved = match in_force(&policies, choice).value {
            ChoiceValue::Boolean(on) => u8::from(on).to_string(),
            ChoiceValue::Option(option) => option.0.to_owned(),
            other => panic!("{name}: {other:?}"),
        };
        assert_eq!(saved, value, "{name}");
    }
    let adult = store
        .categories()
        .unwrap()
        .into_iter()
        .find(|category| category.name == "Adulto")
        .unwrap()
        .id;
    let limits: Vec<_> = store
        .exceptions()
        .unwrap()
        .into_iter()
        .map(|one| (one.choice, one.level, one.value))
        .collect();
    assert_eq!(
        limits,
        [(
            ChoiceKey::CheckoutDebtLimit,
            PolicyLevel::Category(adult),
            ChoiceValue::MoneyLimit(MoneyLimit::Above(elzevir_domain::catalog::Money(5_000))),
        )]
    );
    store.shutdown().unwrap();
}

/// A library made by `elzevir init` starts with a loan rule, and after the switch only
/// Koha's rules decide (docs/specs/circulation/rules.md, item 24).
#[test]
fn the_switch_leaves_none_of_the_rules_a_new_library_starts_with() {
    use elzevir_app::circulation_rules::RuleBook;
    let dir = tempfile::tempdir().unwrap();
    let sql = dir.path().join("library.sql");
    std::fs::write(&sql, dump()).unwrap();
    let data = dir.path().join("data");
    let data_arg = data.to_str().unwrap();
    let made = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["init", "--name", "Fictional library", "--profile", "public"])
        .args(["--data-dir", data_arg, "--config"])
        .arg(dir.path().join("server.toml"))
        .env("ELZEVIR_STAFF_PASSWORD", "synthetic-password")
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", text(&made.stderr));
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        data_arg,
        sql.to_str().unwrap(),
    ]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    assert!(
        report
            .lines()
            .any(|line| line == "starting rules of the new library taken out: 9"),
        "{report}"
    );
    let store = open_store(&data);
    let mut rules: Vec<(&str, String)> = store
        .rules()
        .unwrap()
        .into_iter()
        .map(|rule| (rule.kind.koha_name(), rule.value))
        .collect();
    rules.sort();
    let koha = [
        // From `useDaysMode` (general, and the blank rule of CTR) and
        // `ReservesMaxPickUpDelay` (koha-cutover.md, item 7c).
        ("daysmode", "Days"),
        ("daysmode", "Days"),
        ("holds_pickup_period", "3"),
        ("issuelength", "21"),
        ("note", "Fictional note"),
        // The fees of the item type `FLM` (item 7e).
        ("rental_fee", "2.50"),
        ("rental_fee_daily", "0.75"),
        ("rentaldiscount", "10"),
        ("unseen_renewals_allowed", "2"),
    ]
    .map(|(kind, value)| (kind, value.to_owned()));
    assert_eq!(rules, koha);
}

/// docs/specs/migration/koha-left-behind.md.
fn the_report_ends_with_what_stays_in_koha(report: &str) {
    let (_, left) = report.split_once("== what stays in Koha\n").unwrap();
    for line in [
        "To finish in Koha before the switch: none",
        "To set up again in Elzevir (1): Elzevir has them, but the switch does not bring them: write them down and make them again.",
        "  mail servers: 2",
        "Saved SQL reports (2): None is brought; the last to run come first. Each one says where to go on with it in Elzevir. Before leaving Koha, compare the answers of the ones in use and keep the results you need.",
        "  \"Loans of the month\" (report 2 in Koha): last run on 2026-11-30. Ready report in Elzevir: \"Open loans\"",
        "  \"Shelf check\" (report 1 in Koha): never run. To assemble in Elzevir, with: Item, Order line",
        "  circulation ODUE: 2 texts; write it in Administration > Notices",
        "  members LOCAL_CARD: 1 text; Elzevir has no such notice",
        "  files attached to patrons: 1",
        "Plugins: none",
        "  koha_plugin_example_table: 3 rows",
    ] {
        assert!(
            left.lines().any(|found| found == line),
            "{line} not in\n{left}"
        );
    }
    for private in ["example_column", "An example text", "example-patron.pdf"] {
        assert!(!report.contains(private), "{private} in\n{report}");
    }
}

/// docs/specs/opac/oai-pmh.md, items 11j and 11k.
fn the_sets_a_search_says_come_and_the_others_are_named(data: &Path, report: &str) {
    use elzevir_app::catalog::CatalogReader as _;
    use elzevir_app::oai::OaiSetStore as _;

    for line in [
        "sets for harvest (OAI-PMH): 1 brought, 3 left out",
        "set sea \"About the sea\" left out because no search of the OPAC reads that field the same way (650$a is \"Sea\" and 952$a is not \"CTR\")",
        "set empty \"No rule yet\" left out because it has no rule",
        "set a b left out: `a b` is not a setSpec",
        "make a set left out from a search, under Administration > Harvest by other catalogs",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    let store = open_store(data);
    let sets = store.sets().unwrap();
    assert_eq!(sets.len(), 1);
    let set = &sets.first().unwrap().fields;
    assert_eq!(
        (set.spec.as_str(), set.name.as_str()),
        ("central", "Central books")
    );
    assert_eq!(set.description, "What the branch has.\n\nEvery week.");
    let places = store.koha_places().unwrap();
    let central = places
        .branches
        .get("CTR")
        .and_then(|ids| ids.first())
        .unwrap();
    assert_eq!(set.search, format!("f=branch%3A{central}"));
    store.shutdown().unwrap();
}

/// docs/specs/catalog/oai-harvesting.md, items 21 to 21b.
fn the_repositories_come_paused(data: &Path, report: &str) {
    use elzevir_app::harvest_sources::HarvestSources as _;

    for line in [
        "repositories to harvest (OAI-PMH): 3 brought, all of them paused",
        "repository with the name of another, now \"The network (2)\": The network",
        "repositories of authorities: Koha does not say which of its authorities came from them, so what the first harvest brings enters beside the ones already here; look at the likely duplicate authorities afterwards: Names",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    let store = open_store(data);
    let kept: Vec<_> = store
        .harvest_sources()
        .unwrap()
        .into_iter()
        .map(|source| {
            (
                source.fields.name,
                source.fields.address,
                source.fields.paused,
            )
        })
        .collect();
    let paused = |name: &str, address: &str| (name.to_owned(), address.to_owned(), true);
    assert_eq!(
        kept,
        [
            paused("Names", "https://names.example/oai"),
            paused("The network", "https://network.example/oai"),
            paused("The network (2)", "http://journals.example/oai"),
        ]
    );
    store.shutdown().unwrap();
}

/// docs/specs/catalog/copy-cataloging.md, items 9 to 9i.
fn the_servers_come_and_the_report_names_what_needs_attention(data: &Path, report: &str) {
    use elzevir_app::source_servers::{ServerState, SourceServers as _};

    for line in [
        "servers to copy records from: 2 brought, 1 of them in use",
        "servers that need a password, which does not come: type it on the page of each, then ask it: Members only",
        "servers that had an XSLT over their records, which has no equivalent: check a record of each: Open to all",
        "servers that were limited to some libraries and come for all: each operator chooses the servers asked: Open to all",
        "server left out because Elzevir does not read its record format: Another format",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    let store = open_store(data);
    let servers: Vec<_> = store
        .servers()
        .unwrap()
        .into_iter()
        .map(|server| (server.entry.name, server.entry.state))
        .collect();
    assert_eq!(
        servers,
        [
            ("Open to all".to_owned(), ServerState::InUse),
            ("Members only".to_owned(), ServerState::Listed),
        ]
    );
    store.shutdown().unwrap();
    // The login is in the list alone, and the password is nowhere.
    let database = std::fs::read(data.join("elzevir.db")).unwrap();
    for private in ["example-user", "example-secret"] {
        assert!(!report.contains(private), "{private} in\n{report}");
        let kept = database
            .windows(private.len())
            .any(|bytes| bytes == private.as_bytes());
        assert_eq!(kept, private == "example-user", "{private}");
    }
}

/// docs/specs/operations/institutional-login.md, section 8.
fn the_institutions_logins_come_without_their_secrets(data: &Path, report: &str) {
    use elzevir_app::sign_in_providers::{SecretState, SignInProviders as _};

    for line in [
        "institution's logins: 1 brought, offered to nobody yet",
        "logins that found the patron by the card number: offer it to the patrons and choose how it finds them: Example University",
        "logins that let the staff in: offer it to them, and each one links their account once: Example University",
        "login left out because it has no address of an OpenID Connect configuration, and without one nothing proves who somebody is: ask the institution for that address: Older protocol",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    let store = open_store(data);
    let logins = store.providers().unwrap();
    assert_eq!(logins.len(), 1);
    let login = logins.first().unwrap();
    assert_eq!(login.entry.issuer, "https://login.example.org");
    assert_eq!(login.entry.client_id, "example-library");
    assert_eq!(login.entry.secret, SecretState::Needed);
    assert!(!login.for_staff && login.for_patrons.is_none() && login.tested_at.is_none());
    store.shutdown().unwrap();
    // The secret is nowhere, the History included.
    let database = std::fs::read(data.join("elzevir.db")).unwrap();
    let secret = b"example-hidden";
    assert!(!database.windows(secret.len()).any(|bytes| bytes == secret));
    assert!(!report.contains("example-hidden"), "{report}");
}

/// Outside `finesMode` `production` Koha charges no fine, and `useDaysMode` and
/// `ReservesMaxPickUpDelay` answer where no rule does (koha-cutover.md, item 7c). The
/// check against the same dump finds nothing unexplained in the rules.
fn rules_answer_as_koha_did(data: &Path, sql: &str) {
    use elzevir_app::circulation_rules::RuleBook;
    use elzevir_data::RuleKind;
    use elzevir_domain::circulation_rules::{RuleScopeKey, effective_rule};

    let store = open_store(data);
    let rules = RuleBook::rules(&store).unwrap();
    let general = |kind| {
        effective_rule(&rules, kind, &RuleScopeKey::default()).map(|rule| rule.value.clone())
    };
    assert_eq!(general(RuleKind::Fine), None);
    assert_eq!(general(RuleKind::Daysmode).as_deref(), Some("Days"));
    assert_eq!(general(RuleKind::HoldsPickupPeriod).as_deref(), Some("3"));
    store.shutdown().unwrap();

    let verify = elzevir(&["verify-koha", "--data-dir", data.to_str().unwrap(), sql]);
    let report = text(&verify.stdout);
    assert!(
        report.contains("finesMode is not production, so Koha charges no fines"),
        "{report}\n{}",
        text(&verify.stderr)
    );
    assert!(
        !report.contains("daysmode (") && !report.contains("rule_value differs"),
        "{report}"
    );
}

fn the_page_shows_the_lists(data: &Path) {
    let (_server, address) = start(data);
    let adm = sign_in(address, "adm");
    let get = |path: &str| request(address, "GET", path, &adm, "");

    let hub = get("/equipe/admin");
    assert!(hub.contains("href=\"/equipe/admin/troca-koha\""), "{hub}");

    // Stored without effect opens first.
    let stored = get("/equipe/admin/troca-koha");
    assert!(stored.starts_with("HTTP/1.0 200 "), "{stored}");
    assert!(stored.contains("by the command line."), "{stored}");
    for text in [
        "Applied (9)",
        "Stored without effect (2)",
        "Not brought (61)",
        "<td>SMSSendDriver</td><td></td><td>Kept in [koha_legacy]: Elzevir does not have the setting for it yet.</td>",
        "Unseen renewals allowed (rule 4; branch any, category ADU, item type any)</td><td>2</td>",
    ] {
        assert!(stored.contains(text), "{text} not in\n{stored}");
    }
    assert!(stored.contains("aria-current=\"page\">Stored without effect (2)"));

    // Not brought: 61 lines, 50 to a page, and the next page reachable.
    let first = get("/equipe/admin/troca-koha?lista=nao-trazido");
    assert!(first.contains("Lines 1 to 50 of 61."), "{first}");
    assert_eq!(first.matches("<tr><td>").count(), 50);
    assert!(first.contains("pagina=2\" rel=\"next\""), "{first}");
    let second = get("/equipe/admin/troca-koha?lista=nao-trazido&pagina=2");
    assert!(second.contains("Lines 51 to 61 of 61."), "{second}");
    assert!(second.contains("Not brought: Elzevir has no branch with this code."));
    assert!(second.contains("<td>0.75</td><td>Not brought: Koha was not charging fines"));
    assert!(second.contains("rel=\"prev\""));
    let past = get("/equipe/admin/troca-koha?lista=nao-trazido&pagina=9");
    assert!(past.starts_with("HTTP/1.0 303 "), "{past}");

    // No preference value reaches the page.
    assert!(!first.contains("three years") && !second.contains("fictional"));

    // Without the system permission the page does not open.
    let cir = sign_in(address, "cir");
    let browser = format!("{cir}Accept: text/html\r\n");
    let refused = request(address, "GET", "/equipe/admin/troca-koha", &browser, "");
    assert!(refused.starts_with("HTTP/1.0 403 "), "{refused}");
    // The refusal page names the permission (interaction question 7).
    assert!(
        refused.contains("does not have the permission")
            && refused.contains("“System: Koha switch report, previous copies, reports for the public, and the AI Center”"),
        "{refused}"
    );
}

#[test]
fn without_a_switch_the_page_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_store(dir.path());
    account(&store, "adm", Permission::System);
    assert!(store.latest_switch_report().unwrap().is_none());
    store.shutdown().unwrap();
    let (_server, address) = start(dir.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/troca-koha", &adm, "");
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
    assert!(page.contains("No switch from Koha was recorded in this library."));
    assert!(page.contains("elzevir report-koha-switch"));
    assert!(!page.contains("<table"));
}
