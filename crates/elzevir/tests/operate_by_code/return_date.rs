// SPDX-License-Identifier: GPL-3.0-or-later
//! The return date of a check-in at the desk and in the header (check-in.md, items 22 to
//! 27; evolution roadmap item W2-14, second part): now, the return box's day, or a date
//! the operator gives, always said on the page, and never carried to another day.

use std::net::SocketAddr;

use jiff::ToSpan;
use jiff::civil::Date;

use super::super::index_ready::first_round;
use super::super::store_access::{lend_first_item, open};
use super::super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// The value of the form field `name` as `page` draws it first.
fn field<'a>(page: &'a str, name: &str) -> &'a str {
    page.split_once(&format!("name=\"{name}\" value=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap_or_else(|| panic!("no {name}: {page}"))
        .0
}

/// Whether the control of the return date after `part` of the page has `mode` on.
fn mode_on(page: &str, part: &str, mode: &str) -> bool {
    let control = page
        .split_once(part)
        .and_then(|(_, rest)| rest.split_once("data-return-when"))
        .and_then(|(_, rest)| rest.split_once("</fieldset>"))
        .unwrap_or_else(|| panic!("no control after {part}: {page}"))
        .0;
    control.contains(&format!(
        "name=\"devolvido\" value=\"{mode}\" autocomplete=\"off\" aria-keyshortcuts=\"F6\" checked"
    ))
}

/// The commands of the check-ins made, oldest first.
fn checkins(data: &std::path::Path) -> Vec<String> {
    let store = open(data);
    let commands = store
        .readers()
        .read(|connection| {
            connection
                .prepare("SELECT command FROM audit_log WHERE kind = 'circ.checkin' ORDER BY seq")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()
        })
        .unwrap();
    store.shutdown().unwrap();
    commands
}

struct Desk {
    address: SocketAddr,
    cookie: String,
    token: String,
    /// The branch the desk is at.
    branch: String,
    /// The library's day, as the page says it.
    today: Date,
}

impl Desk {
    fn open(address: SocketAddr) -> Self {
        let cookie = sign_in(address, "cir");
        let page = request(address, "GET", "/equipe/circulacao/devolucao", &cookie, "");
        assert_status(&page, 200);
        Self {
            token: csrf(&page).to_owned(),
            branch: selected_desk(&page).to_owned(),
            today: field(&page, "devolvido_dia").parse().unwrap(),
            address,
            cookie,
        }
    }

    /// Reads `code` in the desk's own form, with the return date fields in `when`.
    fn read(&self, code: &str, when: &str) -> String {
        request(
            self.address,
            "POST",
            "/equipe/circulacao/devolucao",
            &format!("{}{FORM}", self.cookie),
            &format!(
                "csrf={}&desk={}&barcode={code}&{when}",
                self.token, self.branch
            ),
        )
    }

    /// Reads `code` in the header's Check-in scope; `extra` are more request headers.
    fn read_in_header(&self, code: &str, when: &str, extra: &str) -> String {
        request(
            self.address,
            "POST",
            "/equipe/busca",
            &format!("{}{extra}{FORM}", self.cookie),
            &format!("csrf={}&escopo=devolucao&q={code}&{when}", self.token),
        )
    }
}

#[test]
fn the_return_box_dates_every_reading_until_the_mode_is_left() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    // It takes ended loans off the history read below.
    first_round(data.path());
    let desk = Desk::open(address);
    let (today, yesterday) = (desk.today, desk.today - 1.day());
    let on = format!("devolvido=caixa&devolvido_dia={today}");

    // The desk starts at "Now" and offers the box with its date: every day is open here.
    let page = request(
        address,
        "GET",
        "/equipe/circulacao/devolucao",
        &desk.cookie,
        "",
    );
    assert!(mode_on(&page, "<main", "agora"), "{page}");
    assert!(page.contains(&format!("Return box: {yesterday}")), "{page}");

    // The result says both dates, and the desk and the header stay in the mode.
    let page = desk.read("0001", &on);
    assert_status(&page, 200);
    assert!(
        page.contains(&format!("Returned: 0001, on {yesterday} "))
            && page.contains(&format!("(read on {today}).")),
        "{page}"
    );
    assert!(mode_on(&page, "<main", "caixa"), "{page}");
    assert!(mode_on(&page, "id=\"staff-bar\"", "caixa"), "{page}");
    // The patron's History says it too.
    let history = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}/historico"),
        &desk.cookie,
        "",
    );
    assert!(
        history.contains(&format!("with the return box's date, {yesterday} "))
            || history.contains(&format!("with the return box&#39;s date, {yesterday} ")),
        "{history}"
    );
    // The same reading again says that it was done, and the mode stays on.
    let page = desk.read("0001", &on);
    assert!(
        page.contains("0001 had already been returned at "),
        "{page}"
    );
    assert!(mode_on(&page, "<main", "caixa"), "{page}");

    // Another screen, and the desk opened again, are at "Now".
    for screen in [
        "/equipe/circulacao/devolucao",
        "/equipe/circulacao/renovacao",
    ] {
        let page = request(address, "GET", screen, &desk.cookie, "");
        assert!(
            mode_on(&page, "id=\"staff-bar\"", "agora"),
            "{screen}: {page}"
        );
    }
    drop(server);
    // The trail keeps that the box gave the date.
    let commands = checkins(data.path());
    assert!(
        commands[0].contains(&format!("\"returned\":{{\"ReturnBox\":\"{yesterday}T")),
        "{commands:?}"
    );
}

#[test]
fn a_date_given_is_used_or_refused_with_its_value_and_nothing_is_written() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let desk = Desk::open(address);
    let today = desk.today;
    let given = |date: &str, time: &str| {
        format!("devolvido=data&devolvido_dia={today}&devolvido_data={date}&devolvido_hora={time}")
    };

    // Before the checkout, after now, no date, and a mode chosen on another day: each says
    // why, with the date, and what to do.
    let tomorrow = (today + 1.day()).to_string();
    let yesterday = today - 1.day();
    for (when, said) in [
        (given("2026-03-01", ""), "This loan began on 2026-03-02"),
        (given(&tomorrow, ""), tomorrow.as_str()),
        (given("", ""), "0001 was not returned. Give the return date"),
        (
            format!("devolvido=caixa&devolvido_dia={yesterday}"),
            "0001 was not returned. The return date was chosen on another day",
        ),
    ] {
        let page = desk.read("0001", &when);
        assert_status(&page, 422);
        assert!(page.contains(said), "{when}: {page}");
    }
    // The ended mode is off again; the date refused stays to be corrected.
    let page = desk.read(
        "0001",
        &format!("devolvido=caixa&devolvido_dia={yesterday}"),
    );
    assert!(mode_on(&page, "<main", "agora"), "{page}");
    let page = desk.read("0001", &given("2026-03-01", ""));
    assert!(mode_on(&page, "<main", "data"), "{page}");
    assert_eq!(field(&page, "devolvido_data"), "2026-03-01");
    // A mode the page does not have is not a form of ours.
    assert_status(&desk.read("0001", "devolvido=ontem"), 400);

    // The header's line says the same, never with the patron, and brings the control of the
    // new day when the mode ended.
    let line = desk.read_in_header(
        "0001",
        &format!("devolvido=caixa&devolvido_dia={yesterday}"),
        "HX-Request: true\r\n",
    );
    assert!(
        line.contains("strip-refused") && line.contains("<template data-return-ended>"),
        "{line}"
    );
    assert!(
        line.contains(&format!("name=\"devolvido_dia\" value=\"{today}\"")),
        "{line}"
    );
    let line = desk.read_in_header(
        "0001",
        &given("2026-03-05", "14:30"),
        "HX-Request: true\r\n",
    );
    assert!(
        line.contains("Returned: 0001, on 2026-03-05 14:30")
            && !line.contains("data-return-ended")
            && !line.contains("Silva"),
        "{line}"
    );
    drop(server);
    let commands = checkins(data.path());
    assert_eq!(commands.len(), 1, "no refusal wrote anything: {commands:?}");
    assert!(
        commands[0].contains("\"returned\":\"2026-03-05T14:30:00"),
        "{commands:?}"
    );
}

#[test]
fn the_header_without_scripts_answers_with_the_desk_in_the_same_mode() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let desk = Desk::open(address);
    let today = desk.today;
    let when =
        format!("devolvido=data&devolvido_dia={today}&devolvido_data=2026-03-05&devolvido_hora=");
    let page = desk.read_in_header("0001", &when, "");
    assert_status(&page, 200);
    assert!(page.contains("Returned: 0001, on 2026-03-05 "), "{page}");
    assert!(mode_on(&page, "<main", "data"), "{page}");
    assert!(mode_on(&page, "id=\"staff-bar\"", "data"), "{page}");
    // The search scopes leave the return date behind.
    let found = request(
        address,
        "POST",
        "/equipe/busca",
        &format!("{}{FORM}", desk.cookie),
        &format!("csrf={}&escopo=leitores&q=ana&{when}", desk.token),
    );
    assert_status(&found, 303);
    assert!(!found.contains("devolvido"), "{found}");
    // Who may not check in sees no control.
    let page = request(address, "GET", "/equipe", &sign_in(address, "cat"), "");
    assert!(!page.contains("data-return-when"), "{page}");
    drop(server);
}
