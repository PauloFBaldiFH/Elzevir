// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash registers and their sessions, through the real store
//! (docs/specs/circulation/cash-register.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{
    AccountLineId, ManualEntry, PayRefusal, PaymentRequest, ReduceCharge, SendId, VoidRefusal,
    VoidRequest,
};
use elzevir_app::cash::{
    CashCommand, CashDesk, CashOutput, CashRefusal, CashRegister, CashRegisterId, CashSession,
    CashSessionId, MovementWay, NoCashSession, RegisterChange, RegisterDetails, SessionState,
};
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_payment_methods::{PaymentMethodChange, PaymentMethodId};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::account::{ManualKind, PaymentKind, Reduction, RefundTo};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

type Refused = CommandFailed<WriteRefusal>;

fn submit(store: &ElzevirStore, command: WriteCommand) -> Result<WriteOutput, Refused> {
    store.submit(command).unwrap().wait()
}

fn now() -> Zoned {
    "2026-12-07T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn send(number: u32) -> SendId {
    SendId::parse(&format!("{number:064x}")).unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    patron: PatronId,
    cash: PaymentMethodId,
    card: PaymentMethodId,
    register: CashRegisterId,
}

fn details(name: &str) -> RegisterDetails {
    RegisterDetails {
        name: name.to_owned(),
        description: String::new(),
        float: Money(5_000),
    }
}

fn patron(store: &ElzevirStore, branch: BranchId) -> PatronId {
    let category = CategoryChange::Create {
        name: "Adulto".to_owned(),
        enrolment: Enrolment::Until(date(2099, 12, 31)),
    };
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(category)),
    ) else {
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
        branch,
        category,
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    };
    match submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
    ) {
        Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) => patron,
        other => panic!("{other:?}"),
    }
}

/// A library of two branches, one patron who owes 100.00, two methods, and a register at the
/// first branch.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (code, name) in [("B1", "Central"), ("B2", "Anexo")] {
        let named = NamedCode {
            table: CodeTable::Branch,
            code: code.to_owned(),
            name: name.to_owned(),
        };
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![named])),
        )
        .unwrap();
    }
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let (central, annex) = (branch("Central"), branch("Anexo"));
    let patron = patron(&store, central);
    for name in ["Dinheiro", "Cartão"] {
        let change = PaymentMethodChange::Add {
            name: name.to_owned(),
        };
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::ChangePaymentMethod(change)),
        )
        .unwrap();
    }
    let methods = store.payment_methods().unwrap();
    let method = |name: &str| methods.iter().find(|m| m.name == name).unwrap().id;
    let (cash, card) = (method("Dinheiro"), method("Cartão"));
    let mut library = Library {
        dir,
        store,
        central,
        annex,
        patron,
        cash,
        card,
        register: CashRegisterId(0),
    };
    library.set_cash(cash, true);
    library.register = library.add("Balcão").unwrap();
    library.charge(10_000);
    library
}

impl Library {
    fn cash(&self, command: CashCommand) -> Result<CashOutput, CashRefusal> {
        match submit(&self.store, WriteCommand::Cash(command)) {
            Ok(WriteOutput::Cash(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Cash(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn add(&self, name: &str) -> Result<CashRegisterId, CashRefusal> {
        let added = self.cash(CashCommand::AddRegister {
            desk: self.central,
            register: details(name),
        })?;
        match added {
            CashOutput::Register(register) => Ok(register),
            other => panic!("{other:?}"),
        }
    }

    fn found(&self, register: CashRegisterId) -> CashRegister {
        let all = self.store.registers(None).unwrap();
        all.into_iter().find(|each| each.id == register).unwrap()
    }

    fn change(
        &self,
        register: CashRegisterId,
        change: RegisterChange,
    ) -> Result<CashOutput, CashRefusal> {
        self.cash(CashCommand::ChangeRegister {
            desk: self.central,
            register,
            row_version: self.found(register).row_version,
            change,
        })
    }

    fn open(&self, cents: i64) -> Result<CashSessionId, CashRefusal> {
        let opened = self.cash(CashCommand::Open {
            desk: self.central,
            register: self.register,
            float: Money(cents),
        })?;
        Ok(opened.session().unwrap())
    }

    fn moves(
        &self,
        session: CashSessionId,
        way: MovementWay,
        cents: i64,
        form: u32,
    ) -> Result<CashOutput, CashRefusal> {
        self.cash(CashCommand::Move {
            desk: self.central,
            session,
            way,
            amount: Money(cents),
            reason: "Banco".to_owned(),
            send: send(form),
        })
    }

    fn count(&self, session: CashSessionId, cents: i64, after: u32) -> Result<Money, CashRefusal> {
        let counted = self.cash(CashCommand::Count {
            desk: self.central,
            session,
            counted: Money(cents),
            after,
        })?;
        match counted {
            CashOutput::Counted { difference, .. } => Ok(difference),
            other => panic!("{other:?}"),
        }
    }

    fn explain(
        &self,
        session: CashSessionId,
        reason: &str,
        after: u32,
    ) -> Result<CashOutput, CashRefusal> {
        self.cash(CashCommand::Explain {
            desk: self.central,
            session,
            reason: reason.to_owned(),
            after,
        })
    }

    fn session(&self, session: CashSessionId) -> CashSession {
        self.store.session(session).unwrap().unwrap()
    }

    fn set_cash(&self, id: PaymentMethodId, is_cash: bool) {
        let change = PaymentMethodChange::SetCash { id, is_cash };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ChangePaymentMethod(change)),
        )
        .unwrap();
    }

    fn charge(&self, cents: i64) {
        let entry = ManualEntry {
            patron: self.patron,
            kind: ManualKind::Charge,
            amount: Money(cents),
            reason: "Cópias".to_owned(),
            barcode: None,
            desk: self.central,
            at: now(),
            send: send(9_000),
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PostManual(entry)),
        )
        .unwrap();
    }

    fn asked(&self, cents: i64, method: Option<PaymentMethodId>) -> PaymentRequest {
        PaymentRequest {
            patron: self.patron,
            kind: PaymentKind::Payment,
            amount: Money(cents),
            lines: Vec::new(),
            desk: self.central,
            at: now(),
            method,
            register: Some(self.register),
            send: None,
            terminal: None,
        }
    }

    fn pay(&self, request: PaymentRequest) -> Result<AccountLineId, PayRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Pay(request)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::Paid(paid))) => Ok(paid.credit),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Pay(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn void(&self, line: AccountLineId) -> Result<AccountLineId, VoidRefusal> {
        let request = VoidRequest {
            patron: self.patron,
            line,
            note: None,
            desk: self.central,
            at: now(),
            register: Some(self.register),
        };
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::VoidCredit(request)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::Voided(voided))) => Ok(voided.void),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Void(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// Gives back `cents` of the charge of the library, and says the payout.
    fn refund(&self, cents: i64, to: RefundTo, form: u32) -> Option<AccountLineId> {
        let request = ReduceCharge {
            patron: self.patron,
            line: AccountLineId(1),
            reduction: Reduction::Refund(to),
            amount: Money(cents),
            reason: "Cobrado a mais".to_owned(),
            desk: self.central,
            at: now(),
            send: send(form),
            method: Some(self.cash),
            register: Some(self.register),
        };
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ReduceCharge(request)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::Reduced(reduced))) => reduced.payout,
            other => panic!("{other:?}"),
        }
    }

    fn read<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    /// The session of an account line and whether it was in the drawer.
    fn place(&self, line: AccountLineId) -> Option<(i64, bool)> {
        let text: Option<String> = self.read(&format!(
            "SELECT (SELECT session_id || ' ' || in_drawer FROM cash_session_lines
                     WHERE line_id = {})",
            line.0
        ));
        let text = text?;
        let (session, drawer) = text.split_once(' ').unwrap();
        Some((session.parse().unwrap(), drawer == "1"))
    }
}

/// What came in less what went out, by every method.
fn total(session: &CashSession) -> i64 {
    let each = session.takings.iter();
    each.map(|by| by.received.0 - by.given_back.0).sum()
}

/// The acceptance proof of the card (doc 03, `W7-02`).
#[test]
fn a_day_of_cash_card_refund_and_bank_closes_with_the_right_amount_and_a_reason() {
    let library = library();
    let session = library.open(5_000).unwrap();
    library
        .pay(library.asked(3_000, Some(library.cash)))
        .unwrap();
    library
        .pay(library.asked(2_000, Some(library.card)))
        .unwrap();
    library.pay(library.asked(500, None)).unwrap();
    let payout = library.refund(700, RefundTo::Patron, 1).unwrap();
    assert_eq!(library.refund(100, RefundTo::Credit, 2), None);
    library.moves(session, MovementWay::Out, 4_000, 3).unwrap();
    library.moves(session, MovementWay::In, 1_000, 4).unwrap();
    assert_eq!(library.place(payout), Some((session.0, true)));

    let open = library.session(session);
    assert_eq!(open.state, SessionState::Open);
    // Not shown before the count (item 9).
    assert_eq!((open.expected, open.difference()), (None, None));
    let by: Vec<_> = open
        .takings
        .iter()
        .map(|by| {
            (
                by.method.as_deref(),
                by.in_drawer,
                by.received.0,
                by.given_back.0,
            )
        })
        .collect();
    assert_eq!(
        by,
        [
            (Some("Dinheiro"), true, 3_000, 700),
            (None, true, 500, 0),
            (Some("Cartão"), false, 2_000, 0),
        ]
    );

    // 50.00 + 30.00 + 5.00 - 7.00 - 40.00 + 10.00 = 48.00.
    assert_eq!(library.count(session, 4_700, 0), Ok(Money(-100)));
    let counted = library.session(session);
    assert_eq!(counted.state, SessionState::Counted);
    assert_eq!(counted.expected, Some(Money(4_800)));
    assert_eq!(library.explain(session, "  ", 1), Err(CashRefusal::Reason));
    assert_eq!(library.count(session, 4_790, 1), Ok(Money(-10)));
    // A page that showed only the first count.
    assert_eq!(
        library.explain(session, "Troco", 1),
        Err(CashRefusal::CountedMeanwhile)
    );
    library.explain(session, "Troco errado", 2).unwrap();

    let closed = library.session(session);
    assert_eq!(closed.state, SessionState::Closed);
    assert_eq!(closed.difference(), Some(Money(-10)));
    assert_eq!(closed.reason, "Troco errado");
    let counts: Vec<i64> = closed.counts.iter().map(|count| count.counted.0).collect();
    assert_eq!(counts, [4_700, 4_790]);
    for refused in [
        library.count(session, 4_800, 2).map(drop),
        library.explain(session, "Outra", 2).map(drop),
    ] {
        assert_eq!(refused, Err(CashRefusal::Closed));
    }
    assert_eq!(
        library.moves(session, MovementWay::In, 10, 5).map(drop),
        Err(CashRefusal::NotOpen)
    );
}

#[test]
fn a_count_that_agrees_closes_and_the_float_alone_is_what_is_expected() {
    let library = library();
    let session = library.open(5_000).unwrap();
    assert_eq!(
        library.explain(session, "Nada", 0),
        Err(CashRefusal::NotCounted)
    );
    assert_eq!(library.count(session, 5_000, 0), Ok(Money(0)));
    let closed = library.session(session);
    assert_eq!(closed.state, SessionState::Closed);
    assert_eq!(closed.reason, "");
    assert!(closed.closed.is_some());
}

/// Items 12, 21, 24 and 25.
#[test]
fn what_comes_after_the_count_is_in_the_next_session_or_refused() {
    let library = library();
    let first = library.open(0).unwrap();
    let before = library.pay(library.asked(100, Some(library.cash))).unwrap();
    library.count(first, 90, 0).unwrap();
    let refused = library.pay(library.asked(200, Some(library.cash)));
    assert_eq!(refused, Err(NoCashSession::NotOpen.into()));
    let by_card = library.pay(library.asked(300, Some(library.card))).unwrap();
    let unstated = library.pay(library.asked(50, None)).unwrap();
    // The first still waits for its reason, and the desk goes on.
    let second = library.open(0).unwrap();
    let after = library.pay(library.asked(200, Some(library.cash))).unwrap();
    assert_eq!(library.place(before), Some((first.0, true)));
    assert_eq!(library.place(by_card), None);
    assert_eq!(library.place(unstated), None);
    assert_eq!(library.place(after), Some((second.0, true)));
    assert_eq!(total(&library.session(first)), 100);
    assert_eq!(total(&library.session(second)), 200);
}

/// Item 21: many desks pay while somebody counts and opens again.
#[test]
fn a_payment_at_the_instant_of_closing_is_in_one_session_only() {
    let library = library();
    let first = library.open(0).unwrap();
    let paid: i64 = std::thread::scope(|scope| {
        let desks: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    (0..25)
                        .filter(|_| {
                            library
                                .pay(library.asked(1, Some(library.cash)))
                                .map_err(|refusal| {
                                    assert_eq!(refusal, NoCashSession::NotOpen.into());
                                })
                                .is_ok()
                        })
                        .count()
                })
            })
            .collect();
        library.count(first, 0, 0).unwrap();
        library.open(0).unwrap();
        let paid = desks.into_iter().map(|desk| desk.join().unwrap());
        i64::try_from(paid.sum::<usize>()).unwrap()
    });
    let kept: i64 = library.read("SELECT count(*) FROM cash_session_lines");
    let lines: i64 =
        library.read("SELECT count(*) FROM account_lines WHERE credit_type = 'PAYMENT'");
    assert_eq!((kept, lines), (paid, paid));
    let first = library.session(first);
    // Nothing entered after the count.
    assert_eq!(first.expected, Some(Money(total(&first))));
}

/// Item 18 and edge case 4.
#[test]
fn a_void_is_in_the_session_of_its_payment_while_it_takes_money_and_then_in_todays() {
    let library = library();
    let first = library.open(0).unwrap();
    let [wrong, card, kept] = [
        (400, library.cash),
        (500, library.card),
        (600, library.cash),
    ]
    .map(|(cents, method)| library.pay(library.asked(cents, Some(method))).unwrap());
    let void = library.void(wrong).unwrap();
    assert_eq!(library.place(void), Some((first.0, true)));
    assert_eq!(library.count(first, 600, 0), Ok(Money(0)));

    assert_eq!(library.void(kept), Err(NoCashSession::NotOpen.into()));
    let owed: i64 = library.read("SELECT sum(outstanding) FROM account_lines WHERE amount > 0");
    let void = library.void(card).unwrap();
    assert_eq!(library.place(void), None);
    assert_eq!(
        library.read::<i64>("SELECT sum(outstanding) FROM account_lines WHERE amount > 0"),
        owed + 500
    );
    let second = library.open(1_000).unwrap();
    let void = library.void(kept).unwrap();
    assert_eq!(library.place(void), Some((second.0, true)));
    assert_eq!(library.count(second, 400, 0), Ok(Money(0)));
    let first = library.session(first);
    assert_eq!(first.expected, Some(Money(600)));
    // The void shows under the method of its payment.
    let by: Vec<_> = first
        .takings
        .iter()
        .map(|by| (by.method.as_deref(), by.received.0, by.given_back.0))
        .collect();
    assert_eq!(
        by,
        [(Some("Dinheiro"), 1_000, 400), (Some("Cartão"), 500, 0)]
    );
}

/// Items 15, 16, 19, 20 and 26, and edge case 3.
#[test]
fn only_money_enters_a_session_and_the_account_is_the_same() {
    let library = library();
    let session = library.open(0).unwrap();
    let once = PaymentRequest {
        send: Some(send(1)),
        ..library.asked(100, Some(library.cash))
    };
    let line = library.pay(once.clone()).unwrap();
    assert!(matches!(
        library.pay(once),
        Err(PayRefusal::AlreadyRecorded(_))
    ));
    for kind in [
        PaymentKind::Writeoff,
        PaymentKind::Replacement,
        PaymentKind::Compensation,
    ] {
        let settled = PaymentRequest {
            kind,
            ..library.asked(100, None)
        };
        let settled = library.pay(settled).unwrap();
        assert_eq!(library.place(settled), None);
        assert_eq!(
            library.void(settled).map(|void| library.place(void)),
            Ok(None)
        );
    }
    library.set_cash(library.cash, false);
    assert_eq!(library.place(line), Some((session.0, true)));
    assert_eq!(total(&library.session(session)), 100);

    // The same payments without a register leave the same account.
    let none = PaymentRequest {
        register: None,
        ..library.asked(100, Some(library.cash))
    };
    let apart = library.pay(none).unwrap();
    assert_eq!(library.place(apart), None);
    let as_kept = |line: AccountLineId| -> String {
        library.read(&format!(
            "SELECT credit_type || amount || outstanding || payment_method || branch_id
             FROM account_lines WHERE id = {}",
            line.0
        ))
    };
    assert_eq!(as_kept(apart), as_kept(line));
}

#[test]
fn a_movement_is_written_once_and_says_why() {
    let library = library();
    let session = library.open(1_000).unwrap();
    for _ in 0..2 {
        library.moves(session, MovementWay::Out, 1_500, 1).unwrap();
    }
    let moved = library.session(session).movements;
    assert_eq!(moved.len(), 1);
    assert_eq!(
        (moved[0].amount, moved[0].reason.as_str()),
        (Money(-1_500), "Banco")
    );
    assert_eq!(
        library.moves(session, MovementWay::In, 0, 2),
        Err(CashRefusal::NotPositive)
    );
    // More than there should be is taken as it was said (edge case 2).
    assert_eq!(library.count(session, 0, 0), Ok(Money(500)));
    // The form of before, sent again after the count, says it was done.
    library.moves(session, MovementWay::Out, 1_500, 1).unwrap();
}

/// Items 1 to 5 and 7.
#[test]
fn registers_have_one_name_one_default_and_are_archived_only_when_closed() {
    let library = library();
    assert_eq!(library.add(" balcão "), Err(CashRefusal::NameTaken));
    let other = library.add("Copiadora").unwrap();
    for register in [library.register, other] {
        library
            .change(register, RegisterChange::Default(true))
            .unwrap();
    }
    assert!(!library.found(library.register).is_default);
    assert!(library.found(other).is_default);
    assert_eq!(
        library.change(other, RegisterChange::Details(details("BALCÃO"))),
        // SQLite folds only A to Z, as the name of a payment method does.
        Ok(CashOutput::Register(other))
    );
    library
        .change(other, RegisterChange::Archived(true))
        .unwrap();
    let archived = library.found(other);
    assert!(archived.archived && !archived.is_default);
    assert_eq!(
        library.change(other, RegisterChange::Default(true)),
        Err(CashRefusal::Archived)
    );
    assert_eq!(
        library.cash(CashCommand::ChangeRegister {
            desk: library.central,
            register: other,
            row_version: 1,
            change: RegisterChange::Archived(false),
        }),
        Err(CashRefusal::Stale)
    );
    assert_eq!(
        library.cash(CashCommand::Open {
            desk: library.annex,
            register: library.register,
            float: Money(0),
        }),
        Err(CashRefusal::UnknownRegister)
    );
    let session = library.open(0).unwrap();
    assert!(matches!(library.open(0), Err(CashRefusal::AlreadyOpen(_))));
    assert!(matches!(
        library.change(library.register, RegisterChange::Archived(true)),
        Err(CashRefusal::AlreadyOpen(_))
    ));
    assert_eq!(library.found(library.register).open, Some(session));
    assert_eq!(library.store.registers(Some(library.annex)), Ok(Vec::new()));

    let at_annex = PaymentRequest {
        desk: library.annex,
        ..library.asked(100, Some(library.card))
    };
    assert_eq!(
        library.pay(at_annex),
        Err(NoCashSession::UnknownRegister.into())
    );
    let touched: String = library.read(
        "SELECT group_concat(entity_kind || ':' || entity_id, ' ')
         FROM (SELECT DISTINCT entity_kind, entity_id FROM audit_entities
               WHERE entity_kind IN (30, 31) ORDER BY 1, 2)",
    );
    assert_eq!(touched, "30:1 30:2 31:1");
}

/// The day recorded on Koha, step by step: the lines of the session add up to what
/// `add_cashup` wrote, but for the void, which Koha leaves out (items 29 and 30).
#[test]
fn the_session_adds_up_to_what_koha_writes_at_the_cash_up() {
    let recorded: Vec<Vec<&str>> = include_str!("data/koha-cash-register-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    let library = library();
    let mut paid = std::collections::HashMap::new();
    let mut session = library.open(0).unwrap();
    let (mut at_register, mut voided, mut cash_ups) = (0, 0, Vec::new());
    for step in &recorded {
        match step[..] {
            ["line", _, what, "PAYMENT", method, at_register_too, cents] => {
                let cents = -cents.parse::<i64>().unwrap();
                let method = match method {
                    "CASH" => Some(library.cash),
                    "CARD" => Some(library.card),
                    _ => None,
                };
                let mut request = library.asked(cents, method);
                if at_register_too == "no" {
                    request.register = None;
                } else {
                    at_register += cents;
                }
                paid.insert(what, library.pay(request).unwrap());
            }
            ["line", _, _, "PAYOUT", "CASH", "yes", cents] => {
                let cents = cents.parse().unwrap();
                library.refund(cents, RefundTo::Patron, 1).unwrap();
                at_register -= cents;
            }
            ["line", _, what, "VOID", _, at_register_too, cents] => {
                // Koha's void has no register, so its sum never sees it.
                assert_eq!(at_register_too, "no");
                let payment = if what == "void_same_day" {
                    "cash_then_void"
                } else {
                    "cash"
                };
                library.void(paid[payment]).unwrap();
                voided += cents.parse::<i64>().unwrap();
            }
            ["cashup", _, written, received, given, ..] => {
                let done = library.session(session);
                assert_eq!(total(&done), at_register - voided);
                cash_ups.push([
                    at_register,
                    -written.parse::<i64>().unwrap(),
                    received.parse::<i64>().unwrap() - given.parse::<i64>().unwrap(),
                ]);
                library.count(session, 0, 0).unwrap();
                session = library.open(0).unwrap();
                (at_register, voided) = (0, 0);
            }
            // The write-off and the refund kept as credit move no money, and a payment in
            // cash with no register is refused, as here (item 24).
            ["line" | "refused" | "reread", ..] => {}
            ref other => panic!("{other:?}"),
        }
    }
    // Ours, what Koha wrote, and what its summary says when it is read back: the payment of
    // the very second of the cash-up (6.00) is missing from the amount written.
    assert_eq!(
        cash_ups,
        [[3_685, 3_685, 3_685], [1_400, 800, 1_400], [0, 0, 0]]
    );
}
