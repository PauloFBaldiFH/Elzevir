// SPDX-License-Identifier: GPL-3.0-or-later
//! Wrong passwords of patrons at the terminals (docs/specs/circulation/sip2.md, item 21b), and
//! the cases recorded on the Koha oracle by `tools/koha-parity/sip_patron_passwords.pl`.

use elzevir_app::card_tries::Place;

use super::sip2_payments::recorded;
use super::sip2_renew_all::add_patron;
use super::*;

/// What a terminal at `address` is answered, after it signed in.
fn answers(desk: &Desk, address: [u8; 4], messages: &[String]) -> Vec<String> {
    let login = "9300CNterm1|COterminal-secret|".to_owned();
    let sent = [&[login], messages, &[String::new()]].concat().join("\r");
    let mut wire = Wire {
        sent: Cursor::new(sent.into_bytes()),
        answered: Vec::new(),
    };
    serve(&mut wire, Some(address.into()), desk).unwrap();
    let answered = String::from_utf8(wire.answered).unwrap();
    let mut answers = answered.split_terminator('\r').map(str::to_owned);
    assert_eq!(answers.next().unwrap(), "941");
    answers.collect()
}

/// Whether each answer says that the password is right; nothing when it does not say.
fn told(desk: &Desk, address: [u8; 4], messages: &[String]) -> Vec<Option<bool>> {
    answers(desk, address, messages)
        .iter()
        .map(
            |answer| match (answer.contains("CQY|"), answer.contains("CQN|")) {
                (false, false) => None,
                (right, _) => Some(right),
            },
        )
        .collect()
}

/// A library whose terminal writes as the recordings do.
fn with_terminal(dir: &tempfile::TempDir) -> Setup {
    let setup = library(dir);
    let ways = TerminalWays {
        terminator: Terminator::Cr,
        encoding: Encoding::Utf8,
        ..TerminalWays::default()
    };
    keep_terminal(&setup, "term1", &ways);
    setup
}

fn give_password(setup: &Setup, patron: PatronId, password: &str) {
    let command = PatronCommand::SetPassword {
        patron,
        password_hash: Some(hash_password(password).unwrap()),
    };
    submit(&setup.store, WriteCommand::Patrons(command)).unwrap();
}

/// The card of the first patron, whose password is `leitura-segura`.
fn card_of(setup: &Setup) -> String {
    let patron = setup.store.patron(setup.patron).unwrap().unwrap();
    patron.fields.cardnumber
}

/// The three messages that carry a patron's password, of the patron with `card`.
pub(super) fn with_password(card: &str, password: &str) -> [String; 3] {
    let now = "20261126    143005";
    [
        format!("23001{now}AOCentral|AA{card}|AD{password}|"),
        format!("63001{now}          AOCentral|AA{card}|AD{password}|"),
        format!("25{now}AOCentral|AA{card}|AD{password}|"),
    ]
}

/// Item 21b: a password cannot be guessed at a terminal, whatever the message, and who tries
/// keeps nobody else waiting.
#[test]
fn wrong_passwords_of_a_card_lock_it_at_that_address_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let setup = with_terminal(&dir);
    give_password(&setup, setup.other, "outra-senha");
    let card = card_of(&setup);
    let desk = desk(&setup, "2026-11-26T14:30:05", &Arc::default());
    let (wrong, right) = (
        with_password(&card, "errada"),
        with_password(&card, "leitura-segura"),
    );
    let (first, second) = ([192, 0, 2, 1], [192, 0, 2, 2]);

    // Four wrong ones, and the right one starts the count again.
    let four = [&wrong[..], &wrong[..1], &right[..1]].concat();
    let expected = [[Some(false); 4].as_slice(), &[Some(true)]].concat();
    assert_eq!(told(&desk, first, &four), expected);
    assert_eq!(told(&desk, first, &four), expected);
    // Five, and not even the right one is looked at there, in any of the messages.
    let five = [&wrong[..], &wrong[..2], &right[..]].concat();
    assert_eq!(told(&desk, first, &five), [Some(false); 8]);
    // The OPAC counts with the terminals.
    let at = |address: [u8; 4]| Place::Network(Some(address.into()));
    let opac = |address| desk.attempts.begin_from(&card, at(address), Instant::now());
    assert!(!opac(first));
    // The patron at the other address, and another patron at this one, are not kept waiting.
    assert!(opac(second));
    assert_eq!(told(&desk, second, &right), [Some(true); 3]);
    let other = with_password("000002", "outra-senha");
    assert_eq!(told(&desk, first, &other), [Some(true); 3]);
    // Without a password the machine goes on as it was.
    let none = "63001{now}          AOCentral|AA{card}|"
        .replace("{now}", "20261126    143005")
        .replace("{card}", &card);
    assert_eq!(told(&desk, first, &[none]), [None]);
}

/// Item 21b: only a password that somebody typed counts.
#[test]
fn what_is_no_guess_of_a_password_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let setup = with_terminal(&dir);
    let card = card_of(&setup);
    let desk = desk(&setup, "2026-11-26T14:30:05", &Arc::default());
    let machine = [192, 0, 2, 1];
    let empty = vec![with_password(&card, ""); 10].concat();
    told(&desk, machine, &empty);
    let unknown = vec![with_password("999999", "errada"); 10].concat();
    told(&desk, machine, &unknown);
    let right = vec![with_password(&card, "leitura-segura"); 3].concat();
    assert_eq!(told(&desk, machine, &right), [Some(true); 9]);
}

/// The recorded cases, each with a patron of its own. Koha counts and locks by the card alone,
/// until the staff unlock it; from one address the terminal is told the same here. Its cases
/// without a limit, or with 0, never lock, and stop before the limit an Elzevir comes with. The
/// lock the staff places (`staff_lock`) has no counterpart.
#[test]
fn a_terminal_is_told_of_wrong_passwords_as_kohas_is() {
    let dir = tempfile::tempdir().unwrap();
    let setup = with_terminal(&dir);
    let machine = [192, 0, 2, 1];
    let now = "20261126    143005";
    let kinds = [
        "status_",
        "information",
        "enable",
        "reset",
        "not_looked",
        "mixed",
        "to_opac",
        "from_opac",
    ];
    let cases = recorded(
        include_str!("../data/koha-sip2-patron-passwords-oracle.tsv"),
        &kinds,
    );
    assert_eq!(cases.len(), 59);
    let mut desk = desk(&setup, "2026-11-26T14:30:05", &Arc::default());
    let mut case = "";
    for exchange in &cases {
        let (name, card) = &exchange.case;
        if *name != case {
            case = name;
            let patron = add_patron((&setup.store, setup.patron), card);
            give_password(&setup, patron, "Certa-fict-1");
            desk.attempts = Arc::default();
            if exchange.steps == "3" {
                desk.attempts.wait_after(3);
            }
        }
        let step = exchange.message;
        let (message, typed) = step.split_once(' ').unwrap();
        let place = Place::Network(Some(machine.into()));
        let answer = if message == "opac" {
            // What the sign-in of the OPAC does with the count.
            let open = desk.attempts.begin_from(card, place, Instant::now());
            assert!(!(open && typed == "right"), "{case}: {step}");
            "refused".to_owned()
        } else {
            let password = match typed {
                "wrong" => "AD0000|",
                "right" => "ADCerta-fict-1|",
                "none" => "",
                "empty" => "AD|",
                "zero" => "AD0|",
                other => panic!("a step the replay does not know: {other}"),
            };
            let middle = match message {
                "23" => format!("001{now}"),
                "63" => format!("001{now}          "),
                _ => now.to_owned(),
            };
            let asked = format!("{message}{middle}AOCentral|AA{card}|{password}");
            answers(&desk, machine, &[asked])
                .concat()
                .replacen(now, "NOW", 1)
        };
        assert_eq!(answer, exchange.answer, "{case}: {step}");
    }
}
