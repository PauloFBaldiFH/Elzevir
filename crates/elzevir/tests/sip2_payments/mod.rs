// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron owes in the patron information (`64`) and the payment at a terminal
//! (`37`), against the cases recorded on the Koha oracle by
//! `tools/koha-parity/sip_money_and_holds.pl` (docs/specs/circulation/sip2.md, items 31 and
//! 32). Each case is told by its steps, which the recorder explains.

use elzevir_app::accounts::{AccountLine, LineKind, ManualEntry, PaymentRequest, SendId};
use elzevir_app::patron_payment_methods::PaymentMethodChange;
use elzevir_app::restrictions::{RestrictPatron, StaffRestrictionCommand};
use elzevir_domain::account::{ManualKind, PaymentKind};

use super::sip2_renew_all::{add_patron, cents, choose, circulate};
use super::*;

/// When the terminal asks, as the oracle was told.
const ASKED: &str = "2026-11-26T14:30:05";
const LOGIN: &str = "9300CNterm1|COterminal-secret|CPCentral|";

/// One message of the recording, with what it left on the patron's account.
pub(super) struct Exchange {
    /// The case, and the card number Koha's script gave its patron.
    pub(super) case: (&'static str, String),
    pub(super) steps: &'static str,
    pub(super) message: &'static str,
    pub(super) answer: String,
    pub(super) left: &'static str,
}

/// The cases whose names start with one of `kinds`, with the names of this library where Koha writes its codes
/// (DEV-0004).
pub(super) fn recording(kinds: &[&str]) -> Vec<Exchange> {
    recorded(
        include_str!("../data/koha-sip2-money-and-holds-oracle.tsv"),
        kinds,
    )
}

/// The same of any recording of the terminals.
pub(super) fn recorded(rows: &'static str, kinds: &[&str]) -> Vec<Exchange> {
    let mut cases: Vec<&str> = Vec::new();
    rows.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let mut next = || columns.next().unwrap();
            let case = next();
            if !cases.contains(&case) {
                cases.push(case);
            }
            let exchange = Exchange {
                case: (case, format!("FICTRA{}", cases.len())),
                steps: next(),
                message: next(),
                answer: next()
                    .replace("AOFICTRA|", "AOCentral|")
                    .replace("PCFICTRA|", "PCAdulto|")
                    .replace("BHREA|", "BHBRL|")
                    .replace("Greetings from Koha.", "Greetings from Elzevir.")
                    .replace("NOT READ", "96"),
                left: next(),
            };
            kinds
                .iter()
                .any(|kind| case.starts_with(kind))
                .then_some(exchange)
        })
        .collect()
}

/// What is left on the account, as the recorder writes it.
pub(super) fn left(setup: &Setup, patron: PatronId) -> String {
    let mut lines: Vec<AccountLine> = setup.store.account(patron).unwrap();
    lines.sort_by_key(|line| line.id);
    let shown = |money: Money| elzevir_app::self_check::two_decimals(money);
    let mut parts: Vec<String> = lines
        .iter()
        .filter(|line| matches!(line.kind, LineKind::Debit(_)))
        .map(|line| shown(line.outstanding))
        .collect();
    let credit: i64 = (lines.iter())
        .filter(|line| matches!(line.kind, LineKind::Credit(_)))
        .map(|line| -line.outstanding.0)
        .sum();
    if credit > 0 {
        parts.push(format!("credit {}", shown(Money(credit))));
    }
    parts.join("; ")
}

/// The patron's charges, in the order they were made.
fn charges(setup: &Setup, patron: PatronId) -> Vec<AccountLine> {
    let mut lines = setup.store.account(patron).unwrap();
    lines.retain(|line| matches!(line.kind, LineKind::Debit(_)));
    lines.sort_by_key(|line| line.id);
    lines
}

/// Posts a charge or a credit by hand; each sending has a name of its own.
fn post(setup: &Setup, patron: PatronId, kind: ManualKind, amount: &str, reason: &str) {
    let number = setup.store.account(patron).unwrap().len();
    circulate(
        setup,
        CirculationCommand::PostManual(ManualEntry {
            patron,
            kind,
            amount: cents(amount),
            reason: reason.to_owned(),
            barcode: None,
            desk: setup.unit,
            at: zoned(ASKED),
            send: SendId::of_terminal(&[&patron.0.to_string(), &number.to_string()]),
        }),
    );
}

/// How the terminal of a case is set.
#[derive(Default)]
pub(super) struct Account {
    refuses_excess: bool,
    writeoff: Option<String>,
    first_version: bool,
}

/// Takes the steps of a case.
pub(super) fn prepare(
    setup: &Setup,
    database: &rusqlite::Connection,
    patron: PatronId,
    steps: &str,
) -> Account {
    let mut account = Account::default();
    choose(
        setup,
        ChoiceKey::RequirePaymentMethod,
        ChoiceValue::Boolean(steps.contains("pref RequirePaymentType 1")),
    );
    for step in steps.split("; ").filter(|step| !step.is_empty()) {
        let words: Vec<&str> = step.splitn(3, ' ').collect();
        match (words[0], words.get(1).copied().unwrap_or_default()) {
            ("owes", amount) => post(setup, patron, ManualKind::Charge, amount, words[2]),
            ("credit", amount) => post(setup, patron, ManualKind::Credit, amount, "Crédito"),
            ("paid", number) => {
                let line = charges(setup, patron)[number.parse::<usize>().unwrap() - 1].id;
                circulate(
                    setup,
                    CirculationCommand::Pay(PaymentRequest {
                        patron,
                        kind: PaymentKind::Payment,
                        amount: cents(words[2]),
                        lines: vec![line],
                        desk: setup.unit,
                        at: zoned(ASKED),
                        method: None,
                        send: None,
                        register: None,
                        terminal: None,
                    }),
                );
            }
            ("restrict", _) => circulate(
                setup,
                CirculationCommand::StaffRestriction(StaffRestrictionCommand::Place(
                    RestrictPatron {
                        patron,
                        kind: None,
                        reason: "Nota interna da equipe".to_owned(),
                        patron_text: step.strip_prefix("restrict ").map(str::to_owned),
                        until: None,
                        at: zoned(ASKED),
                        send: None,
                    },
                )),
            ),
            ("expired", _) => {
                database
                    .execute(
                        "UPDATE patrons SET expires = '2026-01-31' WHERE id = ?1",
                        [patron.0],
                    )
                    .unwrap();
            }
            ("pref", "RequirePaymentType") => {}
            ("account", "disallow_overpayment") => account.refuses_excess = true,
            ("account", "payment_type_writeoff") => account.writeoff = Some(words[2].to_owned()),
            ("account", "protocol") => account.first_version = true,
            other => panic!("a step the replay does not know: {other:?}"),
        }
    }
    account
}

/// The recorded cases that Elzevir answers otherwise, with its own answer and what it
/// leaves: money that would go where the patron did not mean (DEV-0038).
fn deviation(case: &str, message: usize, koha: (String, &str)) -> (String, String) {
    match (case, message) {
        // `1,50` is 1.50, not 1.00.
        ("pay_comma", _) => (koha.0, "1.50; 2.50".to_owned()),
        // The charge of someone else is not this patron's to pay.
        ("pay_charge_of_other", _) => (koha.0.replacen("38Y", "38N", 1), koha.1.to_owned()),
        // The same payment sent again is recorded once.
        ("pay_twice", 1) => (koha.0, "1.00; 2.50".to_owned()),
        _ => (koha.0, koha.1.to_owned()),
    }
}

fn setup(dir: &tempfile::TempDir) -> Setup {
    let setup = library(dir);
    for name in ["SIP00", "SIP01", "SIP02"] {
        circulate(
            &setup,
            CirculationCommand::ChangePaymentMethod(PaymentMethodChange::Add {
                name: name.to_owned(),
            }),
        );
    }
    setup
}

#[test]
fn what_a_patron_owes_and_pays_at_a_terminal_is_answered_as_koha_answers_it() {
    let dir = tempfile::tempdir().unwrap();
    let setup = setup(&dir);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let recorded = recording(&["owes_", "pay_"]);
    assert_eq!(recorded.len(), 55);
    post(
        &setup,
        setup.other,
        ManualKind::Charge,
        "9",
        "De outra pessoa",
    );
    let of_other = charges(&setup, setup.other)[0].id.0;

    let mut differences = Vec::new();
    for case in recorded.chunk_by(|one, next| one.case == next.case) {
        let (name, card) = &case[0].case;
        let patron = add_patron((&setup.store, setup.patron), card);
        let account = prepare(&setup, &database, patron, case[0].steps);
        let mine = charges(&setup, patron);
        for (number, exchange) in case.iter().enumerate() {
            let message = exchange
                .message
                .replace("{card}", card)
                .replace("{here}", "Central")
                .replace("{othercharge}", &of_other.to_string())
                .replace(
                    "{charge2}",
                    &mine
                        .get(1)
                        .map(|line| line.id.0.to_string())
                        .unwrap_or_default(),
                );
            let version = if account.first_version {
                "9900301.00"
            } else {
                "9900302.00"
            };
            let (answers, _) = converse_with(
                &setup,
                ASKED,
                (!account.refuses_excess, account.writeoff.as_deref()),
                &[LOGIN, version, &message],
            );
            let koha = deviation(name, number, (exchange.answer.clone(), exchange.left));
            let ours = (answers[2].replace(NOW, "NOW"), left(&setup, patron));
            if ours != koha {
                differences.push(format!("{name}\n  koha: {koha:?}\n  ours: {ours:?}"));
            }
        }
    }
    assert_eq!(charges(&setup, setup.other)[0].outstanding, Money(900));
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// The number a terminal gives a payment stops only the same payment sent again.
#[test]
fn only_the_same_payment_of_the_same_terminal_and_day_is_a_repetition() {
    let dir = tempfile::tempdir().unwrap();
    let setup = setup(&dir);
    submit(
        &setup.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "term2".to_owned(),
            password_hash: hash_password("terminal-secret").unwrap(),
            permissions: with_split_out(
                [Permission::StaffInterface, Permission::OperateDesk].into(),
            ),
        }),
    )
    .unwrap();
    let card = add_patron((&setup.store, setup.patron), "FICTRA1");
    post(&setup, card, ManualKind::Charge, "20", "Multa");
    let pay = |login: &str, day: &str, amount: &str, number: &str| {
        let login = LOGIN.replace("term1", login);
        let message = format!("37{day}    1430050100BRLAOCentral|AAFICTRA1|BV{amount}|BK{number}|");
        let (answers, _) = converse_at(&setup, ASKED, &[&login, "9900302.00", &message]);
        assert!(answers[2].starts_with("38Y"), "{answers:?}");
        left(&setup, card)
    };
    assert_eq!(pay("term1", "20261126", "2.00", "7"), "18.00");
    assert_eq!(pay("term1", "20261126", "2.00", "7"), "18.00");
    assert_eq!(pay("term1", "20261126", "2.00", "8"), "16.00");
    assert_eq!(pay("term1", "20261126", "3.00", "7"), "13.00");
    assert_eq!(pay("term1", "20261127", "2.00", "7"), "11.00");
    assert_eq!(pay("term2", "20261126", "2.00", "7"), "9.00");
    // With no number there is nothing to tell a repetition by.
    assert_eq!(pay("term1", "20261126", "2.00", ""), "7.00");
    assert_eq!(pay("term1", "20261126", "2.00", ""), "5.00");
}

#[test]
fn a_terminal_whose_account_receives_no_payments_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let setup = setup(&dir);
    submit(
        &setup.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "term2".to_owned(),
            password_hash: hash_password("terminal-secret").unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    )
    .unwrap();
    post(&setup, setup.patron, ManualKind::Charge, "3", "Multa");
    let message = "3720261126    1430050100BRLAOCentral|AA000001|BV3.00|BK7|";
    let login = LOGIN.replace("term1", "term2");
    let (answers, _) = converse_at(&setup, ASKED, &[&login, "9900302.00", message]);
    assert_eq!(
        answers[2],
        format!("38N{NOW}AOCentral|AA000001|BK7|AFPayment not allowed at this terminal|")
    );
    assert_eq!(left(&setup, setup.patron), "3.00");
}
