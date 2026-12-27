// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscription form through the running server: the choice of the Instance, a new
//! subscription, its refusals, an edit and the preview with its tick boxes
//! (docs/specs/serials/subscriptions.md, items 9 and 23).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, InstanceChange, NewIdentifier, WorkChange,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionDraft, Subscriptions};
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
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

/// The address a redirect answers.
fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            line.split_once(": ")
                .filter(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value)
        })
        .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn journal(store: &ElzevirStore, title: &str, issn: &str) -> InstanceId {
    let record = new_record(
        vec![WorkChange::Title(title.to_owned())],
        vec![InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Issn,
            value: issn.to_owned(),
            qualifier: None,
        }])],
    )
    .unwrap();
    match submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("a new record answers with its Instance, got {other:?}"),
    }
}

/// A subscription of `instance` with fictional terms: monthly, numbered from 1.
fn subscribe(
    store: &ElzevirStore,
    actor: StaffId,
    instance: InstanceId,
    ends: Option<jiff::civil::Date>,
) {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance,
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: ends
                .is_none()
                .then(|| Length::Issues(NonZeroU16::new(120).unwrap())),
            typed_end: ends,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [7, 0, 0],
            inner: [0, 0, 0],
            call_number: Some("050 R454".to_owned()),
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    Subscriptions::change(store, actor, command).unwrap();
}

/// A staff member who works subscriptions, one who does not, two journals with a
/// subscription each, one of them already expired.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut worker = None;
    for (login, permission) in [
        ("assinaturas", Permission::EditSubscriptions),
        ("editor", Permission::EditSubscriptions),
        ("balcao", Permission::OperateDesk),
    ] {
        let created = submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected a staff account, got {created:?}")
        };
        worker.get_or_insert(id);
    }
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING;
             INSERT INTO circulation_policies (id, name)
                 VALUES (40, 'Revista do mês'), (41, 'Revista emprestável');
             INSERT INTO staff_permissions SELECT id, 'create_subscriptions' FROM staff_accounts
                 WHERE login = 'assinaturas';",
        )
        .unwrap();
    let actor = worker.unwrap();
    let review = journal(&store, "Revista Fictícia de Letras", "0034-7280");
    let bulletin = journal(&store, "Boletim Imaginário", "1234-5679");
    subscribe(&store, actor, review, None);
    subscribe(&store, actor, bulletin, Some(date(2026, 3, 1)));
    store.shutdown().unwrap();
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

const NEW: &str = "/equipe/periodicos/assinaturas/nova";

/// The fields of a monthly subscription of `instance` for 12 issues from 10 March 2026.
fn fields<'a>(token: &'a str, instance: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("csrf", token),
        ("row_version", "0"),
        ("instance", instance),
        ("branch", "1"),
        ("sublocation", ""),
        ("collection", ""),
        ("call_number", " 780 A615 "),
        ("note", "Na referência."),
        ("staff_note", ""),
        ("frequency", "7"),
        ("pattern", "1"),
        ("language", ""),
        ("first_issue", "2026-03-10"),
        ("start", "2026-03-01"),
        ("length", "12"),
        ("length_unit", "issues"),
        ("end", ""),
        ("grace_days", "5"),
    ]
}

#[test]
fn staff_choose_a_title_and_create_a_subscription() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let list = get(address, &session, "/equipe/periodicos/assinaturas");
    assert!(list.contains(&format!("href=\"{NEW}\"")), "{list}");

    // The choice of the title searches the catalog once the indexer caught up.
    let deadline = Instant::now() + Duration::from_mins(1);
    let found = loop {
        let page = get(address, &session, &format!("{NEW}?busca=boletim"));
        if page.contains("Boletim Imaginário") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_status(&found, 200);
    assert!(
        found.contains(&format!("href=\"{NEW}?instancia=2\"")),
        "{found}"
    );
    assert!(!found.contains("Revista Fictícia"), "{found}");
    let none = get(address, &session, &format!("{NEW}?busca=atlas"));
    assert!(none.contains("atlas"), "{none}");

    let form = get(address, &session, &format!("{NEW}?instancia=2"));
    assert_status(&form, 200);
    assert!(form.contains("Boletim Imaginário"), "{form}");
    assert!(form.contains("ISSN 1234-5679"), "{form}");
    // A year of issues is offered at once (item 23.7).
    assert!(form.contains("name=\"length\" type=\"number\" min=\"1\" max=\"9999\" inputmode=\"numeric\" value=\"12\""), "{form}");
    // Both policies are offered; the previous issue's defaults to keeping its own.
    assert!(
        form.contains("<option value=\"40\">Revista do mês</option>"),
        "{form}"
    );
    assert!(form.contains("Keep the policy it has"), "{form}");
    let token = csrf(&form);
    let mut typed = fields(&token, "2");
    typed.extend([("item_policy", "40"), ("previous_policy", "41")]);
    let saved = post(address, &session, NEW, &typed);
    assert_status(&saved, 303);
    assert_eq!(location(&saved), "/equipe/periodicos/assinaturas/3");
    let page = get(address, &session, "/equipe/periodicos/assinaturas/3");
    for shown in [
        "Boletim Imaginário",
        "780 A615",
        "Na referência.",
        "5 days",
        "12 issues",
        "2027-03-10 (from the length)",
        "Revista do mês",
        "Revista emprestável",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    // The number starts at the pattern's starting value.
    assert!(
        page.contains("<span class=\"subscription-figure\">No. 1</span>"),
        "{page}"
    );
    assert!(
        page.contains("href=\"/equipe/periodicos/assinaturas/3/editar\""),
        "{page}"
    );
}

#[test]
fn a_refused_form_comes_back_with_its_reasons_beside_the_fields() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let form = get(address, &session, &format!("{NEW}?instancia=1"));
    let token = csrf(&form);
    let mut wrong = fields(&token, "1");
    for (name, value) in &mut wrong {
        match *name {
            "branch" | "frequency" => *value = "",
            "start" => *value = "2026-04-01",
            "end" => *value = "2026-03-01",
            "grace_days" => *value = "400",
            _ => {}
        }
    }
    let refused = post(address, &session, NEW, &wrong);
    assert_status(&refused, 422);
    // A previous-issue policy that names none is refused at its own select.
    let mut unknown = fields(&token, "1");
    unknown.push(("previous_policy", "999"));
    let at_previous = post(address, &session, NEW, &unknown);
    assert_status(&at_previous, 422);
    assert!(
        at_previous.contains(
            "id=\"sub-previous-policy-error\">Choose a circulation policy from the list."
        ),
        "{at_previous}"
    );
    assert!(
        !at_previous.contains("sub-item-policy-error"),
        "{at_previous}"
    );
    for (field, message) in [
        ("sub-branch-error", "Choose a library."),
        ("sub-frequency-error", "Choose a frequency."),
        ("sub-end-error", "The end date comes before the start date."),
        ("sub-grace-error", "The grace period must be 0 to 365 days."),
    ] {
        assert!(
            refused.contains(&format!("id=\"{field}\">{message}")),
            "{field}: {refused}"
        );
    }
    // What was typed comes back.
    assert!(refused.contains("value=\" 780 A615 \""), "{refused}");
    assert!(refused.contains(">Na referência.</textarea>"), "{refused}");
    // Nothing was saved.
    assert_status(
        &get(address, &session, "/equipe/periodicos/assinaturas/3"),
        404,
    );
}

#[test]
fn staff_edit_a_subscription_and_a_stale_edit_is_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "editor");
    let form = get(address, &session, "/equipe/periodicos/assinaturas/1/editar");
    assert_status(&form, 200);
    assert!(form.contains("value=\"050 R454\""), "{form}");
    // The counter shows under the pattern's own name, at the value it stands at.
    assert!(
        form.contains("<label for=\"sub-value-x\">Number</label>"),
        "{form}"
    );
    assert!(
        form.contains("name=\"value_x\" type=\"number\" inputmode=\"numeric\" value=\"7\""),
        "{form}"
    );
    assert!(!form.contains("Choose another title"), "{form}");
    let token = csrf(&form);
    let version = form
        .split_once("name=\"row_version\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    let mut changed = fields(&token, "1");
    for (name, value) in &mut changed {
        match *name {
            "row_version" => *value = &version,
            "call_number" => *value = "050 R454 ex.2",
            "first_issue" | "start" => *value = "2026-01-15",
            "length" => *value = "120",
            _ => {}
        }
    }
    changed.push(("counters_for", "1"));
    changed.push(("value_x", "7"));
    let saved = post(
        address,
        &session,
        "/equipe/periodicos/assinaturas/1/editar",
        &changed,
    );
    assert_status(&saved, 303);
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(page.contains("050 R454 ex.2"), "{page}");
    // The same version again is refused: someone saved meanwhile.
    let stale = post(
        address,
        &session,
        "/equipe/periodicos/assinaturas/1/editar",
        &changed,
    );
    assert_status(&stale, 422);
    assert!(
        stale.contains("Someone changed this subscription"),
        "{stale}"
    );

    // Editing does not let a staff member create.
    assert_status(&get(address, &session, &format!("{NEW}?instancia=1")), 403);
    let list = get(address, &session, "/equipe/periodicos/assinaturas");
    assert!(!list.contains(&format!("href=\"{NEW}\"")), "{list}");
    let desk = sign_in(address, "balcao");
    assert_status(
        &get(address, &desk, "/equipe/periodicos/assinaturas/1/editar"),
        403,
    );
    assert_status(&post(address, &desk, NEW, &fields(&token, "1")), 403);
    assert_status(&get(address, "", NEW), 303);
    assert_status(
        &get(address, &session, "/equipe/periodicos/assinaturas/9/editar"),
        404,
    );
}

/// `base` with `changes`: each replaces the field of its name, or is added.
fn with<'a>(
    base: &[(&'a str, &'a str)],
    changes: &[(&'a str, &'a str)],
) -> Vec<(&'a str, &'a str)> {
    let mut fields: Vec<_> = base
        .iter()
        .filter(|(name, _)| !changes.iter().any(|(changed, _)| changed == name))
        .copied()
        .collect();
    fields.extend_from_slice(changes);
    fields
}

#[test]
fn the_form_previews_the_issues_and_a_tick_box_makes_one_not_come_out() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let form = get(address, &session, &format!("{NEW}?instancia=2"));
    // Nothing chosen yet: the preview says what it lacks.
    assert!(form.contains("data-subscription-preview"), "{form}");
    assert!(
        form.contains("The issues show here once the prediction is filled in. Choose a frequency. Choose a numbering."),
        "{form}"
    );
    let token = csrf(&form);
    let base = fields(&token, "2");

    // Asking for the preview draws it and saves nothing.
    let preview = post(
        address,
        &session,
        NEW,
        &with(&base, &[("intent", "preview")]),
    );
    assert_status(&preview, 200);
    assert!(
        preview.contains("<th scope=\"row\">No. 12</th>"),
        "{preview}"
    );
    assert!(!preview.contains("No. 13"), "{preview}");
    assert!(
        preview.contains("2026-04-10 <span class=\"muted\">Fri</span>"),
        "{preview}"
    );
    // Every issue after the first has a tick box; a monthly serial has no weekday boxes.
    assert!(!preview.contains("id=\"sub-irregular-1\""), "{preview}");
    assert!(preview.contains("id=\"sub-irregular-12\""), "{preview}");
    assert!(!preview.contains("name=\"weekday\""), "{preview}");
    assert!(!preview.contains("field-error"), "{preview}");
    assert_status(
        &get(address, &session, "/equipe/periodicos/assinaturas/3"),
        404,
    );

    // A ticked issue shows as one that does not come out, and saving keeps it.
    let ticked = with(&base, &[("irregular", "3"), ("skip_numbers", "1")]);
    let preview = post(
        address,
        &session,
        NEW,
        &with(&ticked, &[("intent", "preview")]),
    );
    assert!(
        preview.contains(
            "value=\"3\" data-weekday=\"0\" checked aria-label=\"No. 3 does not come out\""
        ),
        "{preview}"
    );
    assert_eq!(preview.matches("class=\"subscription-skipped\"").count(), 1);
    assert!(
        preview.contains("name=\"skip_numbers\" value=\"1\" checked"),
        "{preview}"
    );
    let saved = post(
        address,
        &session,
        NEW,
        &with(&ticked, &[("intent", "save")]),
    );
    assert_status(&saved, 303);
    let page = get(address, &session, "/equipe/periodicos/assinaturas/3");
    assert!(page.contains("3 (their numbers are skipped too)"), "{page}");

    // A position past the length has no box, and the edit form keeps it as it is.
    let edited = with(&base, &[("irregular", "3"), ("irregular", "40")]);
    let preview = post(
        address,
        &session,
        NEW,
        &with(&edited, &[("intent", "preview")]),
    );
    assert!(
        preview.contains("<input type=\"hidden\" name=\"irregular\" value=\"40\">"),
        "{preview}"
    );
}

#[test]
fn a_weekday_box_ticks_every_issue_of_a_daily_serial_on_that_day() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let token = csrf(&get(address, &session, &format!("{NEW}?instancia=2")));
    // One issue a day from Tuesday 10 March 2026, for two weeks.
    let daily = with(
        &fields(&token, "2"),
        &[("frequency", "2"), ("length", "14"), ("intent", "preview")],
    );
    let preview = post(address, &session, NEW, &daily);
    assert_status(&preview, 200);
    assert!(
        preview
            .contains("id=\"sub-weekday-0\" name=\"weekday\" value=\"0\" data-weekday-box=\"0\">"),
        "{preview}"
    );

    // Ticking Sunday ticks the 15th and the 22nd, positions 6 and 13.
    let sunday = with(&daily, &[("weekday", "0")]);
    let preview = post(address, &session, NEW, &sunday);
    assert!(
        preview.contains("data-weekday-box=\"0\" checked"),
        "{preview}"
    );
    assert!(
        preview.contains("name=\"weekday_was\" value=\"0\""),
        "{preview}"
    );
    for position in ["6", "13"] {
        assert!(
            preview.contains(&format!(
                "name=\"irregular\" value=\"{position}\" data-weekday=\"0\" checked"
            )),
            "{position}: {preview}"
        );
    }
    assert_eq!(preview.matches("class=\"subscription-skipped\"").count(), 2);

    // Unticking it unticks them; another box ticked by hand stays.
    let untick = with(
        &daily,
        &[
            ("weekday_was", "0"),
            ("irregular", "6"),
            ("irregular", "13"),
            ("irregular", "2"),
        ],
    );
    let preview = post(address, &session, NEW, &untick);
    assert!(
        !preview.contains("data-weekday-box=\"0\" checked"),
        "{preview}"
    );
    assert_eq!(preview.matches("class=\"subscription-skipped\"").count(), 1);
    assert!(
        preview.contains("name=\"irregular\" value=\"2\" data-weekday=\"3\" checked"),
        "{preview}"
    );

    // Saving with a box ticked and no script saves Sundays as not coming out.
    let saved = post(
        address,
        &session,
        NEW,
        &with(&sunday, &[("intent", "save")]),
    );
    assert_status(&saved, 303);
    let page = get(address, &session, "/equipe/periodicos/assinaturas/3");
    assert!(page.contains("6, 13"), "{page}");
}

#[test]
fn a_new_pattern_brings_its_own_counters_and_an_irregular_frequency_no_boxes() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let token = csrf(&get(address, &session, &format!("{NEW}?instancia=2")));
    let base = fields(&token, "2");
    let changed = with(
        &base,
        &[
            ("pattern", "2"),
            ("counters_for", "1"),
            ("value_x", "7"),
            ("intent", "preview"),
        ],
    );
    let preview = post(address, &session, NEW, &changed);
    assert_status(&preview, 200);
    assert!(
        preview.contains("name=\"counters_for\" value=\"2\""),
        "{preview}"
    );
    assert!(preview.contains("name=\"value_z\""), "{preview}");
    assert!(
        preview.contains("name=\"value_x\" type=\"number\" inputmode=\"numeric\" value=\"1\""),
        "{preview}"
    );

    let irregular = with(
        &base,
        &[
            ("frequency", "13"),
            ("irregular", "4"),
            ("intent", "preview"),
        ],
    );
    let preview = post(address, &session, NEW, &irregular);
    assert!(
        preview.contains("<th scope=\"row\">No. 12</th>"),
        "{preview}"
    );
    assert!(!preview.contains("id=\"sub-irregular-"), "{preview}");
    assert!(preview.contains("No date"), "{preview}");
    assert!(
        preview.contains("<input type=\"hidden\" name=\"irregular\" value=\"4\">"),
        "{preview}"
    );
}

#[test]
fn a_subscription_names_its_vendor_and_keeps_it_once_inactive() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO vendors (id, name, active, notes)
             VALUES (1, 'Agência Fictícia', 1, ''), (2, 'Livraria Antiga', 0, '');
         INSERT INTO staff_permissions SELECT id, 'vendors' FROM staff_accounts
             WHERE login = 'assinaturas';",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let form = get(address, &session, &format!("{NEW}?instancia=1"));
    // Only active vendors are offered to a new subscription.
    assert!(
        form.contains("<option value=\"1\">Agência Fictícia</option>"),
        "{form}"
    );
    assert!(!form.contains("Livraria Antiga"), "{form}");
    let token = csrf(&form);
    let mut inactive = fields(&token, "1");
    inactive.push(("vendor", "2"));
    let refused = post(address, &session, NEW, &inactive);
    assert_status(&refused, 422);
    assert!(
        refused.contains("id=\"sub-vendor-error\">This vendor is inactive."),
        "{refused}"
    );
    let mut typed = fields(&token, "1");
    typed.push(("vendor", "1"));
    assert_status(&post(address, &session, NEW, &typed), 303);
    let page = get(address, &session, "/equipe/periodicos/assinaturas/3");
    assert!(
        page.contains("<a href=\"/equipe/aquisicao/fornecedores/1\">Agência Fictícia</a>"),
        "{page}"
    );
    // Staff who do not keep the vendors see the name without the link.
    let editor = get(
        address,
        &sign_in(address, "editor"),
        "/equipe/periodicos/assinaturas/3",
    );
    assert!(editor.contains("<dd>Agência Fictícia</dd>"), "{editor}");

    // A vendor in use cannot be deleted; made inactive, the subscription keeps it.
    let vendor_page = get(address, &session, "/equipe/aquisicao/fornecedores/1");
    let deleted = post(
        address,
        &session,
        "/equipe/aquisicao/fornecedores/1/apagar",
        &[("csrf", &csrf(&vendor_page)), ("row_version", "1")],
    );
    assert_status(&deleted, 422);
    assert!(
        deleted.contains("One subscription names this vendor"),
        "{deleted}"
    );
    db.execute("UPDATE vendors SET active = 0 WHERE id = 1", [])
        .unwrap();
    let edit = get(address, &session, "/equipe/periodicos/assinaturas/3/editar");
    assert!(
        edit.contains("<option value=\"1\" selected>Agência Fictícia (inactive)</option>"),
        "{edit}"
    );
}

/// The fields of subscription 1 as stored, with `changes`, for an edit.
fn stored_fields(token: &str, version: &str, changes: &[(&str, &str)]) -> String {
    let stored = with(
        &fields(token, "1"),
        &[
            ("row_version", version),
            ("call_number", "050 R454"),
            ("first_issue", "2026-01-15"),
            ("start", "2026-01-15"),
            ("length", "120"),
            ("counters_for", "1"),
            ("value_x", "7"),
        ],
    );
    encoded(&with(&stored, changes))
}

fn version_of(form: &str) -> String {
    form.split_once("name=\"row_version\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

#[test]
fn the_form_keeps_the_history_by_hand_and_its_own_counts() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "editor");
    let edit = "/equipe/periodicos/assinaturas/1/editar";
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    let form = get(address, &session, edit);
    assert!(
        !form.contains(
            "name=\"manual_history\" value=\"1\" aria-describedby=\"sub-manual-hint\" checked"
        ),
        "{form}"
    );
    assert!(
        form.contains("name=\"offers_alerts\" value=\"1\" aria-describedby=\"sub-alerts-hint\">"),
        "{form}"
    );
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(page.contains("<dd>By receiving</dd>"), "{page}");

    // A count out of 1 to 100 is refused beside its field, as typed.
    let body = stored_fields(
        &csrf(&form),
        &version_of(&form),
        &[("staff_issue_count", "0"), ("opac_issue_count", "12")],
    );
    let refused = request(address, "POST", edit, &headers, &body);
    assert_status(&refused, 422);
    assert!(
        refused.contains(
            "id=\"sub-staff-count-error\">The number of latest issues shown must be 1 to 100."
        ),
        "{refused}"
    );
    assert!(refused.contains("name=\"opac_issue_count\" type=\"number\" min=\"1\" max=\"100\" inputmode=\"numeric\" value=\"12\""), "{refused}");

    let body = stored_fields(
        &csrf(&form),
        &version_of(&form),
        &[
            ("manual_history", "1"),
            ("staff_issue_count", "5"),
            ("offers_alerts", "1"),
        ],
    );
    assert_status(&request(address, "POST", edit, &headers, &body), 303);
    let form = get(address, &session, edit);
    // The box of new-issue alerts is kept too (history-and-alerts.md, item 18).
    assert!(
        form.contains(
            "name=\"offers_alerts\" value=\"1\" aria-describedby=\"sub-alerts-hint\" checked"
        ),
        "{form}"
    );
    assert!(
        form.contains(
            "name=\"manual_history\" value=\"1\" aria-describedby=\"sub-manual-hint\" checked"
        ),
        "{form}"
    );
    assert!(form.contains("name=\"staff_issue_count\" type=\"number\" min=\"1\" max=\"100\" inputmode=\"numeric\" value=\"5\""), "{form}");
    assert!(form.contains("name=\"opac_issue_count\" type=\"number\" min=\"1\" max=\"100\" inputmode=\"numeric\" value=\"\""), "{form}");
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(page.contains("<dd>By hand</dd>"), "{page}");
}

#[test]
fn staff_edit_the_history_on_its_own_form() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "editor");
    let history = "/equipe/periodicos/assinaturas/1/historico";
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    // A subscription that never received an issue starts its history on its start date.
    assert!(page.contains("<dd>2026-01-15 to: current</dd>"), "{page}");
    assert!(page.contains(&format!("href=\"{history}\"")), "{page}");
    let form = get(address, &session, history);
    assert_status(&form, 200);
    assert!(
        form.contains("History of Revista Fictícia de Letras"),
        "{form}"
    );
    assert!(
        form.contains("receiving and deleting issues keep changing"),
        "{form}"
    );
    assert!(
        form.contains("name=\"start\" type=\"date\" required value=\"2026-01-15\""),
        "{form}"
    );
    let token = csrf(&form);

    // Every refusal shows beside its field, with what was typed.
    let refused = post(
        address,
        &session,
        history,
        &[
            ("csrf", &token),
            ("start", "2026-02-01"),
            ("end", "2026-01-01"),
            ("received", "No. 1; No. 2"),
            ("missing", ""),
            ("staff_note", ""),
            ("public_note", &"n".repeat(2001)),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("id=\"history-end-error\">The end date comes before the start date."),
        "{refused}"
    );
    assert!(
        refused.contains(
            "id=\"history-public-note-error\">The public note has at most 2000 characters."
        ),
        "{refused}"
    );
    assert!(refused.contains(">No. 1; No. 2</textarea>"), "{refused}");

    let saved = post(
        address,
        &session,
        history,
        &[
            ("csrf", &token),
            ("start", "2025-01-15"),
            ("end", "2026-06-30"),
            ("received", "; No. 1; No. 2"),
            ("missing", "No. 3"),
            ("staff_note", "Doação da 1 à 2."),
            ("public_note", "; Coleção desde 2025."),
        ],
    );
    assert_status(&saved, 303);
    assert_eq!(
        location(&saved),
        "/equipe/periodicos/assinaturas/1#historico"
    );
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    for shown in [
        "<dd>2025-01-15 to 2026-06-30</dd>",
        "<dd>No. 1; No. 2</dd>",
        "<dd>No. 3</dd>",
        "<dd>Doação da 1 à 2.</dd>",
        "<dd>Coleção desde 2025.</dd>",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }

    // A bad token, a staff member who may not edit, and an unknown subscription.
    let forged = post(
        address,
        &session,
        history,
        &[("csrf", "forged"), ("start", "2025-01-15")],
    );
    assert_status(&forged, 403);
    let desk = sign_in(address, "balcao");
    assert_status(&get(address, &desk, history), 403);
    assert_status(
        &get(
            address,
            &session,
            "/equipe/periodicos/assinaturas/9/historico",
        ),
        404,
    );
}

#[test]
fn a_copy_brings_the_first_one_but_for_what_the_library_leaves_empty() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(page.contains(&format!("href=\"{NEW}?copiar=1\"")), "{page}");
    // Who only edits is offered no copy, and has no way to one.
    let editor = sign_in(address, "editor");
    let page = get(address, &editor, "/equipe/periodicos/assinaturas/1");
    assert!(!page.contains("copiar=1"), "{page}");
    assert_status(&get(address, &editor, &format!("{NEW}?copiar=1")), 403);
    assert_status(&get(address, &session, &format!("{NEW}?copiar=99")), 404);

    let copy = get(address, &session, &format!("{NEW}?copiar=1"));
    assert_status(&copy, 200);
    for shown in [
        "Copy subscription",
        "Revista Fictícia de Letras",
        "value=\"050 R454\"",
        "name=\"row_version\" value=\"0\"",
        "name=\"copied_from\" value=\"1\"",
        "name=\"value_x\" type=\"number\"",
        "value=\"120\"",
        "?copiar=1&#38;busca=\"",
    ] {
        assert!(copy.contains(shown), "{shown}: {copy}");
    }
    // Another title keeps the copy.
    let pick = get(address, &session, &format!("{NEW}?copiar=1&busca="));
    assert!(
        pick.contains("name=\"copiar\" value=\"1\"") && pick.contains("Choose its title"),
        "{pick}"
    );
    let other = get(
        address,
        &session,
        &format!("{NEW}?copiar=1&instancia=2&busca="),
    );
    assert!(
        other.contains("Boletim Imaginário") && other.contains("value=\"050 R454\""),
        "{other}"
    );

    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE technical_settings SET copy_leaves_empty = 'instance,call_number,length'",
            [],
        )
        .unwrap();
    // The library leaves the title empty too, so it is asked first.
    let pick = get(address, &session, &format!("{NEW}?copiar=1"));
    assert!(pick.contains("Choose its title"), "{pick}");
    let copy = get(address, &session, &format!("{NEW}?copiar=1&instancia=1"));
    assert_status(&copy, 200);
    assert!(
        !copy.contains("050 R454") && !copy.contains("value=\"120\""),
        "{copy}"
    );

    let token = csrf(&copy);
    let mut typed = fields(&token, "1");
    typed.push(("copied_from", "1"));
    let saved = post(address, &session, NEW, &typed);
    assert_eq!(location(&saved), "/equipe/periodicos/assinaturas/3");
    let first = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(first.contains("050 R454"), "{first}");
}
