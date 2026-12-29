// SPDX-License-Identifier: GPL-3.0-or-later
//! The calendar screen, through the running server (docs/specs/circulation/calendar.md,
//! items 9 to 16 and 20).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::calendar::CalendarBook;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::calendar::{Calendar, DatedEntry};
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Weekday, date};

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

type Response = ureq::http::Response<String>;

fn request(address: SocketAddr, path: &str, cookie: &str, form: Option<&str>) -> Response {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_mins(1)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let method = if form.is_some() { "POST" } else { "GET" };
    let mut request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("http://{address}{path}"))
        .header("Host", "localhost");
    if !cookie.is_empty() {
        request = request.header("Cookie", cookie);
    }
    let response = match form {
        Some(body) => agent.run(
            request
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body)
                .unwrap(),
        ),
        None => agent.run(request.body(()).unwrap()),
    }
    .unwrap_or_else(|e| panic!("{method} {path}: {e}"));
    let (parts, mut body) = response.into_parts();
    Response::from_parts(
        parts,
        body.read_to_string()
            .unwrap_or_else(|e| panic!("{method} {path}: {e}")),
    )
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

/// An administrator, a cataloguer and two branches. Returns the branches' ids.
fn library(data: &Path) -> (i64, i64) {
    let store = open(data);
    for (login, permission) in [
        ("adm", Permission::CirculationPolicy),
        ("cat", Permission::Cataloguing),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
    }
    let mut ids = Vec::new();
    for name in ["Biblioteca Central", "Biblioteca do Bairro"] {
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        ids.push(branch.0);
    }
    store.shutdown().unwrap();
    let [central, bairro] = ids.as_slice() else {
        panic!("two branches");
    };
    (*central, *bairro)
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn session_cookie(response: &Response, name: &str) -> String {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .find(|cookie| cookie.split_once('=').is_some_and(|(key, _)| key == name))
        .unwrap()
        .to_owned()
}

fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "/equipe/login", "", None);
    let cookie = session_cookie(&page, "elzevir_login_csrf");
    let form = format!(
        "login={login}&password=synthetic-password&csrf={}",
        csrf(page.body())
    );
    let signed = request(address, "/equipe/login", &cookie, Some(&form));
    assert_status(&signed, 303);
    session_cookie(&signed, "elzevir_session")
}

fn assert_status(response: &Response, expected: u16) {
    assert_eq!(response.status().as_u16(), expected, "{}", response.body());
}

#[test]
fn closings_are_added_shown_removed_and_copied_on_the_screen() {
    let data = tempfile::tempdir().unwrap();
    let (central, bairro) = library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let cat = sign_in(address, "cat");
    assert_status(
        &request(address, "/equipe/admin/calendario", &cat, None),
        403,
    );
    assert!(
        request(address, "/equipe/admin", &adm, None)
            .body()
            .contains("/equipe/admin/calendario")
    );

    let month = format!("/equipe/admin/calendario?branch={central}&month=2026-11");
    let page = request(address, &month, &adm, None);
    assert_status(&page, 200);
    assert!(page.body().contains("November 2026"), "{}", page.body());
    let post = |fields: &str| {
        request(
            address,
            "/equipe/admin/calendario",
            &adm,
            Some(&format!(
                "csrf={}&branch={central}&month=2026-11&{fields}",
                csrf(page.body())
            )),
        )
    };
    assert_status(&post("action=weekly&weekday=0&title=Domingo"), 303);
    assert_status(
        &post("action=annual&day=25&annual_month=12&title=Natal"),
        303,
    );
    let saved = post("action=dates&first=2026-11-20&last=&title=Consci%C3%AAncia+Negra");
    assert_status(&saved, 303);
    assert!(
        saved
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("saved=1"),
        "{saved:?}"
    );
    assert_status(
        &post("action=dates&first=2026-11-22&open=1&title=Feira"),
        303,
    );
    // A range that runs backwards is refused, and the page says why.
    let refused = post("action=dates&first=2026-11-30&last=2026-11-01&title=Errado");
    assert_status(&refused, 422);
    assert!(refused.body().contains("These dates do not make a range"));

    let page = request(address, &month, &adm, None);
    assert!(
        page.body().contains("title=\"Consciência Negra\""),
        "{}",
        page.body()
    );
    assert!(page.body().contains("calendar-exception"));
    assert!(page.body().contains("25 December"));
    assert_status(
        &post("action=remove_dates&first=2026-11-20&last=2026-11-20"),
        303,
    );
    assert_status(&post(&format!("action=copy&to={bairro}")), 303);
    drop(server);

    let store = open(data.path());
    assert_eq!(
        store.calendar(BranchId(central)).unwrap(),
        Calendar::always_open()
            .closed_every(Weekday::Sunday)
            .closed_annually(elzevir_domain::calendar::AnnualHoliday { month: 12, day: 25 })
            .on(date(2026, 11, 22), DatedEntry::Open)
    );
    let copied = store.calendar(BranchId(bairro)).unwrap();
    assert!(copied.is_closed(date(2026, 11, 29)) && copied.is_closed(date(2027, 12, 25)));
}

#[test]
fn the_opening_hours_are_saved_and_a_refusal_keeps_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    let (central, bairro) = library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let cat = sign_in(address, "cat");
    let screen = format!("/equipe/admin/calendario?branch={central}&month=2026-11");
    let page = request(address, &screen, &adm, None);
    let token = csrf(page.body()).to_owned();
    let post = |path: &str, cookie: &str, fields: &str| {
        let form = format!("csrf={token}&branch={central}&month=2026-11&{fields}");
        request(address, path, cookie, Some(&form))
    };
    let hours = "/equipe/admin/calendario/horario";
    assert_status(&post(hours, &cat, "opens_1=08:00&closes_1=18:00"), 403);
    let forged = request(address, hours, &adm, Some("csrf=x&branch=1&opens_1=08:00"));
    assert_status(&forged, 403);

    // The whole week in one form; what is empty has no hours.
    let week = "opens_0=&closes_0=&opens_1=08:00&closes_1=18:30&opens_4=08:00&closes_4=";
    assert_status(&post(hours, &adm, week), 303);
    let sunday = "action=weekly&weekday=0&title=Domingo";
    assert_status(&post("/equipe/admin/calendario", &adm, sunday), 303);
    let page = request(address, &screen, &adm, None);
    for field in [
        "name=\"opens_1\" value=\"08:00\"",
        "name=\"closes_1\" value=\"18:30\"",
        "name=\"opens_4\" value=\"08:00\"",
        "name=\"closes_4\" value=\"\"",
        "aria-label=\"Monday: opens\"",
        "Sunday <span class=\"form-hint\">Closed every week</span>",
    ] {
        assert!(page.body().contains(field), "{field}: {}", page.body());
    }

    // Closing before opening, or something that is not a time, writes nothing.
    for (weekday, name, closes) in [(2, "Tuesday", "07:00"), (3, "Wednesday", "25h")] {
        let wrong = format!("opens_{weekday}=09:15&closes_{weekday}={closes}");
        let refused = post(hours, &adm, &wrong);
        assert_status(&refused, 422);
        assert!(
            refused
                .body()
                .contains(&format!("The hours of {name} were not saved"))
        );
        let kept = format!("name=\"opens_{weekday}\" value=\"09:15\"");
        assert!(refused.body().contains(&kept), "{}", refused.body());
    }
    let copy = format!("action=copy&to={bairro}");
    assert_status(&post("/equipe/admin/calendario", &adm, &copy), 303);
    drop(server);

    let store = open(data.path());
    let stored = store.hours(BranchId(central)).unwrap();
    let monday = stored.0[1].unwrap();
    assert_eq!(monday.close.unwrap(), jiff::civil::time(18, 30, 0, 0));
    assert_eq!((stored.0[2], stored.0[4].unwrap().close), (None, None));
    assert_eq!(store.hours(BranchId(bairro)).unwrap(), stored);
}

/// The page says what closed days do to a fine now, not what they do by default (audit of
/// rules, ACQ-12).
#[test]
fn the_calendar_says_what_closed_days_do_to_a_fine() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let said = |expected: &str, other: &str| {
        let (server, address) = start(data.path());
        let adm = sign_in(address, "adm");
        let page = request(address, "/equipe/admin/calendario", &adm, None);
        assert_status(&page, 200);
        assert!(page.body().contains(expected), "{}", page.body());
        assert!(!page.body().contains(other), "{}", page.body());
        assert!(page.body().contains("/equipe/admin/escolhas#"));
        drop(server);
    };
    let skips = "An overdue fine does not count the closed days.";
    let counts = "An overdue fine counts every day, the closed ones too.";
    said(skips, counts);
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::FinesCalendar),
            value: ChoiceValue::Option(OptionName("ignoreCalendar")),
            row_version: store.rows().unwrap().version(ChoiceKey::FinesCalendar),
            reason: Some("board decision".to_owned()),
        }),
    );
    drop(store);
    said(counts, skips);
}
