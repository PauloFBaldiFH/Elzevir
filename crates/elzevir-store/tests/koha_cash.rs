// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's cash registers, written twice (docs/specs/circulation/cash-register.md, item 44).
//! The patron and the amounts are fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::cash::{CashCommand, CashDesk as _, CashRegisterId, CashSessionId, SessionState};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaCashMigrated, KohaPlan, plan};
use elzevir_app::modules::{Module, ModuleCommand, ModuleSettings as _};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::reports::Period;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseCashRegisters','1');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adult');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictional','CTR','ADU');
CREATE TABLE `cash_registers` (`id` int, `name` varchar(24), `description` longtext,
  `branch` varchar(10), `branch_default` tinyint(1), `starting_float` decimal(28,6),
  `archived` tinyint(1));
INSERT INTO `cash_registers` VALUES (1,'Desk','','CTR',1,20.000000,0),
  (2,'Twin','','CTR',1,NULL,0),(3,'Lost','','GONE',0,NULL,0);
CREATE TABLE `cash_register_actions` (`id` int, `code` varchar(24), `register_id` int,
  `manager_id` int, `amount` decimal(28,6), `timestamp` timestamp);
INSERT INTO `cash_register_actions` VALUES
  (1,'CASHUP',1,1,-12.500000,'2026-10-01 15:00:00'),
  (2,'CASHUP',3,1,-1.000000,'2026-10-01 15:00:00');
CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, `date` timestamp,
  `amount` decimal(28,6), `credit_type_code` varchar(80), `debit_type_code` varchar(80),
  `payment_type` varchar(80), `amountoutstanding` decimal(28,6), `timestamp` timestamp,
  `register_id` int);
INSERT INTO `accountlines` VALUES
  (1,1,'2026-10-01 12:00:00',-10,'PAYMENT',NULL,'CASH',0,'2026-10-01 12:00:00',1),
  (2,1,'2026-10-01 12:00:00',-2.5,'PAYMENT',NULL,'CARD',0,'2026-10-01 12:00:00',1),
  (3,1,'2026-10-01 16:00:00',-4,'PAYMENT',NULL,'CASH',0,'2026-10-01 16:00:00',1),
  (4,1,'2026-10-01 14:00:00',-1,'PAYMENT',NULL,'CASH',0,'2026-10-01 14:00:00',3);
";

fn send(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// What the switch does, in its order.
fn bring(store: &ElzevirStore, plan: &KohaPlan) -> KohaCashMigrated {
    for batch in plan.batches() {
        let command = PatronCommand::MigrateKoha(Box::new(batch));
        send(store, WriteCommand::Patrons(command));
    }
    let mut done = KohaCashMigrated::default();
    for register in plan.cash_batches() {
        let answer = send(store, WriteCommand::BringKohaCash(Box::new(register)));
        let WriteOutput::KohaCashBrought(write) = answer else {
            panic!("{answer:?}");
        };
        done.add(write);
    }
    for batch in plan.account_batches() {
        let command = PatronCommand::MigrateKohaAccounts(Box::new(batch));
        send(store, WriteCommand::Patrons(command));
    }
    done
}

#[test]
fn what_koha_closed_stays_closed_and_a_second_run_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let plan = plan(DUMP.as_bytes(), date(2026, 12, 1), &zone).unwrap();
    let first = bring(&store, &plan);
    assert_eq!(
        first,
        KohaCashMigrated {
            registers: 2,
            registers_left: 1,
            cash_ups: 1,
            opened: 1,
        }
    );
    let registers = store.registers(None).unwrap();
    // One default a branch, whatever the dump says.
    assert_eq!(registers.iter().filter(|one| one.is_default).count(), 1);
    let desk = registers
        .iter()
        .find(|one| one.details.name == "Desk")
        .unwrap();

    let closed = store.session(CashSessionId(1)).unwrap().unwrap();
    assert!(closed.never_counted());
    assert_eq!(closed.expected, Some(Money(1250)));
    assert_eq!(closed.difference(), None);
    assert_eq!(closed.takings.len(), 2);
    let open = store.session(desk.open.unwrap()).unwrap().unwrap();
    assert_eq!((open.state, open.float), (SessionState::Open, Money(2000)));
    assert_eq!(open.takings[0].received, Money(400));

    // The report has the use of Koha, without a count, and not the one still open.
    let day = date(2026, 10, 1);
    let ended = store.ended(Period::new(day, day).unwrap()).unwrap();
    let [of_koha] = ended.as_slice() else {
        panic!("{ended:?}");
    };
    assert_eq!(
        (of_koha.in_drawer, of_koha.other, of_koha.given_back),
        (Money(1000), Money(250), Money(0))
    );
    assert_eq!(of_koha.counted, None);
    let before = Period::new(date(2026, 9, 1), date(2026, 9, 30)).unwrap();
    assert_eq!(store.ended(before).unwrap(), []);

    let on = ModuleCommand::Switch {
        module: Module::Cash,
        on: true,
        row_version: 0,
    };
    store.change_module(StaffId(0), on).unwrap();
    // Counted at the desk, the open one stays so after a second run.
    count(&store, desk.branch, desk.open.unwrap());
    let again = bring(&store, &plan);
    assert_eq!(
        again,
        KohaCashMigrated {
            registers_left: 1,
            ..KohaCashMigrated::default()
        }
    );
    let uses = store.uses(CashRegisterId(desk.id.0), 0).unwrap();
    assert_eq!(uses.total, 2);
    assert_eq!(uses.uses[0].counted, Some(Money(2400)));
    assert_eq!(store.session(CashSessionId(1)).unwrap().unwrap(), closed);
}

/// Counts what the drawer should have: the usual change and the payment since the cash-up.
fn count(store: &ElzevirStore, desk: BranchId, session: CashSessionId) {
    let answer = send(
        store,
        WriteCommand::Cash(CashCommand::Count {
            desk,
            session,
            counted: Money(2400),
            after: 0,
        }),
    );
    assert!(matches!(answer, WriteOutput::Cash(_)), "{answer:?}");
    let session = store.session(session).unwrap().unwrap();
    assert_eq!(session.state, SessionState::Closed);
    assert_eq!(session.difference(), Some(Money(0)));
}
