// SPDX-License-Identifier: GPL-3.0-or-later
//! A terminal that is changed, or whose account is, while it is connected
//! (docs/specs/circulation/sip2.md, items 38 and 39).

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::sip_terminals::{
    SipTerminals as _, TerminalCommand, TerminalEntry, TerminalWays, Terminator,
};
use elzevir_app::staff::{StaffDirectory as _, hash_password};
use elzevir_app::staff_profiles::ProfileCommand;
use elzevir_sip2::serve;

use crate::oracle::submit;
use crate::{Setup, desk, keep_terminal, keeper, library};

const LOGIN: &str = "9300CNterm1|COterminal-secret|";
const STATUS: &str = "9900302.00";

/// What happens in a conversation, in order.
enum Step<'a> {
    /// The terminal sends a message.
    Say(&'a str),
    /// Somebody at the library does something.
    Do(&'a dyn Fn()),
}

/// A connection whose terminal sends its messages one at a time.
struct Line<'a> {
    steps: std::vec::IntoIter<Step<'a>>,
    answered: Vec<u8>,
}

impl Read for Line<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        for step in self.steps.by_ref() {
            match step {
                Step::Do(what) => what(),
                Step::Say(message) => {
                    let sent = format!("{message}\r");
                    buffer[..sent.len()].copy_from_slice(sent.as_bytes());
                    return Ok(sent.len());
                }
            }
        }
        Ok(0)
    }
}

impl Write for Line<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.answered.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The first two characters of each answer, and how the last message ended in the log.
fn answers(setup: &Setup, steps: Vec<Step<'_>>) -> (Vec<String>, &'static str) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let desk = desk(setup, "2026-11-26T14:30:05", &log);
    let mut line = Line {
        steps: steps.into_iter(),
        answered: Vec::new(),
    };
    serve(&mut line, None, &desk).unwrap();
    let answered = String::from_utf8(line.answered).unwrap();
    let codes = answered
        .split(['\r', '\n'])
        .filter(|answer| !answer.is_empty())
        .map(|answer| answer.chars().take(2).collect())
        .collect();
    let last = log.lock().unwrap().last().unwrap().outcome.as_str();
    (codes, last)
}

fn ways() -> TerminalWays {
    TerminalWays {
        terminator: Terminator::Cr,
        ..TerminalWays::default()
    }
}

/// Changes the terminal of `term1` as `change` says.
fn change(setup: &Setup, change: impl Fn(&mut TerminalEntry)) {
    let kept = setup.store.terminal_of("term1").unwrap().unwrap();
    let mut entry = kept.entry;
    change(&mut entry);
    let command = TerminalCommand::Change {
        id: kept.id,
        row_version: kept.row_version,
        entry,
    };
    setup
        .store
        .change_terminals(Some(keeper(setup)), command)
        .unwrap();
}

#[test]
fn what_changes_at_the_library_ends_the_connection_at_the_next_message() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    keep_terminal(&setup, "term1", &ways());
    let term1 = setup.store.by_login("term1").unwrap().unwrap().id;
    let staff = |command: ProfileCommand| {
        submit(
            &setup.store,
            WriteCommand::Staff(StaffCommand::Profile(command)),
        )
        .unwrap();
    };
    let password = |password: &str| {
        staff(ProfileCommand::SetPassword {
            staff: term1,
            password_hash: hash_password(password).unwrap(),
        });
    };
    let active = |active| {
        staff(ProfileCommand::SetActive {
            staff: term1,
            active,
        });
    };
    let during = |what: &dyn Fn()| {
        let steps = vec![
            Step::Say(LOGIN),
            Step::Say(STATUS),
            Step::Do(what),
            Step::Say(STATUS),
            Step::Say(STATUS),
        ];
        answers(&setup, steps)
    };
    let two = || vec!["94".to_owned(), "98".to_owned()];
    let four = || [two(), vec!["98".to_owned(), "98".to_owned()]].concat();

    // Nothing changed: the terminal goes on.
    assert_eq!(during(&|| {}), (four(), "answered"));
    // Another password; with the same one written again, the hash is another too.
    assert_eq!(during(&|| password("another")), (two(), "closed"));
    password("terminal-secret");
    assert_eq!(during(&|| active(false)), (two(), "closed"));
    active(true);
    assert_eq!(
        during(&|| change(&setup, |entry| entry.branch = setup.annex)),
        (two(), "closed")
    );
    assert_eq!(
        during(&|| change(&setup, |entry| entry.active = false)),
        (two(), "closed")
    );
    // Turned off, it does not sign in; another message then closes the connection.
    assert_eq!(during(&|| {}), (vec!["94".to_owned()], "closed"));
    change(&setup, |entry| entry.active = true);
    assert_eq!(
        during(&|| {
            let kept = setup.store.terminal_of("term1").unwrap().unwrap();
            let remove = TerminalCommand::Remove {
                id: kept.id,
                row_version: kept.row_version,
                name: kept.entry.name,
                staff: kept.entry.staff,
            };
            setup
                .store
                .change_terminals(Some(keeper(&setup)), remove)
                .unwrap();
        }),
        (two(), "closed")
    );
}

#[test]
fn a_terminal_out_of_the_register_does_not_sign_in_whatever_its_account_may_do() {
    let dir = tempfile::tempdir().unwrap();
    let setup = library(&dir);
    let steps = || vec![Step::Say(LOGIN), Step::Say(LOGIN)];
    let log = Arc::new(Mutex::new(Vec::new()));
    let refused = |setup: &Setup| {
        let mut line = Line {
            steps: steps().into_iter(),
            answered: Vec::new(),
        };
        serve(&mut line, None, &desk(setup, "2026-11-26T14:30:05", &log)).unwrap();
        String::from_utf8(line.answered).unwrap()
    };
    assert_eq!(refused(&setup).matches("940").count(), 2);
    keep_terminal(&setup, "term1", &ways());
    assert_eq!(refused(&setup).matches("941").count(), 2);
}
