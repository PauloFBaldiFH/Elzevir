// SPDX-License-Identifier: GPL-3.0-or-later
//! A signed-in patron changing their own password, through the running server
//! (docs/specs/opac/patron-account.md, items 59 to 63), also when the staff set it (items 84 to
//! 90).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Cpf, Enrolment};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{header, request, start};

const OLD: &str = "leitura-antiga";
const NEW: &str = "leitura-nova-1";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const PAGE: &str = "/conta/senha/trocar";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A branch, a category and Ana, a fictitious patron with card 00012345 and an OPAC password.
fn library(data: &Path, config: &str) {
    std::fs::write(data.join("elzevir.toml"), config).unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: Some(Cpf::parse("529.982.247-25").unwrap()),
            date_of_birth: None,
            email: Some("ana@example.org".to_owned()),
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
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(OLD).unwrap()),
        }),
    );
    store.shutdown().unwrap();
}

fn status(response: &str) -> u16 {
    response
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap()
}

fn csrf(page: &str) -> String {
    running_server::between(page, "name=\"csrf\" value=\"", '"').to_owned()
}

/// The `Cookie:` line that sends back the cookie `name` the response set.
fn cookie(response: &str, name: &str) -> Option<String> {
    let line = response.lines().find(|line| {
        line.to_ascii_lowercase()
            .starts_with(&format!("set-cookie: {name}="))
    })?;
    let value = line.split_once(": ")?.1.split_once(';')?.0;
    Some(format!("Cookie: {value}\r\n"))
}

/// Signs in with `password`; the session's `Cookie:` line, or `None` when refused.
fn sign_in(address: SocketAddr, password: &str) -> Option<String> {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let form_cookie = cookie(&page, "elzevir_patron_csrf").unwrap();
    let answer = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("{form_cookie}{FORM}"),
        &format!("csrf={}&card=00012345&password={password}", csrf(&page)),
    );
    (status(&answer) == 303).then(|| cookie(&answer, "elzevir_patron").unwrap())
}

/// Sends the form with the session's own token.
fn change(address: SocketAddr, session: &str, current: &str, new: &str, again: &str) -> String {
    let page = request(address, "GET", PAGE, session, "");
    assert_eq!(status(&page), 200, "{page}");
    request(
        address,
        "POST",
        PAGE,
        &format!("{session}{FORM}"),
        &format!(
            "csrf={}&atual={current}&senha={new}&repetir={again}",
            csrf(&page)
        ),
    )
}

#[test]
fn a_signed_in_patron_changes_their_password_and_other_sessions_end() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let here = sign_in(address, OLD).unwrap();
    let elsewhere = sign_in(address, OLD).unwrap();

    // The account links to the page, which is never stored and starts on the current
    // password (item 60).
    let account = request(address, "GET", "/conta", &here, "");
    assert!(account.contains(&format!("href=\"{PAGE}\"")), "{account}");
    let page = request(address, "GET", PAGE, &here, "");
    assert_eq!(header(&page, "cache-control"), Some("no-store"), "{page}");
    assert!(
        page.contains("autocomplete=\"current-password\" autofocus"),
        "{page}"
    );

    // Each refusal says why, in Koha's order (item 61).
    for (current, new, again, reason) in [
        ("errada-123", NEW, NEW, "The current password is not right."),
        (
            OLD,
            NEW,
            "outra-senha",
            "The two passwords are not the same.",
        ),
        (
            OLD,
            "curta",
            "curta",
            "The password needs at least 8 characters.",
        ),
        (
            OLD,
            "00012345",
            "00012345",
            "cannot be the card number or the ID number",
        ),
        (
            OLD,
            "52998224725",
            "52998224725",
            "cannot be the card number or the ID number",
        ),
    ] {
        let refused = change(address, &here, current, new, again);
        assert_eq!(status(&refused), 422, "{refused}");
        assert!(refused.contains(reason), "{reason}: {refused}");
    }

    let done = change(address, &here, OLD, NEW, NEW);
    assert_eq!(status(&done), 200, "{done}");
    assert!(done.contains("Your password changed."), "{done}");

    // The refusals told nobody; the change told Ana once (account-messages.md, item 4).
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    // A sign-in is counted for the day, the branch and the category, and neither the count
    // nor the log says who (lgpd.md, item 33b).
    let counted: Vec<(i64, i64, i64)> = db
        .prepare("SELECT branch_id, category_id, sign_ins FROM opac_sign_ins")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(counted, [(1, 1, 2)]);
    let logged: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.count_sign_in'
              AND actor IS NULL AND command = '{\"rows\":1}'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 2);
    let told: String = db
        .query_row("SELECT group_concat(kind) FROM notices", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(told, "PASSWORD_CHANGE");

    // This session goes on; the other one ended (item 63).
    assert_eq!(status(&request(address, "GET", "/conta", &here, "")), 200);
    let ended = request(address, "GET", "/conta", &elsewhere, "");
    assert_eq!(header(&ended, "location"), Some("/conta/entrar"), "{ended}");
    assert!(sign_in(address, OLD).is_none());
    assert!(sign_in(address, NEW).is_some());

    // The log keeps the patron, not the hash (item 62).
    let (actor, logged): (Option<i64>, String) = db
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'patrons.change_own_password'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actor, None);
    assert!(!logged.contains("argon2"), "{logged}");
}

/// Signs in through the API with `password`: the `Authorization:` line of the token.
fn token(address: SocketAddr, password: &str) -> String {
    let issued = request(
        address,
        "POST",
        "/api/v1/patron/tokens",
        "Content-Type: application/json\r\n",
        &format!("{{\"card\":\"00012345\",\"password\":\"{password}\"}}"),
    );
    assert_eq!(status(&issued), 201, "{issued}");
    let token = running_server::between(&issued, "\"token\":\"", '"');
    format!("Authorization: Bearer {token}\r\n")
}

/// Item 63: whoever puts another password in place of the old one, the patron or the staff,
/// ends what the old one opened, on the site and in applications.
#[test]
fn another_password_ends_what_the_old_one_opened() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "pat".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::EditPatrons].into(),
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let site = |session: &str| status(&request(address, "GET", "/conta", session, ""));
    let api = |bearer: &str| {
        let account = "/api/v1/patron/account";
        status(&request(address, "GET", account, bearer, ""))
    };

    // The patron, at one place on the site.
    let (here, phone) = (sign_in(address, OLD).unwrap(), token(address, OLD));
    assert_eq!(api(&phone), 200);
    assert_eq!(status(&change(address, &here, OLD, NEW, NEW)), 200);
    assert_eq!((site(&here), api(&phone)), (200, 401));

    // The staff, who have no place of the patron's to keep, by setting one and by taking it.
    let (staff, csrf) = running_server::sign_in(address, "pat", "synthetic-password");
    for (form, now) in [
        (format!("csrf={csrf}&password={OLD}"), NEW),
        (format!("csrf={csrf}&remove=1"), OLD),
    ] {
        let (here, phone) = (sign_in(address, now).unwrap(), token(address, now));
        let set = request(
            address,
            "POST",
            "/equipe/leitores/1/senha",
            &format!("{staff}{FORM}"),
            &form,
        );
        assert_eq!(status(&set), 303, "{set}");
        assert_eq!((site(&here), api(&phone)), (303, 401), "{form}");
    }
}

#[test]
fn wrong_current_passwords_count_toward_the_sign_in_limit() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address, OLD).unwrap();
    for _ in 0..5 {
        let refused = change(address, &session, "errada-123", NEW, NEW);
        assert_eq!(status(&refused), 422, "{refused}");
    }
    // Locked: even the right current password is not checked (item 61).
    let locked = change(address, &session, OLD, NEW, NEW);
    assert_eq!(status(&locked), 429, "{locked}");
    assert!(locked.contains("Too many attempts"), "{locked}");
    assert!(sign_in(address, OLD).is_none(), "the card number is locked");
}

#[test]
fn without_a_session_or_its_token_nothing_changes() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let page = request(address, "GET", PAGE, "", "");
    assert_eq!(header(&page, "location"), Some("/conta/entrar"), "{page}");
    let session = sign_in(address, OLD).unwrap();
    let forged = request(
        address,
        "POST",
        PAGE,
        &format!("{session}{FORM}"),
        &format!("csrf=forged&atual={OLD}&senha={NEW}&repetir={NEW}"),
    );
    assert_eq!(status(&forged), 403, "{forged}");
    assert!(sign_in(address, OLD).is_some());
}

#[test]
fn off_there_is_no_link_and_no_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "[opac]\npassword_change = false\n");
    let (_server, address) = start(data.path());
    let session = sign_in(address, OLD).unwrap();
    let account = request(address, "GET", "/conta", &session, "");
    assert!(!account.contains(PAGE), "{account}");
    assert_eq!(status(&request(address, "GET", PAGE, &session, "")), 404);
}

/// The staff set Ana's password and the library asks for another one (item 84).
fn asks_for_another(data: &Path) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE patrons SET password_set_by_staff = 1;
             UPDATE circulation_settings SET change_staff_password = 1;",
        )
        .unwrap();
}

/// Items 85 to 87: every page of the account leads to the change, which refuses the password
/// the staff set, and the account opens after it, also in a library where patrons do not
/// change their passwords.
#[test]
fn a_password_the_staff_set_opens_only_the_change() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "[opac]\npassword_change = false\n");
    asks_for_another(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, OLD).unwrap();
    for closed in ["/conta", "/conta/privacidade", "/conta/historico"] {
        let led = request(address, "GET", closed, &session, "");
        assert_eq!(header(&led, "location"), Some(PAGE), "{closed}: {led}");
        assert_eq!(header(&led, "cache-control"), Some("no-store"), "{led}");
    }
    let page = request(address, "GET", PAGE, &session, "");
    assert!(page.contains("The library set this password"), "{page}");

    let same = change(address, &session, OLD, OLD, OLD);
    assert_eq!(status(&same), 422, "{same}");
    assert!(same.contains("The new password is the one you"), "{same}");
    assert!(same.contains("The library set this password"), "{same}");

    let done = change(address, &session, OLD, NEW, NEW);
    assert_eq!(status(&done), 200, "{done}");
    assert_eq!(
        status(&request(address, "GET", "/conta", &session, "")),
        200
    );
    // From here on the library's own choice holds again (item 59).
    assert_eq!(status(&request(address, "GET", PAGE, &session, "")), 404);
}

/// Item 88: the API says what is missing, and still answers who the patron is.
#[test]
fn the_api_waits_for_the_change_too() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    asks_for_another(data.path());
    let (_server, address) = start(data.path());
    let bearer = token(address, OLD);
    let loans = request(address, "GET", "/api/v1/patron/loans", &bearer, "");
    assert_eq!(status(&loans), 403, "{loans}");
    assert!(loans.contains("password_change_required"), "{loans}");
    let own = request(address, "GET", "/api/v1/patron/account", &bearer, "");
    assert_eq!(status(&own), 200, "{own}");
}

/// What the library saves wins over its file, at the next request
/// (docs/specs/operations/policy-choices.md, item 36).
#[test]
fn a_saved_choice_wins_over_the_file() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "[opac]\npassword_change = false\n");
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let choice = ChoiceKey::PasswordChange;
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(true),
            row_version,
            reason: None,
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, OLD).unwrap();
    assert!(request(address, "GET", "/conta", &session, "").contains(PAGE));
    assert_eq!(status(&request(address, "GET", PAGE, &session, "")), 200);
}
