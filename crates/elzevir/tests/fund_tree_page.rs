// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of one budget and its fund tree through the running server
//! (docs/specs/acquisitions/budgets.md, items 9 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::budgets::{BudgetCommand, BudgetOutput, Budgets};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::Budget;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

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

fn staff(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn money(units: i64) -> Amount {
    Amount::from_millionths(units * 1_000_000).unwrap()
}

/// A budget of 1,000.00 (number 1), a locked one (number 2), a branch, and four staff
/// members: `keeper` keeps every fund, `funder` keeps the funds, `buyer` keeps budgets
/// only and `cat` catalogues.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central');")
        .unwrap();
    staff(&store, "cat", Permission::Cataloguing);
    staff(&store, "keeper", Permission::AllFunds);
    staff(&store, "funder", Permission::Funds);
    let buyer = staff(&store, "buyer", Permission::Budgets);
    for (description, locked) in [("Livros 2026", false), ("Livros 2025", true)] {
        let added = store.change_budgets(
            buyer,
            BudgetCommand::AddBudget(Budget {
                description: description.to_owned(),
                first_day: date(2026, 1, 1),
                last_day: date(2026, 12, 31),
                total: Some(money(1_000)),
                active: true,
                locked,
            }),
        );
        assert!(
            matches!(added, Ok(BudgetOutput::BudgetSaved(_))),
            "{added:?}"
        );
    }
    store.shutdown().unwrap();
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

const PAGE: &str = "/equipe/aquisicao/orcamentos/1";

/// Saves the fund form with `fields` and the session's token.
fn save(address: SocketAddr, session: &str, token: &str, fields: &[(&str, &str)]) -> String {
    let mut all = vec![("csrf", token)];
    all.extend_from_slice(fields);
    post(address, session, PAGE, &all)
}

fn fund<'a>(code: &'a str, parent: &'a str, allocated: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("code", code),
        ("name", code),
        ("parent", parent),
        ("branch", ""),
        ("allocated", allocated),
        ("access", "anyone"),
    ]
}

/// The value of the owner select's option for `login`.
fn staff_value(page: &str, login: &str) -> String {
    let (before, _) = page.split_once(&format!("\">{login}</option>")).unwrap();
    before.rsplit_once("value=\"").unwrap().1.to_owned()
}

#[test]
fn the_keeper_builds_the_fund_tree() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let keeper = sign_in(address, "keeper");

    let page = request(address, "GET", PAGE, &keeper, "");
    assert_status(&page, 200);
    assert!(
        page.contains("No fund yet") && page.contains("Central"),
        "{page}"
    );
    let token = csrf(&page);

    let top = save(address, &keeper, &token, &fund("LIV", "", "600"));
    assert_status(&top, 200);
    assert!(top.contains("Saved.") && top.contains(">400.00<"), "{top}");
    let child = save(address, &keeper, &token, &fund("LIV-INF", "1", "250.5"));
    assert_status(&child, 200);
    assert!(child.contains("fund-depth-1"), "{child}");
    assert!(child.contains(">349.50<"), "free under LIV: {child}");

    // More than is free, a taken code and a bad amount keep what was typed.
    let over = save(address, &keeper, &token, &fund("PER", "", "500"));
    assert_status(&over, 422);
    assert!(over.contains("Only 400.00 is free there."), "{over}");
    assert!(over.contains("value=\"PER\""), "{over}");
    let repeated = save(address, &keeper, &token, &fund("liv", "", "10"));
    assert_status(&repeated, 422);
    assert!(
        repeated.contains("The code liv is already used"),
        "{repeated}"
    );
    let malformed = save(address, &keeper, &token, &fund("PER", "", "1,2,3"));
    assert_status(&malformed, 422);

    // Lowering a parent below its children is refused; moving LIV under its child too.
    let mut lower = fund("LIV", "", "200");
    lower.push(("editing", "1"));
    let lowered = save(address, &keeper, &token, &lower);
    assert_status(&lowered, 422);
    assert!(lowered.contains("250.50 already given"), "{lowered}");
    let mut loop_ = fund("LIV", "2", "600");
    loop_.push(("editing", "1"));
    assert_status(&save(address, &keeper, &token, &loop_), 422);

    // The edit form keeps every decimal and offers no fund under itself.
    let edit = request(address, "GET", &format!("{PAGE}?editar=1"), &keeper, "");
    assert!(edit.contains("value=\"600.00\""), "{edit}");
    assert!(!edit.contains("LIV-INF – LIV-INF</option>"), "{edit}");
    let under = request(address, "GET", &format!("{PAGE}?sob=1"), &keeper, "");
    assert!(under.contains("<option value=\"1\" selected>"), "{under}");

    // A parent offers no delete and is refused; its child goes, then it.
    let delete = |id: &str| {
        post(
            address,
            &keeper,
            &format!("{PAGE}/apagar"),
            &[("csrf", &token), ("id", id)],
        )
    };
    let kept = delete("1");
    assert_status(&kept, 422);
    assert!(kept.contains("cannot be deleted"), "{kept}");
    assert_status(&delete("2"), 200);
    let gone = delete("1");
    assert_status(&gone, 200);
    assert!(
        gone.contains("Fund deleted.") && gone.contains("No fund yet"),
        "{gone}"
    );
}

#[test]
fn who_sees_and_who_changes_the_funds() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let funder = sign_in(address, "funder");
    let cat = sign_in(address, "cat");

    // The budgets permission sees the tree without its form; the funds permission
    // changes funds and sees the budgets list without its form.
    let seen = request(address, "GET", PAGE, &buyer, "");
    assert_status(&seen, 200);
    assert!(!seen.contains("id=\"currency-form\""), "{seen}");
    let token = csrf(&request(
        address,
        "GET",
        "/equipe/aquisicao/orcamentos",
        &buyer,
        "",
    ));
    assert_status(&save(address, &buyer, &token, &fund("LIV", "", "10")), 403);
    let list = request(address, "GET", "/equipe/aquisicao/orcamentos", &funder, "");
    assert_status(&list, 200);
    assert!(
        list.contains("href=\"/equipe/aquisicao/orcamentos/1\""),
        "{list}"
    );
    assert!(!list.contains("id=\"currency-form\""), "{list}");
    let funder_token = csrf(&request(address, "GET", PAGE, &funder, ""));
    let added = save(address, &funder, &funder_token, &fund("LIV", "", "10"));
    assert_status(&added, 200);
    let budget_post = post(
        address,
        &funder,
        "/equipe/aquisicao/orcamentos/apagar",
        &[("csrf", &funder_token), ("id", "1")],
    );
    assert_status(&budget_post, 403);

    // A locked budget shows no form and refuses a hand-made one.
    let locked = request(
        address,
        "GET",
        "/equipe/aquisicao/orcamentos/2",
        &funder,
        "",
    );
    assert!(locked.contains("This budget is locked"), "{locked}");
    assert!(!locked.contains("id=\"currency-form\""), "{locked}");
    let by_hand = post(
        address,
        &funder,
        "/equipe/aquisicao/orcamentos/2",
        &[
            ("csrf", &funder_token),
            ("code", "X"),
            ("name", "X"),
            ("allocated", "1"),
            ("access", "anyone"),
        ],
    );
    assert_status(&by_hand, 422);

    // Forged tokens, unknown budgets, values the page never offers, other permissions.
    let forged = post(address, &funder, PAGE, &[("csrf", "forged"), ("code", "X")]);
    assert_status(&forged, 403);
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/aquisicao/orcamentos/99",
            &funder,
            "",
        ),
        404,
    );
    let mut odd = fund("Y", "x", "1");
    odd.push(("csrf", &funder_token));
    assert_status(&post(address, &funder, PAGE, &odd), 400);
    assert_status(&request(address, "GET", PAGE, &cat, ""), 403);
    assert_status(&request(address, "GET", PAGE, "", ""), 303);
    let bar = |session: &str| request(address, "GET", "/equipe/barra?escopo=acervo", session, "");
    assert!(bar(&funder).contains("/equipe/aquisicao/orcamentos"));
    assert!(!bar(&cat).contains("/equipe/aquisicao/orcamentos"));
}

#[test]
fn the_fund_names_who_may_use_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let keeper = sign_in(address, "keeper");
    let funder = sign_in(address, "funder");

    // The keeper opens a fund to its owner, its users and the Central branch.
    let page = request(address, "GET", PAGE, &keeper, "");
    assert!(
        !page.contains("name=\"unidade\""),
        "all funds needs no desk: {page}"
    );
    let token = csrf(&page);
    let (owner, user) = (staff_value(&page, "keeper"), staff_value(&page, "buyer"));
    let mut fields = fund("LIV", "", "100");
    fields.retain(|(name, _)| !matches!(*name, "access" | "branch"));
    fields.extend([
        ("branch", "1"),
        ("owner", owner.as_str()),
        ("access", "owner_users_branch"),
        ("users", user.as_str()),
    ]);
    let saved = save(address, &keeper, &token, &fields);
    assert_status(&saved, 200);
    assert!(
        saved.contains("Owner, managers and branch")
            && saved.contains("owner: keeper")
            && saved.contains("1 manager<"),
        "{saved}"
    );
    let edit = request(address, "GET", &format!("{PAGE}?editar=1"), &keeper, "");
    assert!(
        edit.contains(&format!("value=\"{user}\" checked")),
        "{edit}"
    );
    assert!(
        edit.contains("<option value=\"owner_users_branch\" selected>"),
        "{edit}"
    );

    // The funder is neither owner nor user: only at the fund's branch may they change it.
    let page = request(address, "GET", PAGE, &funder, "");
    assert!(page.contains("name=\"unidade\""), "{page}");
    let funder_token = csrf(&page);
    let delete = |desk: &str| {
        post(
            address,
            &funder,
            &format!("{PAGE}/apagar"),
            &[("csrf", &funder_token), ("id", "1"), ("desk", desk)],
        )
    };
    let elsewhere = delete("");
    assert_status(&elsewhere, 422);
    assert!(
        elsewhere.contains("You may not change this fund."),
        "{elsewhere}"
    );
    let at_desk = request(address, "GET", &format!("{PAGE}?unidade=1"), &funder, "");
    assert!(at_desk.contains("name=\"desk\" value=\"1\""), "{at_desk}");
    let deleted = delete("1");
    assert_status(&deleted, 200);
    assert!(deleted.contains("Fund deleted."), "{deleted}");

    // A user the page never offers, too many users or an unknown field are refused.
    let mut odd = fund("PER", "", "1");
    odd.push(("users", "ana"));
    assert_status(&save(address, &keeper, &token, &odd), 400);
    let mut unknown = fund("PER", "", "1");
    unknown.push(("role", "x"));
    assert_status(&save(address, &keeper, &token, &unknown), 400);
    let mut missing = fund("PER", "", "1");
    missing.push(("owner", "999"));
    let refused = save(address, &keeper, &token, &missing);
    assert_status(&refused, 422);
    assert!(refused.contains("no longer on the list"), "{refused}");
}
