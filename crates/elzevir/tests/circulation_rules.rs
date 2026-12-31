// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation rules and notices screens, through the running server
//! (docs/specs/circulation/rules.md, items 8 to 13; avisos.md, items 28 to 30).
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

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{CategoryChange, PatronCommand, PatronOutput};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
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

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// An administrator, a cataloguer, a branch, a policy, a category and a loan period of 21
/// days for any scope. Returns the ids of the branch, the category and the policy.
fn library(data: &Path) -> (i64, i64, i64) {
    let store = open(data);
    for (login, permission) in [
        ("adm", Permission::System),
        // One part of the administration permission each (staff-profiles.md, item 43d).
        ("pol", Permission::CirculationPolicy),
        ("mon", Permission::MoneyPolicy),
        ("cat", Permission::Cataloguing),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out([Permission::StaffInterface, permission].into()),
            }),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Catalog(CatalogOutput::Policy(policy)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreatePolicy {
            name: "Empréstimo curto".to_owned(),
        }),
    ) else {
        panic!("no policy");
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
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("issuelength".to_owned(), Some("21".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    (branch.0, category.0, policy.0)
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
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_session"))
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
}

#[test]
fn a_period_out_of_range_keeps_the_form_and_saves_no_other_rule() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let open = || request(address, "GET", "/equipe/admin/regras", &adm, "");
    let save = |period| {
        let body = format!(
            "csrf={}&branch=0&category=0&policy=0&v.issuelength={period}&v.renewalperiod=7",
            csrf(&open())
        );
        request(address, "POST", "/equipe/admin/regras", &headers, &body)
    };
    let refused = save("3651");
    assert_status(&refused, 422);
    assert!(refused.contains("Loan period: enter a whole number from 0 to 3650."));
    assert!(refused.contains("value=\"3651\""));
    let page = open();
    assert!(page.contains("<strong>21</strong>") && !page.contains("<strong>7</strong>"));
    assert_status(&save("3650"), 303);
    assert!(open().contains("<strong>3650</strong>"));
}

#[test]
fn rules_are_changed_by_scope_and_say_where_their_value_comes_from() {
    let data = tempfile::tempdir().unwrap();
    let (branch, _category, policy) = library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let cat = sign_in(address, "cat");
    assert_status(
        &request(address, "GET", "/equipe/admin/regras", &cat, ""),
        403,
    );
    assert!(!request(address, "GET", "/equipe/admin", &cat, "").contains("/equipe/admin/regras"));
    assert!(request(address, "GET", "/equipe/admin", &adm, "").contains("/equipe/admin/regras"));

    // The branch inherits the loan period of any scope, and says so.
    let scope = format!("/equipe/admin/regras?branch={branch}&category=0&policy=0");
    let page = request(address, "GET", &scope, &adm, "");
    assert_status(&page, 200);
    assert!(
        page.contains("<strong>21</strong> <span class=\"form-hint\">from any · any · any</span>"),
        "{page}"
    );

    assert!(!page.contains("Why this rule?"));
    let form = |fields: &str| {
        format!(
            "csrf={}&branch={branch}&category=0&policy=0&{fields}",
            csrf(&page)
        )
    };
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let saved = request(
        address,
        "POST",
        "/equipe/admin/regras",
        &headers,
        &form("v.issuelength=14&v.fine=0%2C50&v.finedays=&b.finedays=1&v.renewalsallowed="),
    );
    assert_status(&saved, 303);
    assert!(location(&saved).contains("saved=1"), "{saved}");
    let page = request(address, "GET", location(&saved), &adm, "");
    assert!(page.contains("<strong>14</strong> <span class=\"form-hint\">this scope</span>"));
    assert!(page.contains("<strong>0.50</strong>"));
    assert_eq!(page.matches("Why this rule?").count(), 1);
    assert!(page.contains("A rule for one branch takes priority over a rule for all branches."));
    assert!(page.contains("Next matching rule"));
    assert!(page.contains("21 · from any · any · any"));
    // The empty suspension is kept on purpose, and shown as such.
    assert!(page.contains("<strong>empty</strong> <span class=\"form-hint\">this scope</span>"));
    assert!(page.contains("name=\"b.finedays\" value=\"1\" checked"));
    // Overview: any scope with one rule, the branch with three.
    assert!(
        page.contains(">1 rule<") && page.contains(">3 rules<"),
        "{page}"
    );

    // A refused value keeps what was typed and stores nothing.
    let refused = request(
        address,
        "POST",
        "/equipe/admin/regras",
        &headers,
        &form("v.issuelength=7&v.fine=1%2C5.0"),
    );
    assert_status(&refused, 422);
    assert!(refused.contains("<strong>14</strong>"));
    assert!(refused.contains("21 · from any · any · any"));
    assert!(refused.contains("Fine amount: enter an amount such as 1.50 or 1,50."));
    assert!(refused.contains("value=\"1,5.0\""));
    let page = request(address, "GET", &scope, &adm, "");
    assert!(page.contains("<strong>14</strong>") && !page.contains("<strong>7</strong>"));

    // With a policy chosen, a rule set only per branch and category has no field.
    let by_policy = format!("/equipe/admin/regras?branch=0&category=0&policy={policy}");
    let page = request(address, "GET", &by_policy, &adm, "");
    assert!(page.contains("Not set per circulation policy."));
    assert!(!page.contains("name=\"v.max_holds\""));

    // A policy that lends by the hour says beside the suspension that it never suspends.
    let never = "a loan by the hour never suspends the patron";
    assert!(!page.contains(never), "{page}");
    let by_the_hour = format!(
        "csrf={}&branch=0&category=0&policy={policy}&v.lengthunit=hours&v.finedays=2",
        csrf(&page)
    );
    let saved = request(
        address,
        "POST",
        "/equipe/admin/regras",
        &headers,
        &by_the_hour,
    );
    assert_status(&saved, 303);
    let page = request(address, "GET", &by_policy, &adm, "");
    assert_eq!(page.matches(never).count(), 1, "{page}");
    let page = request(address, "GET", &scope, &adm, "");
    assert!(!page.contains(never), "{page}");
    drop(server);

    // Only what changed went to the writer, one command each time.
    let store = open(data.path());
    let changes: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log WHERE kind = 'circ.set_rules'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    // One from the setup, two from the screen.
    assert_eq!(changes, 3);
}

/// Ana and Bruno open the same scope. Ana saves the period, and Bruno saves the fine from his
/// older page: both stay. Over the same rule, Bruno is asked first (rules.md, item 12a).
#[test]
fn an_older_page_does_not_undo_the_change_of_a_colleague() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let open = || request(address, "GET", "/equipe/admin/regras", &adm, "");
    let page = open();
    // Every field of the page, as a browser sends it, with some typed over.
    let save = |page: &str, typed: &[(&str, &str)]| {
        let mut body = format!("csrf={}&branch=0&category=0&policy=0", csrf(page));
        for input in page.split("<input ").skip(1) {
            let input = input.split_once('>').unwrap().0;
            let of = |name: &str| {
                let start = input.split_once(&format!("{name}=\""))?.1;
                Some(start.split_once('"')?.0.replace('=', "%3D"))
            };
            let Some(name) = of(" name").or_else(|| of("name")) else {
                continue;
            };
            if name.starts_with("v.") || name.starts_with("w.") {
                let value = typed.iter().find(|(rule, _)| *rule == name);
                let value = value.map_or_else(|| of("value").unwrap(), |(_, v)| (*v).to_owned());
                write!(body, "&{name}={value}").unwrap();
            }
        }
        request(address, "POST", "/equipe/admin/regras", &headers, &body)
    };
    let row = |page: &str, rule: &str| {
        let from = page.split_once(&format!("id=\"rule-{rule}\"")).unwrap().1;
        from.split_once("</tr>").unwrap().0.to_owned()
    };
    assert_status(&save(&page, &[("v.issuelength", "14")]), 303);
    assert_status(&save(&page, &[("v.fine", "1.00")]), 303);
    let now = open();
    assert!(row(&now, "issuelength").contains("<strong>14</strong>"));
    assert!(row(&now, "fine").contains("<strong>1.00</strong>"));
    // The fine has no interval, and the row says that it charges nobody (item 16a).
    let silent = "This fine charges nobody: the interval is missing.";
    assert!(row(&now, "fine").contains(silent));

    // Both over the period.
    let asked = save(&page, &[("v.issuelength", "30"), ("v.chargeperiod", "1")]);
    assert_status(&asked, 409);
    let told = "Loan period: it is now 14, and you typed 30.";
    assert!(asked.contains(told), "{asked}");
    assert!(row(&asked, "issuelength").contains("value=\"30\""));
    assert!(row(&asked, "fine").contains("value=\"1.00\""), "{asked}");
    assert!(row(&open(), "issuelength").contains("<strong>14</strong>"));
    assert_status(&save(&asked, &[]), 303);
    let now = open();
    assert!(row(&now, "issuelength").contains("<strong>30</strong>"));
    assert!(row(&now, "fine").contains("<strong>1.00</strong>"));
    assert!(!row(&now, "fine").contains(silent), "{now}");
    drop(server);
}

/// Each part of the administration permission changes its own rules: a period needs the
/// circulation policy, a fine the policy of money and patron blocks, and the page shows the
/// other's value with who may change it (staff-profiles.md, item 43d).
#[test]
fn a_rule_that_charges_needs_the_money_permission_and_the_others_do_not() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    for (login, own, value, other, holder) in [
        (
            "pol",
            "issuelength",
            "14",
            "fine",
            "Money and patron blocks",
        ),
        ("mon", "fine", "0.50", "issuelength", "Circulation policy"),
    ] {
        let cookie = sign_in(address, login);
        let page = request(address, "GET", "/equipe/admin/regras", &cookie, "");
        assert_status(&page, 200);
        assert!(page.contains(&format!("name=\"v.{own}\"")), "{page}");
        assert!(!page.contains(&format!("name=\"v.{other}\"")), "{page}");
        assert!(
            page.contains(&format!("Only an account with the “{holder}")),
            "{page}"
        );
        let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
        let post = |fields: &str| {
            request(
                address,
                "POST",
                "/equipe/admin/regras",
                &headers,
                &format!("csrf={}&branch=0&category=0&policy=0&{fields}", csrf(&page)),
            )
        };
        // A form made by hand with the other's rule is refused whole.
        assert_status(&post(&format!("v.{own}={value}&v.{other}=3")), 403);
        assert_status(&post(&format!("v.{own}={value}")), 303);
        // The calendar and the notices are not for the money permission, nor the notices
        // for the circulation policy.
        let open = |path: &str| request(address, "GET", path, &cookie, "");
        let calendar = if login == "pol" { 200 } else { 403 };
        assert_status(&open("/equipe/admin/calendario"), calendar);
        assert_status(&open("/equipe/admin/avisos"), 403);
        assert_status(&open("/equipe/admin/troca-koha"), 403);
        assert_status(&open("/equipe/admin/regras/historico"), 200);
    }
    drop(server);
    let stored = |kind: &str| {
        open(data.path())
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT value FROM circulation_rules WHERE kind = ?1",
                    [kind],
                    |row| row.get::<_, String>(0),
                )
            })
            .unwrap()
    };
    assert_eq!(stored("issuelength"), "14");
    assert_eq!(stored("fine"), "0.50");
}

fn count(data: &Path, sql: &str) -> i64 {
    open(data)
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

#[test]
fn overdue_notice_gaps_follow_the_saved_rules_of_each_branch() {
    let data = tempfile::tempdir().unwrap();
    let (branch, student, _) = library(data.path());
    let store = open(data.path());
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(child))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Children".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Annex".to_owned(),
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let path = "/equipe/admin/avisos";
    let page = || request(address, "GET", path, &adm, "");
    let token = csrf(&page()).to_owned();
    let save = |at: i64, category: i64, fields: &str| {
        let answer = request(
            address,
            "POST",
            path,
            &format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&branch={at}&category={category}&{fields}"),
        );
        assert_status(&answer, 303);
    };
    let heading = "Categories without overdue notices";
    save(0, child.0, "d1=7&p1=1");
    save(0, student, "d1=5&e1=1");
    assert!(!page().contains(heading));

    // Only the branch with its own rule loses the general rule for children.
    save(branch, student, "d1=3&e1=1");
    let shown = page();
    let gaps = shown
        .split_once(heading)
        .unwrap_or_else(|| panic!("missing coverage"))
        .1
        .split_once("</ul>")
        .unwrap()
        .0;
    assert!(
        gaps.contains("Biblioteca Central") && gaps.contains("Children"),
        "{gaps}"
    );
    assert!(
        !gaps.contains("Annex") && !gaps.contains("Estudante"),
        "{gaps}"
    );

    // A restriction by itself delivers nothing. A second level on paper does.
    save(branch, child.0, "d1=4&r1=1");
    assert!(page().contains(heading));
    save(branch, child.0, "d1=4&r1=1&d2=7&p2=1");
    assert!(!page().contains(heading));
    save(branch, child.0, "d1=");
    assert!(page().contains(heading));
    save(branch, student, "d1=");
    assert!(!page().contains(heading));
}

#[test]
fn notice_rules_and_category_messages_are_set_on_their_screen() {
    let data = tempfile::tempdir().unwrap();
    let (branch, category, _policy) = library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let cat = sign_in(address, "cat");
    assert_status(
        &request(address, "GET", "/equipe/admin/avisos", &cat, ""),
        403,
    );
    assert!(request(address, "GET", "/equipe/admin", &adm, "").contains("/equipe/admin/avisos"));

    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert_status(&page, 200);
    assert!(page.contains("No overdue notice rule yet"), "{page}");
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let post = |path: &str, fields: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={token}&{fields}"),
        )
    };

    // Days that are not a number come back as typed, and nothing is stored.
    let refused = post(
        "/equipe/admin/avisos",
        &format!("branch={branch}&category={category}&d1=tr%C3%AAs&e1=1&d2=&d3="),
    );
    assert_status(&refused, 422);
    assert!(refused.contains("Days overdue are a whole number above zero."));
    assert!(refused.contains("value=\"três\""));
    // Levels out of order are refused by the command, also without storing.
    let refused = post(
        "/equipe/admin/avisos",
        &format!("branch={branch}&category={category}&d1=10&d2=5&d3="),
    );
    assert_status(&refused, 422);
    assert!(refused.contains("after the level before it"), "{refused}");

    let saved = post(
        "/equipe/admin/avisos",
        &format!("branch={branch}&category={category}&d1=3&e1=1&d2=&d3=10&p3=1&r3=1"),
    );
    assert_status(&saved, 303);
    let page = request(address, "GET", location(&saved), &adm, "");
    assert!(
        page.contains("Level 1: 3 days, E-mail<br>Level 3: 10 days, Print, Restricts the patron")
    );
    assert!(page.contains("name=\"d3\" value=\"10\""));
    assert!(page.contains("name=\"r3\" value=\"1\" checked"));

    // Message preferences, item 6: the hold notice is a box of each category's
    // preferences; only the category that changed goes to the writer.
    let hold = format!("reserva.{category}=1");
    let saved = post("/equipe/admin/avisos/vencimento", &hold);
    assert_status(&saved, 303);
    let page = request(address, "GET", location(&saved), &adm, "");
    assert!(page.contains(&format!("name=\"reserva.{category}\" value=\"1\" checked")));
    assert!(!page.contains("/equipe/admin/avisos/reservas"));
    assert_status(&post("/equipe/admin/avisos/vencimento", &hold), 303);
    drop(server);

    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM overdue_notice_rules WHERE restricts"
        ),
        1
    );
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.set_due_notices'"
        ),
        1
    );
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.set_overdue_notice_rules'"
        ),
        1
    );
}

#[test]
fn notice_texts_are_written_refused_and_taken_back_on_their_screen() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(
        page.contains("value=\"Overdue items at {library}\"") && page.contains("Dear {name},"),
        "{page}"
    );
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let post = |fields: &str| {
        request(
            address,
            "POST",
            "/equipe/admin/avisos/textos",
            &headers,
            &format!("csrf={token}&{fields}"),
        )
    };

    // The hold's last day is not in an overdue notice.
    let refused = post("kind=OVERDUE1&subject=Atraso&body=At%C3%A9+%7Bdate%7D");
    assert_status(&refused, 422);
    assert!(refused.contains("{date} is not a placeholder of this notice."));
    assert!(refused.contains("Até {date}</textarea>"), "{refused}");

    let saved = post("kind=OVERDUE1&subject=Atraso+em+%7Blibrary%7D&body=Ol%C3%A1+%7Bname%7D");
    assert_status(&saved, 303);
    let page = request(address, "GET", location(&saved), &adm, "");
    assert!(page.contains("value=\"Atraso em {library}\"") && page.contains(">library text<"));

    // The notice of a cancelled hold is off until the library saves its text, even as
    // offered; the button turns it off again (holds.md, item 24).
    assert!(page.contains(">not sent yet<"), "{page}");
    let offered = page
        .split_once("name=\"kind\" value=\"HOLD_CANCELLATION\"")
        .and_then(|(_, form)| form.split_once("</form>"))
        .unwrap()
        .0;
    let part = |before: &str, after: &str| {
        let (_, rest) = offered.split_once(before).unwrap();
        rest.split_once(after).unwrap().0.to_owned()
    };
    let subject = part("name=\"subject\" value=\"", "\"");
    let text = part("maxlength=\"8000\">", "</textarea>");
    assert!(
        text.contains("{title}") && text.contains("{reason}"),
        "{text}"
    );
    let typed = format!("kind=HOLD_CANCELLATION&subject={subject}&body={text}");
    let on = post(&typed.replace('\n', "%0D%0A").replace(' ', "+"));
    assert_status(&on, 303);
    let saved = "SELECT count(*) FROM notice_texts WHERE kind = 'HOLD_CANCELLATION'";
    assert_eq!(count(data.path(), saved), 1);
    let page = request(address, "GET", location(&on), &adm, "");
    assert!(
        !page.contains(">not sent yet<") && page.contains(">Stop sending this notice<"),
        "{page}"
    );
    assert_status(
        &post("kind=HOLD_CANCELLATION&subject=x&body=y&default=1"),
        303,
    );
    assert_eq!(count(data.path(), saved), 0);

    // The button takes the built-in text back.
    let back = post("kind=OVERDUE1&subject=x&body=y&default=1");
    assert_status(&back, 303);
    drop(server);
    assert_eq!(count(data.path(), "SELECT count(*) FROM notice_texts"), 0);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.set_notice_text'"
        ),
        4
    );
}

/// A gateway on this machine that answers one request with 200; the request it read.
fn gateway() -> (String, std::thread::JoinHandle<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        let mut read = Vec::new();
        let mut buffer = [0; 4096];
        // The request ends when its JSON body closes.
        while !read.ends_with(b"}") {
            let Ok(count) = stream.read(&mut buffer) else {
                break;
            };
            if count == 0 {
                break;
            }
            read.extend_from_slice(buffer.get(..count).unwrap());
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
        String::from_utf8(read).unwrap()
    });
    (url, served)
}

#[test]
fn with_a_channel_the_screen_writes_short_texts_and_sends_a_test_message() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (url, gateway_thread) = gateway();
    // `PATH` is always set; its value stands in for the token.
    std::fs::write(
        data.path().join("elzevir.toml"),
        format!(
            "[notices]\narea = \"44\"\n[notices.whatsapp]\nurl = \"{url}\"\n\
             gateway = \"json\"\ntoken_env = \"PATH\"\n"
        ),
    )
    .unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(
        page.contains("value=\"{library}: you borrowed {items}. Thank you for your visit!\"")
            && page.contains("name=\"reserva_celular."),
        "{page}"
    );
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let post = |path: &str, fields: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={token}&{fields}"),
        )
    };
    let short = "/equipe/admin/avisos/textos-curtos";
    // Edge case 22: two lines, and the hold's day in a checkout text.
    assert_status(&post(short, "kind=CHECKOUT&text=a%0Ab"), 422);
    let refused = post(short, "kind=CHECKOUT&text=at%C3%A9+%7Bdate%7D");
    assert_status(&refused, 422);
    assert!(refused.contains("value=\"até {date}\""), "{refused}");
    assert_status(
        &post(short, "kind=CHECKOUT&text=%7Blibrary%7D%3A+%7Bitems%7D"),
        303,
    );
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(page.contains("value=\"{library}: {items}\""), "{page}");
    assert_status(&post(short, "kind=CHECKOUT&text=x&default=1"), 303);

    // Item 24: the number typed without the area code gets the library's.
    let tested = post("/equipe/admin/avisos/teste", "number=9876-5432");
    assert_status(&tested, 200);
    assert!(
        tested.contains("WhatsApp took the test message."),
        "{tested}"
    );
    let sent = gateway_thread.join().unwrap();
    assert!(
        sent.contains("\"to\":\"+5544998765432\"") && sent.contains("Bearer "),
        "{sent}"
    );
    let bad = post("/equipe/admin/avisos/teste", "number=12");
    assert!(bad.contains("The mobile number is not one"), "{bad}");
    drop(server);
    assert_eq!(
        count(data.path(), "SELECT count(*) FROM notice_short_texts"),
        0
    );
    assert_eq!(count(data.path(), "SELECT count(*) FROM notices"), 0);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.set_short_notice_text'"
        ),
        2
    );
}

#[test]
fn without_a_channel_the_screen_shows_no_short_text_or_test() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(!page.contains("textos-curtos") && !page.contains("_celular."));
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let tested = request(
        address,
        "POST",
        "/equipe/admin/avisos/teste",
        &headers,
        &format!("csrf={}&number=44998765432", csrf(&page)),
    );
    assert_status(&tested, 404);
    drop(server);
}

#[test]
fn the_claim_text_is_on_the_screen_only_with_a_mail_server_and_never_for_the_phone() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(!page.contains("value=\"CLAIM\""), "{page}");
    drop(server);

    // Nothing listens on port 9: the screen only needs the server to be configured.
    let (url, _gateway) = gateway();
    std::fs::write(
        data.path().join("elzevir.toml"),
        format!(
            "[notices]\narea = \"44\"\n[notices.email]\nfrom = \"biblioteca@example.org\"\n\
             host = \"127.0.0.1\"\nport = 9\nsecurity = \"none\"\n\
             [notices.whatsapp]\nurl = \"{url}\"\ngateway = \"json\"\ntoken_env = \"PATH\"\n\
             [serials]\nclaims_from = \"periodicos@example.org\"\n"
        ),
    )
    .unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(
        page.contains("Claim of serial issues to a vendor")
            && page.contains("value=\"Claim of serial issues not received\"")
            && page.contains("To {vendor},")
            && page.contains("Placeholders: {vendor} {contact} {issues}"),
        "{page}"
    );
    // One form for the e-mail text, none for the phone.
    assert_eq!(page.matches("name=\"kind\" value=\"CLAIM\"").count(), 1);
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let post = |path: &str, fields: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={token}&{fields}"),
        )
    };
    let refused = post(
        "/equipe/admin/avisos/textos",
        "kind=CLAIM&subject=Reclama%C3%A7%C3%A3o&body=%7Bname%7D",
    );
    assert_status(&refused, 422);
    assert!(refused.contains("{name} is not a placeholder of this notice."));
    assert_status(
        &post(
            "/equipe/admin/avisos/textos",
            "kind=CLAIM&subject=Reclama%C3%A7%C3%A3o+%7Bvendor%7D&body=%7Bcontact%7D%0A%7Bissues%7D",
        ),
        303,
    );
    assert_status(
        &post("/equipe/admin/avisos/textos-curtos", "kind=CLAIM&text=x"),
        400,
    );
    drop(server);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM notice_texts WHERE kind = 'CLAIM' AND subject = 'Reclamação {vendor}'"
        ),
        1
    );
    assert_eq!(
        count(data.path(), "SELECT count(*) FROM notice_short_texts"),
        0
    );
}

/// History and alerts, item 27: the alert of a new serial issue has a text and a short text
/// for the phone on the screen, with its placeholders.
#[test]
fn the_serial_alert_has_a_text_and_a_short_text() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (url, _gateway) = gateway();
    std::fs::write(
        data.path().join("elzevir.toml"),
        format!(
            "[notices]\narea = \"44\"\n\
             [notices.whatsapp]\nurl = \"{url}\"\ngateway = \"json\"\ntoken_env = \"PATH\"\n"
        ),
    )
    .unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(
        page.contains("New serial issue")
            && page.contains("value=\"New issue available: {title}\"")
            && page.contains("Placeholders: {name} {library} {address} {phone} {email} {site} {title} {issue} {published} {branch}"),
        "{page}"
    );
    // One form for the e-mail text and one for the phone.
    assert_eq!(
        page.matches("name=\"kind\" value=\"SERIAL_ALERT\"").count(),
        2
    );
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let post = |path: &str, fields: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={token}&{fields}"),
        )
    };
    assert_status(
        &post(
            "/equipe/admin/avisos/textos",
            "kind=SERIAL_ALERT&subject=Chegou+%7Btitle%7D&body=%7Bissue%7D+%7Bbranch%7D",
        ),
        303,
    );
    assert_status(
        &post(
            "/equipe/admin/avisos/textos-curtos",
            "kind=SERIAL_ALERT&text=%7Blibrary%7D%3A+%7Bissue%7D",
        ),
        303,
    );
    drop(server);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM notice_texts WHERE kind = 'SERIAL_ALERT' AND subject = 'Chegou {title}'"
        ),
        1
    );
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM notice_short_texts WHERE kind = 'SERIAL_ALERT'"
        ),
        1
    );
}

/// The rules screen shows what decides, marks what is only stored and hides the rules of
/// modules this version does not have, keeping their values (docs/specs/circulation/
/// rules.md, items 16 to 19; evolution item W1-4).
#[test]
fn the_screen_shows_the_rules_that_decide_and_hides_those_of_absent_modules() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    // Values a Koha migration brought: one hidden kind and one the screen shows.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO circulation_rules (kind, value) VALUES ('unseen_renewals_allowed', '3');
             INSERT INTO circulation_rules (kind, value) VALUES ('rentaldiscount', '10');",
        )
        .unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let scope = "/equipe/admin/regras?branch=0&category=0&policy=0";
    let page = request(address, "GET", scope, &adm, "");
    assert_status(&page, 200);

    // 49 kinds decide or annotate with every module off, and none is only stored; the hidden
    // ones are not there.
    assert_eq!(page.matches("class=\"rule-row\"").count(), 49, "{page}");
    assert_eq!(page.matches("data-effect=\"stored\"").count(), 0);
    assert_eq!(page.matches(">Stored, no effect yet<").count(), 0);
    // Without a rule the screen says which value decides (holds.md, items 4.8 and 4.9).
    assert!(page.contains("no rule: 0 applies"), "{page}");
    assert!(
        page.contains("no rule: the patron may choose the item"),
        "{page}"
    );
    // These kinds decide since W2-20, W2-22 and W2-33, so their rows carry no mark.
    for deciding in [
        "onshelfholds",
        "decreaseloanholds",
        "waiting_hold_cancellation",
        "hold_fee",
        "expire_reserves_charge",
        "rental_fee",
        "rental_fee_daily",
        "rental_fee_hourly",
        "rentaldiscount",
    ] {
        let row = page
            .split(&format!("for=\"rule-{deciding}\""))
            .nth(1)
            .unwrap();
        assert!(
            !row.split("</th>").next().unwrap().contains("rules-stored"),
            "{deciding}"
        );
    }
    for hidden in [
        "recalls_allowed",
        "recalls_per_record",
        "on_shelf_recalls",
        "recall_due_date_interval",
        "recall_overdue_fine",
        "recall_shelf_time",
        "bookings_lead_period",
        "bookings_trail_period",
        "article_requests",
        "article_request_fee",
        "open_article_requests_limit",
        "unseen_renewals_allowed",
    ] {
        assert!(!page.contains(&format!("rule-{hidden}\"")), "{hidden}");
    }
    assert!(!page.contains("Recalls allowed (total)"));
    // The other kind shows its migrated value and stays editable.
    assert!(
        page.contains("name=\"v.rentaldiscount\" value=\"10\""),
        "{page}"
    );
    // The overview still counts the hidden value: three rules at any scope.
    assert!(page.contains(">3 rules<"), "{page}");

    // A hidden kind posted by hand is refused, and its value stays.
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let form = |fields: &str| format!("csrf={}&branch=0&category=0&policy=0&{fields}", csrf(&page));
    let refused = request(
        address,
        "POST",
        "/equipe/admin/regras",
        &headers,
        &form("v.unseen_renewals_allowed=9"),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains(
            "Unseen renewals allowed belongs to a module this version of Elzevir does not have."
        ),
        "{refused}"
    );
    // One the screen shows is saved as typed.
    let saved = request(
        address,
        "POST",
        "/equipe/admin/regras",
        &headers,
        &form("v.rentaldiscount=15"),
    );
    assert_status(&saved, 303);
    drop(server);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM circulation_rules
             WHERE (kind, value) IN (VALUES ('unseen_renewals_allowed', '3'), ('rentaldiscount', '15'))"
        ),
        2
    );
}

/// What a policy says of its lost Items: at the end of its rules, for who changes the money
/// rules (docs/specs/circulation/lost-items.md, item 4a).
#[test]
fn a_policy_says_what_its_lost_items_cost() {
    let data = tempfile::tempdir().unwrap();
    let (_branch, _category, policy) = library(data.path());
    let (server, address) = start(data.path());
    let money = sign_in(address, "mon");
    let form =
        |cookie: &str| format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let path = format!("/equipe/admin/regras?policy={policy}");
    let general = request(address, "GET", "/equipe/admin/regras", &money, "");
    assert!(!general.contains("id=\"loss-charge\""), "{general}");
    let page = request(address, "GET", &path, &money, "");
    assert!(page.contains("Lost Items of Empréstimo curto"), "{page}");
    let send = |price: &str, note: &str| {
        request(
            address,
            "POST",
            "/equipe/admin/regras/perda",
            &form(&money),
            &format!(
                "csrf={}&policy={policy}&price={price}&note={note}",
                csrf(&page)
            ),
        )
    };
    // Refused with what to type, and what was typed stays.
    let refused = send("0", "Etiqueta");
    assert_status(&refused, 422);
    assert!(refused.contains("above zero"), "{refused}");
    assert!(refused.contains("value=\"Etiqueta\""), "{refused}");
    assert!(refused.contains(" autofocus"), "{refused}");
    let saved = send("45.5", "Etiqueta+e+capa");
    assert_status(&saved, 303);
    let page = request(address, "GET", location(&saved), &money, "");
    assert!(page.contains("name=\"price\" value=\"45.50\""), "{page}");
    assert!(page.contains("value=\"Etiqueta e capa\""), "{page}");
    // Who changes the other rules reads it and cannot change it.
    let rules = sign_in(address, "pol");
    let read = request(address, "GET", &path, &rules, "");
    assert!(read.contains("<dd>45.50</dd>"), "{read}");
    assert!(!read.contains("/equipe/admin/regras/perda"), "{read}");
    let blocked = request(
        address,
        "POST",
        "/equipe/admin/regras/perda",
        &format!("{}Accept: text/html\r\n", form(&rules)),
        &format!("csrf={}&policy={policy}&price=1&note=", csrf(&read)),
    );
    assert_status(&blocked, 403);
    // The History of the rules has the change, and so does the one of the policy.
    for (account, path) in [
        (&money, "/equipe/admin/regras/historico".to_owned()),
        (
            &sign_in(address, "cat"),
            format!("/equipe/admin/cadastros/politicas/{policy}/historico"),
        ),
    ] {
        let history = request(address, "GET", &path, account, "");
        assert!(
            history.contains("Charge for lost Items changed"),
            "{history}"
        );
    }
    drop(server);
}
