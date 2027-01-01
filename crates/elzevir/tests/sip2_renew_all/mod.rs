// SPDX-License-Identifier: GPL-3.0-or-later
//! "Renew all" (message `65`) and the staff's restriction in the patron messages, against
//! the cases recorded on the Koha oracle by `tools/koha-parity/sip_renew_all.pl`
//! (docs/specs/circulation/sip2.md, items 21, 23 and 28a). Each case is told by its steps,
//! which the recorder explains; here they are the commands of the desk.

use elzevir_app::accounts::{ManualEntry, SendId};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    MoneyLimit, OptionName,
};
use elzevir_app::loans::RenewRequest;
use elzevir_app::restrictions::{RestrictPatron, StaffRestrictionCommand};
use elzevir_domain::account::ManualKind;
use jiff::ToSpan;

use super::*;

/// When the terminal asks; the steps count their days from here.
const ASKED: &str = "2026-12-23T07:15:00";
const LOGIN: &str = "9300CNterm1|COterminal-secret|CPCentral|";
/// The staff's own words on a restriction, which no terminal may show.
const STAFF_REASON: &str = "Nota interna da equipe";

/// One message of the recording.
struct Exchange {
    case: &'static str,
    steps: &'static str,
    message: String,
    answer: String,
}

/// The recording, with the names of this library where Koha writes its codes (DEV-0004).
fn recording() -> Vec<Exchange> {
    include_str!("../data/koha-sip2-renew-all-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut columns = line.split('\t');
            let mut next = || columns.next().unwrap();
            Exchange {
                case: next(),
                steps: next(),
                message: next().replace("AOFICTRA|", "AOCentral|"),
                answer: next()
                    .replace("AOFICTRA|", "AOCentral|")
                    .replace("PCFICTRA|", "PCAdulto|")
                    .replace("BHREA|", "BHBRL|")
                    .replace("Greetings from Koha.", "Greetings from Elzevir."),
            }
        })
        .collect()
}

pub(super) fn circulate(setup: &Setup, command: CirculationCommand) {
    submit(&setup.store, WriteCommand::Circulation(command)).unwrap();
}

pub(super) fn choose(setup: &Setup, choice: ChoiceKey, value: ChoiceValue) {
    let row_version = setup.store.circulation_row().unwrap().row_version;
    submit(
        &setup.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version,
            reason: Some("board decision".to_owned()),
        }),
    )
    .unwrap();
}

/// The two preferences some cases change, back to Koha's defaults.
fn usual_choices(setup: &Setup) {
    set_preference(setup, "FineNoRenewals", "100");
    set_preference(setup, "OverduesBlockRenewing", "allow");
}

fn set_preference(setup: &Setup, name: &str, value: &str) {
    match name {
        "FineNoRenewals" => choose(
            setup,
            ChoiceKey::RenewalDebtLimit,
            ChoiceValue::MoneyLimit(MoneyLimit::Above(cents(value))),
        ),
        "OverduesBlockRenewing" => {
            let option = ["allow", "block", "blockitem"]
                .into_iter()
                .find(|option| *option == value)
                .unwrap();
            choose(
                setup,
                ChoiceKey::OverduesBlockRenewing,
                ChoiceValue::Option(OptionName(option)),
            );
        }
        other => panic!("a preference the replay does not know: {other}"),
    }
}

/// `4.50` or `3` in cents.
pub(super) fn cents(amount: &str) -> Money {
    let (units, rest) = amount.split_once('.').unwrap_or((amount, "00"));
    Money(units.parse::<i64>().unwrap() * 100 + rest.parse::<i64>().unwrap())
}

/// The oracle's two policies: `Breve` renews only in the last three days. Loans may be
/// long, because the cases choose when each is due.
fn oracle_rules(library: &Library) {
    let rules: Vec<RecordedRules> = serde_json::from_str(
        r#"[{"context": {"library_id": "*", "patron_category_id": "*", "item_type_id": "*"},
             "rules": {"issuelength": "60", "maxissueqty": "50", "renewalsallowed": "2",
                       "renewalperiod": "7", "lengthunit": "days", "fine": "1.00",
                       "chargeperiod": "1", "firstremind": "0",
                       "reservesallowed": "5", "holds_per_record": "5"}},
            {"context": {"library_id": "*", "patron_category_id": "*", "item_type_id": "Breve"},
             "rules": {"norenewalbefore": "3"}}]"#,
    )
    .unwrap();
    library.set_rules(&rules).unwrap();
}

pub(super) fn add_patron((store, like): (&ElzevirStore, PatronId), card: &str) -> PatronId {
    let mut fields = store.patron(like).unwrap().unwrap().fields;
    card.clone_into(&mut fields.cardnumber);
    "Ficticia".clone_into(&mut fields.surname);
    fields.first_name = Some("Ana".to_owned());
    fields.expires = Some(date(2099, 12, 31));
    let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
    ) else {
        panic!("no patron");
    };
    patron
}

/// `loan <days since lent> <days until due> [renewed|held|onsite|soon]`.
fn lend(setup: &Setup, patron: PatronId, barcode: &str, step: &[&str]) {
    let now = zoned(ASKED);
    let days = |text: &str| text.parse::<i64>().unwrap().days();
    let lent = now.checked_sub(days(step[1])).unwrap();
    let how = step.get(3).copied().unwrap_or_default();
    circulate(
        setup,
        CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: setup.unit,
            on_site: how == "onsite",
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            automatic_renewal: false,
            later_in_list: false,
            chosen_due: (how != "onsite").then(|| now.date().checked_add(days(step[2])).unwrap()),
            at: lent.clone(),
        }),
    );
    match how {
        "renewed" => {
            for _ in 0..2 {
                circulate(
                    setup,
                    CirculationCommand::Renew(RenewRequest {
                        barcode: barcode.to_owned(),
                        override_limit: false,
                        exception: None,
                        desk: None,
                        at: lent.clone(),
                        by_patron: None,
                        as_shown: None,
                        self_check: false,
                        at_desk: false,
                        through_api: false,
                        chosen_due: None,
                    }),
                );
            }
        }
        "held" => circulate(
            setup,
            CirculationCommand::PlaceHold(HoldRequest {
                patron: setup.other,
                barcode: barcode.to_owned(),
                level: HoldLevel::Item,
                pickup: setup.unit,
                at: now,
                send: None,
                by_patron: false,
                from: None,
                until: None,
                note: None,
                exception: None,
            }),
        ),
        "" | "onsite" | "soon" => {}
        other => panic!("a loan the replay does not know: {other}"),
    }
}

/// `restrict <days until it ends, - for none> <type> <comment>`: the comment of the staff
/// is the text for the patron, as the switch brings it (koha-patrons.md, item 14b).
fn restrict(setup: &Setup, database: &rusqlite::Connection, patron: PatronId, step: &str) {
    let mut words = step.splitn(4, ' ').skip(1);
    let ends = words.next().unwrap();
    let kind = words.next().unwrap();
    let comment = words.next().map(|text| text.replace("\\n", "\n"));
    let now = zoned(ASKED);
    let until = (ends != "-").then(|| {
        now.date()
            .checked_add(ends.parse::<i64>().unwrap().days())
            .unwrap()
    });
    if kind == "MANUAL" {
        circulate(
            setup,
            CirculationCommand::StaffRestriction(StaffRestrictionCommand::Place(RestrictPatron {
                patron,
                kind: None,
                reason: STAFF_REASON.to_owned(),
                patron_text: comment,
                until,
                at: now.checked_sub(20.days()).unwrap(),
                send: None,
            })),
        );
        return;
    }
    database
        .execute(
            "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            (
                patron.0,
                kind,
                until.map(|day| day.to_string()),
                now.to_string(),
            ),
        )
        .unwrap();
}

/// What Koha writes by itself on a restriction a rule made, and Elzevir leaves out
/// (DEV-0023).
fn without_rule_comment(answer: &str) -> String {
    answer
        .replace(" -- OVERDUES_PROCESS 01/12/2026", "")
        .replace(" -- Email address invalid", "")
}

#[test]
fn renew_all_and_the_restriction_are_answered_as_koha_answers_them() {
    let dir = tempfile::tempdir().unwrap();
    let codes: BTreeSet<(bool, String)> = [
        (true, "Central".to_owned()),
        (true, "Anexo".to_owned()),
        (false, "Livros".to_owned()),
        (false, "Breve".to_owned()),
    ]
    .into();
    let library = Library::new(&dir, &codes, "Central", "Adulto");
    oracle_rules(&library);
    let recorded = recording();
    let mut cases: Vec<(&str, &str)> = Vec::new();
    for exchange in recorded
        .iter()
        .filter(|exchange| exchange.case != "unknown")
    {
        if !cases.contains(&(exchange.case, exchange.steps)) {
            cases.push((exchange.case, exchange.steps));
        }
    }
    let patrons: Vec<PatronId> = (1..=cases.len())
        .map(|number| add_patron((&library.store, library.patron), &format!("FICTRA{number}")))
        .collect();
    let waiting = add_patron((&library.store, library.patron), "FICTRA-WAITS");
    for (case, steps) in &cases {
        let loans = steps.split("; ").filter(|step| step.starts_with("loan"));
        for (number, loan) in loans.enumerate() {
            library.add_item(
                &format!("{case}-{}", number + 1),
                ("Central", "Central"),
                if loan.ends_with("soon") {
                    "Breve"
                } else {
                    "Livros"
                },
                ItemStatus::default(),
            );
        }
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
    let setup = Setup {
        patron: library.patron,
        category: library.category,
        other: waiting,
        unit: library.branches["Central"],
        annex: library.branches["Anexo"],
        store: Arc::new(library.store),
    };
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();

    let mut differences = Vec::new();
    for ((case, steps), patron) in cases.iter().zip(patrons) {
        prepare(&setup, &database, patron, (case, steps));
        compare(&setup, &recorded, case, &mut differences);
    }
    compare(&setup, &recorded, "unknown", &mut differences);
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// Takes the steps of a case: the loans first, since what follows may stop a checkout.
fn prepare(
    setup: &Setup,
    database: &rusqlite::Connection,
    patron: PatronId,
    (case, steps): (&str, &str),
) {
    usual_choices(setup);
    let steps: Vec<&str> = steps.split("; ").filter(|step| !step.is_empty()).collect();
    let (loans, others): (Vec<&str>, Vec<&str>) =
        steps.into_iter().partition(|step| step.starts_with("loan"));
    for (number, loan) in loans.iter().enumerate() {
        let words: Vec<&str> = loan.split(' ').collect();
        lend(setup, patron, &format!("{case}-{}", number + 1), &words);
    }
    for step in others {
        let words: Vec<&str> = step.split(' ').collect();
        match words[0] {
            "pref" => set_preference(setup, words[1], words[2]),
            "restrict" => restrict(setup, database, patron, step),
            "expired" => {
                database
                    .execute(
                        "UPDATE patrons SET expires = '2026-01-31' WHERE id = ?1",
                        [patron.0],
                    )
                    .unwrap();
            }
            "owes" => circulate(
                setup,
                CirculationCommand::PostManual(ManualEntry {
                    patron,
                    kind: ManualKind::Charge,
                    amount: cents(words[1]),
                    reason: "Segunda via do cartão".to_owned(),
                    barcode: None,
                    desk: setup.unit,
                    at: zoned(ASKED),
                    send: SendId::parse(&format!("{:064x}", patron.0)).unwrap(),
                }),
            ),
            other => panic!("a step the replay does not know: {other}"),
        }
    }
}

/// Sends the messages of `case` and notes each answer that is not Koha's.
fn compare(setup: &Setup, recorded: &[Exchange], case: &str, differences: &mut Vec<String>) {
    let exchanges: Vec<&Exchange> = recorded.iter().filter(|e| e.case == case).collect();
    let mut messages = vec![LOGIN];
    messages.extend(exchanges.iter().map(|exchange| exchange.message.as_str()));
    let (answers, _) = converse_at(setup, ASKED, &messages);
    assert_eq!(answers.len(), messages.len(), "{case}: {answers:?}");
    for (exchange, ours) in exchanges.iter().zip(&answers[1..]) {
        let ours = ours.replace("20261223    071500", "NOW");
        let koha = without_rule_comment(&exchange.answer);
        if ours != koha {
            differences.push(format!("{case}\n  koha: {koha}\n  ours: {ours}"));
        }
        assert!(!ours.contains(STAFF_REASON), "{case}: {ours}");
    }
}

/// A terminal still on version 1.00 cannot ask for it, and `BX` offers it on 2.00.
#[test]
fn only_a_terminal_on_version_2_renews_all() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let all = format!("65{NOW}AOCentral|AA000001|");
    let (answers, events) = converse(&setup, &[LOGIN, "9900301.00", &all, "9900302.00", &all]);
    assert_eq!(answers[2], "96");
    assert!(answers[3].ends_with("|BXYYYYYYYYYYYNYYYY|"), "{answers:?}");
    assert_eq!(answers[4], format!("66100000000{NOW}AOCentral|"));
    // The log names the message, never the card or the loans.
    assert_eq!(
        (events[3].message.as_str(), events[3].outcome.as_str()),
        ("65", "answered")
    );
}
