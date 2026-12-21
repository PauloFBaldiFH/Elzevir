// SPDX-License-Identifier: GPL-3.0-or-later
//! The budgets page through the running server (docs/specs/acquisitions/budgets.md, items
//! 8, 10, 13 and 14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::budgets::{BudgetCommand, BudgetOutput, Budgets, FundDraft};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{Budget, BudgetId};
use elzevir_domain::acquisitions::fund::{Fund, FundAccess, FundCode};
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

/// A buyer with the budgets permission, a cataloguer without it, and a budget of 1,000.00
/// whose one fund was given 400.00.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    staff(&store, "cat", Permission::Cataloguing);
    let buyer = staff(&store, "buyer", Permission::Budgets);
    let keeper = staff(&store, "keeper", Permission::AllFunds);
    let Ok(BudgetOutput::BudgetSaved(budget)) = store.change_budgets(
        buyer,
        BudgetCommand::AddBudget(Budget {
            description: "Livros 2026".to_owned(),
            first_day: date(2026, 1, 1),
            last_day: date(2026, 12, 31),
            total: Some(money(1_000)),
            active: true,
            locked: false,
        }),
    ) else {
        panic!("expected a budget")
    };
    let draft = FundDraft {
        fund: Fund {
            code: FundCode::parse("LIV").unwrap(),
            name: "Livros".to_owned(),
            parent: None,
            branch: None,
            allocated: money(400),
            warn_percent: None,
            warn_amount: None,
            notes: String::new(),
            access: FundAccess::Anyone,
        },
        owner: None,
        users: BTreeSet::new(),
    };
    let added = store.change_budgets(
        keeper,
        BudgetCommand::AddFund {
            budget,
            draft,
            desk: None,
        },
    );
    assert!(matches!(added, Ok(BudgetOutput::FundSaved(_))), "{added:?}");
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

const PAGE: &str = "/equipe/aquisicao/orcamentos";

fn save(address: SocketAddr, session: &str, token: &str, fields: &[(&str, &str)]) -> String {
    let mut all = vec![("csrf", token)];
    all.extend_from_slice(fields);
    post(address, session, PAGE, &all)
}

fn row_action(address: SocketAddr, session: &str, action: &str, fields: &[(&str, &str)]) -> String {
    post(address, session, &format!("{PAGE}/{action}"), fields)
}

#[test]
fn the_buyer_keeps_the_budgets() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");

    let page = request(address, "GET", PAGE, &buyer, "");
    assert_status(&page, 200);
    assert!(
        page.contains("Livros 2026") && page.contains("1,000.00"),
        "{page}"
    );
    assert!(page.contains("1 fund<"), "{page}");
    assert!(
        !page.contains(&format!("action=\"{PAGE}/apagar\"")),
        "a budget with funds offers no delete"
    );
    let token = csrf(&page);

    // A budget without total, active and unlocked.
    let added = save(
        address,
        &buyer,
        &token,
        &[
            ("description", "Livros 2027"),
            ("first_day", "2027-01-01"),
            ("last_day", "2027-12-31"),
            ("total", ""),
            ("active", "1"),
        ],
    );
    assert_status(&added, 200);
    assert!(
        added.contains("Saved.") && added.contains("No total") && added.contains(">no funds<"),
        "{added}"
    );

    // The edit form shows every decimal kept; a total below the funds is refused.
    let edit = request(address, "GET", &format!("{PAGE}?editar=1"), &buyer, "");
    assert!(edit.contains("name=\"editing\" value=\"1\""), "{edit}");
    assert!(edit.contains("value=\"1000.00\""), "{edit}");
    let below = save(
        address,
        &buyer,
        &token,
        &[
            ("editing", "1"),
            ("description", "Livros 2026"),
            ("first_day", "2026-01-01"),
            ("last_day", "2026-12-31"),
            ("total", "300"),
            ("active", "1"),
        ],
    );
    assert_status(&below, 422);
    assert!(below.contains("400.00 already given"), "{below}");

    // Lock and unlock.
    let locked = row_action(
        address,
        &buyer,
        "travar",
        &[("csrf", &token), ("id", "1"), ("lock", "1")],
    );
    assert_status(&locked, 200);
    assert!(
        locked.contains("budget-locked\">Locked") && locked.contains(">Unlock<"),
        "{locked}"
    );
    let unlocked = row_action(address, &buyer, "travar", &[("csrf", &token), ("id", "1")]);
    assert_status(&unlocked, 200);
    assert!(!unlocked.contains("budget-locked\">"), "{unlocked}");
    let missing = row_action(address, &buyer, "travar", &[("csrf", &token), ("id", "99")]);
    assert_status(&missing, 404);

    // A budget with funds stays; an empty one goes.
    let kept = row_action(address, &buyer, "apagar", &[("csrf", &token), ("id", "1")]);
    assert_status(&kept, 422);
    assert!(kept.contains("Delete its funds first"), "{kept}");
    let deleted = row_action(address, &buyer, "apagar", &[("csrf", &token), ("id", "2")]);
    assert_status(&deleted, 200);
    assert!(
        deleted.contains("Budget deleted.") && !deleted.contains("Livros 2027"),
        "{deleted}"
    );
}

#[test]
fn a_refused_form_keeps_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let token = csrf(&request(address, "GET", PAGE, &buyer, ""));

    // A day the browser did not send and a malformed total keep what was typed.
    let wrong_day = save(
        address,
        &buyer,
        &token,
        &[
            ("description", "Livros 2027"),
            ("first_day", "01/01/2027"),
            ("last_day", "2027-12-31"),
        ],
    );
    assert_status(&wrong_day, 422);
    assert!(wrong_day.contains("value=\"Livros 2027\""), "{wrong_day}");
    let wrong_total = save(
        address,
        &buyer,
        &token,
        &[
            ("description", "Livros 2027"),
            ("first_day", "2027-01-01"),
            ("last_day", "2027-12-31"),
            ("total", "12,3,4"),
        ],
    );
    assert_status(&wrong_total, 422);
    assert!(
        wrong_total.contains("Type the total as an amount"),
        "{wrong_total}"
    );
    let reversed = save(
        address,
        &buyer,
        &token,
        &[
            ("description", "Livros 2027"),
            ("first_day", "2027-12-31"),
            ("last_day", "2027-01-01"),
        ],
    );
    assert_status(&reversed, 422);
    assert!(
        reversed.contains("cannot come before the first"),
        "{reversed}"
    );
}

#[test]
fn forged_forms_and_other_permissions_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let cat = sign_in(address, "cat");
    let keeper = sign_in(address, "keeper");

    let forged = post(
        address,
        &buyer,
        PAGE,
        &[("csrf", "forged"), ("description", "x")],
    );
    assert_status(&forged, 403);
    let forged_lock = row_action(
        address,
        &buyer,
        "travar",
        &[("csrf", "forged"), ("id", "1")],
    );
    assert_status(&forged_lock, 403);
    let forged_delete = row_action(
        address,
        &buyer,
        "apagar",
        &[("csrf", "forged"), ("id", "1")],
    );
    assert_status(&forged_delete, 403);
    // Keeping funds shows the budgets but does not change them.
    let seen = request(address, "GET", PAGE, &keeper, "");
    assert_status(&seen, 200);
    assert!(!seen.contains("/travar"), "{seen}");
    assert_status(&request(address, "GET", PAGE, &cat, ""), 403);
    let tree = request(address, "GET", &format!("{PAGE}/1"), &keeper, "");
    let keeper_token = csrf(&tree);
    for (session, token) in [(&cat, "x"), (&keeper, keeper_token.as_str())] {
        let posted = row_action(address, session, "apagar", &[("csrf", token), ("id", "1")]);
        assert_status(&posted, 403);
    }
    assert_status(&request(address, "GET", PAGE, "", ""), 303);

    // The Acquisitions hub page offers the page to whoever sees it.
    let bar = |session: &str| request(address, "GET", "/equipe/modulo/aquisicoes", session, "");
    assert!(bar(&buyer).contains(PAGE));
    assert!(bar(&keeper).contains(PAGE));
    assert!(!bar(&cat).contains(PAGE));
}

#[test]
fn the_buyer_copies_a_budget_to_close_the_year() {
    // Item 24: the copy form, a copy changed by 10% and cut to 50, and a refused form.
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let keeper = sign_in(address, "keeper");
    let form = format!("{PAGE}/1/copiar");

    let list = request(address, "GET", PAGE, &buyer, "");
    assert!(list.contains(&format!("href=\"{form}\"")), "{list}");
    let page = request(address, "GET", &form, &buyer, "");
    assert_status(&page, 200);
    assert!(
        page.contains("value=\"Livros 2026\"")
            && page.contains("value=\"2027-01-01\"")
            && page.contains("value=\"2027-12-31\""),
        "{page}"
    );
    let token = csrf(&page);
    let refused = post(
        address,
        &buyer,
        &form,
        &[
            ("csrf", &token),
            ("description", "Livros 2027"),
            ("first_day", "2027-01-01"),
            ("last_day", "2027-12-31"),
            ("percent", ""),
            ("step", "50"),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("A step needs a percentage") && refused.contains("value=\"50\""),
        "{refused}"
    );
    let copied = post(
        address,
        &buyer,
        &form,
        &[
            ("csrf", &token),
            ("description", "Livros 2027"),
            ("first_day", "2027-01-01"),
            ("last_day", "2027-12-31"),
            ("percent", "10"),
            ("step", "50"),
            ("retire_original", "1"),
        ],
    );
    assert_status(&copied, 303);
    assert!(copied.contains(&format!("location: {PAGE}/2")), "{copied}");
    let list = request(address, "GET", PAGE, &buyer, "");
    assert!(
        list.contains("Livros 2027") && list.contains("1,100.00"),
        "{list}"
    );

    // Keeping funds does not close the year.
    assert_status(&request(address, "GET", &form, &keeper, ""), 403);
    let forged = post(
        address,
        &buyer,
        &form,
        &[("csrf", "forged"), ("percent", "10")],
    );
    assert_status(&forged, 403);
    drop(server);

    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let budgets = store.budgets().unwrap();
    let copy = budgets
        .iter()
        .find(|line| line.budget.description == "Livros 2027")
        .unwrap();
    assert!(copy.budget.active);
    assert!(
        budgets
            .iter()
            .any(|line| line.budget.description == "Livros 2026" && !line.budget.active)
    );
    let funds = store.funds(copy.id).unwrap();
    // 400.00 + 10% is 440.00, cut down to 400.00.
    assert_eq!(funds.len(), 1);
    assert_eq!(funds[0].draft.fund.allocated, money(400));
}

#[test]
fn the_buyer_moves_the_awaited_lines_to_the_new_year() {
    // Items 25 and 26: a copy that starts at zero takes the awaited line and the unspent
    // amount; the same budget is refused, and keeping funds does not move lines.
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');
             INSERT INTO baskets (id, vendor_id, name, created_on)
                 VALUES (1, 1, 'Livros', '2026-03-01');
             INSERT INTO order_lines (id, basket_id, fund_id, quantity, rate, list_includes_tax,
                 list_price, discount, tax_rate, retail, replacement, estimated, unit,
                 retail_tax_included, retail_tax_excluded, estimated_tax_included,
                 estimated_tax_excluded, unit_tax_included, unit_tax_excluded, tax_value,
                 status, created_on)
             VALUES (1, 1, 1, 2, 100000, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                 'ordered', '2026-03-01');",
        )
        .unwrap();
    let (server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let keeper = sign_in(address, "keeper");
    let copy_form = format!("{PAGE}/1/copiar");
    let page = request(address, "GET", &copy_form, &buyer, "");
    let copied = post(
        address,
        &buyer,
        &copy_form,
        &[
            ("csrf", &csrf(&page)),
            ("description", "Livros 2027"),
            ("first_day", "2027-01-01"),
            ("last_day", "2027-12-31"),
            ("zero_funds", "1"),
            ("retire_original", "1"),
        ],
    );
    assert_status(&copied, 303);

    let form = format!("{PAGE}/1/mover-linhas");
    let list = request(address, "GET", PAGE, &buyer, "");
    assert!(list.contains(&format!("href=\"{form}\"")), "{list}");
    let page = request(address, "GET", &form, &buyer, "");
    assert_status(&page, 200);
    assert!(
        page.contains("<option value=\"2\">Livros 2027</option>")
            && !page.contains("<option value=\"1\">"),
        "{page}"
    );
    let token = csrf(&page);
    let same = post(address, &buyer, &form, &[("csrf", &token), ("to", "1")]);
    assert_status(&same, 422);
    assert!(same.contains("already in this budget"), "{same}");
    let moved = post(
        address,
        &buyer,
        &form,
        &[("csrf", &token), ("to", "2"), ("move_unspent", "1")],
    );
    assert_status(&moved, 200);
    assert!(
        moved.contains("The lines were moved.")
            && moved.contains("<th scope=\"row\">LIV</th>")
            && moved.contains("400.00"),
        "{moved}"
    );

    assert_status(&request(address, "GET", &form, &keeper, ""), 403);
    let forged = post(address, &buyer, &form, &[("csrf", "forged"), ("to", "2")]);
    assert_status(&forged, 403);
    drop(server);

    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let funds = store.funds(BudgetId(2)).unwrap();
    assert_eq!(funds[0].draft.fund.allocated, money(400));
    let fund: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT fund_id FROM order_lines WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(fund, funds[0].id.0);
}
