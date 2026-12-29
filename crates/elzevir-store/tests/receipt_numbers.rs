// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbers of the receipts, through the real store
//! (docs/specs/circulation/receipts.md, section 2). The patron and the amounts are fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{
    AccountLineId, ManualEntry, PaymentRequest, ReduceCharge, SendId, VoidRequest,
};
use elzevir_app::catalog::{CatalogCommand, CatalogReader as _};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _, OptionName,
    OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::plan;
use elzevir_app::loans::LoanDesk as _;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::registries::RegistryChange;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::account::{ManualKind, PaymentKind, Reduction};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    let answer: Result<_, CommandFailed<WriteRefusal>> = store.submit(command).unwrap().wait();
    answer.unwrap()
}

/// A moment of the recording, `2026-12-07 10:00:00`, in the library's zone.
fn at(moment: &str) -> Zoned {
    let civil: jiff::civil::DateTime = moment.parse().unwrap();
    civil.in_tz("America/Sao_Paulo").unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    patron: PatronId,
}

impl Library {
    /// Two branches with the codes of the recording, and one patron who owes 100.00.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let named = ["FICTRA", "FICTRB"].map(|code| NamedCode {
            table: CodeTable::Branch,
            code: code.to_owned(),
            name: code.to_owned(),
        });
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(named.into())),
        );
        let category = CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        };
        let command = WriteCommand::Patrons(PatronCommand::ChangeCategory(category));
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) =
            submit(&store, command)
        else {
            panic!("no category");
        };
        let fields = PatronFields {
            cardnumber: "A1".to_owned(),
            surname: "Fictícia".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: branch(&store, "FICTRA"),
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        let command = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(&store, command) else {
            panic!("no patron");
        };
        let library = Self { dir, store, patron };
        library.circulate(CirculationCommand::PostManual(ManualEntry {
            patron,
            kind: ManualKind::Charge,
            amount: Money(10_000),
            reason: "Cópias".to_owned(),
            barcode: None,
            desk: branch(&library.store, "FICTRA"),
            at: at("2026-12-01 09:00:00"),
            send: SendId::parse(&"a".repeat(64)).unwrap(),
        }));
        library
    }

    fn circulate(&self, command: CirculationCommand) -> CirculationOutput {
        match submit(&self.store, WriteCommand::Circulation(command)) {
            WriteOutput::Circulation(output) => output,
            other => panic!("{other:?}"),
        }
    }

    fn choose(&self, choice: ChoiceKey, value: ChoiceValue) {
        let command = CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version: self.store.circulation_row().unwrap().row_version,
            reason: Some("prestação de contas".to_owned()),
        };
        submit(&self.store, WriteCommand::CirculationSettings(command));
    }

    fn way(&self, way: &'static str) {
        self.choose(
            ChoiceKey::ReceiptNumbering,
            ChoiceValue::Option(OptionName(way)),
        );
    }

    fn numbered(&self, codes: &[&str]) {
        let set = OptionSet::of(codes.iter().copied()).unwrap();
        self.choose(ChoiceKey::NumberedCredits, ChoiceValue::OptionSet(set));
    }

    fn asked(&self, kind: PaymentKind, desk: BranchId, moment: &str) -> PaymentRequest {
        PaymentRequest {
            patron: self.patron,
            kind,
            amount: Money(100),
            lines: Vec::new(),
            desk,
            at: at(moment),
            method: None,
            register: None,
            send: None,
            terminal: None,
        }
    }

    fn pay(&self, request: PaymentRequest) -> AccountLineId {
        match self.circulate(CirculationCommand::Pay(request)) {
            CirculationOutput::Paid(paid) => paid.credit,
            other => panic!("{other:?}"),
        }
    }

    fn write(&self, sql: &str) {
        let database = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        database.execute(sql, []).unwrap();
    }

    fn number(&self, line: AccountLineId) -> Option<String> {
        let lines = self.store.account(self.patron).unwrap();
        let found = lines.iter().find(|found| found.id == line).unwrap();
        found.receipt_number.clone()
    }
}

fn branch(store: &ElzevirStore, name: &str) -> BranchId {
    let codes = store.codes().unwrap();
    codes.branches.iter().find(|b| b.name == name).unwrap().id
}

/// Item 11: the numbers of the recording, but for the two that a series never has here.
/// Koha gives 10000 again and again after 9999, and starts the continuous series at 1 over
/// receipts that already had the numbers of their lines (DEV-0042).
#[test]
fn each_credit_takes_the_number_koha_gives_and_none_is_given_twice() {
    let recorded = include_str!("data/koha-receipt-number-oracle.tsv");
    let steps = recorded.lines().filter(|line| !line.starts_with('#'));
    let library = Library::new();
    let (mut chosen, mut marked) = ("line", Vec::new());
    library.numbered(&marked);
    let mut lines: Vec<AccountLineId> = Vec::new();
    let mut given = std::collections::BTreeSet::new();
    // The lines the account had when the continuous series started.
    let mut before = None;
    for step in steps {
        let [way, moment, desk, what, kind, number] = step.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{step}");
        };
        let way = if way == "-" { "line" } else { way };
        if way != chosen {
            let way = ["line", "incremental", "annual", "branchyyyymmincr"]
                .into_iter()
                .find(|known| *known == way)
                .unwrap();
            library.way(way);
            chosen = way;
        }
        match what {
            "no way was chosen" => marked.push("PAYMENT"),
            "a type that is marked now" => marked.push("WRITEOFF"),
            _ => {}
        }
        library.numbered(&marked);
        let desk = branch(&library.store, desk);
        let line = match what {
            "void" => {
                let request = VoidRequest {
                    patron: library.patron,
                    line: *lines.last_chunk::<2>().unwrap().first().unwrap(),
                    note: None,
                    desk,
                    at: at(moment),
                    register: None,
                    no_money_left: false,
                };
                match library.circulate(CirculationCommand::VoidCredit(request)) {
                    CirculationOutput::Voided(voided) => voided.void,
                    other => panic!("{other:?}"),
                }
            }
            "the payment that was voided" => lines[lines.len() - 3],
            "nine thousand and more" => {
                library.write(&format!(
                    "UPDATE receipt_series SET last = 9999 WHERE series = '{}'",
                    number.strip_suffix("9999").unwrap()
                ));
                continue;
            }
            _ => {
                let kind = match kind {
                    "PAYMENT" => PaymentKind::Payment,
                    _ => PaymentKind::Writeoff,
                };
                library.pay(library.asked(kind, desk, moment))
            }
        };
        let found = library.number(line);
        if what == "first" {
            before = Some(line.0 - 1);
        }
        let expected = match (what, way, number) {
            (_, _, "-") => None,
            ("and the next", "annual", _) => Some("2027-10001".to_owned()),
            ("and the next", "branchyyyymmincr", _) => Some("FICTRA20270110001".to_owned()),
            (_, "incremental", number) if number.len() < 4 => {
                Some((number.parse::<i64>().unwrap() + before.unwrap()).to_string())
            }
            _ => Some(number.to_owned()),
        };
        assert_eq!(found, expected, "{step}");
        if what != "the payment that was voided"
            && let Some(found) = found
        {
            assert!(given.insert(found), "given twice: {step}");
        }
        lines.push(line);
    }
}

/// Items 8 and 9: what is not a payment is numbered when its type is chosen, a form sent
/// twice takes one number, and a branch with no prefix has its own number.
#[test]
fn a_number_is_spent_once_and_a_branch_without_a_prefix_has_one_too() {
    let library = Library::new();
    let annex = branch(&library.store, "FICTRB");
    let moment = "2026-12-07 10:00:00";
    library.way("branchyyyymmincr");
    let mut request = library.asked(PaymentKind::Payment, annex, moment);
    request.send = SendId::parse(&"b".repeat(64));
    let first = library.pay(request.clone());
    assert_eq!(library.number(first).unwrap(), "FICTRB2026120001");
    let again = WriteCommand::Circulation(CirculationCommand::Pay(request));
    assert!(library.store.submit(again).unwrap().wait().is_err());
    let command = CatalogCommand::ChangeRegistry(RegistryChange::BarcodePrefix {
        branch: annex,
        prefix: None,
    });
    submit(&library.store, WriteCommand::Catalog(command));
    let second = library.pay(library.asked(PaymentKind::Payment, annex, moment));
    assert_eq!(
        library.number(second).unwrap(),
        format!("{}-2026120001", annex.0)
    );
    let discount = |form: &str| {
        let request = ReduceCharge {
            patron: library.patron,
            line: AccountLineId(1),
            reduction: Reduction::Discount,
            amount: Money(100),
            reason: "Acordo".to_owned(),
            desk: branch(&library.store, "FICTRA"),
            at: at(moment),
            send: SendId::parse(&form.repeat(64)).unwrap(),
            method: None,
            register: None,
        };
        match library.circulate(CirculationCommand::ReduceCharge(request)) {
            CirculationOutput::Reduced(reduced) => library.number(reduced.credit),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(discount("c"), None);
    library.numbered(&["PAYMENT", "DISCOUNT"]);
    assert_eq!(discount("d").unwrap(), "FICTRA2026120001");
}

/// Item 12: what Koha numbered keeps its number, and the next one follows it.
#[test]
fn the_numbers_of_koha_stay_and_go_on() {
    const DUMP: &str = "\
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('FICTRA','FICTRA'),('FICTRB','FICTRB');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adult');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictional','FICTRA','ADU');
CREATE TABLE `account_credit_types` (`code` varchar(80), `description` varchar(200),
  `credit_number_enabled` tinyint(1), `is_system` tinyint(1));
INSERT INTO `account_credit_types` VALUES ('PAYMENT','',1,1),('WRITEOFF','',0,1),
  ('RAFFLE','',1,0);
CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, `date` timestamp,
  `amount` decimal(28,6), `credit_type_code` varchar(80), `debit_type_code` varchar(80),
  `credit_number` varchar(20), `amountoutstanding` decimal(28,6), `timestamp` timestamp);
INSERT INTO `accountlines` VALUES
  (1,1,'2026-12-01 12:00:00',-1,'PAYMENT',NULL,'2026-0041',0,'2026-12-01 12:00:00'),
  (2,1,'2026-12-01 12:00:00',-1,'PAYMENT',NULL,'2026-0007',0,'2026-12-01 12:00:00'),
  (3,1,'2026-12-01 12:00:00',-1,'PAYMENT',NULL,'FICTRB2026120003',0,'2026-12-01 12:00:00'),
  (4,1,'2026-12-01 12:00:00',-1,'PAYMENT',NULL,'812',0,'2026-12-01 12:00:00'),
  (5,1,'2026-12-01 12:00:00',-1,'PAYMENT',NULL,'A/12',0,'2026-12-01 12:00:00'),
  (6,1,'2026-12-01 12:00:00',-1,'WRITEOFF',NULL,NULL,0,'2026-12-01 12:00:00');
";
    let library = Library::new();
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let plan = plan(DUMP.as_bytes(), date(2026, 12, 1), &zone).unwrap();
    let marks = plan.numbered_credits.as_deref().unwrap();
    assert!(marks.iter().map(|kind| kind.code()).eq(["PAYMENT"]));
    for _ in 0..2 {
        for batch in plan.batches() {
            let command = PatronCommand::MigrateKoha(Box::new(batch));
            submit(&library.store, WriteCommand::Patrons(command));
        }
        for batch in plan.account_batches() {
            let command = PatronCommand::MigrateKohaAccounts(Box::new(batch));
            submit(&library.store, WriteCommand::Patrons(command));
        }
    }
    let database = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let kept: String = database
        .query_row(
            "SELECT group_concat(coalesce(receipt_number, '-'), ' ') FROM
                 (SELECT receipt_number FROM account_lines WHERE patron_id <> ?1 ORDER BY id)",
            [library.patron.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, "2026-0041 2026-0007 FICTRB2026120003 812 A/12 -");
    let annex = branch(&library.store, "FICTRB");
    for (way, next) in [
        ("annual", "2026-0042"),
        ("branchyyyymmincr", "FICTRB2026120004"),
        ("incremental", "813"),
    ] {
        library.way(way);
        let line = library.pay(library.asked(PaymentKind::Payment, annex, "2026-12-07 10:00:00"));
        assert_eq!(library.number(line).unwrap(), next, "{way}");
    }
}
