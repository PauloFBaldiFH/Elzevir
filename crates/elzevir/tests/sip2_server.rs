// SPDX-License-Identifier: GPL-3.0-or-later
//! A self-check conversation through the SIP2 server on the real store
//! (docs/specs/circulation/sip2.md, items 16 to 30).

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests: a missing code or field fails the test"
)]

mod oracle;
mod sip2_bins;
mod sip2_choices;
mod sip2_holds;
mod sip2_patron_passwords;
mod sip2_payments;
mod sip2_renew_all;
mod sip2_sessions;

use std::collections::BTreeSet;
use std::io::{self, Cursor, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::catalog::ItemStatus;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName, OptionSet,
};
use elzevir_app::commands::WriteOutput;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::holds::{HoldAside, HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanDesk as _};
use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::sip_terminals::{SipTerminals as _, TerminalCommand, TerminalEntry, TerminalWays};
use elzevir_app::staff::{Permission, StaffDirectory as _, StaffId, hash_password, with_split_out};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::catalog::Money;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule, Guarantor};
use elzevir_domain::hold::{Found, HoldMatch};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_sip2::{Desk, Encoding, SipEvent, Terminator, serve};
use elzevir_store::ElzevirStore;
use jiff::Zoned;
use jiff::civil::date;
use oracle::{Library, RecordedRules, submit};

/// The fixed fields' date of every request and response.
const NOW: &str = "20261126    143005";

/// The running binary, stopped when the test ends.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

/// The messages a terminal sends, then what the server wrote back.
struct Wire {
    sent: Cursor<Vec<u8>>,
    answered: Vec<u8>,
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.sent.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.answered.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The store, and the unit of the terminals.
struct Setup {
    /// The patron who signs in at the terminal.
    patron: PatronId,
    /// Their category.
    category: PatronCategoryId,
    /// A second patron, who places holds.
    other: PatronId,
    store: Arc<ElzevirStore>,
    unit: BranchId,
    /// Another branch, where a hold may be picked up.
    annex: BranchId,
}

fn library(dir: &tempfile::TempDir) -> Setup {
    let codes: BTreeSet<(bool, String)> = [
        (true, "Central".to_owned()),
        (true, "Anexo".to_owned()),
        (false, "Livros".to_owned()),
    ]
    .into();
    let library = Library::new(dir, &codes, "Central", "Adulto");
    let rules: Vec<RecordedRules> = serde_json::from_str(
        r#"[{"context": {"library_id": "*", "patron_category_id": "*", "item_type_id": "*"},
             "rules": {"issuelength": "14", "maxissueqty": "5", "renewalsallowed": "2",
                       "renewalperiod": "7", "lengthunit": "days",
                       "reservesallowed": "5", "holds_per_record": "1"}}]"#,
    )
    .unwrap();
    library.set_rules(&rules).unwrap();
    for barcode in 1001..=1008 {
        library.add_item(
            &barcode.to_string(),
            ("Central", "Central"),
            "Livros",
            ItemStatus::default(),
        );
    }
    submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "term1".to_owned(),
            password_hash: hash_password("terminal-secret").unwrap(),
            permissions: with_split_out(
                [Permission::StaffInterface, Permission::OperateDesk].into(),
            ),
        }),
    )
    .unwrap();
    submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "reader".to_owned(),
            password_hash: hash_password("reader-secret").unwrap(),
            permissions: [Permission::StaffInterface].into(),
        }),
    )
    .unwrap();
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: library.patron,
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    )
    .unwrap();
    let Ok(WriteOutput::Patrons(PatronOutput::Added(other))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000002".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Bia".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: Some("bia@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch: library.branches["Central"],
            category: library.category,
            enrolled: date(2026, 1, 1),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no second patron");
    };
    Setup {
        patron: library.patron,
        category: library.category,
        other,
        unit: library.branches["Central"],
        annex: library.branches["Anexo"],
        store: Arc::new(library.store),
    }
}

/// Runs one connection that sends `messages`; the answers, one per line, and the log.
fn converse(setup: &Setup, messages: &[&str]) -> (Vec<String>, Vec<SipEvent>) {
    converse_at(setup, "2026-11-26T14:30:05", messages)
}

/// The moment `at`, in the library's time zone.
fn zoned(at: &str) -> Zoned {
    format!("{at}-03:00[America/Sao_Paulo]").parse().unwrap()
}

/// Runs one connection at the moment `now`.
fn converse_at(setup: &Setup, now: &str, messages: &[&str]) -> (Vec<String>, Vec<SipEvent>) {
    converse_with(setup, now, (true, None), messages)
}

/// The account that keeps the terminals of the tests.
fn keeper(setup: &Setup) -> StaffId {
    let store = &setup.store;
    if store.by_login("keeper").unwrap().is_none() {
        let account = StaffCommand::Create {
            login: "keeper".to_owned(),
            password_hash: "x".to_owned(),
            permissions: [Permission::StaffInterface, Permission::SelfCheckTerminals].into(),
        };
        submit(store, WriteCommand::Staff(account)).unwrap();
    }
    store.by_login("keeper").unwrap().unwrap().id
}

/// Puts the terminal of `login` in the register, or has it answered as `ways` say; nothing
/// when no account has the login.
fn keep_terminal(setup: &Setup, login: &str, ways: &TerminalWays) {
    let store = &setup.store;
    let Some(account) = store.by_login(login).unwrap() else {
        return;
    };
    let entry = TerminalEntry {
        name: login.to_owned(),
        staff: account.id,
        branch: setup.unit,
        ways: ways.clone(),
        active: true,
    };
    let command = match store.terminal_of(login).unwrap() {
        None => TerminalCommand::Add(entry),
        Some(kept) if kept.entry == entry => return,
        Some(kept) => TerminalCommand::Change {
            id: kept.id,
            row_version: kept.row_version,
            entry,
        },
    };
    store
        .change_terminals(Some(keeper(setup)), command)
        .unwrap();
}

/// The server's desk on the store of `setup`, at the moment `now`.
fn desk(setup: &Setup, now: &str, log: &Arc<Mutex<Vec<SipEvent>>>) -> Desk {
    let (now, log) = (zoned(now), Arc::clone(log));
    let store = &setup.store;
    Desk {
        staff: Arc::clone(store) as _,
        patrons: Arc::clone(store) as _,
        messages: Arc::clone(store) as _,
        accounts: Arc::clone(store) as _,
        loans: Arc::clone(store) as _,
        self_check: Arc::clone(store) as _,
        policy: Arc::clone(store) as _,
        currency: Some("BRL".to_owned()),
        terminals: Arc::clone(store) as _,
        sign_ins: Arc::default(),
        attempts: Arc::default(),
        clock: Arc::new(move || now.clone()),
        board: Arc::default(),
        log: Arc::new(move |event| log.lock().unwrap().push(event)),
    }
}

/// Runs one connection at the moment `now`, at a terminal that keeps what is paid in excess
/// or not and forgives with a way of paying, if any.
fn converse_with(
    setup: &Setup,
    now: &str,
    (keeps_excess, writeoff_type): (bool, Option<&str>),
    messages: &[&str],
) -> (Vec<String>, Vec<SipEvent>) {
    let ways = TerminalWays {
        terminator: Terminator::Cr,
        encoding: Encoding::Utf8,
        keeps_excess,
        writeoff_type: writeoff_type.map(str::to_owned),
    };
    for login in ["term1", "term2", "reader"] {
        keep_terminal(setup, login, &ways);
    }
    let log = Arc::new(Mutex::new(Vec::new()));
    let desk = desk(setup, now, &log);
    let mut sent = Vec::new();
    for message in messages {
        sent.extend_from_slice(message.as_bytes());
        sent.push(b'\r');
    }
    let mut wire = Wire {
        sent: Cursor::new(sent),
        answered: Vec::new(),
    };
    serve(&mut wire, None, &desk).unwrap();
    let answers = String::from_utf8(wire.answered)
        .unwrap()
        .split_terminator('\r')
        // A refused login ends in CR LF: no terminal chose its terminator yet.
        .map(|answer| answer.trim_start_matches('\n').to_owned())
        .filter(|answer| !answer.is_empty())
        .collect();
    let events = log.lock().unwrap().clone();
    (answers, events)
}

#[test]
fn a_terminal_signs_in_lends_renews_and_takes_back() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let (answers, events) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|CPCentral|",
            "9900302.00",
            "2300120261126    143005AOCentral|AA000001|ADleitura-segura|",
            &format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|"),
            &format!("63001{NOW}Y         AOCentral|AA000001|ADleitura-segura|"),
            &format!("17{NOW}AOCentral|AB1001|"),
            &format!("29NN{NOW}                  AOCentral|AA000001|AB1001|"),
            &format!("09N{NOW}{NOW}APCentral|AOCentral|AB1001|"),
            &format!("35{NOW}AOCentral|AA000001|"),
        ],
    );
    let greeting = "BHBRL|BV0|AFGreetings from Elzevir. |";
    let expected = [
        "941".to_owned(),
        format!("98YYYYNN100005{NOW}2.00AOCentral|BXYYYYYYYYYYYNYYYY|"),
        // Koha joins the first name and the surname with a space, even without a first name.
        format!("24              001{NOW}AE Leitora|AA000001|BLY|CQY|{greeting}AOCentral|"),
        format!("121NNY{NOW}AOCentral|AA000001|AB1001|AJObra|AH20261210    235900|"),
        format!(
            "64              001{NOW}000000000001000000000000AOCentral|AA000001|AE Leitora|BLY|CQY|BHBRL|BV0|CC5|PCAdulto|PIY|AFGreetings from Elzevir. |"
        ),
        format!("18040201{NOW}AB1001|AJObra|AQCentral|APCentral|BGCentral|AH20261210    235900|"),
        format!("301YNN{NOW}AA000001|AB1001|AJObra|AH20261217    235900|CK|AOCentral|"),
        format!("101YNN{NOW}AOCentral|AB1001|AQCentral|AJObra|AA000001|"),
        format!("36Y{NOW}AOCentral|AA000001|AFThank you!|"),
    ];
    assert_eq!(answers, expected);
    // The log names the terminal and the message, never the card or the barcode.
    assert_eq!(events.len(), 9);
    assert!(
        events
            .iter()
            .all(|event| event.terminal.as_deref() == Some("term1"))
    );
    assert!(
        events
            .iter()
            .all(|event| event.outcome.as_str() == "answered")
    );
}

/// A renewal at the machine is made at the branch of the terminal, asked for alone or as a
/// checkout of what the patron already has (docs/specs/circulation/renewal.md, items 6c and 15).
#[test]
fn a_renewal_at_the_terminal_is_made_at_its_branch() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let renewal = format!("29NN{NOW}                  AOCentral|AA000001|AB1001|");
    let lending = format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|");
    let sign_in = "9300CNterm1|COterminal-secret|CPCentral|";
    converse(&setup, &[sign_in, &lending]);
    // As if another branch had lent it.
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute("UPDATE loans SET branch_id = ?1", [setup.annex.0])
        .unwrap();
    converse_at(&setup, "2026-11-27T10:00:00", &[sign_in, &renewal]);
    converse_at(&setup, "2026-11-28T10:00:00", &[sign_in, &lending]);
    let made: Vec<(i64, i64)> = database
        .prepare("SELECT branch_id, channel FROM loan_renewals ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let here = (setup.unit.0, 3);
    assert_eq!(made, [here, here]);
}

/// A checkout sent again because its answer got lost is the same checkout: it answers as the
/// first one and spends no renewal. Later it renews, as in Koha
/// (docs/specs/circulation/sip2.md, item 26b).
#[test]
fn a_checkout_sent_again_at_once_spends_no_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let sign_in = "9300CNterm1|COterminal-secret|CPCentral|";
    let lending = format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|");
    let at = |moment: &str| {
        let (answers, _) = converse_at(&setup, moment, &[sign_in, &lending]);
        answers.last().unwrap().clone()
    };
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let renewals = || -> i64 {
        database
            .query_row("SELECT renewals FROM loans", [], |row| row.get(0))
            .unwrap()
    };
    // The time of the answer is its own; the rest is the loan.
    let loan = |answer: &str| {
        let (kind, rest) = answer.split_at(6);
        (kind.to_owned(), rest.get(18..).unwrap().to_owned())
    };
    let first = at("2026-11-26T14:30:05");
    // The terminal connects again and sends what had no answer.
    for moment in ["2026-11-26T14:30:10", "2026-11-26T14:31:05"] {
        assert_eq!(loan(&at(moment)), loan(&first), "{moment}");
        assert_eq!(renewals(), 0, "{moment}");
    }
    assert!(first.starts_with("121NNY"), "{first}");
    let later = at("2026-11-26T14:31:06");
    assert!(later.starts_with("121YNY"), "{later}");
    assert_eq!(renewals(), 1);
    // A renewal made is not a checkout sent again.
    assert!(at("2026-11-26T14:31:10").starts_with("121YNY"));
}

/// The fee of the loan is charged once, even when it blocks the patron from then on.
#[test]
fn a_checkout_sent_again_is_charged_once() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    submit(
        &setup.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("rental_fee".to_owned(), Some("6.00".to_owned()))].into(),
        })),
    )
    .unwrap();
    let sign_in = "9300CNterm1|COterminal-secret|CPCentral|";
    let lending =
        format!("11YN{NOW}                  AOCentral|AA000001|AB1001|BOY|ADleitura-segura|");
    for moment in ["2026-11-26T14:30:05", "2026-11-26T14:30:15"] {
        let (answers, _) = converse_at(&setup, moment, &[sign_in, &lending]);
        assert!(answers[1].starts_with("121NNY"), "{answers:?}");
        assert!(answers[1].contains("|BV6.00|"), "{answers:?}");
        assert_eq!(debits(&dir, &setup, 0), "RENT:600:desk", "{moment}");
    }
}

/// EMP-2 of the audit of 2026-12: nobody at a terminal confirms a loan that the rules make due
/// before today, so it is refused, as in Koha (docs/specs/circulation/checkout.md, item 34a).
#[test]
fn a_loan_the_rules_make_overdue_is_refused_at_the_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    submit(
        &setup.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("hardduedate".to_owned(), Some("2026-06-30".to_owned()))].into(),
        })),
    )
    .unwrap();
    let sign_in = "9300CNterm1|COterminal-secret|CPCentral|";
    let lending = format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|");
    let (answers, _) = converse_at(&setup, "2026-11-26T14:30:05", &[sign_in, &lending]);
    assert!(
        answers[1].starts_with("120") && answers[1].contains("INVALID_DATE"),
        "{answers:?}"
    );
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let loans: i64 = database
        .query_row("SELECT count(*) FROM loans", [], |row| row.get(0))
        .unwrap();
    assert_eq!(loans, 0);
}

/// Only this terminal's own loan: what the desk lent a moment ago renews, as in Koha.
#[test]
fn a_loan_of_the_desk_a_moment_ago_is_renewed_at_the_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let sign_in = "9300CNterm1|COterminal-secret|CPCentral|";
    let lending = format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|");
    converse_at(&setup, "2026-11-26T14:30:05", &[sign_in, &lending]);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "UPDATE audit_log SET actor = NULL WHERE kind = 'circ.checkout'",
            [],
        )
        .unwrap();
    let (answers, _) = converse_at(&setup, "2026-11-26T14:30:10", &[sign_in, &lending]);
    assert!(answers[1].starts_with("121YNY"), "{answers:?}");
}

/// A return the network does not take at the terminal's branch is refused with the branch to
/// take the Item to (docs/specs/circulation/branch-rules.md, item 7).
#[test]
fn a_return_at_another_branch_says_where_to_take_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let sign_in = "9300CNterm1|COterminal-secret|CPCentral|";
    let lending = format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|");
    converse(&setup, &[sign_in, &lending]);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "UPDATE items SET home_branch = ?1 WHERE barcode = '1001'",
            [setup.annex.0],
        )
        .unwrap();
    submit(
        &setup.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ReturnAt),
            value: ChoiceValue::Option(OptionName("homebranch")),
            row_version: setup.store.circulation_row().unwrap().row_version,
            reason: Some("Council of November".to_owned()),
        }),
    )
    .unwrap();
    let returning = format!("09N{NOW}{NOW}APCentral|AOCentral|AB1001|AC|");
    let (answers, _) = converse(&setup, &[sign_in, &returning]);
    let answer = answers.last().unwrap();
    assert!(answer.starts_with("100"), "{answer}");
    for said in ["|CTAnexo|", "|CV04|", "|AFCheckin failed|"] {
        assert!(answer.contains(said), "{said}: {answer}");
    }
    let loans: i64 = database
        .query_row("SELECT count(*) FROM loans", [], |row| row.get(0))
        .unwrap();
    assert_eq!(loans, 1);
}

/// What the library leaves out of renewals is not renewed at the terminal, with the text of
/// Koha (docs/specs/circulation/renewal.md, item 9b).
#[test]
fn a_terminal_says_that_the_item_is_not_renewed() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    submit(
        &setup.store,
        WriteCommand::Circulation(CirculationCommand::ChangeNoRenewal(NoRenewalChange {
            items: NoRenewal::Collection(None),
            renews: false,
        })),
    )
    .unwrap();
    let (answers, _) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|",
            &format!("11YN{NOW}                  AOCentral|AA000001|AB1001|ADleitura-segura|"),
            &format!("29NN{NOW}                  AOCentral|AA000001|AB1001|"),
        ],
    );
    assert!(answers[2].starts_with("300"), "{answers:?}");
    assert!(
        answers[2].contains("AFItem renewal is not allowed"),
        "{answers:?}"
    );
}

/// The oracle's branch and rule: closed on Sundays, 1.00 a day, and loans of eleven open
/// days, which fall due on 2026-12-14 when lent on 2026-12-01.
fn oracle_rule(setup: &Setup) {
    let closed = CirculationCommand::ChangeCalendar(CalendarChange {
        branch: setup.unit,
        action: CalendarAction::CloseWeekday {
            weekday: 0,
            text: HolidayText {
                title: "Domingo".to_owned(),
                description: None,
            },
        },
    });
    let values = [
        ("maxissueqty", "50"),
        ("issuelength", "11"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("firstremind", "0"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    let rule = CirculationCommand::SetRules(RuleChange {
        scope: RuleScopeKey::default(),
        values,
    });
    for command in [closed, rule] {
        submit(&setup.store, WriteCommand::Circulation(command)).unwrap();
    }
}

/// The return date of message `09`, against the cases recorded on the Koha oracle by
/// `tools/koha-parity/sip_return_date.pl` (sip2.md, item 27).
#[test]
fn a_terminals_return_date_ends_the_loan_as_koha_does() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    oracle_rule(&setup);
    let cases: Vec<Vec<&str>> = include_str!("data/koha-sip2-return-date-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    let barcode = |number: usize| (1001 + number).to_string();
    for number in 0..cases.len() {
        submit(
            &setup.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: setup.patron,
                barcode: barcode(number),
                desk: setup.unit,
                on_site: false,
                confirmed: true,
                exception: None,
                later_in_list: false,
                chosen_due: None,
                keep_loan_period: false,
                automatic_renewal: false,
                at: zoned("2026-12-01T10:00:00"),
            })),
        )
        .unwrap();
    }
    let mut compared = 0;
    for (number, case) in cases.iter().enumerate() {
        let [name, sent, taken, koha_fine, koha_returned] = case[..] else {
            panic!("{case:?}");
        };
        let sent = sent.trim_matches(['[', ']']);
        // Koha fails on what is no date, closes a loan before it began, and charges up to a
        // date to come; Elzevir takes the check-in's own time in all four (DEV-0009).
        let (fine, returned) = match name {
            "no_date" | "no_such_day" => {
                assert_eq!(taken, "0", "{name}");
                ("6.00", "now")
            }
            "before_checkout" | "future" => ("6.00", "now"),
            _ => {
                compared += 1;
                (koha_fine, koha_returned)
            }
        };
        let barcode = barcode(number);
        let (answers, _) = converse_at(
            &setup,
            "2026-12-21T19:16:00",
            &[
                "9300CNterm1|COterminal-secret|",
                &format!("09N20261221    191600{sent:18}APCentral|AOCentral|AB{barcode}|"),
            ],
        );
        assert!(answers[1].starts_with("101YNN"), "{name}: {answers:?}");
        let (charged, ended) = setup
            .store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT (SELECT SUM(amount) FROM account_lines l WHERE l.item_id = r.item_id),
                            r.returned_at
                     FROM returned_loans r JOIN items i ON i.id = r.item_id
                     WHERE i.barcode = ?1",
                    [&barcode],
                    |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, String>(1)?)),
                )
            })
            .unwrap();
        let charged = charged.map_or_else(
            || "-".to_owned(),
            |cents| format!("{}.{:02}", cents / 100, cents % 100),
        );
        assert_eq!(charged, fine, "{name}");
        let returned = if returned == "now" {
            "2026-12-21 19:16"
        } else {
            returned
        };
        assert_eq!(
            ended.get(..16).unwrap().replace('T', " "),
            returned,
            "{name}"
        );
    }
    assert_eq!(compared, 4, "the cases where both do the same");
}

#[test]
fn the_patron_status_tells_the_family_debt_over_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    // The second patron is the first one's guarantee and owes 6.00; the family may owe 5.00
    // (docs/specs/circulation/guarantors.md, item 12).
    for command in [
        PatronCommand::ChangeCategory(CategoryChange::SetGuarantee {
            category: setup.category,
            rule: GuaranteeRule::Allowed,
            may_guarantee: true,
            limits: GuaranteeLimits {
                guarantees: None,
                family: Some(Money(500)),
            },
        }),
        PatronCommand::SetGuarantors {
            patron: setup.other,
            guarantors: vec![Guarantor::Patron {
                patron: setup.patron,
                relationship: String::new(),
            }],
            read: None,
        },
    ] {
        submit(&setup.store, WriteCommand::Patrons(command)).unwrap();
    }
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                 created_at, updated_at)
             VALUES (?1, 'OVERDUE', 'RETURNED', 600, 600,
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]',
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]')",
            [setup.other.0],
        )
        .unwrap();
    let (answers, _) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|CPCentral|",
            "2300120261126    143005AOCentral|AA000001|ADleitura-segura|",
        ],
    );
    // Koha: `C4::SIP::ILS::Patron::new`, the family debt in `fine_blocked` and the message.
    let status = &answers[1];
    // Charges, renewals, recalls and holds denied; not the excessive fines, which Koha
    // compares with the patron's own debt.
    assert!(status.starts_with("24YYYY          001"), "{status}");
    assert!(
        status.contains(
            "AFGreetings from Elzevir.  -- Patron blocked by fines (6) on related accounts|"
        ),
        "{status}"
    );
}

/// The terminal hears only of the debts that count to the limit of loans, as in Koha
/// (docs/specs/circulation/account.md, item 8a).
#[test]
fn a_kind_of_debt_that_does_not_count_is_not_told_to_the_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                 created_at, updated_at)
             VALUES (?1, 'OVERDUE', 'RETURNED', 600, 600,
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]',
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]')",
            [setup.patron.0],
        )
        .unwrap();
    let status = || {
        let (answers, _) = converse(
            &setup,
            &[
                "9300CNterm1|COterminal-secret|CPCentral|",
                "2300120261126    143005AOCentral|AA000001|ADleitura-segura|",
            ],
        );
        answers[1].clone()
    };
    let blocked = status();
    assert!(
        blocked.contains("|BV6|") && blocked.contains("Patron blocked by fines"),
        "{blocked}"
    );
    submit(
        &setup.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::DebtsNotCounted),
            value: ChoiceValue::OptionSet(OptionSet::from_text("OVERDUE").unwrap()),
            row_version: setup.store.circulation_row().unwrap().row_version,
            reason: Some("board decision".to_owned()),
        }),
    )
    .unwrap();
    let free = status();
    assert!(
        free.contains("|BV0|") && !free.contains("blocked"),
        "{free}"
    );
}

/// The end of an enrolment on the terminal, a day later than on the desk
/// (docs/specs/circulation/expiry-notices.md, item 14).
#[test]
fn the_terminal_says_that_the_enrolment_is_about_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let ends = setup
        .store
        .patron(setup.patron)
        .unwrap()
        .unwrap()
        .fields
        .expires
        .unwrap();
    let day = ends.strftime("%d/%m/%Y").to_string();
    for (left, said) in [
        (30, String::new()),
        (29, format!("Your card will expire on {day}")),
        (0, format!("Your card will expire on {day}")),
        (-1, format!("Your account has expired as of {day}")),
    ] {
        let now = format!("{}T14:30:05", ends - jiff::Span::new().days(left));
        let (answers, _) = converse_at(
            &setup,
            &now,
            &[
                "9300CNterm1|COterminal-secret|CPCentral|",
                "2300120261126    143005AOCentral|AA000001|ADleitura-segura|",
            ],
        );
        let message = format!("|AFGreetings from Elzevir. {said}|");
        assert!(answers[1].contains(&message), "{left}: {}", answers[1]);
    }
}

#[test]
fn a_patrons_password_still_in_kohas_hash_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    // Koha 26.05 on the oracle: `bcrypt('Senha fictícia 1', ...)`, as the switch brings it.
    let koha_hash = "$2a$08$KBCwKxOzLha2MUDgW0PjXeL8PLapJrHH7Qyn8x/oWtvIYu16Gx/s2";
    submit(
        &setup.store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: setup.other,
            password_hash: Some(koha_hash.to_owned()),
        }),
    )
    .unwrap();
    let (answers, _) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|CPCentral|",
            "2300120261126    143005AOCentral|AA000002|ADSenha fictícia 1|",
            "2300120261126    143005AOCentral|AA000002|ADSenha fictícia 2|",
        ],
    );
    let greeting = "BHBRL|BV0|AFGreetings from Elzevir. ";
    assert_eq!(
        answers[1..],
        [
            format!("24              001{NOW}AEBia Souza|AA000002|BLY|CQY|{greeting}|AOCentral|"),
            format!(
                "24              001{NOW}AEBia Souza|AA000002|BLY|CQN|{greeting} -- Invalid password|AOCentral|"
            ),
        ]
    );
}

#[test]
fn a_login_without_circulation_or_a_wrong_password_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    for login in [
        "9300CNreader|COreader-secret|",
        "9300CNterm1|COwrong|",
        "9300CNunknown|COterminal-secret|",
    ] {
        let (answers, events) = converse(&setup, &[login, "9900302.00"]);
        // Refused: `940`, and the next message closes the connection.
        assert_eq!(answers, ["940"], "{login}");
        assert_eq!(events[0].outcome.as_str(), "refused");
        assert_eq!(events[1].outcome.as_str(), "closed");
    }
}

/// Item 18a: a machine that insists on a wrong password waits, and one at another address
/// with the same login is let in all the same.
#[test]
fn wrong_passwords_in_a_row_make_that_machine_wait_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    keep_terminal(&setup, "term1", &TerminalWays::default());
    let log = Arc::new(Mutex::new(Vec::new()));
    let desk = desk(&setup, "2026-11-26T14:30:05", &log);
    let ask = |machine: [u8; 4], logins: &[&str]| {
        let sent = [logins, &[""]].concat().join("\r");
        let mut wire = Wire {
            sent: Cursor::new(sent.into_bytes()),
            answered: Vec::new(),
        };
        serve(&mut wire, Some(machine.into()), &desk).unwrap();
        let answered = String::from_utf8(wire.answered).unwrap();
        let outcomes: Vec<&str> = std::mem::take(&mut *log.lock().unwrap())
            .iter()
            .map(|event| event.outcome.as_str())
            .collect();
        (answered.matches("941").count(), outcomes)
    };
    let (wrong, right) = ("9300CNterm1|COwrong|", "9300CNterm1|COterminal-secret|");
    let (first, second) = ([192, 0, 2, 1], [192, 0, 2, 2]);

    let (entered, outcomes) = ask(first, &[wrong; 30]);
    assert_eq!(entered, 0);
    let expected = [vec!["refused"; 5], vec!["waiting"; 25]].concat();
    assert_eq!(outcomes, expected);
    // Not even the right password is looked at there while it waits.
    assert_eq!(ask(first, &[right]), (0, vec!["waiting"]));
    // The machine at the other address signs in, and again when it is already in.
    assert_eq!(ask(second, &[right, right]), (2, vec!["answered"; 2]));
    // Wrong passwords of a terminal that is in count too, and it stays in as it was.
    let (entered, outcomes) = ask(
        second,
        &[&[right], [wrong; 6].as_slice(), &["9900302.00"]].concat(),
    );
    assert_eq!(entered, 1);
    let expected = [
        vec!["answered"],
        vec!["refused"; 5],
        vec!["waiting", "answered"],
    ];
    assert_eq!(outcomes, expected.concat());
}

/// Item 18a: the machines of the library come back at the same moment, all behind one address
/// and with one login, and none waits for the others.
#[test]
fn machines_that_come_back_together_all_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    keep_terminal(&setup, "term1", &TerminalWays::default());
    let log = Arc::new(Mutex::new(Vec::new()));
    let desk = desk(&setup, "2026-11-26T14:30:05", &log);
    let together = std::sync::Barrier::new(24);
    let entered = std::thread::scope(|scope| {
        let machines: Vec<_> = (0..24)
            .map(|_| {
                scope.spawn(|| {
                    let mut wire = Wire {
                        sent: Cursor::new(b"9300CNterm1|COterminal-secret|\r".to_vec()),
                        answered: Vec::new(),
                    };
                    together.wait();
                    serve(&mut wire, Some([192, 0, 2, 1].into()), &desk).unwrap();
                    String::from_utf8(wire.answered).unwrap().contains("941")
                })
            })
            .collect();
        let entered = machines.into_iter().map(|machine| machine.join().unwrap());
        entered.filter(|entered| *entered).count()
    });
    assert_eq!(entered, 24);
}

/// Item 18a: a login that no terminal has and a right password refused for what the account
/// may do do not count.
#[test]
fn only_a_wrong_password_makes_a_machine_wait() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let nobody = "9300CNunknown|COterminal-secret|";
    for login in [nobody, "9300CNreader|COreader-secret|"] {
        let (answers, events) = converse(&setup, &[login; 6]);
        assert_eq!(answers, ["940"; 6]);
        assert!(
            events
                .iter()
                .all(|event| event.outcome.as_str() == "refused")
        );
    }
}

#[test]
fn a_message_before_the_login_closes_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let (answers, _) = converse(&setup, &["9900302.00", "9300CNterm1|COterminal-secret|"]);
    assert!(answers.is_empty(), "{answers:?}");
}

#[test]
fn a_checkin_with_a_hold_waiting_sets_it_aside_and_names_who_asked() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let (answers, _) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|",
            &format!("11YN{NOW}                  AOCentral|AA000001|AB1001|"),
        ],
    );
    assert!(answers[1].starts_with("121"), "{answers:?}");
    submit(
        &setup.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: setup.other,
            barcode: "1001".to_owned(),
            level: HoldLevel::Item,
            pickup: setup.unit,
            from: None,
            until: None,
            note: None,
            at: "2026-11-26T14:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            send: None,
            by_patron: false,
        })),
    )
    .unwrap();
    let (answers, _) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|",
            &format!("17{NOW}AOCentral|AB1001|"),
            &format!("09N{NOW}{NOW}APCentral|AOCentral|AB1001|"),
            &format!("17{NOW}AOCentral|AB1001|"),
        ],
    );
    let item = format!("{NOW}AB1001|AJObra|AQCentral|APCentral|BGCentral|CF1|");
    let expected = [
        "941".to_owned(),
        format!("18040201{item}AH20261210    235900|"),
        // Alert 01: the hold is picked up here, and the Item waits for it.
        format!(
            "101YNY{NOW}AOCentral|AB1001|AQCentral|AJObra|AA000001|CY000002|CTCentral|DABia Souza (bia@example.org)|CV01|"
        ),
        format!("18080201{item}CM20261203    235900|"),
    ];
    assert_eq!(answers, expected);
}

/// The staff read the Item in and confirm the hold it answers.
fn read_in(setup: &Setup) {
    let at = zoned("2026-11-26T15:00:00");
    let checkin = CirculationCommand::Checkin(CheckinRequest {
        barcode: "1001".to_owned(),
        desk: setup.unit,
        at: at.clone(),
        returned: None,
        at_desk: true,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    });
    let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) =
        submit(&setup.store, WriteCommand::Circulation(checkin))
    else {
        panic!("not checked in");
    };
    if let Some(HoldMatch::Reserved(hold)) = done.hold.map(|hold| hold.found) {
        let aside = CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: "1001".to_owned(),
            desk: setup.unit,
            branch_desk: None,
            at,
        });
        submit(&setup.store, WriteCommand::Circulation(aside)).unwrap();
    }
}

/// What a terminal does to a hold, and the staff after it, against the cases recorded on the
/// Koha oracle by `tools/koha-parity/terminal_hold.pl` (holds.md, item 14b). Koha says `P`,
/// in processing, of the hold that waits for the staff: here it is still in the queue. The
/// patron is told once the hold is waiting, in both.
#[test]
fn a_hold_filled_at_a_terminal_waits_for_the_staff_when_the_library_chose_so() {
    let cases = include_str!("data/koha-terminal-hold-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'));
    let mut compared = 0;
    for case in cases {
        let [waits, pickup, terminal, told, staff, told_after] =
            case.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        let dir = tempfile::tempdir().unwrap();
        let setup = library(&dir);
        let row_version = setup.store.circulation_row().unwrap().row_version;
        submit(
            &setup.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(ChoiceKey::TerminalHoldsWait),
                value: ChoiceValue::Boolean(waits == "yes"),
                row_version,
                reason: None,
            }),
        )
        .unwrap();
        let hold = HoldRequest {
            exception: None,
            patron: setup.other,
            barcode: "1001".to_owned(),
            level: HoldLevel::Item,
            pickup: if pickup == "here" {
                setup.unit
            } else {
                setup.annex
            },
            from: None,
            until: None,
            note: None,
            at: zoned("2026-11-26T14:00:00"),
            send: None,
            by_patron: false,
        };
        submit(
            &setup.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(hold)),
        )
        .unwrap();
        let state = || match setup.store.holds(setup.other, date(2026, 11, 20)).unwrap()[0].found {
            Some(Found::Waiting) => ("W", "1"),
            Some(Found::InTransit) => ("T", "0"),
            None => ("P", "0"),
        };
        let (answers, _) = converse(
            &setup,
            &[
                "9300CNterm1|COterminal-secret|",
                &format!("09N{NOW}{NOW}APCentral|AOCentral|AB1001|"),
            ],
        );
        // The terminal names who asked in either case.
        assert!(answers[1].contains("CY000002|"), "{case}: {answers:?}");
        assert_eq!(state(), (terminal, told), "{case}: after the terminal");
        read_in(&setup);
        assert_eq!(state(), (staff, told_after), "{case}: after the staff");
        compared += 1;
    }
    assert_eq!(compared, 4);
}

/// The debits of the patron after the `last` account line, as the recording writes them; the
/// terminal's branch is the only one that may charge.
fn debits(dir: &tempfile::TempDir, setup: &Setup, last: i64) -> String {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT debit_type, amount, branch_id FROM account_lines
             WHERE id > ?1 AND debit_type IS NOT NULL ORDER BY id",
        )
        .unwrap();
    let lines: Vec<String> = statement
        .query_map([last], |row| {
            let (kind, amount): (String, i64) = (row.get(0)?, row.get(1)?);
            let desk = row.get::<_, Option<i64>>(2)? == Some(setup.unit.0);
            Ok(format!(
                "{kind}:{amount}:{}",
                if desk { "desk" } else { "other" }
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    if lines.is_empty() {
        "-".to_owned()
    } else {
        lines.join(" ")
    }
}

/// An amount of the recording, in cents.
fn cents(amount: &str) -> i64 {
    let (whole, part) = amount.split_once('.').unwrap_or((amount, ""));
    format!("{whole}{part:0<2}").parse().unwrap()
}

/// Prepares one case: no loan and no debt left, then the loan it starts from, then its rules.
fn prepare(dir: &tempfile::TempDir, setup: &Setup, loan: &str, rules: &[(&str, &str)]) -> i64 {
    let set = |values: &[(&str, &str)]| {
        let change = RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        };
        let command = WriteCommand::Circulation(CirculationCommand::SetRules(change));
        submit(&setup.store, command).unwrap();
    };
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch("DELETE FROM loans; UPDATE account_lines SET outstanding = 0;")
        .unwrap();
    set(&[
        ("rental_fee", "0"),
        ("rental_fee_daily", "0"),
        ("maxissueqty", "99"),
        ("issuelength", "5"),
        ("renewalperiod", "3"),
        (
            "renewalsallowed",
            if loan == "no_renewals" { "0" } else { "5" },
        ),
    ]);
    if matches!(loan, "theirs" | "no_renewals") {
        let checkout = CheckoutRequest {
            patron: setup.patron,
            barcode: "1001".to_owned(),
            desk: setup.unit,
            on_site: false,
            automatic_renewal: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            at: zoned("2026-11-26T14:00:00"),
        };
        let command = WriteCommand::Circulation(CirculationCommand::Checkout(checkout));
        submit(&setup.store, command).unwrap();
    }
    if loan == "too_many" {
        set(&[("maxissueqty", "0")]);
    }
    set(rules);
    connection
        .query_row(
            "SELECT coalesce(max(id), 0) FROM account_lines",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

/// What a terminal is told of a fee and what is charged, against the cases recorded on the
/// Koha oracle by `tools/koha-parity/sip_fees.pl` (sip2.md, items 26a and 28b).
/// With `all`, the renewal is asked with "renew all", which renews with the same Koha function
/// and says no fee.
fn fees_as_koha(message: &str, all: bool, expected: usize) {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let cases = include_str!("data/koha-sip2-fees-oracle.tsv")
        .lines()
        .filter_map(|line| line.strip_prefix(message)?.strip_prefix('\t'));
    let mut compared = 0;
    for case in cases {
        let [
            loan,
            fixed,
            daily,
            discount,
            asks,
            ack,
            made,
            kind,
            amount,
            said,
            charged,
        ] = case.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        let discount = if discount == "none" { "0" } else { discount };
        let rules = [
            ("rental_fee", fixed),
            ("rental_fee_daily", daily),
            ("rentaldiscount", discount),
        ];
        let last = prepare(&dir, &setup, loan, &rules);
        let row_version = setup.store.circulation_row().unwrap().row_version;
        let save = CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ConfirmRentalFee),
            value: ChoiceValue::Boolean(asks == "1"),
            row_version,
            reason: Some("Council of November".to_owned()),
        };
        submit(&setup.store, WriteCommand::CirculationSettings(save)).unwrap();

        let ack = match ack {
            "-" => String::new(),
            ack => format!("BO{ack}|"),
        };
        let sent = match message {
            "checkout" => format!(
                "11YN{NOW}                  AOCentral|AA000001|AB1001|{ack}ADleitura-segura|"
            ),
            _ if all => format!("65{NOW}AOCentral|AA000001|{ack}"),
            _ => format!("29NN{NOW}                  AOCentral|AA000001|AB1001|{ack}"),
        };
        let (answers, _) = converse(&setup, &["9300CNterm1|COterminal-secret|", &sent]);
        let answer = &answers[1];
        if all {
            let listed = if made == "yes" { "BM1001|" } else { "BN1001|" };
            assert!(answer.contains(listed), "{case}: {answer}");
        } else {
            let done = if made == "yes" { '1' } else { '0' };
            assert_eq!(answer.chars().nth(2), Some(done), "{case}: {answer}");
        }
        if amount == "-" || all {
            assert!(!answer.contains("|BV"), "{case}: {answer}");
        } else {
            let fee = format!("|BV{amount}|BHBRL|BT{kind}|");
            assert!(answer.contains(&fee), "{case}: {answer}");
        }
        // Koha names a limit by the first key of a hash, in an order of its own.
        if loan != "too_many" && !all {
            let words = answer.split_once("|AF").map_or("-", |(_, rest)| {
                rest.split_once('|').map_or(rest, |(words, _)| words)
            });
            assert_eq!(words, said, "{case}: {answer}");
        }
        let charged: Vec<String> = charged
            .split(' ')
            .map(|debit| match debit.split(':').collect::<Vec<_>>()[..] {
                [kind, amount, branch] => format!("{kind}:{}:{branch}", cents(amount)),
                _ => debit.to_owned(),
            })
            .collect();
        assert_eq!(debits(&dir, &setup, last), charged.join(" "), "{case}");
        compared += 1;
    }
    assert_eq!(compared, expected);
}

#[test]
fn a_terminal_asks_the_patron_to_accept_the_fee_of_a_loan_as_kohas_does() {
    fees_as_koha("checkout", false, 51);
}

#[test]
fn a_terminal_asks_the_patron_to_accept_the_fee_of_a_renewal_as_kohas_does() {
    fees_as_koha("renewal", false, 22);
}

#[test]
fn renewing_all_leaves_out_a_loan_whose_fee_the_patron_did_not_accept() {
    fees_as_koha("renewal", true, 22);
}

#[test]
fn a_terminal_does_not_know_the_patrons_its_account_does_not_see() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let hold = WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
        patron: setup.other,
        barcode: "1001".to_owned(),
        level: HoldLevel::Item,
        pickup: setup.unit,
        from: None,
        until: None,
        note: None,
        at: zoned("2026-11-26T14:00:00"),
        send: None,
        by_patron: false,
        exception: None,
    }));
    submit(&setup.store, hold).unwrap();
    // Bia is of the annex, and the account of the terminal works at the other branch only.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "UPDATE patrons SET branch_id = {annex} WHERE id = {bia};
             INSERT INTO staff_reach (staff_id)
                 SELECT id FROM staff_accounts WHERE login = 'term1';
             INSERT INTO staff_reach_branches (staff_id, branch_id)
                 SELECT id, {unit} FROM staff_accounts WHERE login = 'term1';
             DELETE FROM staff_permissions WHERE permission = 'see_other_branch_patrons';",
            annex = setup.annex.0,
            bia = setup.other.0,
            unit = setup.unit.0,
        ))
        .unwrap();
    let asked = |card: &str| format!("23000{NOW}AOCentral|AA{card}|");
    let (answers, _) = converse(
        &setup,
        &[
            "9300CNterm1|COterminal-secret|",
            &asked("000001"),
            &asked("000002"),
            &asked("999999"),
            &format!("11YN{NOW}                  AOCentral|AA000002|AB1002|"),
            &format!("09N{NOW}{NOW}APCentral|AOCentral|AB1001|"),
        ],
    );
    assert!(answers[1].contains("BLY"), "{answers:?}");
    // The card of a patron out of sight is answered as one nobody has.
    assert!(answers[2].contains("BLN"), "{answers:?}");
    assert_eq!(answers[2].replace("000002", "999999"), answers[3]);
    assert!(answers[4].starts_with("120"), "{answers:?}");
    // The Item is held, and the terminal does not say for whom.
    assert!(answers[5].contains("CV01"), "{answers:?}");
    assert!(
        answers.iter().all(|answer| !answer.contains("Bia")),
        "{answers:?}"
    );
    assert!(!answers[5].contains("000002"), "{answers:?}");
}

#[test]
fn the_server_listens_for_terminals_from_the_configuration() {
    let dir = tempfile::tempdir().unwrap();
    drop(library(&dir));
    std::fs::write(
        dir.path().join("elzevir.toml"),
        "[sip2]\nlisten = \"127.0.0.1:0\"\n\n[[sip2.terminals]]\nlogin = \"term1\"\nunit = \"Central\"\nterminator = \"cr\"\n",
    )
    .unwrap();
    let log = dir.path().join("output.log");
    let output = std::fs::File::create(&log).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(dir.path())
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    let (address, site): (SocketAddr, SocketAddr) = loop {
        let printed = std::fs::read_to_string(&log).unwrap();
        let said = |before: &str| printed.lines().find_map(|line| line.strip_prefix(before));
        if let (Some(address), Some(site)) =
            (said("SIP2 on "), said("elzevir: listening on http://"))
        {
            break (address.parse().unwrap(), site.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{printed}");
        assert!(Instant::now() < deadline, "{printed}");
        std::thread::sleep(Duration::from_millis(20));
    };
    // Item 17: connections that say nothing give their place to a machine that signs in.
    let silent: Vec<TcpStream> = (0..64)
        .map(|_| TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap())
        .collect();
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .write_all(b"9300CNterm1|COterminal-secret|\r9900302.00\r")
        .unwrap();
    let mut answered = Vec::new();
    let mut buffer = [0_u8; 512];
    while !answered.ends_with(b"\r") || answered.split(|byte| *byte == b'\r').count() < 3 {
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "closed: {answered:?}");
        answered.extend_from_slice(&buffer[..read]);
    }
    let answered = String::from_utf8(answered).unwrap();
    assert!(answered.starts_with("941\r98YYYYNN100005"), "{answered}");
    // Who came after does not take the place of the one that signed in.
    let later: Vec<TcpStream> = (0..64)
        .map(|_| TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap())
        .collect();
    std::thread::sleep(Duration::from_millis(500));

    // Item 21b: the wrong passwords of a card at the terminals count with those of the API.
    assert!(api_sign_in(site).starts_with("HTTP/1.1 401"));
    let asked = sip2_patron_passwords::with_password("000002", "errada");
    for message in asked.iter().cycle().take(5) {
        stream.write_all(format!("{message}\r").as_bytes()).unwrap();
        let mut answered = Vec::new();
        while !answered.ends_with(b"\r") {
            let read = stream.read(&mut buffer).unwrap();
            assert!(read > 0, "closed: {answered:?}");
            answered.extend_from_slice(&buffer[..read]);
        }
    }
    assert!(api_sign_in(site).starts_with("HTTP/1.1 429"));
    drop((silent, later));
}

/// What the API answers to a sign-in with the card `000002` and a wrong password.
fn api_sign_in(site: SocketAddr) -> String {
    let body = r#"{"card": "000002", "password": "errada"}"#;
    let mut stream = TcpStream::connect(site).unwrap();
    write!(
        stream,
        "POST /api/v1/patron/tokens HTTP/1.1\r\nHost: {site}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}
