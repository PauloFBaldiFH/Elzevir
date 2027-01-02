// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff profiles through the running server (docs/specs/operations/staff-profiles.md,
//! items 6 to 8), and the pages that check holds and fines (item 12).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod after_post;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Sends the request and reads the answer, going on to the page of an operation done.
fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let response = send(address, method, path, headers, body);
    if method != "POST" {
        return response;
    }
    after_post::shown(path, response, |page| {
        send(address, "GET", page, headers, "")
    })
}

/// Sends one request and reads its answer.
fn send(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn session_cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    line.split_once(": ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
        .to_owned()
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = session_cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &headers,
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_session"))
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn accounts(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("admin", Permission::StaffAccounts),
        ("cir", Permission::OperateDesk),
        ("caixa", Permission::OperateDesk),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                // `caixa` gets holds and fines too, as `add-staff --circulation` does.
                permissions: if login == "caixa" {
                    with_split_out([Permission::StaffInterface, permission].into())
                } else {
                    [Permission::StaffInterface, permission].into()
                },
            }),
        );
    }
    store.shutdown().unwrap();
}

fn post(address: SocketAddr, cookie: &str, body: &str) -> String {
    let page = request(address, "GET", "/equipe/admin/perfis", cookie, "");
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={}&{body}", csrf(&page));
    request(address, "POST", "/equipe/admin/perfis", &headers, &body)
}

/// The id of the profile whose form shows `name`.
fn profile_id(page: &str, name: &str) -> String {
    let form = page
        .split("<form ")
        .find(|form| form.contains(&format!("value=\"{name}\"")))
        .unwrap();
    form.split_once("name=\"profile\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// The id of account `login` in the accounts table.
fn staff_id(page: &str, login: &str) -> String {
    let row = page
        .split("<tr>")
        // The login links to the account's page, then to its History.
        .find(|row| row.contains(&format!(">{login}</a> <a ")))
        .unwrap();
    row.split_once("name=\"staff\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

#[test]
fn an_administrator_edits_profiles_and_open_sessions_follow() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    let (_server, address) = start(dir.path());
    let admin = sign_in(address, "admin");
    let desk = sign_in(address, "cir");

    // Item 8: the page is the administrators'.
    let page = request(address, "GET", "/equipe/admin/perfis", &desk, "");
    assert_status(&page, 403);
    let anonymous = request(address, "GET", "/equipe/admin/perfis", "", "");
    assert_status(&anonymous, 303);

    let saved = post(
        address,
        &admin,
        "action=save&profile=&name=Gestao&permission=staff_interface&permission=staff_accounts",
    );
    assert_status(&saved, 303);
    assert!(
        saved.contains("/equipe/admin/perfis?feito=salvo"),
        "{saved}"
    );
    let saved = post(
        address,
        &admin,
        "action=save&profile=&name=Fora&permission=operate_desk",
    );
    assert_status(&saved, 303);
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    assert_status(&page, 200);
    let (management, away) = (profile_id(&page, "Gestao"), profile_id(&page, "Fora"));
    let cir = staff_id(&page, "cir");
    let admin_id = staff_id(&page, "admin");

    // Edge cases 1 and 2, and a forged form.
    let taken = post(address, &admin, "action=save&profile=&name=GESTAO");
    assert_status(&taken, 409);
    let blank = post(address, &admin, "action=save&profile=&name=+++");
    assert_status(&blank, 422);
    let headers = format!("{admin}Content-Type: application/x-www-form-urlencoded\r\n");
    let forged = request(
        address,
        "POST",
        "/equipe/admin/perfis",
        &headers,
        "csrf=wrong&action=remove&profile=1",
    );
    assert_status(&forged, 403);
    let unknown = post(address, &admin, "action=save&name=X&permission=root");
    assert_status(&unknown, 400);

    // Item 7: the desk's open session gains staff accounts at once.
    let given = post(
        address,
        &admin,
        &format!("action=give&staff={cir}&profile={management}"),
    );
    assert_status(&given, 303);
    let page = request(address, "GET", "/equipe/admin/perfis", &desk, "");
    assert_status(&page, 200);

    // Item 6: with two administrators, one may leave; the last one may not.
    let left = post(
        address,
        &admin,
        &format!("action=give&staff={admin_id}&profile={away}"),
    );
    assert_status(&left, 303);
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    assert!(!page.starts_with("HTTP/1.0 200 "), "{page}");
    let last = post(
        address,
        &desk,
        &format!("action=give&staff={cir}&profile={away}"),
    );
    assert_status(&last, 409);

    // Item 5: a profile in use stays.
    let removed = post(
        address,
        &desk,
        &format!("action=remove&profile={management}"),
    );
    assert_status(&removed, 409);
}

#[test]
fn circulation_alone_takes_no_payment_and_places_no_hold() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    let (_server, address) = start(dir.path());
    for (login, refused) in [("cir", true), ("caixa", false)] {
        let cookie = sign_in(address, login);
        let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
        let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cookie, "");
        let body = format!("csrf={}&op=pay", csrf(&desk));
        for path in ["/equipe/leitores/1/conta", "/equipe/leitores/1/reservas"] {
            let answer = request(address, "POST", path, &headers, &body);
            assert_eq!(
                answer.starts_with("HTTP/1.0 403 "),
                refused,
                "{login} {path}: {answer}"
            );
        }
        // Edge case 7: the profiles page is not the desk's either.
        let page = request(address, "GET", "/equipe/admin/perfis", &cookie, "");
        assert_status(&page, 403);
    }
}

#[test]
fn an_account_is_created_disabled_and_given_a_password_on_the_page() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    let (_server, address) = start(dir.path());
    let admin = sign_in(address, "admin");
    let saved = post(
        address,
        &admin,
        "action=save&profile=&name=Balcao&permission=staff_interface&permission=operate_desk",
    );
    assert_status(&saved, 303);
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    let desk = profile_id(&page, "Balcao");

    // Item 13 and edge case 8.
    let spaced = post(
        address,
        &admin,
        &format!("action=open&login=eva+souza&password=synthetic-password&profile={desk}"),
    );
    assert_status(&spaced, 422);
    let short = post(
        address,
        &admin,
        &format!("action=open&login=eva&password=short&profile={desk}"),
    );
    assert_status(&short, 422);
    let created = post(
        address,
        &admin,
        &format!("action=open&login=eva&password=synthetic-password&profile={desk}"),
    );
    assert_status(&created, 303);
    assert!(created.contains("feito=aberta"), "{created}");
    let taken = post(
        address,
        &admin,
        &format!("action=open&login=eva&password=synthetic-password&profile={desk}"),
    );
    assert_status(&taken, 409);
    let eva_session = sign_in(address, "eva");
    let checkin = request(
        address,
        "GET",
        "/equipe/circulacao/devolucao",
        &eva_session,
        "",
    );
    assert_status(&checkin, 200);

    // Item 14: disabling ends her session and the login says why.
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    let eva = staff_id(&page, "eva");
    let disabled = post(address, &admin, &format!("action=disable&staff={eva}"));
    assert_status(&disabled, 303);
    let checkin = request(
        address,
        "GET",
        "/equipe/circulacao/devolucao",
        &eva_session,
        "",
    );
    assert_status(&checkin, 303);
    let login = request(address, "GET", "/equipe/login", "", "");
    let cookie = session_cookie(&login, "elzevir_login_csrf");
    let attempt = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "login=eva&password=synthetic-password&csrf={}",
            csrf(&login)
        ),
    );
    assert!(!attempt.starts_with("HTTP/1.0 303 "), "{attempt}");
    assert!(attempt.contains("This account is disabled"), "{attempt}");

    // Item 15: enabled again with a new password.
    let enabled = post(address, &admin, &format!("action=enable&staff={eva}"));
    assert_status(&enabled, 303);
    let set = post(
        address,
        &admin,
        &format!("action=password&staff={eva}&password=another-password"),
    );
    assert_status(&set, 303);
    let attempt = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "login=eva&password=synthetic-password&csrf={}",
            csrf(&login)
        ),
    );
    assert!(!attempt.starts_with("HTTP/1.0 303 "), "{attempt}");
}

/// Item 15b: an account without the permission of the accounts changes its own password; its
/// other sessions end, and guesses at the current one wait as sign-ins do.
#[test]
fn an_account_changes_its_own_password_and_its_other_sessions_end() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    let (_server, address) = start(dir.path());
    let own = "/equipe/minha-senha";
    let (here, elsewhere) = (sign_in(address, "cir"), sign_in(address, "cir"));
    let page = request(address, "GET", own, &here, "");
    assert_status(&page, 200);
    assert!(page.contains("href=\"/equipe/minha-senha\""), "{page}");
    let change = |now: &str, new: &str, again: &str| {
        let headers = format!("{here}Content-Type: application/x-www-form-urlencoded\r\n");
        let token = csrf(&page);
        let body = format!("csrf={token}&atual={now}&senha={new}&repetir={again}");
        request(address, "POST", own, &headers, &body)
    };
    let current = "synthetic-password";
    for (now, new, again, said) in [
        (
            current,
            "one-new-secret",
            "other-new-secret",
            "not the same",
        ),
        (current, current, current, "is the current one"),
        (current, "short", "short", "at least 8"),
        (
            "mistaken-guess",
            "one-new-secret",
            "one-new-secret",
            "is not right",
        ),
    ] {
        let refused = change(now, new, again);
        assert_status(&refused, 422);
        assert!(refused.contains(said), "{said}: {refused}");
    }
    let forged = request(
        address,
        "POST",
        own,
        &format!("{here}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf=forged&atual={current}&senha=one-new-secret&repetir=one-new-secret"),
    );
    assert_status(&forged, 403);
    assert_status(&request(address, "GET", own, &elsewhere, ""), 200);

    let changed = change(current, "one-new-secret", "one-new-secret");
    assert_status(&changed, 303);
    let shown = request(address, "GET", &format!("{own}?feito=1"), &here, "");
    assert_status(&shown, 200);
    assert!(shown.contains("Password changed"), "{shown}");
    // The other session is over, and the old password opens nothing.
    assert_status(&request(address, "GET", own, &elsewhere, ""), 303);
    // Who manages the accounts sees it in the history of the account.
    let admin = sign_in(address, "admin");
    let list = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    let history = format!(
        "/equipe/admin/perfis/contas/{}/historico",
        staff_id(&list, "cir")
    );
    let history = request(address, "GET", &history, &admin, "");
    assert!(history.contains("Own password changed"), "{history}");
    for guess in 0..4 {
        let refused = change(current, "another-new-secret", "another-new-secret");
        assert_status(&refused, 422);
        assert!(refused.contains("is not right"), "{guess}: {refused}");
    }
    change(current, "another-new-secret", "another-new-secret");
    let waiting = change("one-new-secret", "another-new-secret", "another-new-secret");
    assert_status(&waiting, 429);
    assert!(waiting.contains("was not checked"), "{waiting}");
}
mod report_branches;

/// Items 44 and 45: each box says what it allows, and the page points out what the update
/// gave to a profile until a person saves it.
#[test]
fn each_permission_explains_itself_and_the_page_asks_for_a_choice() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_profiles (id, name) VALUES (7, 'Balcao');
         INSERT INTO staff_profile_permissions VALUES
             (7, 'staff_interface'), (7, 'operate_desk'), (7, 'anonymize_patrons');
         -- The permission of a module shows only while the module is on.
         INSERT INTO module_settings VALUES ('offline', 1, 1), ('cash', 1, 1),
             ('course_reserves', 1, 1), ('interlibrary_loan', 1, 1),
             ('electronic_resources', 1, 1), ('recalls', 1, 1),
             ('bookings', 1, 1), ('sales', 1, 1), ('academic_deposits', 1, 1),
             ('rotation', 1, 1), ('article_copies', 1, 1), ('edi', 1, 1), ('home_delivery', 1, 1);",
    )
    .unwrap();
    drop(db);
    let (_server, address) = start(dir.path());
    let admin = sign_in(address, "admin");
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    assert_status(&page, 200);
    for permission in Permission::ALL {
        let name = permission.as_str();
        for form in ["7", "new"] {
            let id = format!("about-{form}-{name}");
            assert!(page.contains(&format!("aria-describedby=\"{id}\"")), "{id}");
            let (_, line) = page.split_once(&format!("id=\"{id}\">")).unwrap();
            let (line, _) = line.split_once("</p>").unwrap();
            // A key without a text shows as itself.
            assert!(!line.contains("staff-permission-about"), "{line}");
            assert!(line.len() > 20, "{id}: {line}");
        }
    }
    let asks = "Check who may do what cannot be undone";
    assert!(page.contains(asks), "{page}");
    assert!(page.contains("<a href=\"#profile-7\">Balcao</a>: Anonymize and delete patrons"));

    let kept = post(
        address,
        &admin,
        "action=save&profile=7&name=Balcao&permission=staff_interface\
         &permission=operate_desk&permission=anonymize_patrons",
    );
    assert_status(&kept, 303);
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    assert_status(&page, 200);
    assert!(!page.contains(asks), "{page}");
}

/// Items 25a and 48a: the choices of "Staff and access", from the page that saves them to
/// the profiles page that obeys them and the History that shows each sign-in.
#[test]
fn who_administers_the_system_is_guarded_and_sign_ins_are_kept_by_choice() {
    const CHOICES: &str = "/equipe/admin/escolhas";
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "sistema".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::StaffAccounts,
                Permission::System,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(dir.path());
    let system = sign_in(address, "sistema");
    let admin = sign_in(address, "admin");
    let page = request(address, "GET", "/equipe/admin/perfis", &admin, "");
    let (guarded, own) = (staff_id(&page, "sistema"), staff_id(&page, "admin"));
    let password = format!("action=password&staff={guarded}&password=another-password");
    let refused = post(address, &admin, &password);
    assert_status(&refused, 409);
    assert!(
        refused.contains("this account or profile has the &#34;System&#34; permission")
            || refused.contains("this account or profile has the \"System\" permission"),
        "{refused}"
    );
    let raised = post(
        address,
        &admin,
        "action=save&profile=&name=Tudo&permission=staff_interface&permission=system",
    );
    assert_status(&raised, 409);

    // Only who has the permission changes the group's choices.
    let choose = |cookie: &str, version: &str, choice: &str, value: &str| {
        let page = request(address, "GET", CHOICES, cookie, "");
        let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = format!(
            "csrf={}&row_version={version}&choice={choice}&action=save&value={value}",
            csrf(&page)
        );
        request(address, "POST", CHOICES, &headers, &body)
    };
    assert_status(&request(address, "GET", CHOICES, &admin, ""), 403);
    let history = format!("/equipe/admin/perfis/contas/{own}/historico");
    let before = request(address, "GET", &history, &system, "");
    assert_status(&before, 200);
    assert!(!before.contains("Signed in"), "{before}");
    let recorded = choose(&system, "1", "staff.accounts.record_sign_ins", "yes");
    assert_status(&recorded, 303);
    let off = choose(&system, "2", "staff.accounts.protect_system_accounts", "no");
    assert_status(&off, 303);
    sign_in(address, "admin");
    let after = request(address, "GET", &history, &system, "");
    assert!(after.contains("Signed in"), "{after}");
    // The library chose otherwise, and the same form works.
    assert_status(&post(address, &admin, &password), 303);
}
