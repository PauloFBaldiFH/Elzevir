// SPDX-License-Identifier: GPL-3.0-or-later
//! The policy choices page through the running server: value and source, impact preview,
//! save, stale refusal, undo, History and the refusal without permission
//! (docs/specs/operations/policy-choices.md, items 17 to 21; evolution roadmap item W1-8a).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

mod library_profile;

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

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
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

fn csrf(page: &str) -> String {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

fn cookie(response: &str, name: &str) -> String {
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

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let login_cookie = cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {login_cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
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
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", cookie(&signed, "elzevir_session"))
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(name);
        body.push('=');
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                body.push(char::from(byte));
            } else {
                write!(body, "%{byte:02X}").unwrap();
            }
        }
    }
    body
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &encoded(fields))
}

/// An administrator and an editor of news and pages, who has no administration.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        // Both parts of the choices, and no staff accounts.
        (
            "admin",
            [Permission::CirculationPolicy, Permission::MoneyPolicy].as_slice(),
        ),
        // The choices of the technical services, two of them about money.
        (
            "technical",
            &[Permission::CatalogPolicy, Permission::MoneyPolicy],
        ),
        ("editor", &[Permission::NewsAndPages]),
        // One part of the administration permission each (staff-profiles.md, item 43d).
        ("policy", &[Permission::CirculationPolicy]),
        ("money", &[Permission::MoneyPolicy]),
        ("privacy", &[Permission::PrivacyPolicy]),
        // The choices about staff accounts belong to who has the installation's permission.
        ("system", &[Permission::System]),
        // Who creates staff profiles and patron categories.
        (
            "people",
            &[Permission::StaffAccounts, Permission::EditPatrons],
        ),
        ("registrar", &[Permission::EditPatrons]),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions
                    .iter()
                    .copied()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(created, WriteOutput::StaffCreated(_)));
    }
    store.shutdown().unwrap();
}

const PAGE: &str = "/equipe/admin/escolhas";
const KEY: &str = "circulation.due_date.return_before_expiry";
const QUESTION: &str = "Should a due date stop at the end of the patron";

fn send(
    address: SocketAddr,
    session: &str,
    token: &str,
    version: &str,
    choice: (&str, &str, &str),
) -> String {
    let (action, value, undo) = choice;
    let mut fields = vec![
        ("csrf", token),
        ("row_version", version),
        ("choice", KEY),
        ("action", action),
        ("value", value),
    ];
    if !undo.is_empty() {
        fields.push(("undo", undo));
    }
    post(address, session, PAGE, &fields)
}

fn assert_says(page: &str, said: &[&str]) {
    for said in said {
        assert!(page.contains(said), "{said}: {page}");
    }
}

#[test]
fn the_choices_page_saves_previews_undoes_and_keeps_a_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");

    // Nothing saved: Koha's default, with its source, origin, channels and preview.
    let page = get(PAGE);
    assert_status(&page, 200);
    assert_says(
        &page,
        &[
            "<h1>Policy choices</h1>",
            "<h2>Loans and due dates</h2>",
            QUESTION,
            "In force: No, Koha",
            "The library saved no value.",
            "Koha preference ReturnBeforeExpiry",
            "at the desk, in the OPAC, in the API, at SIP2 terminals, in the periodic run",
            "If you save yes now: 0 open loans of 0 patrons",
            "href=\"/equipe/admin/escolhas/historico\"",
            "name=\"row_version\" value=\"1\"",
        ],
    );
    assert!(!page.contains("Use the default"), "{page}");
    assert!(!page.contains("Last change"), "{page}");
    let token = csrf(&page);

    // Administration lists the page.
    assert!(get("/equipe/admin").contains("href=\"/equipe/admin/escolhas\""));

    // Save yes at the version read.
    let saved = send(address, &admin, &token, "1", ("save", "yes", ""));
    assert_status(&saved, 303);
    assert!(
        saved.contains("location: /equipe/admin/escolhas?feito=salvo"),
        "{saved}"
    );
    let page = get(&format!("{PAGE}?feito=salvo"));
    assert_says(
        &page,
        &[
            "Choice saved.",
            "In force: Yes, saved by the library (version 2 of the choices).",
            "If you save no now: 0 open loans of 0 patrons",
            "Use the default",
            "admin, from nothing saved (the file or Koha",
            "to Yes.",
            "name=\"undo\" value=\"reset:\"",
        ],
    );

    // A second screen still at version 1 is refused and sees what is stored.
    let stale = send(address, &admin, &token, "1", ("save", "no", ""));
    assert_status(&stale, 422);
    assert_says(
        &stale,
        &[
            "Someone saved the choices after you opened this page",
            "In force: Yes",
        ],
    );

    // Undo: the value it replaced was none, so the column empties again.
    let undone = send(address, &admin, &token, "2", ("save", "yes", "reset:"));
    assert_status(&undone, 303);
    assert!(undone.contains("feito=padrao"), "{undone}");
    let page = get(PAGE);
    assert_says(
        &page,
        &["In force: No, Koha", "name=\"undo\" value=\"save:yes\""],
    );
    assert!(!page.contains(">Use the default<"), "{page}");

    // The History names each change and its value, newest first.
    let history = get("/equipe/admin/escolhas/historico");
    assert_status(&history, 200);
    assert_says(
        &history,
        &[
            "Policy choices",
            "2 entries",
            "Choice back to the default: Should a due date stop",
            "Choice saved: Should a due date stop",
            "Back to the policy choices",
        ],
    );
    let newest = history.find("Choice back to the default").unwrap();
    let oldest = history.find("Choice saved:").unwrap();
    assert!(newest < oldest, "{history}");

    drop(server);
}

#[test]
fn the_choices_page_refuses_bad_forms_and_staff_without_administration() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let token = csrf(&get(PAGE));
    // Unknown choice, missing value, wrong token.
    let unknown = post(
        address,
        &admin,
        PAGE,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("choice", "circulation.due_date"),
            ("action", "save"),
            ("value", "yes"),
        ],
    );
    assert_status(&unknown, 400);
    assert_status(
        &send(address, &admin, &token, "1", ("save", "maybe", "")),
        400,
    );
    assert_status(
        &send(address, &admin, "forged", "1", ("save", "yes", "")),
        403,
    );

    // Without either policy permission: the refusal page that names them, not a dead link.
    let editor = sign_in(address, "editor");
    for path in [PAGE, "/equipe/admin/escolhas/historico"] {
        let refused = request(
            address,
            "GET",
            path,
            &format!("{editor}Accept: text/html\r\n"),
            "",
        );
        assert_status(&refused, 403);
        assert!(
            refused.contains("The account editor does not have the permission")
                && refused.contains("“Money and patron blocks: fines, fees, suspensions, debt limits and exception reasons”"),
            "{path}: {refused}"
        );
    }
    assert_status(
        &send(
            address,
            &editor,
            &csrf(&get(PAGE)),
            "3",
            ("save", "yes", ""),
        ),
        403,
    );
    drop(server);
}

/// Whoever may change some of the choices sees them all; each is changed only with the
/// permission the registry names for it, and the reasons for a desk exception go with the
/// block matrix (staff-profiles.md, item 43d).
#[test]
fn each_choice_is_changed_with_its_own_permission() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    for (login, own, other, holder, reasons) in [
        ("policy", KEY, HOLD_LIMIT, "“Money and patron blocks: ", 403),
        ("money", HOLD_LIMIT, KEY, "“Circulation policy: ", 200),
        ("privacy", SERVICE_IDLE, KEY, "“Circulation policy: ", 403),
        ("policy", KEY, SERVICE_IDLE, "“Privacy policy: ", 403),
    ] {
        let cookie = sign_in(address, login);
        let page = request(address, "GET", PAGE, &cookie, "");
        assert_status(&page, 200);
        // The other's choice shows its value and who may change it, with no button.
        let form = |key: &str| {
            page.split_once(&format!("name=\"choice\" value=\"{key}\""))
                .unwrap()
                .1
                .split_once("</form>")
                .unwrap()
                .0
        };
        assert!(form(own).contains("value=\"save\""), "{}", form(own));
        let locked = form(other);
        assert!(
            locked.contains("<fieldset disabled ")
                && locked.contains("In force: ")
                && locked.contains(&format!("Only an account with the {holder}"))
                && !locked.contains("<button")
                && !locked.contains("<textarea"),
            "{locked}"
        );
        let reset = |key: &str| {
            post(
                address,
                &cookie,
                PAGE,
                &[
                    ("csrf", &csrf(&page)),
                    ("row_version", "1"),
                    ("choice", key),
                    ("action", "reset"),
                    ("reason", "board decision"),
                ],
            )
        };
        assert_status(&reset(other), 403);
        // Its own is refused only for the version another account's change left behind.
        let own = reset(own);
        assert!(!own.starts_with("HTTP/1.0 403 "), "{own}");
        let path = "/equipe/admin/escolhas/motivos";
        assert_eq!(page.contains(path), reasons == 200, "{page}");
        assert_status(&request(address, "GET", path, &cookie, ""), reasons);
        assert_status(
            &request(address, "GET", "/equipe/admin/escolhas/matriz", &cookie, ""),
            200,
        );
    }
    drop(server);
}

const HOLD_LIMIT: &str = "circulation.debt.hold_debt_limit";

/// A money choice: the amount or "No limit", a preview of the typed amount that saves
/// nothing, the mandatory reason, the amount refusals that keep what was typed, the
/// reason in the last change and in the History (policy-choices.md, item 23).
#[test]
fn a_money_choice_previews_the_amount_typed_and_needs_a_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "<h2>Debt and fines</h2>",
            "Above what debt can a patron not place holds in the OPAC and the API?",
            "In force: 5.00, Koha",
            "What is the most a patron may owe in overdue fines at one time?",
            "In force: No limit, Koha",
            "Koha preference maxoutstanding",
            "Koha preference MaxFine",
            "Reason for the change",
            "name=\"amount\"",
            "value=\"preview\"",
        ],
    );
    let token = csrf(&page);
    let form = |action: &str, value: &str, amount: &str, reason: &str| {
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", "1"),
                ("choice", HOLD_LIMIT),
                ("action", action),
                ("value", value),
                ("amount", amount),
                ("reason", reason),
            ],
        )
    };

    // A preview of the amount typed saves nothing and keeps what was typed.
    let previewed = form("preview", "limit", "7,50", "board decision");
    assert_status(&previewed, 200);
    assert_says(
        &previewed,
        &[
            "Patrons who owe more than the limit: 0 now, 0 with 7.50.",
            "value=\"7,50\"",
            ">board decision</textarea>",
            "name=\"row_version\" value=\"1\"",
        ],
    );

    // Refusals keep the amount and the reason typed.
    let no_reason = form("save", "limit", "7,50", "  ");
    assert_status(&no_reason, 422);
    assert_says(&no_reason, &["say why in", "value=\"7,50\""]);
    for amount in ["abc", "-1", "1,234"] {
        let wrong = form("save", "limit", amount, "board decision");
        assert_status(&wrong, 422);
        assert_says(
            &wrong,
            &[
                "type an amount of zero or more",
                ">board decision</textarea>",
            ],
        );
    }

    let saved = form("save", "limit", "7,50", "board decision");
    assert_status(&saved, 303);
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "In force: 7.50, saved by the library (version 2 of the choices).",
            "to 7.50. Reason: board decision",
            "name=\"undo\" value=\"reset:\"",
        ],
    );

    // The undo of a money choice needs a reason too.
    let undo = |reason: &str| {
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", "2"),
                ("choice", HOLD_LIMIT),
                ("undo", "reset:"),
                ("reason", reason),
            ],
        )
    };
    assert_status(&undo(""), 422);
    assert_status(&undo("trial over"), 303);
    assert_says(&get(PAGE), &["In force: 5.00, Koha"]);

    let history = get("/equipe/admin/escolhas/historico");
    assert_says(
        &history,
        &[
            "Choice saved: Above what debt can a patron not place holds in the OPAC and the API? 7.50 Reason: board decision",
            "Reason: trial over",
        ],
    );
    drop(server);
}

/// A branch and a patron category with names, for the exceptions.
fn named_levels(data: &Path) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (7, 'Infantil');
             INSERT INTO patron_categories (id, name, enrolment_months)
             VALUES (7, 'Professor', 12);",
        )
        .unwrap();
}

/// The value of the level called `name` in the form of the exceptions.
fn level_code(page: &str, name: &str) -> String {
    let before = page.split_once(&format!("\">{name}</option>")).unwrap().0;
    before.rsplit_once("value=\"").unwrap().1.to_owned()
}

/// The exceptions of the checkout debt limit on the screen: previewed, saved for a category
/// and a branch, refused without a level, a reason or the version read, removed, and kept in
/// the History (policy-choices.md, items 109 to 113).
#[test]
fn a_choice_has_exceptions_for_a_branch_and_a_category() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    named_levels(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let page = get(PAGE);
    assert_says(
        &page,
        &["No exceptions: the choice above", "Patron categories"],
    );
    let (branch, category) = (
        level_code(&page, "Infantil"),
        level_code(&page, "Professor"),
    );
    let token = csrf(&page);
    let form = |version: &str, fields: &[(&str, &str)]| {
        let mut all = vec![
            ("csrf", token.as_str()),
            ("row_version", version),
            ("choice", "circulation.debt.checkout_debt_limit"),
            ("value", "limit"),
        ];
        all.extend_from_slice(fields);
        post(address, &admin, "/equipe/admin/escolhas/excecao", &all)
    };
    let why = ("reason", "board decision");

    let previewed = form(
        "1",
        &[
            ("action", "preview"),
            ("level", &category),
            ("amount", "50,00"),
            why,
        ],
    );
    assert_status(&previewed, 200);
    assert_says(
        &previewed,
        &[
            "Patron category Professor: Patrons who owe more than the limit: 0 now, 0 with 50.00.",
            &format!("value=\"{category}\" selected"),
            "value=\"50,00\"",
            "No exceptions: the choice above",
        ],
    );
    for (fields, said) in [
        (
            [("level", ""), ("amount", "50,00"), why],
            "Choose the branch",
        ),
        (
            [("level", &*category), ("amount", "abc"), why],
            "type an amount of zero or more",
        ),
        (
            [("level", &*category), ("amount", "50,00"), ("reason", " ")],
            "say why in",
        ),
        (
            [("level", "c999"), ("amount", "50,00"), why],
            "is no longer there",
        ),
    ] {
        let refused = form("1", &fields);
        assert_status(&refused, 422);
        assert_says(&refused, &[said]);
    }

    let saved = form("1", &[("level", &category), ("amount", "50,00"), why]);
    assert_status(&saved, 303);
    let stale = form("1", &[("level", &branch), ("amount", "0"), why]);
    assert_status(&stale, 422);
    assert_status(&form("2", &[("level", &branch), ("amount", "0"), why]), 303);
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "<th scope=\"row\">Branch Infantil</th><td>0.00</td>",
            "<th scope=\"row\">Patron category Professor</th><td>50.00</td>",
            "aria-label=\"Remove the exception: Branch Infantil\"",
        ],
    );
    assert_status(&form("3", &[("remove", &branch), why]), 303);
    assert!(!get(PAGE).contains("Remove the exception: Branch Infantil"));
    let gone = form("4", &[("remove", &branch), why]);
    assert_status(&gone, 422);
    assert_says(&gone, &["is no longer there"]);

    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &[
            "Exception saved. Patron category Professor: ",
            "Exception removed. Branch Infantil: ",
            "Reason: board decision",
        ],
    );
    drop(server);
}

/// The privacy permission alone changes no choice of circulation, nor its exceptions.
#[test]
fn an_exception_needs_the_permission_of_its_choice() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    named_levels(data.path());
    let (server, address) = start(data.path());
    let other = sign_in(address, "privacy");
    let page = request(address, "GET", PAGE, &other, "");
    let refused = post(
        address,
        &other,
        "/equipe/admin/escolhas/excecao",
        &[
            ("csrf", &csrf(&page)),
            ("row_version", "1"),
            ("choice", "circulation.debt.checkout_debt_limit"),
            ("level", "c7"),
            ("value", "no_limit"),
            ("reason", "board decision"),
        ],
    );
    assert_status(&refused, 403);
    drop(server);
}

/// The checkout and renewal debt limits on the screen: their questions with Koha's
/// values and preferences, and a limit of 0.00, which differs from "No limit", saved with
/// its reason (policy-choices.md, item 23).
#[test]
fn the_checkout_and_renewal_limits_show_and_keep_a_limit_of_zero() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let page = request(address, "GET", PAGE, &admin, "");
    assert_says(
        &page,
        &[
            "Above what debt can a patron not borrow?",
            "In force: 5.00, Koha",
            "Koha preference noissuescharge",
            "Above what balance can a patron not renew?",
            "In force: 100.00, Koha",
            "Koha preference FineNoRenewals",
        ],
    );
    let token = csrf(&page);
    let saved = post(
        address,
        &admin,
        PAGE,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("choice", "circulation.debt.checkout_debt_limit"),
            ("action", "save"),
            ("value", "limit"),
            ("amount", "0,00"),
            ("reason", "no borrowing with any debt"),
        ],
    );
    assert_status(&saved, 303);
    assert_says(
        &request(address, "GET", PAGE, &admin, ""),
        &[
            "In force: 0.00, saved by the library (version 2 of the choices).",
            "Reason: no borrowing with any debt",
        ],
    );
    drop(server);
}

const REASONS: &str = "/equipe/admin/escolhas/motivos";

/// The register of desk exception reasons: reached from the choices page, adds, refuses a
/// name in use with its next step, retires, keeps its changes in the choices' History, and
/// refuses staff without administration (docs/specs/circulation/desk-exceptions.md, items
/// 4 to 7).
#[test]
fn the_exception_reasons_page_keeps_the_register_and_its_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    assert!(get(PAGE).contains(&format!("href=\"{REASONS}\"")));
    let empty = get(REASONS);
    assert_status(&empty, 200);
    assert_says(
        &empty,
        &[
            "Reasons for a desk exception",
            "The library keeps no reasons yet",
            "href=\"/equipe/admin/escolhas\"",
            "href=\"/equipe/admin/escolhas/historico\"",
        ],
    );
    let token = csrf(&empty);
    let added = post(
        address,
        &admin,
        REASONS,
        &[("csrf", &token), ("name", " Course reading ")],
    );
    assert_status(&added, 200);
    assert_says(
        &added,
        &[
            "Reason &#34;Course reading&#34; saved.",
            "1 reason offered at the desk",
            "value=\"Course reading\"",
        ],
    );
    let in_use = post(
        address,
        &admin,
        REASONS,
        &[("csrf", &token), ("name", "COURSE reading")],
    );
    assert_status(&in_use, 422);
    assert_says(
        &in_use,
        &["&#34;COURSE reading&#34; is already a reason the desk offers"],
    );
    let retired = post(
        address,
        &admin,
        REASONS,
        &[
            ("csrf", &token),
            ("id", "1"),
            ("name", "Course reading"),
            ("retire", "1"),
        ],
    );
    assert_status(&retired, 200);
    assert_says(
        &retired,
        &[
            "Reason &#34;Course reading&#34; retired",
            "The library keeps no reasons yet",
        ],
    );
    let history = get("/equipe/admin/escolhas/historico");
    assert_says(
        &history,
        &[
            "Desk exception reason added: Course reading",
            "Desk exception reason retired: Course reading",
        ],
    );
    assert_status(
        &post(
            address,
            &admin,
            REASONS,
            &[("csrf", "forged"), ("name", "Other")],
        ),
        403,
    );

    let editor = sign_in(address, "editor");
    let refused = request(
        address,
        "GET",
        REASONS,
        &format!("{editor}Accept: text/html\r\n"),
        "",
    );
    assert_status(&refused, 403);
    assert!(
        refused.contains(
            "“Money and patron blocks: fines, fees, suspensions, debt limits and exception reasons”"
        ),
        "{refused}"
    );
    drop(server);
}

const OVERDUES: &str = "circulation.desk_blocks.overdues_block_renewing";

/// A choice from a list: one radio button per word with Koha's in force, the preview of
/// the word picked, a word outside the list refused, and the reason in the History
/// (policy-choices.md, item 24).
#[test]
fn a_choice_from_a_list_offers_its_words_and_refuses_any_other() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "When a patron has overdue loans, which renewals are refused?",
            "In force: None: overdue loans do not stop a renewal, Koha",
            "Koha preference OverduesBlockRenewing",
            "name=\"value\" value=\"allow\"",
            "name=\"value\" value=\"block\"",
            "name=\"value\" value=\"blockitem\"",
        ],
    );
    let token = csrf(&page);
    let form = |action: &str, value: &str, reason: &str| {
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", "1"),
                ("choice", OVERDUES),
                ("action", action),
                ("value", value),
                ("reason", reason),
            ],
        )
    };
    let previewed = form("preview", "block", "board decision");
    assert_status(&previewed, 200);
    assert_says(
        &previewed,
        &[
            "Open loans whose renewal the overdues refuse: 0 now, 0 with",
            ">board decision</textarea>",
        ],
    );
    // A word outside the list is a forged form, like "maybe" for a yes or no choice.
    assert_status(&form("save", "sometimes", "board decision"), 400);
    assert_status(&form("save", "blockitem", ""), 422);
    assert_status(&form("save", "blockitem", "board decision"), 303);
    assert_says(
        &get(PAGE),
        &["In force: Only the renewal of the overdue loan itself, saved by the library"],
    );
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &["Only the renewal of the overdue loan itself Reason: board decision"],
    );
    drop(server);
}

/// The group "Acquisitions": the file's value shows its source, a preview counts what the
/// change reaches, what changes the sums of the funds needs its reason, an address that is
/// not one is refused, and an empty address saved is the library's own
/// (policy-choices.md, item 129).
#[test]
fn the_acquisitions_group_starts_from_the_file_and_is_changed_on_the_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[acquisitions]\ncreate_items = \"receiving\"\norders_from = \"compras@example.org\"\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let admin = sign_in(address, "technical");
    let get = || request(address, "GET", PAGE, &admin, "");
    let page = get();
    assert_says(
        &page,
        &[
            "When are the Items of an order created?",
            "In force: On receiving, from elzevir.toml ([acquisitions] create_items)",
            "Do funds add up prices with tax?",
        ],
    );
    let token = csrf(&page);
    let form = |choice: &str, version: &str, action: &str, value: &str, reason: &str| {
        // The addresses are typed in their own field.
        let (value, amount) = if choice.starts_with("orders_") {
            ("text", value)
        } else {
            (value, "")
        };
        let choice = format!("technical.acquisitions.{choice}");
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", version),
                ("choice", &choice),
                ("action", action),
                ("value", value),
                ("amount", amount),
                ("reason", reason),
            ],
        )
    };
    let previewed = form("create_items", "1", "preview", "cataloguing", "");
    assert_status(&previewed, 200);
    assert_says(&previewed, &["No open basket leaves this to the library."]);
    let previewed = form("price_rounding", "1", "preview", "nearest_cent", "");
    assert_says(&previewed, &["No budget in use has funds."]);
    assert_status(
        &form("price_rounding", "1", "save", "nearest_cent", ""),
        422,
    );
    assert_status(
        &form(
            "price_rounding",
            "1",
            "save",
            "nearest_cent",
            "accounting asked",
        ),
        303,
    );
    assert_status(&form("create_items", "2", "save", "cataloguing", ""), 303);
    let refused = form("orders_from", "3", "save", "no address", "");
    assert_status(&refused, 422);
    assert_says(&refused, &["type one e-mail address"]);
    assert_status(&form("orders_from", "3", "save", "", ""), 303);
    assert_says(
        &get(),
        &[
            "In force: On cataloging, saved by the library",
            "In force: To the nearest cent, saved by the library",
        ],
    );
    drop(server);
}

/// Saves or previews `choice` as `admin`, with the token and the version `page` shows.
fn decide(address: SocketAddr, admin: &str, token: &str, fields: [&str; 5]) -> String {
    let [choice, version, action, typed, reason] = fields;
    // A number and a text are typed in their own field.
    let (value, amount) = if choice.ends_with("_count") {
        ("number", typed)
    } else if choice.ends_with("_text") || choice.ends_with("claims_from") {
        ("text", typed)
    } else {
        (typed, "")
    };
    post(
        address,
        admin,
        PAGE,
        &[
            ("csrf", token),
            ("row_version", version),
            ("choice", choice),
            ("action", action),
            ("value", value),
            ("amount", amount),
            ("reason", reason),
        ],
    )
}

/// The choices about serials start from the server's file, refuse a count the record pages
/// cannot show and an address that is none, and are saved on the page (policy-choices.md,
/// item 101).
#[test]
fn the_serials_group_starts_from_the_file_and_is_changed_on_the_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nstaff_issue_count = 5\nrouting_adds_holds = true\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let admin = sign_in(address, "technical");
    let page = request(address, "GET", PAGE, &admin, "");
    assert_says(
        &page,
        &[
            "Are routing lists used?",
            "In force: 5, from elzevir.toml ([serials] staff_issue_count)",
            "How many of the latest issues does the OPAC record show?",
        ],
    );
    let token = csrf(&page);
    let decide = |fields| decide(address, &admin, &token, fields);
    let previewed = decide(["technical.serials.routing_lists", "1", "preview", "no", ""]);
    assert_status(&previewed, 200);
    assert_says(&previewed, &["No subscription has a routing list."]);
    for count in ["0", "101"] {
        let refused = decide(["technical.serials.opac_issue_count", "1", "save", count, ""]);
        assert_status(&refused, 422);
        assert_says(&refused, &["type a whole number from 1 to 100, such as 3."]);
    }
    let refused = decide(["technical.serials.claims_from", "1", "save", "nobody", ""]);
    assert_status(&refused, 422);
    assert_says(&refused, &["type one e-mail address"]);
    assert_status(
        &decide(["technical.serials.opac_issue_count", "1", "save", "100", ""]),
        303,
    );
    assert_status(
        &decide(["technical.serials.staff_issue_count", "2", "save", "7", ""]),
        303,
    );
    assert_says(
        &request(address, "GET", PAGE, &admin, ""),
        &[
            "In force: 100, saved by the library",
            "In force: 7, saved by the library",
        ],
    );
    drop(server);
}

/// The choices about the printed order start as Koha prints it, take a text in several lines
/// and refuse one past the limit (policy-choices.md, item 132).
#[test]
fn the_printing_group_is_changed_on_the_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "technical");
    let page = request(address, "GET", PAGE, &admin, "");
    assert_says(
        &page,
        &[
            "Which columns does the printed order of a basket group have?",
            "In force: Those, with the discount, the tax rate and the total without tax, Koha&#39;s default",
        ],
    );
    let token = csrf(&page);
    let decide = |fields| decide(address, &admin, &token, fields);
    let long = "a".repeat(2_001);
    let refused = decide(["technical.printing.order_text", "1", "save", &long, ""]);
    assert_status(&refused, 422);
    assert_says(&refused, &["type at most 2,000 characters"]);
    let text = "Quote the order number.\r\nSend the invoice with the books.";
    assert_status(
        &decide(["technical.printing.order_text", "1", "save", text, ""]),
        303,
    );
    assert_status(
        &decide(["technical.printing.order_columns", "2", "save", "plain", ""]),
        303,
    );
    let page = request(address, "GET", PAGE, &admin, "");
    assert_says(
        &page,
        &[
            "Quote the order number.\nSend the invoice with the books.</textarea>",
            "In force: Title, ISBN, copies, price and total, saved by the library",
        ],
    );
    drop(server);
}

const CONFIGURATION: &str = "/equipe/admin/configuracao";

/// The page shows each choice and each key of the file with its value and source, finds them
/// by the task, and tells of a secret only that it is there
/// (docs/specs/operations/library-configuration.md, items 1 to 8).
#[test]
fn the_configuration_page_shows_choices_and_file_and_never_a_secret() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nstaff_issue_count = 5\n\
         [search]\ncomplete_words = false\n\
         [covers]\nsources = []\ncontact = \"covers@example.org\"\n\
         [ai]\nenabled = false\nprovider = \"example\"\nprotocol = \"openai\"\n\
         endpoint = \"https://hush:hush@ai.example.org/v1?key=hush\"\ncredential = \"HUSH_KEY\"\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |query: &str| {
        let page = request(
            address,
            "GET",
            &format!("{CONFIGURATION}{query}"),
            &admin,
            "",
        );
        assert_status(&page, 200);
        page
    };
    let page = get("");
    assert_says(
        &page,
        &[
            "In force: 5, from elzevir.toml ([serials] staff_issue_count)",
            "No, from the server&#39;s file",
            "covers@example.org, from the server&#39;s file",
            "https://ai.example.org/v1, from the server&#39;s file",
            "30, Elzevir&#39;s default",
            "Not configured",
        ],
    );
    // A period of erasure that nobody set is said as what it does (lgpd.md, item 12a).
    assert_eq!(page.matches("Blank: kept forever").count(), 4, "{page}");
    assert!(!page.to_lowercase().contains("hush"), "{page}");
    // A key that is a choice shows once, in the choice.
    assert!(!page.contains("serials.staff_issue_count</code>"), "{page}");
    // By the task: the rules, the page of choices and the choices themselves.
    let fines = get("?busca=fine");
    assert_says(
        &fines,
        &[
            "href=\"/equipe/admin/regras\"",
            "href=\"/equipe/admin/escolhas\"",
        ],
    );
    assert!(!fines.contains("search.complete_words"), "{fines}");
    // By the name of the key, also when the key is a choice.
    assert_says(
        &get("?busca=staff_issue_count"),
        &["technical-serials-staff_issue_count"],
    );
    assert_says(&get("?busca=complete_words"), &["search.complete_words"]);
    assert_says(&get("?busca=xyzzy"), &["Nothing found for"]);
    drop(server);
}

const SERVICE_IDLE: &str = "circulation.service.service_idle";

/// A choice Koha does not have: the screen calls its default Elzevir's own and says why
/// there is no Koha preference, the preview tells which services it reaches, saving asks for
/// no reason, and the undo takes it back (policy-choices.md, item 32).
#[test]
fn the_service_time_is_elzevirs_own_choice() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cookie = sign_in(address, "privacy");
    let get = |path: &str| request(address, "GET", path, &cookie, "");
    let page = get(PAGE);
    let own = |page: &str| {
        page.split_once(&format!("name=\"choice\" value=\"{SERVICE_IDLE}\""))
            .unwrap()
            .1
            .split_once("</form>")
            .unwrap()
            .0
            .to_owned()
    };
    assert_says(
        &own(&page),
        &[
            "value=\"minutes_15\" checked",
            "value=\"minutes_60\"",
            "In force: 15 minutes, Elzevir",
            "Koha has no preference for this",
        ],
    );
    assert!(!own(&page).contains("Koha&#39;s default"), "{}", own(&page));
    let send = |version: &str, fields: &[(&str, &str)]| {
        let token = csrf(&page);
        let mut all = vec![
            ("csrf", token.as_str()),
            ("row_version", version),
            ("choice", SERVICE_IDLE),
        ];
        all.extend_from_slice(fields);
        post(address, &cookie, PAGE, &all)
    };
    let previewed = send("1", &[("action", "preview"), ("value", "minutes_5")]);
    assert_status(&previewed, 200);
    assert_says(
        &own(&previewed),
        &[
            "With 5 minutes: applies from the next record opened",
            "In force: 15 minutes",
        ],
    );
    // No time outside the list: a service that never ends is not offered.
    for value in ["minutes_0", "minutes_600", ""] {
        assert_status(&send("1", &[("action", "save"), ("value", value)]), 400);
    }
    assert_status(
        &send("1", &[("action", "save"), ("value", "minutes_5")]),
        303,
    );
    assert_says(
        &own(&get(PAGE)),
        &[
            "In force: 5 minutes, saved by the library",
            "value=\"reset:\"",
        ],
    );
    assert_says(&get("/equipe/admin/escolhas/historico"), &["5 minutes"]);
    assert_status(&send("2", &[("undo", "reset:")]), 303);
    assert_says(&own(&get(PAGE)), &["In force: 15 minutes, Elzevir"]);
    drop(server);
}

const FINES_CALENDAR: &str = "circulation.closed_days.fines_calendar";

/// The group "Closed days": its fine choices show Koha's words in force, the list choice
/// takes one of Koha's own names, a change needs its reason, and the History keeps it
/// (policy-choices.md, item 25; fines.md, item 12).
#[test]
fn the_closed_days_group_offers_kohas_words_and_needs_a_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "Closed days",
            "Do the days the library is closed count toward an overdue fine?",
            "In force: No: a fine counts only the days the library is open, Koha",
            "Koha preference finesCalendar",
            "name=\"value\" value=\"noFinesWhenClosed\"",
            "name=\"value\" value=\"ignoreCalendar\"",
            "Koha preference FinesIncludeGracePeriod",
            "Koha preference ChargeFinesOnClosedDays",
        ],
    );
    let token = csrf(&page);
    let form = |value: &str, reason: &str| {
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", "1"),
                ("choice", FINES_CALENDAR),
                ("action", "save"),
                ("value", value),
                ("reason", reason),
            ],
        )
    };
    assert_status(&form("noSuspensionsWhenClosed", "board decision"), 400);
    assert_status(&form("ignoreCalendar", ""), 422);
    assert_status(&form("ignoreCalendar", "board decision"), 303);
    assert_says(
        &get(PAGE),
        &["In force: Yes: a fine counts every day, open or closed, saved by the library"],
    );
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &["Yes: a fine counts every day, open or closed Reason: board decision"],
    );
    drop(server);
}

const SUSPENSIONS_CALENDAR: &str = "circulation.closed_days.suspensions_calendar";

/// The suspension choices of the group "Closed days": Koha's words in force, a change
/// needs its reason, and the History keeps it (suspension.md, item 13).
#[test]
fn the_suspension_choices_offer_kohas_words_and_need_a_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "Do the days the library is closed count toward the days of a suspension for lateness?",
            "In force: No: a suspension ends after its number of open days, Koha",
            "Koha preference SuspensionsCalendar",
            "name=\"value\" value=\"noSuspensionsWhenClosed\"",
            "Koha preference CumulativeRestrictionPeriods",
            "Do overdue notices skip the days the library is closed, both to go out and to count the days late?",
            "Koha preference OverdueNoticeCalendar",
        ],
    );
    let token = csrf(&page);
    let form = |value: &str, reason: &str| {
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", "1"),
                ("choice", SUSPENSIONS_CALENDAR),
                ("action", "save"),
                ("value", value),
                ("reason", reason),
            ],
        )
    };
    assert_status(&form("noFinesWhenClosed", "board decision"), 400);
    assert_status(&form("ignoreCalendar", ""), 422);
    assert_status(&form("ignoreCalendar", "board decision"), 303);
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &["Yes: a suspension ends after its number of days, open or closed Reason: board decision"],
    );
    drop(server);
}

const MATRIX: &str = "/equipe/admin/escolhas/matriz";

/// The block matrix reads each row from its choice: Koha's answers first, the library's
/// after it saves them, each with its source and a link to the choice; only a policy
/// permission opens it (desk-exceptions.md, item 19).
#[test]
fn the_block_matrix_shows_each_situation_with_its_answer_and_source() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    assert_says(
        &get(PAGE),
        &["<a href=\"/equipe/admin/escolhas/matriz\">Block matrix</a>"],
    );
    let matrix = get(MATRIX);
    assert_status(&matrix, 200);
    assert_says(
        &matrix,
        &[
            "<h1>Block matrix of the desk</h1>",
            "21 situations in this matrix",
            "<th scope=\"row\">Lending a title the patron already borrowed</th>\n    <td>Allows</td>\n    <td>Allows · Asks to confirm</td>",
            "<th scope=\"row\">Lending a title for older people to a younger patron</th>\n    <td>Allows</td>\n    <td>Allows · Asks to confirm · Blocks</td>",
            "<th scope=\"row\">A patron owes more than the checkout debt limit</th>\n    <td>Blocks</td>\n    <td>Blocks · Needs an exception</td>",
            "<td>Asks to confirm</td>",
            "<th scope=\"row\">The patron has as many loans as the rules allow</th>\n    <td>Needs an exception</td>\n    <td>Needs an exception · Blocks</td>",
            "<th scope=\"row\">The item is not for loan</th>\n    <td>Blocks</td>",
            "<th scope=\"row\">Lending an item marked as lost</th>\n    <td>Only warns</td>\n    <td>Only warns · Asks to confirm · Allows</td>",
            "<td>Allows</td>\n    <td>Allows · Needs an exception</td>",
            "In force: No, Koha&#39;s default.",
            "href=\"/equipe/admin/escolhas#circulation-desk_blocks-overdues_block_renewing\"",
        ],
    );
    // An account that does not manage staff reads where the permission is, without a link.
    assert!(
        !matrix.contains("href=\"/equipe/admin/perfis\""),
        "{matrix}"
    );
    let token = csrf(&get(PAGE));
    for (version, key, value) in [
        ("1", "circulation.desk_blocks.allow_fine_override", "yes"),
        ("2", "circulation.desk_blocks.all_fines_need_override", "no"),
        (
            "3",
            "circulation.desk_blocks.overdues_block_renewing",
            "blockitem",
        ),
    ] {
        let saved = post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", version),
                ("choice", key),
                ("action", "save"),
                ("value", value),
                ("reason", "board decision"),
            ],
        );
        assert_status(&saved, 303);
    }
    assert_says(
        &get(MATRIX),
        &[
            "<td>Needs an exception</td>",
            "<td>Only warns</td>",
            "<td>Needs an exception, for the overdue loan only</td>",
            "saved by the library (version 4 of the choices)",
        ],
    );
    let editor = sign_in(address, "editor");
    assert_status(&request(address, "GET", MATRIX, &editor, ""), 403);
    drop(server);
}

const HIGH_HOLDS_VALUE: &str = "circulation.high_holds.decrease_loan_high_holds_value";
const HIGH_HOLDS_STATUSES: &str = "circulation.high_holds.decrease_loan_high_holds_ignore_statuses";

/// The group "Holds and loan period": a whole number typed in its field, refused with the
/// next step when it is not one (high-holds.md, part b).
#[test]
fn the_high_holds_group_takes_a_number_and_a_set_of_statuses() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "Holds and loan period",
            "When many patrons wait for a title, should a new loan of it be shorter?",
            "How many waiting holds are allowed before a loan is shorter?",
            "In force: 0, Koha",
            "Koha preference decreaseLoanHighHoldsValue",
            "name=\"amount\" inputmode=\"numeric\"",
            "type=\"checkbox\" name=\"value\" value=\"itemlost\"",
            "In force: None, Koha",
        ],
    );
    let token = csrf(&page);
    let number = |amount: &str, version: &str| {
        post(
            address,
            &admin,
            PAGE,
            &[
                ("csrf", &token),
                ("row_version", version),
                ("choice", HIGH_HOLDS_VALUE),
                ("action", "save"),
                ("value", "number"),
                ("amount", amount),
            ],
        )
    };
    let refused = number("three", "1");
    assert_status(&refused, 422);
    assert_says(
        &refused,
        &[
            "type a whole number of zero or more, such as 3.",
            "value=\"three\"",
        ],
    );
    assert_status(&number("3", "1"), 303);
    assert_says(&get(PAGE), &["In force: 3, saved by the library"]);
    drop(server);
}

/// The number of wrong passwords holds at once for the staff and for the patrons, and the
/// session starts at eight hours (policy-choices.md, item 48).
#[test]
fn the_wrong_passwords_chosen_hold_for_staff_and_patrons() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "system");
    let page = request(address, "GET", PAGE, &admin, "");
    assert_says(
        &page,
        &[
            "After how many wrong passwords in a row must staff and patrons wait",
            "In force: 0, Koha",
            "Koha preference FailedLoginAttempts",
            "After how many minutes without use does a staff session end?",
            "In force: 480, saved by the library",
        ],
    );
    let token = csrf(&page);
    let saved = post(
        address,
        &admin,
        PAGE,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("choice", "staff.accounts.wrong_passwords_before_wait"),
            ("action", "save"),
            ("value", "number"),
            ("amount", "2"),
        ],
    );
    assert_status(&saved, 303);

    let refused = |form: &str, target: &str, cookie_name: &str, fields: &str| {
        let page = request(address, "GET", form, "", "");
        let headers = format!(
            "Cookie: {}\r\nContent-Type: application/x-www-form-urlencoded\r\n",
            cookie(&page, cookie_name)
        );
        let body = format!("{fields}&csrf={}", csrf(&page));
        request(address, "POST", target, &headers, &body)
    };
    let staff = || {
        let fields = "login=nobody&password=wrong";
        refused(
            "/equipe/login",
            "/equipe/login",
            "elzevir_login_csrf",
            fields,
        )
    };
    assert_status(&staff(), 401);
    let second = staff();
    assert_status(&second, 401);
    assert_says(&second, &["Wait 30 seconds before trying again."]);
    assert_status(&staff(), 429);

    let patron = || {
        let fields = "card=0000&password=wrong";
        refused(
            "/conta/entrar",
            "/conta/entrar",
            "elzevir_patron_csrf",
            fields,
        )
    };
    assert_status(&patron(), 401);
    assert_status(&patron(), 401);
    assert_status(&patron(), 429);
    drop(server);
}

/// The ignored statuses: checkboxes, none checked saving the empty set, and the undo
/// bringing the set back (high-holds.md, part b).
#[test]
fn the_ignored_statuses_are_checked_emptied_and_undone() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let token = csrf(&get(PAGE));
    let statuses = |boxes: &[&str]| {
        let mut fields = vec![
            ("csrf", token.as_str()),
            ("row_version", "1"),
            ("choice", HIGH_HOLDS_STATUSES),
            ("action", "save"),
        ];
        fields.extend(boxes.iter().map(|name| ("value", *name)));
        post(address, &admin, PAGE, &fields)
    };
    assert_status(&statuses(&["shelved"]), 400);
    assert_status(&statuses(&["withdrawn", "itemlost"]), 303);
    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "In force: Lost, Withdrawn, saved by the library",
            "value=\"itemlost\" checked",
            "value=\"withdrawn\" checked",
        ],
    );
    assert!(!page.contains("value=\"damaged\" checked"), "{page}");
    // No box checked saves the empty set, which the undo brings back to the two statuses.
    let emptied = post(
        address,
        &admin,
        PAGE,
        &[
            ("csrf", &token),
            ("row_version", "2"),
            ("choice", HIGH_HOLDS_STATUSES),
            ("action", "save"),
        ],
    );
    assert_status(&emptied, 303);
    assert_says(&get(PAGE), &["In force: None, saved by the library"]);
    let undone = post(
        address,
        &admin,
        PAGE,
        &[
            ("csrf", &token),
            ("row_version", "3"),
            ("choice", HIGH_HOLDS_STATUSES),
            ("undo", "save:itemlost,withdrawn"),
        ],
    );
    assert_status(&undone, 303);
    assert_says(
        &get(PAGE),
        &["In force: Lost, Withdrawn, saved by the library"],
    );
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &["Which items stay out of the count of holdable items?"],
    );
    drop(server);
}

/// policy-choices.md, items 29 and 30: what the server's file says is brought into the
/// library's choices by group, a saved choice hides the file's, and the screens follow it
/// without a restart.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one journey over one server, each step on what the one before left"
)]
fn the_files_values_are_brought_by_group_and_hidden_by_a_saved_choice() {
    const ON_SITE: &str = "circulation.loans.on_site_checkouts";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[circulation]\nrenewal_base = \"now\"\non_site_checkouts = true\n\
         enrolment_renewal_base = \"expiry\"\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let policy = sign_in(address, "policy");
    let get = |path: &str| request(address, "GET", path, &policy, "");
    let bring = |token: &str, version: &str, group: &str| {
        let fields = [("csrf", token), ("row_version", version), ("group", group)];
        post(
            address,
            &policy,
            "/equipe/admin/escolhas/do-arquivo",
            &fields,
        )
    };

    let page = get(PAGE);
    assert_says(
        &page,
        &[
            "From when does a renewal count its new period?",
            "In force: From the moment of the renewal, from elzevir.toml ([circulation] renewal_base)",
            "name=\"group\" value=\"choice-group-loans-and-due-dates\"",
            "name=\"group\" value=\"choice-group-enrolment\"",
            "Does the desk lend items to be used inside the library, due the same day? Yes; \
             From when does a renewal count its new period? From the moment of the renewal",
        ],
    );
    let token = csrf(&page);

    // Another person's forged token and an old version change nothing.
    let group = "choice-group-loans-and-due-dates";
    assert_status(&bring("wrong", "1", group), 403);
    let stale = bring(&token, "9", group);
    assert_status(&stale, 422);
    assert_says(
        &stale,
        &["Someone saved the choices after you opened this page"],
    );

    let brought = bring(&token, "1", group);
    assert_status(&brought, 303);
    let page = get(&format!("{PAGE}?feito=arquivo"));
    assert_says(
        &page,
        &[
            "The values of the server&#39;s file were saved here.",
            "In force: From the moment of the renewal, saved by the library",
            "In force: From the end of the current enrolment, from elzevir.toml",
        ],
    );
    assert!(!page.contains(&format!("value=\"{group}\"")), "{page}");
    assert!(!page.contains("which is not in use"), "{page}");
    // Nothing is left to bring, and an unknown group has nothing either.
    let version = page
        .split_once("name=\"row_version\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap()
        .0
        .to_owned();
    for group in [group, "no-such-group"] {
        let empty = bring(&token, &version, group);
        assert_status(&empty, 422);
        assert_says(&empty, &["has nothing left to bring for this group"]);
    }

    // A saved choice hides the file's, and the screen says so.
    let saved = post(
        address,
        &policy,
        PAGE,
        &[
            ("csrf", &token),
            ("row_version", &version),
            ("choice", ON_SITE),
            ("action", "save"),
            ("value", "no"),
        ],
    );
    assert_status(&saved, 303);
    assert_says(
        &get(PAGE),
        &["elzevir.toml, [circulation] on_site_checkouts) says &#34;Yes&#34;, which is not in use"],
    );
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &[
            "Choices brought from the server&#39;s file: ",
            "From when does a renewal count its new period? From the moment of the renewal",
        ],
    );

    // Who may not change the group sees no button and is refused.
    let money = sign_in(address, "money");
    let page = request(address, "GET", PAGE, &money, "");
    assert!(!page.contains("escolhas/do-arquivo"), "{page}");
    let fields = [
        ("csrf", csrf(&page)),
        ("row_version", "1".to_owned()),
        ("group", "choice-group-enrolment".to_owned()),
    ];
    let fields = fields
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));
    let refused = post(
        address,
        &money,
        "/equipe/admin/escolhas/do-arquivo",
        &fields,
    );
    assert_status(&refused, 422);
    drop(server);
}

/// The computers of the library: a text typed in its field, written one way, refused when it
/// is no list of addresses, emptied, and undone (policy-choices.md, item 103).
#[test]
fn the_library_computers_are_typed_refused_and_undone() {
    const NETWORKS: &str = "opac.portal.library_networks";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let system = sign_in(address, "system");
    let page = request(address, "GET", PAGE, &system, "");
    assert_says(
        &page,
        &[
            "Which computers read the pages only for who signed in without signing in?",
            "Koha preference RestrictedPageLocalIPs",
            "Addresses of the computers",
        ],
    );
    let token = csrf(&page);
    let send = |action: &str, value: &str, typed: &str, version: &str| {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("choice", NETWORKS),
            ("action", action),
            ("value", value),
            ("amount", typed),
        ];
        post(address, &system, PAGE, &fields)
    };
    let now = || request(address, "GET", PAGE, &system, "");

    let refused = send("save", "text", "the reading room", "1");
    assert_status(&refused, 422);
    assert_says(
        &refused,
        &[
            "type addresses of computers, such as 10.0.0.7 or 10.0.0.*, at most 16",
            "value=\"the reading room\"",
        ],
    );
    let preview = send("preview", "text", "192.0.2.*", "1");
    assert_says(&preview, &["No page is only for who signed in yet."]);
    assert_status(&send("save", "text", " 192.0.2.*,198.51.100.7 ", "1"), 303);
    let saved = now();
    assert_says(
        &saved,
        &[
            "In force: 192.0.2.0/24 198.51.100.7, saved by the library",
            "value=\"192.0.2.0/24 198.51.100.7\"",
        ],
    );
    assert_status(&send("save", "text", "", "2"), 303);
    let emptied = now();
    assert_says(&emptied, &["In force: None, saved by the library"]);
    let undo = "save:t192.0.2.0/24 198.51.100.7";
    assert_says(&emptied, &[undo]);
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "3"),
        ("choice", NETWORKS),
        ("action", "undo"),
        ("undo", undo),
    ];
    assert_status(&post(address, &system, PAGE, &fields), 303);
    assert_says(&now(), &["In force: 192.0.2.0/24 198.51.100.7, saved"]);
    drop(server);
}

/// A choice that is on says what the server's file still lacks for it to work
/// (policy-choices.md, item 105).
#[test]
fn a_choice_that_is_on_says_what_the_server_still_needs() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let turn_on = |key: &str, version: &str| {
        let (_server, address) = start(data.path());
        let admin = sign_in(address, "admin");
        let page = request(address, "GET", PAGE, &admin, "");
        assert!(!page.contains("It is on, but the OPAC"), "{page}");
        let token = csrf(&page);
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("choice", key),
            ("action", "save"),
            ("value", "yes"),
        ];
        assert_status(&post(address, &admin, PAGE, &fields), 303);
        request(address, "GET", PAGE, &admin, "")
    };
    let both = turn_on("opac.account.password_reset", "1");
    assert_says(
        &both,
        &["([opac] address) and the mail server ([notices.email])"],
    );
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[opac]\naddress = \"https://opac.example.org\"\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let mail = request(address, "GET", PAGE, &admin, "");
    assert_says(&mail, &["sets the mail server in elzevir.toml"]);
    assert_eq!(mail.matches("It is on, but the OPAC").count(), 1);
    // Accounts people create need the category they wait in (item 90).
    let token = csrf(&mail);
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "2"),
        ("choice", "opac.account.self_registration"),
        ("action", "save"),
        ("value", "yes"),
    ];
    assert_status(&post(address, &admin, PAGE, &fields), 303);
    assert_says(
        &request(address, "GET", PAGE, &admin, ""),
        &["Mark the category in which new patrons wait"],
    );
}

const STAFF_SEE_HISTORY: &str = "staff.privacy.staff_see_history";

/// The installation keeps the reading histories closed to the staff, which Koha does not:
/// changing it and undoing the change closes them again (policy-choices.md, item 20a).
#[test]
fn undoing_a_first_change_goes_back_to_what_the_installation_saved() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cookie = sign_in(address, "privacy");
    let get = |path: &str| request(address, "GET", path, &cookie, "");
    let own = || {
        let page = get(PAGE);
        page.split_once(&format!("name=\"choice\" value=\"{STAFF_SEE_HISTORY}\""))
            .unwrap()
            .1
            .split_once("</form>")
            .unwrap()
            .0
            .to_owned()
    };
    let token = csrf(&get(PAGE));
    let send = |version: &str, fields: &[(&str, &str)]| {
        let mut all = vec![
            ("csrf", token.as_str()),
            ("row_version", version),
            ("choice", STAFF_SEE_HISTORY),
        ];
        all.extend_from_slice(fields);
        post(address, &cookie, PAGE, &all)
    };
    assert_says(&own(), &["In force: No"]);
    let saved = send("1", &[("action", "save"), ("value", "yes")]);
    assert_status(&saved, 303);
    assert_says(
        &own(),
        &["In force: Yes", "name=\"undo\" value=\"save:no\""],
    );
    assert_status(&send("2", &[("undo", "save:no")]), 303);
    assert_says(&own(), &["In force: No"]);
    drop(server);
}
