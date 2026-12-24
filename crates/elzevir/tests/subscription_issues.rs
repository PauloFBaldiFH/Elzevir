// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's issues on its page, on the list of issues and in the receiving form,
//! through the running server (docs/specs/serials/receiving.md, items 26 to 30).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod receive_by_cover;

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::serial_issues::{IssueAction, IssueChange, IssueCommand, SerialIssues};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState, Missing};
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

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let encode = |text: &str| {
        text.bytes()
            .map(|byte| match byte {
                b' ' => "+".to_owned(),
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => {
                    char::from(byte).to_string()
                }
                other => format!("%{other:02X}"),
            })
            .collect::<String>()
    };
    let body = fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &body)
}

/// The value of the field `name` on `page`.
fn field(page: &str, name: &str) -> String {
    let tag = page
        .split_once(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no field {name}: {page}"))
        .1
        .split_once('>')
        .unwrap()
        .0;
    tag.split_once("value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// The id of the issue numbered `number`, read before the server starts.
fn issue_id(data: &Path, number: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM serial_issues WHERE number = ?1",
            [number],
            |row| row.get(0),
        )
        .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn staff(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }),
    );
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected a staff account, got {created:?}")
    };
    id
}

/// A monthly subscription of a fictional journal, numbered from 7.
fn subscribe(store: &ElzevirStore, actor: StaffId) -> SubscriptionId {
    let record = new_record(
        vec![WorkChange::Title("Revista Fictícia de Letras".to_owned())],
        Vec::new(),
    )
    .unwrap();
    let instance: InstanceId = match submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("a new record answers with its Instance, got {other:?}"),
    };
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
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [7, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(store, actor, command).unwrap() {
        elzevir_app::subscriptions::SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

/// Gives the expected issue `state`, numbered `number`, published on its planned date.
fn settle(
    store: &ElzevirStore,
    actor: StaffId,
    id: SubscriptionId,
    number: &str,
    state: IssueState,
) {
    let expected = store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap();
    let mut edit = IssueEdit {
        number: number.to_owned(),
        planned: expected.planned,
        published: expected.planned,
        published_on: None,
        note: None,
        state,
    };
    if state == IssueState::Arrived && number == "No. 9" {
        edit.note = Some("Capa rasgada".to_owned());
        edit.published_on = Some("março de 2026".to_owned());
    }
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: expected.id,
            row_version: expected.row_version,
            action: IssueAction::Edit(edit),
        }],
        skipped: 0,
        carry_notes: false,
        added: None,
        items: ReceivedItems::default(),
    };
    SerialIssues::change(store, actor, command).unwrap();
}

/// Staff who receive issues only, staff who only edit subscriptions, desk staff, and one
/// subscription with three arrived issues, one missing and one expected.
fn library(data: &Path) -> SubscriptionId {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let receiver = staff(&store, "recebe", Permission::ReceiveIssues);
    let editor = staff(&store, "editor", Permission::CreateSubscriptions);
    staff(&store, "balcao", Permission::OperateDesk);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING",
            [],
        )
        .unwrap();
    let id = subscribe(&store, editor);
    settle(&store, receiver, id, "No. 7", IssueState::Arrived);
    settle(
        &store,
        receiver,
        id,
        "No. 8",
        IssueState::Missing(Missing::Lost),
    );
    settle(&store, receiver, id, "No. 9", IssueState::Arrived);
    settle(&store, receiver, id, "No. 10", IssueState::Arrived);
    store.shutdown().unwrap();
    id
}

#[test]
fn the_subscription_page_shows_the_latest_issues_and_links_to_all_of_them() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "recebe");
    let page = get(
        address,
        &session,
        &format!("/equipe/periodicos/assinaturas/{}", id.0),
    );
    assert_status(&page, 200);
    let latest = page.split_once("Latest issues</h2>").unwrap().1;
    let table = latest.split_once("</table>").unwrap().0;
    // Newest first: the expected issue (No. 11, as the pattern reads it), then 10 and 9.
    let order: Vec<_> = ["No. 11", "No. 10", "No. 9", "No. 8"]
        .iter()
        .map(|number| table.find(&format!(">{number}<")))
        .collect();
    assert!(order[0].unwrap() < order[1].unwrap() && order[1].unwrap() < order[2].unwrap());
    assert_eq!(order[3], None, "only three issues: {table}");
    assert!(latest.contains("No. 7; No. 9; No. 10"), "{latest}");
    assert!(latest.contains("<dd>No. 8</dd>"), "{latest}");
    assert!(latest.contains("See all 5 issues"), "{latest}");
    assert!(latest.contains(&format!(
        "href=\"/equipe/periodicos/assinaturas/{}/fasciculos\"",
        id.0
    )));
    // The preview carries on from the expected issue: position 5, No. 11, and the eight
    // issues the twelve-issue length leaves.
    let preview = page.split_once("Issue preview</h2>").unwrap().1;
    let preview = preview.split_once("</table>").unwrap().0;
    assert!(preview.contains("From the expected issue on"), "{preview}");
    let first_row = preview.split_once("<tbody>").unwrap().1;
    let first_row = first_row.split_once("</tr>").unwrap().0;
    assert!(first_row.contains("<td>5</td>"), "{first_row}");
    assert!(first_row.contains("No. 11"), "{first_row}");
    assert!(!preview.contains(">No. 7<"), "{preview}");
    assert_eq!(preview.matches("<tr").count(), 1 + 8, "{preview}");
}

/// The opening tag of the block `id` of the relation map.
fn map_block<'p>(page: &'p str, id: &str) -> Option<&'p str> {
    page.split("<article ")
        .skip(1)
        .find(|block| block.contains(&format!("id=\"{id}\"")))
        .map(|block| block.split_once("</article>").unwrap().0)
}

/// docs/specs/interface/relation-map.md, items 9 to 13.
#[test]
fn the_subscription_page_joins_its_instance_its_issues_and_their_items() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    adds_items(data.path(), id, &["R0101"]);
    let [missing, ninth, tenth] = ["No. 8", "No. 9", "No. 10"].map(|n| issue_id(data.path(), n));
    let instance = instance_of(data.path(), id);
    let item: i64 = {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.execute(
            "INSERT INTO serial_items (item_id, issue_id) SELECT id, ?1 FROM items",
            [tenth],
        )
        .unwrap();
        db.query_row("SELECT id FROM items", [], |row| row.get(0))
            .unwrap()
    };
    let (_server, address) = start(data.path());
    let session = sign_in(address, "recebe");
    let own = format!("/equipe/periodicos/assinaturas/{}", id.0);
    let page = get(address, &session, &own);
    assert_status(&page, 200);

    let block = map_block(&page, &format!("instancia-{instance}")).unwrap();
    assert!(!block.contains("data-parent"), "{block}");
    assert!(block.contains("href=\"/equipe/acervo?at="), "{block}");
    let block = map_block(&page, &format!("assinatura-{}", id.0)).unwrap();
    assert!(block.contains("aria-current=\"page\""), "{block}");
    let subscribes =
        format!("data-parent=\"instancia-{instance}\" data-cord-label=\"subscribes to\"");
    assert!(block.contains(&subscribes), "{block}");
    let of_it = format!("data-parent=\"assinatura-{}\"", id.0);
    let block = map_block(&page, &format!("fasciculo-{tenth}")).unwrap();
    assert!(
        block.contains(&format!("{of_it} data-cord-label=\"issue of\">")),
        "{block}"
    );
    assert!(
        block.contains(&format!("href=\"{own}/fasciculos#linha-{tenth}\"")),
        "{block}"
    );
    // The lost issue is older than the three latest ones, and its cord is broken.
    let block = map_block(&page, &format!("fasciculo-{missing}")).unwrap();
    let broken = format!(
        "{of_it} data-cord-label=\"did not come\" data-cord-missing=\"assinatura-{}\"",
        id.0
    );
    assert!(block.contains(&broken), "{block}");
    // An older issue that arrived is not in the map, which says that there is another.
    let seventh = issue_id(data.path(), "No. 7");
    assert_eq!(map_block(&page, &format!("fasciculo-{seventh}")), None);
    assert!(page.contains("1 other issue<"), "{page}");
    let block = map_block(&page, &format!("exemplar-{item}")).unwrap();
    let became = format!("data-parent=\"fasciculo-{tenth}\" data-cord-label=\"became the item\"");
    assert!(block.contains(&became), "{block}");
    assert!(block.contains("href=\"/equipe/acervo?q=R0101\""), "{block}");

    // The same relations as text, once at each end, the broken one with its reason.
    let relations = page.split_once("class=\"relation-list\"").unwrap().1;
    let relations = relations.split_once("</details>").unwrap().0;
    let lines = |to: &str| relations.matches(&format!("href=\"#{to}\"")).count();
    assert_eq!(lines(&format!("instancia-{instance}")), 1, "{relations}");
    assert_eq!(lines(&format!("fasciculo-{tenth}")), 2, "{relations}");
    assert_eq!(lines(&format!("fasciculo-{ninth}")), 1, "{relations}");
    assert_eq!(lines(&format!("exemplar-{item}")), 1, "{relations}");
    assert_eq!(
        relations.matches("· did not come").count(),
        2,
        "{relations}"
    );
    assert_eq!(lines(&format!("assinatura-{}", id.0)), 5, "{relations}");
    assert!(relations.contains("6 relationships"), "{relations}");
}

#[test]
fn the_list_of_issues_shows_every_issue_with_its_state() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let (_server, address) = start(data.path());
    let path = format!("/equipe/periodicos/assinaturas/{}/fasciculos", id.0);
    let session = sign_in(address, "editor");
    let page = get(address, &session, &path);
    assert_status(&page, 200);
    assert!(
        page.contains("Issues of Revista Fictícia de Letras"),
        "{page}"
    );
    assert!(page.contains("5 issues"), "{page}");
    for (number, state) in [
        ("No. 11", "Expected"),
        ("No. 10", "Arrived"),
        ("No. 8", "Missing: lost"),
        ("No. 7", "Arrived"),
    ] {
        let table = page.split_once("Every issue, newest first").unwrap().1;
        let row = table.split_once(&format!(">{number}<")).unwrap().1;
        let row = row.split_once("</tr>").unwrap().0;
        assert!(row.contains(state), "{number}: {row}");
    }
    assert!(page.contains("Capa rasgada"), "{page}");
    assert!(page.contains("março de 2026"), "{page}");
    assert!(!page.contains("no more are received"), "{page}");
    let desk = sign_in(address, "balcao");
    assert_status(&get(address, &desk, &path), 403);
    assert_status(
        &get(
            address,
            &session,
            "/equipe/periodicos/assinaturas/99/fasciculos",
        ),
        404,
    );
}

#[test]
fn the_receiving_form_opens_on_the_expected_issue_for_staff_who_receive() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let eighth = issue_id(data.path(), "No. 8");
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
    let subscription = get(
        address,
        &receiver,
        &format!("/equipe/periodicos/assinaturas/{}", id.0),
    );
    assert!(
        subscription.contains(&format!("href=\"{path}\">Receive issues<")),
        "{subscription}"
    );
    let form = get(address, &receiver, &path);
    assert_status(&form, 200);
    assert!(
        form.contains("Receive issues of Revista Fictícia de Letras"),
        "{form}"
    );
    let key = field(&form, "issue");
    assert_eq!(field(&form, &format!("number-{key}")), "No. 11");
    // The expected issue is not offered the shelf states; the new line is.
    assert_eq!(form.matches("value=\"bound\"").count(), 1, "{form}");
    assert!(!form.contains(&format!("name=\"version-{eighth}\"")));
    let chosen = get(address, &receiver, &format!("{path}?fasciculo={eighth}"));
    assert_eq!(field(&chosen, "issue"), eighth.to_string());
    assert_eq!(field(&chosen, &format!("number-{eighth}")), "No. 8");
    assert_eq!(chosen.matches("value=\"bound\"").count(), 2, "{chosen}");
    let editor = sign_in(address, "editor");
    let page = get(
        address,
        &editor,
        &format!("/equipe/periodicos/assinaturas/{}", id.0),
    );
    assert!(!page.contains("Receive issues"), "{page}");
    assert_status(&get(address, &editor, &path), 403);
    assert_status(&get(address, &sign_in(address, "balcao"), &path), 403);
}

/// The fields that receive the expected issue on `form`, published the day after it was
/// planned, with a note.
fn receiving(form: &str) -> Vec<(String, String)> {
    let key = field(form, "issue");
    let version = field(form, &format!("version-{key}"));
    [
        ("csrf", csrf(form)),
        ("issue", key.clone()),
        ("version", version),
        ("number", "No. 11".to_owned()),
        ("planned", "2026-05-15".to_owned()),
        ("published", "2026-05-16".to_owned()),
        ("note", "Chegou com atraso".to_owned()),
        ("state", "arrived".to_owned()),
        ("skipped", "0".to_owned()),
    ]
    .into_iter()
    .map(|(name, value)| match name {
        "csrf" | "issue" | "skipped" => (name.to_owned(), value),
        _ => (format!("{name}-{key}"), value),
    })
    .collect()
}

/// Posts `fields`, `changed` replacing the field ending as given.
fn post_with(
    address: SocketAddr,
    session: &str,
    path: &str,
    fields: &[(String, String)],
    changed: &[(&str, &str)],
) -> String {
    let mut sent: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| {
            let replaced = changed
                .iter()
                .find(|(prefix, _)| name.starts_with(&format!("{prefix}-")) || name == prefix);
            (
                name.as_str(),
                replaced.map_or(value.as_str(), |(_, value)| *value),
            )
        })
        .collect();
    sent.extend(
        changed
            .iter()
            .filter(|(name, _)| name.ends_with("-new"))
            .copied(),
    );
    post(address, session, path, &sent)
}

#[test]
fn a_refused_change_shows_its_reasons_keeps_what_was_typed_and_writes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
    let form = get(address, &receiver, &path);
    let fields = receiving(&form);
    let key = field(&form, "issue");
    let version = field(&form, &format!("version-{key}"));
    let refused = post_with(
        address,
        &receiver,
        &path,
        &fields,
        &[("number", " "), ("published", "")],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("The number needs 1 to 255 characters."),
        "{refused}"
    );
    assert!(refused.contains("needs its published date"), "{refused}");
    assert!(refused.contains("Chegou com atraso"), "{refused}");
    let refused = post_with(
        address,
        &receiver,
        &path,
        &fields,
        &[
            ("number-new", "Suplemento"),
            ("published-new", "2026-02-31"),
        ],
    );
    assert_status(&refused, 422);
    assert!(refused.contains("A date is not valid."), "{refused}");
    let refused = post_with(address, &receiver, &path, &fields, &[("version", "77")]);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Someone changed these issues meanwhile"),
        "{refused}"
    );
    assert_eq!(
        field(&refused, &format!("version-{key}")),
        version,
        "the stored version is taken"
    );
    assert_status(
        &post_with(address, &receiver, &path, &fields, &[("csrf", "forged")]),
        403,
    );
    let list = get(
        address,
        &receiver,
        &format!("/equipe/periodicos/assinaturas/{}/fasciculos", id.0),
    );
    assert!(list.contains("5 issues"), "nothing was written: {list}");
}

#[test]
fn receiving_changes_and_adds_issues_and_the_list_says_so() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    asking(data.path(), id);
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
    let form = get(address, &receiver, &path);
    let saved = post_with(
        address,
        &receiver,
        &path,
        &receiving(&form),
        &[
            ("number-new", "Suplemento"),
            ("published-new", "2026-05-20"),
            ("state-new", "arrived"),
        ],
    );
    assert_status(&saved, 303);
    let done = format!(
        "/equipe/periodicos/assinaturas/{}/fasciculos?alterados=1&acrescentado=1",
        id.0
    );
    assert!(
        saved
            .to_ascii_lowercase()
            .contains(&format!("location: {done}")),
        "{saved}"
    );
    let list = get(address, &receiver, &done);
    assert!(
        list.contains("1 issue changed. The issue the subscription did not expect was added."),
        "{list}"
    );
    assert!(
        list.contains("No. 7; No. 9; No. 10; No. 11; Suplemento"),
        "{list}"
    );
    assert!(list.contains("7 issues"), "{list}");
    // The expected issue that arrived alerts the patron who asked; the issue added by hand
    // does not (history-and-alerts.md, item 26).
    assert_eq!(alerts(data.path()).len(), 1);
    assert!(!alerts(data.path()).contains(&"Suplemento".to_owned()));
    // The next expected issue takes the received issue's note, as `carry_notes` is on
    // unless turned off.
    let next = list.split_once(">No. 12<").unwrap().1;
    let next = next.split_once("</tr>").unwrap().0;
    assert!(
        next.contains("Expected") && next.contains("Chegou com atraso"),
        "{next}"
    );
}

/// The tick value of the issue numbered `number` on the list `page`.
fn tick(page: &str, number: &str) -> String {
    let table = page.split_once("class=\"issue-table\"").unwrap().1;
    let row = table
        .split("<tr")
        .find(|row| row.contains(&format!(">{number}<")))
        .unwrap_or_else(|| panic!("no row {number}: {page}"));
    field(row, "fasciculo")
}

#[test]
fn ticked_issues_open_the_form_or_are_deleted_after_a_question() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/fasciculos", id.0);
    let list = get(address, &receiver, &path);
    let token = csrf(&list);
    let (eighth, ninth) = (tick(&list, "No. 8"), tick(&list, "No. 9"));
    let act = |fields: &[(&str, &str)]| {
        let mut sent = vec![("csrf", token.as_str())];
        sent.extend_from_slice(fields);
        post(address, &receiver, &path, &sent)
    };
    let opened = act(&[("intent", "receber"), ("fasciculo", &eighth)]);
    assert_status(&opened, 303);
    let eighth_id = eighth.split_once(':').unwrap().0;
    assert!(
        opened.contains(&format!("receber?fasciculo={eighth_id}")),
        "{opened}"
    );
    let none = act(&[("intent", "apagar")]);
    assert_status(&none, 422);
    assert!(none.contains("Tick at least one issue first."), "{none}");
    let question = act(&[
        ("intent", "apagar"),
        ("fasciculo", &eighth),
        ("fasciculo", &ninth),
    ]);
    assert_status(&question, 200);
    assert!(
        question.contains("Delete 2 issues: No. 9; No. 8?"),
        "{question}"
    );
    assert_eq!(question.matches("name=\"confirmado\"").count(), 2);
    let deleted = act(&[
        ("intent", "apagar-confirmado"),
        ("confirmado", &eighth),
        ("confirmado", &ninth),
    ]);
    assert_status(&deleted, 303);
    let list = get(address, &receiver, &format!("{path}?apagados=2"));
    assert!(list.contains("2 issues deleted."), "{list}");
    assert!(list.contains("3 issues"), "{list}");
    assert!(list.contains("<dd>No. 7; No. 10</dd>"), "{list}");
    let again = act(&[("intent", "apagar-confirmado"), ("confirmado", &eighth)]);
    assert_status(&again, 422);
    assert!(
        again.contains("changed or was deleted meanwhile"),
        "{again}"
    );
    let editor = sign_in(address, "editor");
    let page = get(address, &editor, &path);
    assert!(!page.contains("name=\"fasciculo\""), "{page}");
    let forged = post(
        address,
        &editor,
        &path,
        &[("csrf", "none"), ("intent", "apagar")],
    );
    assert_status(&forged, 403);
}

/// A fictional patron who asked for the subscription's alerts, which it offers, with the
/// "new serial issue" message by e-mail (history-and-alerts.md, items 18 and 28).
fn asking(data: &Path, id: SubscriptionId) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(&format!(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (90, 'Leitores', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, email, branch_id,
                              category_id, enrolled, expires)
         VALUES (90, 'F090', 'Fictícia', 'Bia', 'bia@example.org', 1, 90, '2026-01-01',
                 '2027-12-31');
         INSERT INTO due_notice_preferences (patron_id, kind, digest) VALUES (90, 'SERIAL', 0);
         UPDATE subscriptions SET offers_alerts = 1 WHERE id = {id};
         INSERT INTO serial_alerts (patron_id, subscription_id, asked_at) VALUES (90, {id}, 1);",
        id = id.0
    ))
    .unwrap();
}

/// The issues of the alerts queued, in order (history-and-alerts.md, item 27).
fn alerts(data: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare(
            "SELECT a.issue FROM notices n JOIN notice_serial_issues a ON a.notice_id = n.id
             WHERE n.kind = 'SERIAL_ALERT' AND n.to_address = 'bia@example.org' ORDER BY n.id",
        )
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn generate_next_marks_issues_late_or_arrived_and_says_how_many() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    asking(data.path(), id);
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/fasciculos", id.0);
    let token = csrf(&get(address, &receiver, &path));
    let generate = |fields: &[(&str, &str)]| {
        let mut sent = vec![("csrf", token.as_str()), ("intent", "gerar")];
        sent.extend_from_slice(fields);
        post(address, &receiver, &path, &sent)
    };
    let late = generate(&[("gerar", "atrasado"), ("quantos", "1"), ("skipped", "0")]);
    assert_status(&late, 303);
    assert!(late.contains("fasciculos?gerados=1"), "{late}");
    let list = get(address, &receiver, &format!("{path}?gerados=1"));
    assert!(list.contains("1 issue generated."), "{list}");
    let row = |page: &str, number: &str| {
        let row = page.split_once(&format!(">{number}<")).unwrap().1;
        row.split_once("</tr>").unwrap().0.to_owned()
    };
    assert!(row(&list, "No. 11").contains("Late"), "{list}");
    assert!(row(&list, "No. 12").contains("Expected"), "{list}");
    // A late issue sends no alert (history-and-alerts.md, item 26).
    assert!(alerts(data.path()).is_empty());
    let wrong = generate(&[("gerar", "recebidos"), ("quantos", "0"), ("skipped", "0")]);
    assert_status(&wrong, 422);
    assert!(wrong.contains("Mark 1 to 99 issues arrived."), "{wrong}");
    let arrived = generate(&[
        ("gerar", "recebidos"),
        ("quantos", "2"),
        ("skipped", "0"),
        ("hoje", "1"),
    ]);
    assert_status(&arrived, 303);
    assert!(arrived.contains("fasciculos?gerados=2"), "{arrived}");
    let list = get(address, &receiver, &path);
    assert!(row(&list, "No. 12").contains("Arrived"), "{list}");
    assert!(row(&list, "No. 13").contains("Arrived"), "{list}");
    assert!(row(&list, "No. 14").contains("Expected"), "{list}");
    // One alert for each issue marked arrived (history-and-alerts.md, item 26).
    assert_eq!(alerts(data.path()), ["No. 12", "No. 13"]);
}

/// Makes the subscription add Items under a fictional policy, from shelving place
/// "Hemeroteca" and call number "050 R454", with Items `barcodes` already in the catalog.
fn adds_items(data: &Path, id: SubscriptionId, barcodes: &[&str]) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO circulation_policies (id, name) VALUES (40, 'Periódico novo');
         INSERT INTO sublocations (id, branch_id, name) VALUES (60, 1, 'Hemeroteca');",
    )
    .unwrap();
    db.execute(
        "UPDATE subscriptions SET adds_items = 1, sublocation_id = 60, call_number = '050 R454'
         WHERE id = ?1",
        [id.0],
    )
    .unwrap();
    db.execute(
        "INSERT INTO subscription_policies (subscription_id, new_items) VALUES (?1, 40)",
        [id.0],
    )
    .unwrap();
    for barcode in barcodes {
        db.execute(
            "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT instance_id, ?1, 1, 1, 40 FROM subscriptions WHERE id = ?2",
            rusqlite::params![barcode, id.0],
        )
        .unwrap();
    }
}

/// The value chosen in the select `name` on `page`.
fn chosen_option(page: &str, name: &str) -> String {
    let select = page
        .split_once(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("no select {name}"))
        .1
        .split_once("</select>")
        .unwrap()
        .0;
    select
        .split_once("\" selected")
        .map(|(before, _)| before.rsplit_once("value=\"").unwrap().1.to_owned())
        .unwrap_or_default()
}

#[test]
fn the_receiving_form_offers_items_prefilled_from_the_subscription() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let seventh = issue_id(data.path(), "No. 7");
    adds_items(data.path(), id, &[]);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO serial_items (item_id, issue_id)
             SELECT items.id, ?1 FROM items, subscriptions
             WHERE subscriptions.id = ?2 AND items.instance_id = subscriptions.instance_id",
            [seventh, id.0],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
    let form = get(address, &receiver, &format!("{path}?fasciculo={seventh}"));
    // No Item was made yet, so the arrived issue offers a block.
    assert!(form.contains("Items of this issue"), "{form}");
    let form = get(address, &receiver, &path);
    let key = field(&form, "issue");
    assert_eq!(chosen_option(&form, &format!("item_branch-{key}")), "1");
    assert_eq!(chosen_option(&form, &format!("item_location-{key}")), "60");
    assert_eq!(chosen_option(&form, &format!("item_policy-{key}")), "40");
    assert_eq!(field(&form, &format!("item_call_number-{key}")), "050 R454");
    assert_eq!(field(&form, &format!("item_enumeration-{key}")), "No. 11");
    assert_eq!(field(&form, &format!("item_copies-{key}")), "1");
    // The expected issue is not arrived yet: its block waits for the script to show it.
    assert!(
        form.contains("class=\"receive-items\" data-receive-items hidden"),
        "{form}"
    );
    assert!(form.contains("Empty: no barcode."), "{form}");
}

#[test]
fn receiving_makes_the_items_and_the_list_names_a_taken_barcode() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    adds_items(data.path(), id, &["R0101"]);
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
    let form = get(address, &receiver, &path);
    let key = field(&form, "issue");
    let mut fields = receiving(&form);
    for (name, value) in [
        ("item_branch", "1"),
        ("item_location", "60"),
        ("item_collection", ""),
        ("item_policy", "40"),
        ("item_call_number", "050 R454"),
        ("item_enumeration", ""),
        ("item_barcode", "R0100"),
        ("item_copy_number", ""),
        ("item_copies", "3"),
    ] {
        fields.push((format!("{name}-{key}"), value.to_owned()));
    }
    // A block the server refuses shows its reason in the block and writes nothing.
    let refused = post_with(
        address,
        &receiver,
        &path,
        &fields,
        &[("item_barcode", "ABC")],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("the barcode must end in a number"),
        "{refused}"
    );
    assert!(refused.contains("value=\"ABC\""), "{refused}");
    let refused = post_with(address, &receiver, &path, &fields, &[("item_policy", "")]);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Choose the library and the circulation policy"),
        "{refused}"
    );
    let saved = post_with(address, &receiver, &path, &fields, &[]);
    assert_status(&saved, 303);
    let location = saved
        .lines()
        .find_map(|line| {
            line.strip_prefix("location: ")
                .or_else(|| line.strip_prefix("Location: "))
        })
        .unwrap()
        .trim()
        .to_owned();
    assert!(location.contains("exemplares=2"), "{location}");
    let list = get(address, &receiver, &location);
    assert!(list.contains("2 Items made."), "{list}");
    assert!(
        list.contains("Barcode R0101 of No. 11 is already in use: that copy was not made."),
        "{list}"
    );
    let made: Vec<(String, String)> = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .prepare(
            "SELECT items.barcode, item_issues.statement FROM serial_items
             JOIN items ON items.id = serial_items.item_id
             JOIN item_issues ON item_issues.item_id = items.id ORDER BY items.id",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        made,
        [
            ("R0100".to_owned(), "No. 11".to_owned()),
            ("R0102".to_owned(), "No. 11".to_owned())
        ]
    );
}

/// The `location` header of `response`.
fn location(response: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            line.strip_prefix("location: ")
                .or_else(|| line.strip_prefix("Location: "))
        })
        .unwrap()
        .trim()
        .to_owned()
}

#[test]
fn deleting_ticked_issues_deletes_their_items_only_when_asked_and_allowed() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    adds_items(data.path(), id, &["R0201", "R0202"]);
    let ninth = issue_id(data.path(), "No. 9");
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO serial_items (item_id, issue_id) SELECT id, ?1 FROM items",
        [ninth],
    )
    .unwrap();
    // R0202 is on loan to a fictional patron, so the catalog keeps it.
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             VALUES (5, 'L-5', 'Fictícia', 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, 5, 1, '2026-12-01', '2026-12-15', 0 FROM items WHERE barcode = 'R0202';",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let path = format!("/equipe/periodicos/assinaturas/{}/fasciculos", id.0);
    let ask = |session: &str| {
        let list = get(address, session, &path);
        let token = csrf(&list);
        let tick = tick(&list, "No. 9");
        let question = post(
            address,
            session,
            &path,
            &[("csrf", &token), ("intent", "apagar"), ("fasciculo", &tick)],
        );
        (token, tick, question)
    };
    // Without the permission to delete Items, the question says they stay.
    let receiver = sign_in(address, "recebe");
    let (token, ticked, question) = ask(&receiver);
    assert!(
        question.contains("Their 2 Items stay in the catalog, without their issue."),
        "{question}"
    );
    assert!(!question.contains("name=\"exemplares\""), "{question}");
    let forged = post(
        address,
        &receiver,
        &path,
        &[
            ("csrf", &token),
            ("intent", "apagar-confirmado"),
            ("confirmado", &ticked),
            ("exemplares", "apagar"),
        ],
    );
    assert_status(&forged, 403);
    db.execute(
        "INSERT INTO staff_permissions SELECT id, 'delete_items' FROM staff_accounts
         WHERE login = 'recebe'",
        [],
    )
    .unwrap();
    let receiver = sign_in(address, "recebe");
    let (token, ticked, question) = ask(&receiver);
    assert!(question.contains("name=\"exemplares\""), "{question}");
    assert!(
        question.contains("Also delete their 2 Items."),
        "{question}"
    );
    let deleted = post(
        address,
        &receiver,
        &path,
        &[
            ("csrf", &token),
            ("intent", "apagar-confirmado"),
            ("confirmado", &ticked),
            ("exemplares", "apagar"),
        ],
    );
    assert_status(&deleted, 303);
    let list = get(address, &receiver, &location(&deleted));
    assert!(list.contains("1 issue deleted."), "{list}");
    assert!(list.contains("1 Item deleted with them."), "{list}");
    assert!(
        list.contains("Item R0202 was kept, without its issue: it is on loan."),
        "{list}"
    );
    let left: Vec<String> = db
        .prepare("SELECT barcode FROM items ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(left, ["R0202"]);
    let gone: String = db
        .query_row("SELECT barcode FROM deleted_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(gone, "R0201");
}

/// The Instance subscription `id` receives.
fn instance_of(data: &Path, id: SubscriptionId) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT instance_id FROM subscriptions WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn the_catalog_block_counts_the_subscriptions_and_opens_them_in_a_dialog() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let instance = instance_of(data.path(), id);
    let (_server, address) = start(data.path());
    // Desk staff see the catalog, so they see the subscriptions of a record too
    // (history-and-alerts.md, item 9), but not the subscription's page.
    let desk = sign_in(address, "balcao");
    // The listing reads the index, which the indexer fills shortly after start.
    let deadline = Instant::now() + Duration::from_mins(1);
    let catalog = loop {
        let page = get(address, &desk, "/equipe/acervo?q=ficticia");
        if page.contains("Revista Fictícia de Letras") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_status(&catalog, 200);
    let dialog_url = format!("/equipe/acervo/instancia/{instance}/assinaturas");
    assert!(
        catalog.contains(&format!("data-subscriptions=\"{dialog_url}\"")),
        "{catalog}"
    );
    assert!(catalog.contains("Subscription (1)"), "{catalog}");

    let dialog = get(address, &desk, &dialog_url);
    assert_status(&dialog, 200);
    assert!(dialog.contains("Revista Fictícia de Letras"), "{dialog}");
    assert!(dialog.contains("one subscription"), "{dialog}");
    assert!(
        dialog.contains(&format!("Subscription {}", id.0)),
        "{dialog}"
    );
    assert!(
        !dialog.contains("/equipe/periodicos/assinaturas/"),
        "{dialog}"
    );
    assert!(dialog.contains("<dd>Central</dd>"), "{dialog}");
    assert!(dialog.contains("<dd>No. 8</dd>"), "{dialog}");
    // The latest issues are those that arrived or are missing, newest first, three by
    // default (items 5 and 6): not the expected No. 11 nor the oldest, No. 7.
    let table = dialog.split_once("<tbody>").unwrap().1;
    let order: Vec<_> = ["No. 10", "No. 9", "No. 8"]
        .iter()
        .map(|number| table.find(&format!(">{number}<")).unwrap())
        .collect();
    assert!(order[0] < order[1] && order[1] < order[2], "{table}");
    assert!(
        !table.contains(">No. 11<") && !table.contains(">No. 7<"),
        "{table}"
    );
    assert!(table.contains("Capa rasgada"), "{table}");
    assert!(table.contains("março de 2026"), "{table}");

    // Staff who receive issues get a link to the subscription's page.
    let receiver = sign_in(address, "recebe");
    let theirs = get(address, &receiver, &dialog_url);
    assert!(
        theirs.contains(&format!("href=\"/equipe/periodicos/assinaturas/{}\"", id.0)),
        "{theirs}"
    );
    // An unknown record answers 404, and the dialog needs a session.
    assert_status(
        &get(address, &desk, "/equipe/acervo/instancia/9999/assinaturas"),
        404,
    );
    assert_status(&request(address, "GET", &dialog_url, "", ""), 303);
}

/// A record with no subscription, for the OPAC to show without the section.
fn unsubscribed(data: &Path) -> InstanceId {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let record = new_record(
        vec![WorkChange::Title("Almanaque Inventado".to_owned())],
        Vec::new(),
    )
    .unwrap();
    let instance = match submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("a new record answers with its Instance, got {other:?}"),
    };
    store.shutdown().unwrap();
    instance
}

#[test]
fn the_opac_record_shows_its_subscriptions_without_what_is_for_staff() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let instance = instance_of(data.path(), id);
    let other = unsubscribed(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "UPDATE subscriptions SET note = 'Na sala de periódicos.',
                 staff_note = 'Conferir a fatura.', call_number = '050 R454',
                 opac_issue_count = 2
                 WHERE id = {0};
             UPDATE subscription_history SET staff_note = 'Pedir o No. 8 de novo.',
                 public_note = 'Coleção completa desde 2026, exceto o No. 8.'
                 WHERE subscription_id = {0};",
            id.0
        ))
        .unwrap();
    let (_server, address) = start(data.path());
    // The OPAC needs no session (history-and-alerts.md, item 10).
    let page = request(address, "GET", &format!("/record/{instance}"), "", "");
    assert_status(&page, 200);
    let section = page.split_once("record-subscriptions").unwrap().1;
    assert!(
        section.contains("There is one subscription for this title."),
        "{section}"
    );
    assert!(section.contains("<h3>Central</h3>"), "{section}");
    for shown in [
        "<dd>050 R454</dd>",
        "to: current",
        "<dd>No. 8</dd>",
        "Na sala de periódicos.",
        "Coleção completa desde 2026, exceto o No. 8.",
        "The 2 latest issues",
    ] {
        assert!(section.contains(shown), "{shown}: {section}");
    }
    // The staff notes and the received list stay on the staff side, as in Koha's tab.
    for hidden in [
        "Conferir a fatura.",
        "Pedir o No. 8 de novo.",
        "No. 7; No. 9; No. 10",
    ] {
        assert!(!section.contains(hidden), "{hidden}: {section}");
    }
    // The subscription's own OPAC count: the two newest that arrived or are missing.
    let table = section.split_once("<tbody>").unwrap().1;
    let ten = table.find(">No. 10<").unwrap();
    let nine = table.find(">No. 9<").unwrap();
    assert!(ten < nine, "{table}");
    assert!(
        !table.contains(">No. 8<") && !table.contains(">No. 11<"),
        "{table}"
    );
    assert!(table.contains("Capa rasgada"), "{table}");
    // A record with no subscription shows no section (item 13).
    let plain = request(address, "GET", &format!("/record/{}", other.0), "", "");
    assert_status(&plain, 200);
    assert!(!plain.contains("record-subscriptions"), "{plain}");
}

#[test]
fn the_opac_issues_page_sums_up_the_subscription_and_lists_every_issue_by_year() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let instance = instance_of(data.path(), id);
    let other = unsubscribed(data.path());
    // An issue of the year before, and one with no date at all, which the page leaves out
    // as Koha drops its `manage` group (history-and-alerts.md, item 11).
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO serial_issues (subscription_id, status, planned, published,
                 value_x, value_y, value_z, number)
             VALUES ({0}, 'arrived', '2025-12-15', '2025-12-15', 6, 0, 0, 'No. 6'),
                    ({0}, 'not_issued', NULL, NULL, 99, 0, 0, 'No. 99');",
            id.0
        ))
        .unwrap();
    let (_server, address) = start(data.path());
    let record = request(address, "GET", &format!("/record/{instance}"), "", "");
    let issues_url = format!("/record/{instance}/issues");
    assert!(
        record.contains(&format!("href=\"{issues_url}\"")),
        "{record}"
    );
    let page = request(address, "GET", &issues_url, "", "");
    assert_status(&page, 200);
    assert!(page.contains("Revista Fictícia de Letras"), "{page}");
    // The summary (Koha's simplified view).
    let summary = page.split_once("Every issue by year").unwrap().0;
    for shown in [
        "<h3>Central</h3>",
        "The first subscription was started on",
        "Available issues",
        "<dd>No. 7; No. 9; No. 10</dd>",
        "Unavailable issues",
        "<dd>No. 8</dd>",
    ] {
        assert!(summary.contains(shown), "{shown}: {summary}");
    }
    // Every issue by year (Koha's full view): the newest year open, the others folded.
    let years = page.split_once("Every issue by year").unwrap().1;
    let (before_older, year_2025) = years.split_once("<summary>2025").unwrap();
    let year_2026 = before_older.split_once("<summary>2026").unwrap().1;
    assert!(
        years.contains("<details class=\"serial-year\" open>\n    <summary>2026"),
        "{years}"
    );
    assert!(
        years.contains("<details class=\"serial-year\">\n    <summary>2025"),
        "{years}"
    );
    let positions: Vec<_> = ["No. 11", "No. 10", "No. 9", "No. 8", "No. 7"]
        .iter()
        .map(|number| year_2026.find(&format!(">{number}<")).unwrap())
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{year_2026}"
    );
    // The "published on" text stands for the date when there is one.
    assert!(year_2026.contains(">março de 2026<"), "{year_2026}");
    assert!(year_2025.contains(">No. 6<"), "{year_2025}");
    assert!(!page.contains("No. 99"), "{page}");
    // One subscription: no column names it.
    assert!(!years.contains(">Subscription<"), "{years}");
    // A record with no subscription, or none at all, has no issues page (item 13).
    for missing in [
        format!("/record/{}/issues", other.0),
        "/record/9999/issues".to_owned(),
    ] {
        assert_status(&request(address, "GET", &missing, "", ""), 404);
    }
}

#[test]
fn a_record_the_opac_hides_shows_neither_its_subscriptions_nor_its_issues() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    let instance = instance_of(data.path(), id);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE instances SET opac_hidden = 1 WHERE id = ?1",
            [instance],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    for path in [
        format!("/record/{instance}"),
        format!("/record/{instance}/issues"),
    ] {
        assert_status(&request(address, "GET", &path, "", ""), 404);
    }
}
