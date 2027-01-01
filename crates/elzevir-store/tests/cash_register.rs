// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash registers and their sessions, through the real store
//! (docs/specs/circulation/cash-register.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{
    AccountLineId, AtTerminal, ManualEntry, PayRefusal, PaymentRequest, ReduceCharge, SendId,
    VoidRefusal, VoidRequest,
};
use elzevir_app::cash::{
    CashCommand, CashDesk, CashError, CashOutput, CashRefusal, CashRegister, CashRegisterId,
    CashSession, CashSessionId, CashUses, MovementWay, NoCashSession, RegisterChange,
    RegisterDetails, SessionState, USES_PAGE_SIZE,
};
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::LoanDesk;
use elzevir_app::modules::{
    ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings, ModuleState,
};
use elzevir_app::patron_payment_methods::{PaymentMethodChange, PaymentMethodId};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::module::Module;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::account::{DebitType, ManualKind, PaymentKind, Reduction, RefundTo};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_domain::policy::{MoneyLimit, Source};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

#[path = "cash_register/sales.rs"]
mod sales;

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

/// Switches the module of the cash register, which starts off.
fn switch(store: &ElzevirStore, on: bool) -> Result<(), ModuleError> {
    let state = |state: &ModuleState| state.module == Module::Cash;
    let row_version = (store.modules().unwrap().into_iter().find(state))
        .unwrap()
        .row_version;
    let command = ModuleCommand::Switch {
        module: Module::Cash,
        on,
        row_version,
    };
    store.change_module(StaffId(0), command)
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
    switch(&store, true).unwrap();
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

    /// Another account with the desk's permissions and those of `more`.
    fn account(&self, login: &str, more: &[Permission]) -> StaffId {
        let permissions = [Permission::StaffInterface, Permission::OperateDesk]
            .into_iter()
            .chain(more.iter().copied())
            .collect();
        let created = submit(
            &self.store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: String::new(),
                permissions,
            }),
        );
        match created {
            Ok(WriteOutput::StaffCreated(id)) => id,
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
        submit(&self.store, WriteCommand::CirculationSettings(command)).unwrap();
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
        self.void_saying(line, false)
    }

    /// Voids `line`, saying whether no money had left for it.
    fn void_saying(
        &self,
        line: AccountLineId,
        no_money_left: bool,
    ) -> Result<AccountLineId, VoidRefusal> {
        let request = VoidRequest {
            patron: self.patron,
            line,
            note: None,
            desk: self.central,
            at: now(),
            register: Some(self.register),
            no_money_left,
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

/// Account.md, item 48a, and cash-register.md, item 18a (finding DIN-15 of the audit of rules):
/// a refund voided because no money left takes its payout with it, and one whose money left
/// makes the patron owe it, as before. With the session open and after its count.
#[test]
fn a_refund_handed_to_the_patron_is_voided_with_or_without_its_money() {
    let library = library();
    let owes = || library.read::<i64>("SELECT sum(outstanding) FROM account_lines");
    // The refund is written just before its payout.
    let refund = |cents, form| {
        let payout = library.refund(cents, RefundTo::Patron, form).unwrap();
        (AccountLineId(payout.0 - 1), payout)
    };
    let first = library.open(5_000).unwrap();
    let payment = library
        .pay(library.asked(4_000, Some(library.cash)))
        .unwrap();
    assert_eq!(owes(), 6_000);

    // Open, and nothing left: neither line counts any more, on the account or in the drawer.
    let (wrong, payout) = refund(2_000, 1);
    assert_eq!(library.place(payout), Some((first.0, true)));
    assert_eq!(library.void_saying(wrong, true), Ok(payout));
    assert_eq!((owes(), library.place(payout)), (6_000, None));
    let void = "SELECT count(*) FROM account_lines WHERE status = 'VOID' AND outstanding = 0";
    assert_eq!(library.read::<i64>(void), 2);
    for says in [true, false] {
        assert_eq!(
            library.void_saying(wrong, says),
            Err(VoidRefusal::AlreadyVoid)
        );
    }
    // Open, and the money left: the patron owes it, and the drawer stays short of it. The
    // charge takes the refund again, since the one before is void.
    let (real, payout) = refund(2_000, 2);
    library.void(real).unwrap();
    assert_eq!(
        (owes(), library.place(payout)),
        (8_000, Some((first.0, true)))
    );
    // What was not handed to anybody cannot be said to have stayed.
    assert_eq!(library.refund(100, RefundTo::Credit, 3), None);
    let kept = AccountLineId(library.read("SELECT max(id) FROM account_lines"));
    for other in [payment, kept] {
        assert_eq!(
            library.void_saying(other, true),
            Err(VoidRefusal::NotHanded)
        );
    }
    // 50.00 + 40.00 - 20.00.
    assert_eq!(library.count(first, 7_000, 0), Ok(Money(0)));

    // The second session has two refunds of 10.00 and 5.00, and only the 5.00 left.
    let second = library.open(5_000).unwrap();
    let before = owes();
    let (wrong, unpaid) = refund(1_000, 4);
    let (real, paid) = refund(500, 5);
    assert_eq!(library.count(second, 4_500, 0), Ok(Money(1_000)));
    library
        .explain(second, "Reembolso digitado por engano", 1)
        .unwrap();
    // It moves no money today, so it needs no open session; the closed one does not change.
    assert_eq!(library.void_saying(wrong, true), Ok(unpaid));
    assert_eq!(owes(), before);
    library.void(real).unwrap();
    assert_eq!(owes(), before + 500);
    for line in [unpaid, paid] {
        assert_eq!(library.place(line), Some((second.0, true)));
    }
    let closed = library.session(second);
    assert_eq!(
        (closed.expected, closed.difference()),
        (Some(Money(3_500)), Some(Money(1_000)))
    );
    let third = library.open(5_000).unwrap();
    assert_eq!(library.count(third, 5_000, 0), Ok(Money(0)));
}

/// What the money of a session was for: each charge, what came in, and what went back.
fn kinds(session: &CashSession) -> Vec<(Option<DebitType>, i64, i64)> {
    let each = session.kinds.iter();
    each.map(|of| (of.kind, of.received.0, of.given_back.0))
        .collect()
}

/// Item 40: the division is that of the day, whatever the account does later.
#[test]
fn the_summary_says_what_the_money_was_for_and_does_not_change_later() {
    let library = library();
    let first = library.open(0).unwrap();
    let wrong = library
        .pay(library.asked(1_000, Some(library.card)))
        .unwrap();
    library.void(wrong).unwrap();
    let paid = library.pay(library.asked(9_000, Some(library.cash)));
    library.refund(700, RefundTo::Patron, 1).unwrap();
    assert_eq!(kinds(&library.session(first)), []);
    assert_eq!(library.count(first, 8_300, 0), Ok(Money(0)));
    let closed = library.session(first);
    assert_eq!(kinds(&closed), [(Some(DebitType::Manual), 10_000, 1_700)]);
    assert_eq!(total(&closed), 8_300);

    // Another day the payment is voided: what it paid goes back there, and here nothing
    // changes.
    let second = library.open(9_000).unwrap();
    library.void(paid.unwrap()).unwrap();
    assert_eq!(library.count(second, 0, 0), Ok(Money(0)));
    let second = library.session(second);
    assert_eq!(kinds(&second), [(Some(DebitType::Manual), 0, 9_000)]);
    assert_eq!(library.session(first), closed);
}

/// Item 41.
#[test]
fn the_uses_of_a_register_are_listed_the_latest_first_a_page_at_a_time() {
    let library = library();
    let other = library.add("Infantil").unwrap();
    let uses = |register, offset| library.store.uses(register, offset).unwrap();
    assert_eq!(uses(other, 0), CashUses::default());
    for _ in 0..USES_PAGE_SIZE {
        let session = library.open(100).unwrap();
        assert_eq!(library.count(session, 100, 0), Ok(Money(0)));
    }
    let last = library.open(100).unwrap();
    assert_eq!(library.count(last, 90, 0), Ok(Money(-10)));
    let page = uses(library.register, 0);
    assert_eq!(
        (page.uses.len(), page.total),
        (USES_PAGE_SIZE, USES_PAGE_SIZE + 1)
    );
    let first = page.uses.first().unwrap();
    assert_eq!((first.id, first.state), (last, SessionState::Counted));
    assert_eq!(first.counted, Some(Money(90)));
    assert_eq!((first.expected, &first.closed), (Some(Money(100)), &None));
    let next = uses(library.register, USES_PAGE_SIZE);
    assert_eq!((next.uses.len(), next.total), (1, USES_PAGE_SIZE + 1));
    assert!(next.uses.first().unwrap().closed.is_some());
    assert_eq!(uses(library.register, usize::MAX).uses, []);
    assert_eq!(uses(other, 0).total, 0);
}

/// Items 15, 16, 19 and 20, and edge case 3.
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
        library.change(other, RegisterChange::Details(details("BALCAO"))),
        // Without the accent and in capitals, it is the name of the other one
        // (docs/specs/interface/names.md, item 3).
        Err(CashRefusal::NameTaken)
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

/// Item 26: with the module off no line looks for a session, whatever an old form says, and
/// item 31: it is not switched off while a session is not closed.
#[test]
fn with_the_module_off_no_line_looks_for_a_session() {
    let library = library();
    let session = library.open(0).unwrap();
    let open = ModuleError::Refused(ModuleRefusal::CashSessions {
        open: 1,
        waiting: 0,
    });
    assert_eq!(switch(&library.store, false), Err(open));
    library.count(session, 10, 0).unwrap();
    let waits = ModuleError::Refused(ModuleRefusal::CashSessions {
        open: 0,
        waiting: 1,
    });
    assert_eq!(switch(&library.store, false), Err(waits));
    assert_eq!(library.found(library.register).waiting, [session]);
    library.explain(session, "Troco a mais", 1).unwrap();
    assert!(library.found(library.register).waiting.is_empty());
    switch(&library.store, false).unwrap();

    let line = library.pay(library.asked(100, Some(library.cash))).unwrap();
    assert_eq!(library.place(line), None);
    let void = library.void(line).unwrap();
    assert_eq!(library.place(void), None);
    let opening = CashCommand::Open {
        desk: library.central,
        register: library.register,
        float: Money(0),
    };
    assert!(matches!(
        submit(&library.store, WriteCommand::Cash(opening)),
        Err(CommandFailed::Rejected(WriteRefusal::ModuleOff(
            Module::Cash
        )))
    ));
}

/// Items 24, 25 and 34.
#[test]
fn money_in_cash_needs_a_register_and_the_library_may_ask_it_of_every_payment() {
    let library = library();
    let nowhere = |method| PaymentRequest {
        register: None,
        ..library.asked(100, method)
    };
    let refused = |request| match library.pay(request) {
        Err(PayRefusal::NoSession(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    let cash = Some(library.cash);
    assert_eq!(refused(nowhere(cash)), NoCashSession::NoRegister);
    assert_eq!(refused(library.asked(100, cash)), NoCashSession::NotOpen);
    for passes in [Some(library.card), None] {
        let line = library.pay(nowhere(passes)).unwrap();
        assert_eq!(library.place(line), None);
    }
    // A self-check terminal says no register (item 46).
    let at_terminal = |paid_by: &str| PaymentRequest {
        terminal: Some(AtTerminal {
            paid_by: paid_by.to_owned(),
            keeps_excess: true,
        }),
        ..nowhere(None)
    };
    assert_eq!(refused(at_terminal("00")), NoCashSession::NoRegister);
    let line = library.pay(at_terminal("02")).unwrap();
    assert_eq!(library.place(line), None);

    library.choose(ChoiceKey::RequireCashSession, ChoiceValue::Boolean(true));
    let required = NoCashSession::Required(Source::Institution { row_version: 2 });
    for method in [cash, Some(library.card), None] {
        assert_eq!(refused(nowhere(method)), required);
        assert_eq!(refused(library.asked(100, method)), required);
    }
    let session = library.open(0).unwrap();
    let line = library.pay(library.asked(100, Some(library.card))).unwrap();
    assert_eq!(library.place(line), Some((session.0, false)));
}

/// Items 32 and 33.
#[test]
fn closing_what_another_opened_and_a_large_difference_ask_for_who_may() {
    let library = library();
    let desk = library.account("ana", &[Permission::CashSessions]);
    let also = library.account("bia", &[Permission::CashSessions]);
    let head = library.account(
        "carla",
        &[Permission::CashSessions, Permission::CloseCashOfOthers],
    );
    let none = library.account("davi", &[Permission::ReceivePayments]);
    let (central, register) = (library.central, library.register);
    let open = |who| {
        let command = CashCommand::Open {
            desk: central,
            register,
            float: Money(1_000),
        };
        let opened = library.store.change_cash(who, command)?;
        Ok::<_, CashError>(opened.session().unwrap())
    };
    let count = |who, session, cents, after| {
        let command = CashCommand::Count {
            desk: central,
            session,
            counted: Money(cents),
            after,
        };
        library.store.change_cash(who, command)
    };
    let explain = |who, session, after| {
        let command = CashCommand::Explain {
            desk: central,
            session,
            reason: "Troco errado".to_owned(),
            after,
        };
        library.store.change_cash(who, command)
    };
    assert_eq!(open(none), Err(CashError::Denied));
    let adding = CashCommand::AddRegister {
        desk: central,
        register: details("Outro"),
    };
    assert_eq!(
        library.store.change_cash(head, adding),
        Err(CashError::Denied)
    );

    let session = open(desk).unwrap();
    let Err(CashError::Refused(CashRefusal::OpenedByOther(opened))) =
        count(also, session, 1_000, 0)
    else {
        panic!("somebody else counted");
    };
    assert_eq!(opened.by.as_deref(), Some("ana"));
    assert_eq!(library.session(session).state, SessionState::Open);
    // With no limit, who counted gives the reason of any difference.
    count(desk, session, 1, 0).unwrap();
    assert!(explain(also, session, 1).is_err());
    explain(desk, session, 1).unwrap();

    library.choose(
        ChoiceKey::DifferenceClosedAlone,
        ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(200))),
    );
    let small = open(desk).unwrap();
    count(desk, small, 800, 0).unwrap();
    explain(desk, small, 1).unwrap();

    let large = open(desk).unwrap();
    count(desk, large, 799, 0).unwrap();
    let second = CashError::Refused(CashRefusal::SecondPerson {
        difference: Money(-201),
        limit: Money(200),
        origin: Source::Institution { row_version: 2 },
    });
    assert_eq!(explain(desk, large, 1), Err(second.clone()));
    // Who closes others' sessions is not a second person to their own count.
    count(head, large, 1_201, 1).unwrap();
    let over = CashError::Refused(CashRefusal::SecondPerson {
        difference: Money(201),
        limit: Money(200),
        origin: Source::Institution { row_version: 2 },
    });
    assert_eq!(explain(head, large, 2), Err(over));
    count(desk, large, 799, 2).unwrap();
    assert_eq!(explain(desk, large, 3), Err(second));
    explain(head, large, 3).unwrap();
    let closed = library.session(large);
    assert_eq!(closed.closed.unwrap().by.as_deref(), Some("carla"));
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
