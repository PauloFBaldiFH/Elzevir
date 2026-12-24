// SPDX-License-Identifier: GPL-3.0-or-later
//! The delivery of the results of a schedule, at its screens and on the real server
//! (docs/specs/operations/reports.md, "Delivery of a report").

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, start, start_with};
use super::institution::{Who, only_runs, refuses};
use super::kept::led_to;
use super::{STUDIO, keep, stacks};

const SENT: &str = "/equipe/relatorios/entregas";
const DESTINATIONS: &str = "/equipe/relatorios/destinos";
const DAILY: &str = "quando=semana&dia=1&dia=2&dia=3&dia=4&dia=5&dia=6&dia=7&mes=1&hora=00:00";
const ANSWERS: &str = "q.codes=C0001%0AC0002%0AC0003&q.branch=71&q.since=2026-02-01&q.price=1";

fn also(db: &rusqlite::Connection, login: &str, permission: &str) {
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
        [login, permission],
    )
    .unwrap();
}

/// The message with its parts as they were before they were encoded to travel.
fn readable(message: &str) -> String {
    let mut text = message.replace("=\r\n", "").replace("=3D", "=");
    for part in message.split("\r\n\r\n") {
        let code: String = part
            .split("\r\n--")
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        if let Ok(bytes) = STANDARD.decode(code) {
            text += &String::from_utf8_lossy(&bytes);
        }
    }
    text
}

/// Answers one SMTP conversation; each message it takes goes to `messages`.
fn converse(stream: TcpStream, messages: &Sender<String>) {
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    writer.write_all(b"220 fake\r\n").unwrap();
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let command = line.to_ascii_uppercase();
        let answer: &[u8] = if command.starts_with("DATA") {
            writer.write_all(b"354 go on\r\n").unwrap();
            let mut message = String::new();
            loop {
                let mut data = String::new();
                if reader.read_line(&mut data).unwrap_or(0) == 0 || data == ".\r\n" {
                    break;
                }
                message.push_str(&data);
            }
            drop(messages.send(readable(&message)));
            b"250 queued\r\n"
        } else if command.starts_with("QUIT") {
            drop(writer.write_all(b"221 bye\r\n"));
            return;
        } else {
            b"250 ok\r\n"
        };
        if writer.write_all(answer).is_err() {
            return;
        }
        line.clear();
    }
}

/// Gives the library a mail server on this machine.
fn mail_server(data: &Path) -> Receiver<String> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, messages) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            converse(stream, &sender);
        }
    });
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
             port = {port}\nsecurity = \"none\"\n"
        ),
    )
    .unwrap();
    messages
}

#[test]
fn an_administrator_keeps_the_destinations() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    also(&db, "sender", "system");
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    assert_status(&Who::new(addr, "other").get(DESTINATIONS), 403);
    let refused =
        Who::new(addr, "other").post(DESTINATIONS, "acao=criar&nome=X&email=x@example.org");
    assert_status(&refused, 403);

    let page = sender.get(DESTINATIONS);
    for words in ["No destination was created yet", "has no mail server"] {
        assert!(page.contains(words), "{words}: {page}");
    }
    let page = sender.post(DESTINATIONS, "acao=criar&nome=School&email=school");
    refuses(&page, "an e-mail address like");
    assert!(page.contains("value=\"School\""), "{page}");
    let made = "acao=criar&nome=School&email=school@example.org&pessoal=sim";
    let page = sender.post(DESTINATIONS, made);
    assert_status(&page, 200);
    assert!(page.contains("Gets it (marked by sender)"), "{page}");
    refuses(
        &sender.post(DESTINATIONS, made),
        "Another destination has this name",
    );

    let change = "acao=alterar&destino=1&nome=The+school&email=school@example.org";
    let page = sender.post(DESTINATIONS, change);
    assert!(page.contains("Does not get it"), "{page}");
    let history = sender.get(&format!("{DESTINATIONS}/1/historico"));
    for words in [
        "History of the destination “The school”",
        "Created the destination &#34;School&#34;, marked for personal data",
        "Changed the destination &#34;The school&#34;, without personal data",
    ] {
        assert!(history.contains(words), "{words}: {history}");
    }
    // The name it had is not the one it has.
    let old = sender.post(DESTINATIONS, "acao=apagar&destino=1&nome=School");
    refuses(&old, "Nothing changed");
    let page = sender.post(DESTINATIONS, "acao=apagar&destino=1&nome=The+school");
    assert!(page.contains("The destination was deleted."), "{page}");
    let gone = sender.get(&format!("{DESTINATIONS}/1/historico"));
    assert!(gone.contains("destination 1, which was deleted"), "{gone}");
}

#[test]
fn a_schedule_offers_only_who_can_get_its_result() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("Shelf");
    let list = format!("{STUDIO}/1/agendas");
    // A report of one's own goes only to oneself, and to no address without a mail server.
    let page = sender.get(&list);
    assert!(page.contains("> sender</label>"), "{page}");
    assert!(!page.contains("> recipient</label>"), "{page}");
    assert!(page.contains("the library needs a mail server"), "{page}");
    let recipient: i64 = db
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = 'recipient'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let to_other = format!("nome=Daily&{DAILY}&{ANSWERS}&conta={recipient}");
    assert_status(&sender.post(&list, &to_other), 409);

    assert_status(&sender.give(1, "Shelf", "grupo=&subgrupo="), 303);
    led_to(&sender.post(&list, &format!("{to_other}&vazio=sim")), &list);
    let form = sender.get(&format!("{list}/1"));
    let picked = format!("name=\"conta\" value=\"{recipient}\" checked");
    assert!(form.contains(&picked), "{form}");
    assert!(
        form.contains("name=\"vazio\" value=\"sim\" checked"),
        "{form}"
    );
    let many: Vec<_> = (1..12).map(|id| format!("conta={id}")).collect();
    let many = many.join("&");
    let page = sender.post(&list, &format!("nome=Many&{DAILY}&{ANSWERS}&{many}"));
    refuses(&page, "Pick up to 10 accounts");
}

#[test]
fn an_account_gives_the_address_for_its_messages() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let recipient = Who::new(addr, "recipient");
    let page = recipient.get(SENT);
    assert!(page.contains("Nothing was sent to you"), "{page}");
    refuses(
        &recipient.post(SENT, "email=recipient"),
        "This is not an e-mail address",
    );
    let page = recipient.post(SENT, "email=recipient@example.org");
    assert!(page.contains("The address was saved."), "{page}");
    assert!(
        recipient
            .get(SENT)
            .contains("value=\"recipient@example.org\"")
    );
    assert!(!Who::new(addr, "other").get(SENT).contains("recipient@"));
    let page = recipient.post(SENT, "email=");
    assert!(page.contains("You no longer get messages."), "{page}");
}

/// An account that gives its address, as the field that picks it.
fn gives_an_address(db: &rusqlite::Connection, addr: SocketAddr, login: &str) -> String {
    let account = Who::new(addr, login);
    let set = account.post_from(SENT, SENT, &format!("email={login}@example.org"));
    assert_status(&set, 200);
    let id: i64 = db
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = ?1",
            [login],
            |row| row.get(0),
        )
        .unwrap();
    format!("conta={id}")
}

#[test]
fn a_result_reaches_each_as_it_may() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Fictional', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
         VALUES (71, 'P71', 'Lispector', 'Ada', 71, 71, '2020-01-01', '2099-01-01');
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 71 FROM staff_accounts WHERE login IN ('sender', 'recipient');",
    )
    .unwrap();
    for (login, permission) in [
        ("sender", "system"),
        ("sender", "see_patrons"),
        ("recipient", "see_patrons"),
    ] {
        also(&db, login, permission);
    }
    only_runs(&db, "other", &["report_export"]);
    let messages = mail_server(data.path());
    let settings = data.path().join("server.toml");
    let public = "[server]\npublic_address = \"https://acervo.example.org\"\n";
    std::fs::write(&settings, public).unwrap();
    let more = ["--config", settings.to_str().unwrap()];
    let (server, addr) = start_with(data.path(), &more);
    let sender = Who::new(addr, "sender");
    for (name, personal) in [("School", ""), ("Council", "&pessoal=sim")] {
        let fields = format!("acao=criar&nome={name}&email={name}@example.org{personal}");
        assert_status(&sender.post(DESTINATIONS, &fields), 200);
    }
    let ids = ["recipient", "other"].map(|login| gives_an_address(&db, addr, login));
    let ids = ids.join("&");
    sender.keep("Shelf");
    let surnames = json!({"version": 2, "entity": "patron",
        "show": {"rows": {"columns": [{"field": "surname"}]}}});
    assert_status(&keep(addr, &sender.cookie, "Readers", &surnames), 303);
    for (report, name, answers) in [(1, "Shelf", ANSWERS), (2, "Readers", "")] {
        assert_status(&sender.give(report, name, "grupo=&subgrupo="), 303);
        let list = format!("{STUDIO}/{report}/agendas");
        let fields = format!("nome=Daily&{DAILY}&{answers}&{ids}&destino=1&destino=2");
        led_to(&sender.post(&list, &fields), &list);
    }
    drop(server);
    db.execute_batch("UPDATE report_schedules SET since = '2020-01-01T00:00:00Z'")
        .unwrap();
    let (_server, addr) = start_with(data.path(), &more);

    let next = || messages.recv_timeout(Duration::from_mins(1)).unwrap();
    // The shelf is of no patron: a file goes to whoever may take one.
    let shelf = [next(), next(), next(), next()];
    let to = |all: &[String], who: &str| {
        let header = format!("To: {who}@example.org");
        let found = all.iter().find(|message| message.contains(&header));
        found.unwrap_or_else(|| panic!("{who}: {all:?}")).clone()
    };
    for who in ["other", "School", "Council"] {
        let message = to(&shelf, who);
        assert!(message.contains("C0003"), "{message}");
        assert!(message.contains("Shelf.csv"), "{message}");
    }
    let link = to(&shelf, "recipient");
    assert!(!link.contains("C0003"), "{link}");
    let address = "https://acervo.example.org/equipe/relatorios/estudio/1/guardados/";
    assert!(link.contains(address), "{link}");

    // One of patrons is a link for an account, and goes only to who is marked for it.
    let readers = [next(), next()];
    let link = to(&readers, "recipient");
    assert!(link.contains("personal data of patrons"), "{link}");
    assert!(!link.contains("Lispector"), "{link}");
    let file = to(&readers, "Council");
    assert!(file.contains("Lispector"), "{file}");
    assert!(file.contains("Do not pass it on"), "{file}");
    let nothing = messages.recv_timeout(Duration::from_secs(1));
    assert!(nothing.is_err(), "{nothing:?}");

    let sender = Who::new(addr, "sender");
    let page = sender.get(&format!("{STUDIO}/2/agendas"));
    for words in [
        "recipient: got a message with the link",
        "other: not delivered: the account has no permission",
        "School: not delivered: the result has personal data",
        "Council: got a message with the file",
    ] {
        assert!(page.contains(words), "{words}: {page}");
    }
    let history = sender.get(&format!("{STUDIO}/2/alteracoes"));
    let words = "Council: got a message with the file. Patron data in the result: ";
    assert!(history.contains(words), "{history}");
    let sent = Who::new(addr, "recipient").get(SENT);
    for words in [">Readers<", ">Shelf<", "3 lines"] {
        assert!(sent.contains(words), "{words}: {sent}");
    }
    let other = Who::new(addr, "other").get(SENT);
    assert!(!other.contains(">Readers<"), "{other}");
}
