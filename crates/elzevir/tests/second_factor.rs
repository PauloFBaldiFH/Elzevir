// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor of the staff through the running server
//! (docs/specs/operations/second-factor.md): the test is the phone. Every person is
//! fictional.
#![expect(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;

use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore, OptionName,
};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use running_server::{Server, between, header, request, start};

const PASSWORD: &str = "synthetic-password";
const LOGIN: &str = "/equipe/login";
const CODE: &str = "/equipe/login/codigo";
const OWN: &str = "/equipe/minha-entrada";
const OWN_CODE: &str = "/equipe/minha-entrada/codigo";

/// A library with somebody who keeps the accounts, `ana`, and `desk`, that uses the second
/// factor as `answer` says.
fn library(data: &Path, answer: &'static str) -> (Server, SocketAddr) {
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    for (login, permissions) in [
        ("ana", &[Permission::StaffAccounts, Permission::System][..]),
        ("desk", &[Permission::OperateDesk]),
    ] {
        let mut permissions: std::collections::BTreeSet<_> = permissions.iter().copied().collect();
        permissions.insert(Permission::StaffInterface);
        let create = StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions,
        };
        let sent = store.submit(WriteCommand::Staff(create));
        sent.unwrap().wait().unwrap();
    }
    let choice = ChoiceKey::SecondFactor;
    let save = CirculationSettingsCommand::Save {
        choice: Choice(choice),
        value: ChoiceValue::Option(OptionName(answer)),
        row_version: store.rows().unwrap().version(choice),
        reason: None,
    };
    let sent = store.submit_as(1, WriteCommand::CirculationSettings(save));
    sent.unwrap().wait().unwrap();
    drop(store);
    start(data)
}

#[track_caller]
fn status(answer: &str, expected: u16) {
    let start = format!("HTTP/1.0 {expected} ");
    assert!(answer.starts_with(&start), "{answer}");
}

/// A browser, which keeps each cookie it is given.
struct Browser {
    address: SocketAddr,
    cookies: Vec<(String, String)>,
}

impl Browser {
    const fn new(address: SocketAddr) -> Self {
        Self {
            address,
            cookies: Vec::new(),
        }
    }

    fn asks(&mut self, method: &str, path: &str, fields: &str) -> String {
        let cookies: Vec<_> = (self.cookies.iter())
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        let mut head = format!("Cookie: {}\r\n", cookies.join("; "));
        if method == "POST" {
            head += "Content-Type: application/x-www-form-urlencoded\r\n";
        }
        let answer = request(self.address, method, path, &head, fields);
        for line in answer.split("\r\n\r\n").next().unwrap().lines() {
            if let Some((name, cookie)) = line.split_once(": ")
                && name.eq_ignore_ascii_case("set-cookie")
            {
                let (name, value) = between(cookie, "", ';').split_once('=').unwrap();
                self.cookies.retain(|(kept, _)| kept != name);
                if !value.is_empty() {
                    self.cookies.push((name.to_owned(), value.to_owned()));
                }
            }
        }
        answer
    }

    fn get(&mut self, path: &str) -> String {
        self.asks("GET", path, "")
    }

    /// Sends `fields` to `path`, with the token of the page at `from`.
    fn sends(&mut self, from: &str, path: &str, fields: &str) -> String {
        let page = self.get(from);
        let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
        self.asks("POST", path, &format!("csrf={csrf}&{fields}"))
    }

    /// Types the login and the password.
    fn types(&mut self, login: &str) -> String {
        let fields = format!("login={login}&password={PASSWORD}");
        self.sends(LOGIN, LOGIN, &fields)
    }

    fn is_in(&mut self) -> bool {
        let page = self.get("/equipe/preferencias");
        page.starts_with("HTTP/1.0 200 ")
    }
}

/// The key that a page shows, read by the phone.
struct Phone(ring::hmac::Key);

impl Phone {
    fn reads(page: &str) -> Self {
        let letters = page.split_once("<svg class=\"key-square\"").unwrap().1;
        let letters = between(letters, "<code>", '<').replace(' ', "");
        let mut bytes = Vec::new();
        let (mut held, mut bits) = (0_u32, 0);
        for letter in letters.bytes() {
            let value = match letter {
                b'A'..=b'Z' => letter - b'A',
                b'2'..=b'7' => letter - b'2' + 26,
                other => panic!("no letter of a key: {other}"),
            };
            held = (held << 5) | u32::from(value);
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                bytes.push(u8::try_from((held >> bits) & 0xff).unwrap());
            }
        }
        assert_eq!(bytes.len(), 20);
        let algorithm = ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY;
        Self(ring::hmac::Key::new(algorithm, &bytes))
    }

    /// The code of `later` half minutes from now.
    fn shows(&self, later: i64) -> String {
        let step = Timestamp::now().as_second() / 30 + later;
        let digest = ring::hmac::sign(&self.0, &step.to_be_bytes());
        let digest = digest.as_ref();
        let at = usize::from(digest[19] & 0xf);
        let number = u32::from_be_bytes(digest[at..at + 4].try_into().unwrap()) & 0x7fff_ffff;
        format!("{:06}", number % 1_000_000)
    }

    /// A code that no clock near now shows.
    fn never_shows(&self) -> String {
        let near: Vec<_> = (-3..=3).map(|later| self.shows(later)).collect();
        let mut codes = (0..10).map(|digit| digit.to_string().repeat(6));
        codes.find(|code| !near.contains(code)).unwrap()
    }
}

/// The recovery codes that a page tells.
fn told(page: &str) -> Vec<String> {
    let list = page.split_once("class=\"recovery-codes\">").unwrap().1;
    let list = list.split_once("</ul>").unwrap().0;
    let codes: Vec<_> = (list.split("<code>").skip(1))
        .map(|rest| between(rest, "", '<').to_owned())
        .collect();
    assert_eq!(codes.len(), 10);
    codes
}

/// How often the History keeps something of `kind`.
fn logged(data: &Path, kind: &str) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let count = "SELECT count(*) FROM audit_log WHERE kind = ?1";
    db.query_row(count, [kind], |row| row.get(0)).unwrap()
}

#[test]
fn whoever_turns_it_on_enters_with_the_phone_or_a_recovery_code() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path(), "enabled");
    let mut desk = Browser::new(address);
    status(&desk.types("desk"), 303);
    assert!(desk.is_in());

    // An open session is not enough: the password is asked.
    let begin = |proof: &str| format!("action=comecar&proof={proof}");
    status(&desk.sends(OWN, OWN_CODE, &begin("another")), 401);
    let started = desk.sends(OWN, OWN_CODE, &begin(PASSWORD));
    assert_eq!(header(&started, "location"), Some(OWN_CODE));
    let page = desk.get(OWN_CODE);
    assert_eq!(header(&page, "cache-control"), Some("no-store"));
    let phone = Phone::reads(&page);
    // Nothing counts before the first code.
    let wrong = format!("action=ligar&code={}", phone.never_shows());
    status(&desk.sends(OWN_CODE, OWN_CODE, &wrong), 401);
    status(&Browser::new(address).types("desk"), 303);
    assert_eq!(logged(data.path(), "staff.second_factor_on"), 0);
    let right = format!("action=ligar&code={}", phone.shows(0));
    let done = desk.sends(OWN_CODE, OWN_CODE, &right);
    status(&done, 303);
    let codes = told(&desk.get(header(&done, "location").unwrap()));
    // They are told once.
    assert!(!desk.get(OWN).contains("recovery-codes"));

    // The password alone opens nothing.
    let mut other = Browser::new(address);
    let half = other.types("desk");
    assert_eq!(header(&half, "location"), Some(CODE));
    assert!(!other.is_in());
    let types = |code: &str| format!("code={code}");
    let refused = other.sends(CODE, CODE, &types(&phone.never_shows()));
    status(&refused, 401);
    assert!(!other.is_in());
    assert_eq!(logged(data.path(), "staff.sign_in_refused"), 1 + 1);
    // Another browser does not get to its page.
    status(&Browser::new(address).get(CODE), 401);
    let entered = other.sends(CODE, CODE, &types(&phone.shows(1)));
    status(&entered, 303);
    assert!(other.is_in());

    // The same code opens no other session, and a recovery code opens one.
    let mut third = Browser::new(address);
    third.types("desk");
    status(&third.sends(CODE, CODE, &types(&phone.shows(1))), 401);
    let with_plus = codes[0].to_lowercase().replace('-', "+");
    status(&third.sends(CODE, CODE, &types(&with_plus)), 303);
    assert!(third.is_in());
    let mut fourth = Browser::new(address);
    fourth.types("desk");
    status(&fourth.sends(CODE, CODE, &types(&codes[0])), 401);
    assert!(!fourth.is_in());

    // Turning it off takes a code too.
    let off = |code: &str| format!("action=desligar&proof={code}");
    status(&desk.sends(OWN, OWN_CODE, &off(PASSWORD)), 401);
    status(&desk.sends(OWN, OWN_CODE, &off(&codes[1])), 303);
    let mut fifth = Browser::new(address);
    fifth.types("desk");
    assert!(fifth.is_in());
}

#[test]
fn whoever_has_to_turns_it_on_to_enter_and_is_let_in_again_after_losing_it() {
    let data = tempfile::tempdir().unwrap();
    let (server, address) = library(data.path(), "enforced");
    let mut desk = Browser::new(address);
    let half = desk.types("desk");
    assert_eq!(header(&half, "location"), Some(CODE));
    assert!(!desk.is_in());
    let page = desk.get(CODE);
    let phone = Phone::reads(&page);
    let entered = desk.sends(CODE, CODE, &format!("code={}", phone.shows(0)));
    status(&entered, 200);
    assert_eq!(header(&entered, "cache-control"), Some("no-store"));
    let codes = told(&entered);
    assert!(desk.is_in());
    // It cannot be turned off, and the code is not spent by asking.
    let off = format!("action=desligar&proof={}", codes[0]);
    status(&desk.sends(OWN, OWN_CODE, &off), 409);
    assert!(desk.get(OWN).contains("10 "));

    // Who keeps the accounts takes it away, and the open sessions end.
    let mut ana = Browser::new(address);
    ana.types("ana");
    let page = ana.get(CODE);
    let code = format!("code={}", Phone::reads(&page).shows(0));
    status(&ana.sends(CODE, CODE, &code), 200);
    let account = "/equipe/admin/perfis/contas/2";
    assert!(ana.get(account).contains(&format!("{account}/codigo")));
    let own = ana.sends(account, "/equipe/admin/perfis/contas/1/codigo", "");
    status(&own, 409);
    status(&ana.sends(account, &format!("{account}/codigo"), ""), 303);
    assert!(!desk.is_in());
    // A new phone at the next sign-in.
    let mut again = Browser::new(address);
    again.types("desk");
    assert!(again.get(CODE).contains("key-square"));
    drop(server);

    // With nobody left to ask, the server does it.
    let removed = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["staff", "remove-second-factor", "--login", "ana"])
        .arg("--data-dir")
        .arg(data.path())
        .output()
        .unwrap();
    assert!(removed.status.success(), "{removed:?}");
    assert_eq!(logged(data.path(), "staff.second_factor_removed"), 2);
}

#[test]
fn without_the_key_of_the_installation_a_recovery_code_still_opens() {
    let data = tempfile::tempdir().unwrap();
    let (server, address) = library(data.path(), "enforced");
    let mut desk = Browser::new(address);
    desk.types("desk");
    let phone = Phone::reads(&desk.get(CODE));
    let entered = desk.sends(CODE, CODE, &format!("code={}", phone.shows(0)));
    let codes = told(&entered);
    drop(server);

    let key = data.path().join("second-factor.key");
    std::fs::remove_file(&key).unwrap();
    let (_server, address) = start(data.path());
    let mut desk = Browser::new(address);
    desk.types("desk");
    status(&desk.get(CODE), 503);
    let app = format!("code={}", phone.shows(1));
    status(&desk.sends(CODE, CODE, &app), 503);
    assert!(!desk.is_in());
    let recovery = format!("code={}", codes[9]);
    status(&desk.sends(CODE, CODE, &recovery), 303);
    assert!(desk.is_in());
}
