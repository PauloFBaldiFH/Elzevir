// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's cash registers through the whole switch (docs/specs/circulation/cash-register.md,
//! items 44 and 45), with a fictional patron. The day is the one recorded on the oracle
//! (`koha-cash-register-oracle.tsv`): the amounts of the cash-ups are what Koha wrote.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

/// The times are in UTC, as `mysqldump` writes them.
const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseCashRegisters','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'PAYMENT_TYPE','CASH','Em espécie',NULL),
  (2,'PAYMENT_TYPE','CARD','Cartão',NULL);
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `userid` varchar(75), `flags` int);
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','CTR','ADU',NULL,NULL),
  (9,'X9','Fictício','CTR','ADU','atendente',1);
CREATE TABLE `cash_registers` (`id` int, `name` varchar(24), `description` longtext,
  `branch` varchar(10), `branch_default` tinyint(1), `starting_float` decimal(28,6),
  `archived` tinyint(1));
INSERT INTO `cash_registers` VALUES (1,'Balcão','Entrada','CTR',1,20.000000,0),
  (2,'Antigo','','CTR',0,NULL,1),(3,'Outro','','SEM',0,NULL,0);
CREATE TABLE `cash_register_actions` (`id` int, `code` varchar(24), `register_id` int,
  `manager_id` int, `amount` decimal(28,6), `timestamp` timestamp);
INSERT INTO `cash_register_actions` VALUES
  (1,'CASHUP',1,9,-36.850000,'2026-10-01 15:00:00'),
  (2,'CASHUP',1,1,-8.000000,'2026-10-01 17:00:00'),
  (3,'CASHUP',1,9,0.000000,'2026-10-01 18:00:00');
CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, `date` timestamp,
  `amount` decimal(28,6), `credit_type_code` varchar(80), `debit_type_code` varchar(80),
  `payment_type` varchar(80), `amountoutstanding` decimal(28,6), `timestamp` timestamp,
  `register_id` int, `branchcode` varchar(10));
INSERT INTO `accountlines` VALUES
  (1,1,'2026-10-01 12:00:00',-10,'PAYMENT',NULL,'CASH',0,'2026-10-01 12:00:00',1,'CTR'),
  (2,1,'2026-10-01 12:00:00',-20.10,'PAYMENT',NULL,'CARD',0,'2026-10-01 12:00:00',1,'CTR'),
  (3,1,'2026-10-01 12:00:00',-5.25,'PAYMENT',NULL,NULL,0,'2026-10-01 12:00:00',1,'CTR'),
  (4,1,'2026-10-01 12:00:00',-7,'PAYMENT',NULL,'CARD',0,'2026-10-01 12:00:00',NULL,'CTR'),
  (5,1,'2026-10-01 13:00:00',2.50,NULL,'PAYOUT','CASH',0,'2026-10-01 13:00:00',1,'CTR'),
  (6,1,'2026-10-01 14:00:00',-4,'PAYMENT',NULL,'CASH',0,'2026-10-01 14:00:00',1,'CTR'),
  (7,1,'2026-10-01 14:05:00',4,NULL,'VOID',NULL,0,'2026-10-01 14:05:00',NULL,'CTR'),
  (8,1,'2026-10-01 15:00:00',-6,'PAYMENT',NULL,'CASH',0,'2026-10-01 15:00:00',1,'CTR'),
  (9,1,'2026-10-01 16:00:00',-8,'PAYMENT',NULL,'CASH',0,'2026-10-01 16:00:00',1,'CTR'),
  (10,1,'2026-10-01 19:00:00',-9,'PAYMENT',NULL,'CASH',0,'2026-10-01 19:00:00',1,'CTR'),
  (11,NULL,'2026-10-01 19:00:00',-3,'PURCHASE',NULL,'CASH',0,'2026-10-01 19:00:00',1,'CTR');
CREATE TABLE `account_offsets` (`id` int, `credit_id` int, `debit_id` int, `type` varchar(16),
  `amount` decimal(26,6), `created_on` timestamp);
INSERT INTO `account_offsets` VALUES (1,6,7,'APPLY',-4,'2026-10-01 14:05:00');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
";

fn switch(sql: &Path, data: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["switch-from-koha", "--rehearsal", "--data-dir"])
        .args([data, sql])
        .env_remove("ELZEVIR_SERIAL")
        .env("TZ", "UTC")
        .output()
        .unwrap()
}

fn rows(data: &Path, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_switch_brings_the_registers_the_cash_ups_and_the_session_of_each_payment() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, DUMP).unwrap();
    let output = switch(&sql, &data);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report = String::from_utf8_lossy(&output.stdout);
    for line in [
        "cash registers: 2 brought, 1 left out; cash-ups brought as sessions that were not counted: 3, left out: 0",
        "the module of the cash registers is on, as in Koha",
        "registers left open with the money received since the last cash-up: 1; count each one at the desk",
        "account lines of sales to nobody that cannot come, and stay in Koha: 1",
        "they left 3.00 in the drawers that come open, which the first count shows as money too much",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
    assert!(
        report.contains(
            "Lines of the accounts that stay in Koha: 0 without an amount, a type or a date that can be read, and 1 without a patron"
        ),
        "{report}"
    );
    assert!(!report.contains("Fict"), "a name in the report");

    assert_eq!(
        rows(
            &data,
            "SELECT name || ' ' || float || ' ' || is_default || is_archived
             FROM cash_registers ORDER BY id",
        ),
        ["Balcão 2000 10", "Antigo 0 01"]
    );
    // Koha's amounts, who made each one when that person has an account, and no count.
    assert_eq!(
        rows(
            &data,
            "SELECT s.state || ' ' || s.float || ' ' || coalesce(s.expected, '-') || ' ' ||
                    coalesce(a.login, '-') || ' ' || substr(s.opened_at, 12, 5) || ' ' ||
                    coalesce(substr(s.closed_at, 12, 5), '-') || ' ' ||
                    (SELECT coalesce(sum(-l.amount), 0) FROM cash_session_lines c
                     JOIN account_lines l ON l.id = c.line_id WHERE c.session_id = s.id)
             FROM cash_sessions s LEFT JOIN staff_accounts a ON a.id = s.closed_by ORDER BY s.id",
        ),
        [
            // The payment of the same second is in the summary Koha reads back, not in the
            // amount it wrote: 36.85 and 6.00 (DEV-0040).
            "closed 0 3685 atendente 12:00 15:00 4285",
            "closed 0 800 - 15:00 17:00 800",
            "closed 0 0 atendente 17:00 18:00 0",
            "open 2000 - - 18:00 - 900",
        ]
    );
    assert_eq!(rows(&data, "SELECT 'x' FROM cash_counts").len(), 0);
    assert_eq!(
        rows(
            &data,
            "SELECT l.payment_method || ' ' || c.in_drawer FROM cash_session_lines c
             JOIN account_lines l ON l.id = c.line_id
             WHERE l.payment_method IS NOT NULL GROUP BY 1 ORDER BY 1",
        ),
        ["Cartão 0", "Em espécie 1"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT name || ' ' || is_cash FROM patron_payment_methods
             WHERE name IN ('Cartão', 'Em espécie') ORDER BY name",
        ),
        ["Cartão 0", "Em espécie 1"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT module || ' ' || is_on FROM module_settings WHERE module = 'cash'",
        ),
        ["cash 1"]
    );
}

#[test]
fn a_library_without_registers_gets_none_and_the_module_stays_off() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(
        &sql,
        DUMP.replace("'UseCashRegisters','1'", "'UseCashRegisters','0'"),
    )
    .unwrap();
    assert!(switch(&sql, &data).status.success());
    assert_eq!(
        rows(&data, "SELECT state FROM cash_sessions ORDER BY id"),
        ["closed", "closed", "closed"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT module FROM module_settings WHERE module = 'cash' AND is_on = 1"
        )
        .len(),
        0
    );
}

/// docs/specs/circulation/receipts.md, item 12: the way of numbering, the credits that take a
/// number, the numbers given already, and where each series goes on from.
#[test]
fn the_switch_brings_the_numbers_of_the_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    let (before, _) = DUMP.split_once("CREATE TABLE `accountlines`").unwrap();
    let (_, records) = DUMP.split_once("CREATE TABLE `biblio_metadata`").unwrap();
    let numbered = "\
CREATE TABLE `account_credit_types` (`code` varchar(80), `description` varchar(200),
  `credit_number_enabled` tinyint(1));
INSERT INTO `account_credit_types` VALUES ('PAYMENT','Payment',1),('WRITEOFF','Writeoff',1),
  ('FORGIVEN','Forgiven',0);
CREATE TABLE `accountlines` (`accountlines_id` int, `credit_number` varchar(20),
  `borrowernumber` int, `date` timestamp, `amount` decimal(28,6),
  `credit_type_code` varchar(80), `debit_type_code` varchar(80), `payment_type` varchar(80),
  `amountoutstanding` decimal(28,6), `timestamp` timestamp, `register_id` int,
  `branchcode` varchar(10));
INSERT INTO `accountlines` VALUES
  (1,NULL,1,'2026-10-01 12:00:00',-10,'PAYMENT',NULL,'CASH',0,'2026-10-01 12:00:00',NULL,'CTR'),
  (2,'2026-0007',1,'2026-10-02 12:00:00',-2,'PAYMENT',NULL,'CASH',0,'2026-10-02 12:00:00',NULL,'CTR');
CREATE TABLE `biblio_metadata`";
    let dump = format!("{before}{numbered}{records}").replace(
        "('UseCashRegisters','1')",
        "('AutoCreditNumber','annual'),('FinePaymentAutoPopup','1')",
    );
    std::fs::write(&sql, dump).unwrap();
    let output = switch(&sql, &data);
    let (report, error) = (
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(output.status.success(), "{error}");
    assert_eq!(
        rows(
            &data,
            "SELECT receipt_numbering || ' ' || numbered_credits || ' ' ||
                    open_receipt_after_payment FROM circulation_settings",
        ),
        ["annual PAYMENT,WRITEOFF 1"],
        "{report}"
    );
    assert_eq!(
        rows(
            &data,
            "SELECT coalesce(receipt_number, '-') FROM account_lines ORDER BY id",
        ),
        ["-", "2026-0007"]
    );
    assert_eq!(
        rows(&data, "SELECT series || last FROM receipt_series"),
        ["2026-7"]
    );
    assert!(
        report.contains("from account_credit_types.credit_number_enabled"),
        "{report}"
    );
}

/// Items 23 to 25 of docs/specs/circulation/sales.md.
#[test]
fn the_switch_brings_what_was_sold_to_nobody_and_turns_the_point_of_sale_on() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    let dump = DUMP
        .replace(
            "('UseCashRegisters','1')",
            "('UseCashRegisters','1'),('EnablePointOfSale','1')",
        )
        .replace(
            "1,'CTR');\nCREATE TABLE `account_offsets`",
            "1,'CTR'),
  (12,NULL,'2026-10-01 19:00:00',3,NULL,'BAG',NULL,0,'2026-10-01 19:00:00',NULL,'CTR');
CREATE TABLE `account_debit_types` (`code` varchar(80), `description` varchar(200),
  `can_be_invoiced` tinyint(1), `can_be_sold` tinyint(1), `default_amount` decimal(28,6),
  `is_system` tinyint(1), `archived` tinyint(1));
INSERT INTO `account_debit_types` VALUES ('BAG','Sacola',0,1,3.000000,0,0);
CREATE TABLE `account_offsets`",
        )
        .replace(
            "'2026-10-01 14:05:00');\nCREATE TABLE `biblio",
            "'2026-10-01 14:05:00'),
  (2,11,12,'APPLY',-3,'2026-10-01 19:00:00');\nCREATE TABLE `biblio",
        );
    std::fs::write(&sql, dump).unwrap();
    let output = switch(&sql, &data);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report = String::from_utf8_lossy(&output.stdout);
    for line in [
        "point of sale: 1 articles brought, 0 left out; sales brought: 1, already here: 0, left out: 0",
        "the module of the point of sale is on, as in Koha",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line}\n{report}"
        );
    }
    assert!(!report.contains("sales to nobody"), "{report}");
    assert_eq!(
        rows(
            &data,
            "SELECT i.name || ' ' || i.quantity || ' ' || i.unit || ' ' ||
                    (SELECT count(*) FROM account_lines l
                     WHERE l.sale_id = s.id AND l.patron_id IS NULL)
             FROM sales s JOIN account_lines c ON c.sale_id = s.id
             JOIN sale_lines i ON i.line_id = c.id",
        ),
        ["Sacola 1 300 2"]
    );
    // The open drawer has it with the payment of the patron.
    assert_eq!(
        rows(
            &data,
            "SELECT 'x' || sum(-l.amount) FROM cash_session_lines c
             JOIN account_lines l ON l.id = c.line_id
             JOIN cash_sessions s ON s.id = c.session_id WHERE s.state = 'open'",
        ),
        ["x1200"]
    );
}
