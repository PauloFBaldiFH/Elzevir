// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check terminals under Administration, through the running server and a terminal
//! that connects to it (docs/specs/circulation/sip2.md, items 40 and 41).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const LIST: &str = "/equipe/admin/autoatendimento";
const NEW: &str = "/equipe/admin/autoatendimento/novo";
const PASSWORD: &str = "synthetic-password";

/// The accounts, in the order of their numbers, and a branch.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    for (login, permission) in [
        ("chefe", Permission::SelfCheckTerminals),
        ("totem", Permission::OperateDesk),
        ("semfuncao", Permission::CirculationBackOffice),
    ] {
        submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }));
    }
    submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
        NamedCode {
            table: CodeTable::Branch,
            code: "Central".to_owned(),
            name: "Central".to_owned(),
        },
    ])));
    store.shutdown().unwrap();
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn at(address: SocketAddr, login: &str) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{body}", self.csrf);
        request(self.address, "POST", path, &headers, &body)
    }

    /// The list, once it says `part`: a connection is counted just after it is answered.
    fn list_saying(&self, part: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let page = self.get(LIST);
            if page.contains(part) {
                return page;
            }
            assert!(Instant::now() < deadline, "{part}: {page}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

/// The form's fields for the terminal of `account`.
fn typed(name: &str, account: i64, more: &str) -> String {
    format!(
        "nome={name}&conta={account}&filial=1&ligado=sim&fim=cr&codificacao=utf-8\
         &excesso=recusar&acao=salvar{more}"
    )
}

/// Sends `message` and reads the first two characters of the answer.
fn say(terminal: &mut BufReader<TcpStream>, message: &str) -> String {
    terminal
        .get_mut()
        .write_all(format!("{message}\r").as_bytes())
        .unwrap();
    let mut answer = Vec::new();
    terminal.read_until(b'\r', &mut answer).unwrap();
    String::from_utf8(answer)
        .unwrap()
        .trim()
        .chars()
        .take(2)
        .collect()
}

#[test]
fn a_terminal_is_kept_on_the_screen_and_what_it_does_is_seen_there() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[sip2]\nlisten = \"127.0.0.1:0\"\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let output = std::fs::read_to_string(data.path().join("output.log")).unwrap();
    let machines: SocketAddr = output
        .lines()
        .find_map(|line| line.strip_prefix("SIP2 on "))
        .unwrap()
        .parse()
        .unwrap();
    let connect = || BufReader::new(TcpStream::connect(machines).unwrap());
    let login = format!("9300CNtotem|CO{PASSWORD}|");
    let desk = Desk::at(address, "chefe");

    let page = desk.get(LIST);
    assert!(page.contains("No terminals yet."), "{page}");
    assert!(page.contains("The machines connect to:"), "{page}");
    // Before it is in the register, the account alone opens nothing.
    assert_eq!(say(&mut connect(), &login), "94");

    let page = desk.get(NEW);
    for part in [
        ">totem<",
        ">semfuncao (may not operate the desk)<",
        ">Central<",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let saved = desk.post(NEW, &typed("Entrada", 2, ""));
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(&format!("{LIST}?feito=salvo"));
    for part in [
        "Terminal saved.",
        "1 terminal<",
        ">Entrada<",
        "<code>totem</code>",
        ">Not connected<",
        ">None since the server started<",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }

    // It signs in with no restart, and the screen follows it.
    let mut machine = connect();
    assert_eq!(say(&mut machine, &login), "94");
    let page = desk.list_saying(">Connected<");
    assert!(
        page.contains("Sign-in of the machine, answered, "),
        "{page}"
    );
    assert_eq!(say(&mut machine, "9900302.00"), "98");
    desk.list_saying("Check of the connection, answered, ");
    drop(machine);
    desk.list_saying(">Not connected<");

    // A wrong password in the machine is told, and no password is ever shown.
    assert_eq!(say(&mut connect(), "9300CNtotem|COerrada|"), "94");
    let page = desk.list_saying("refused: check the login and the password");
    for secret in [PASSWORD, "errada"] {
        assert!(!page.contains(secret), "{page}");
    }

    // Changed over an old version: nothing is written, and what was typed stays.
    let one = format!("{LIST}/1");
    let page = desk.get(&one);
    assert!(page.contains("value=\"cr\" selected"), "{page}");
    assert!(page.contains("value=\"utf-8\" selected"), "{page}");
    assert!(page.contains("value=\"recusar\" selected"), "{page}");
    let off = "nome=Sala&conta=2&filial=1&fim=crlf&codificacao=latin-1&excesso=credito&acao=salvar";
    assert!(has_status(
        &desk.post(&one, &format!("row_version=1&{off}")),
        303
    ));
    desk.list_saying(">Turned off<");
    let stale = desk.post(&one, &typed("Outro", 2, "&row_version=1"));
    assert!(has_status(&stale, 422), "{stale}");
    for part in [
        "someone changed this terminal meanwhile",
        "value=\"Outro\"",
        "name=\"row_version\" value=\"2\"",
        "data-unsaved=\"true\"",
    ] {
        assert!(stale.contains(part), "{part}: {stale}");
    }

    let deleted = desk.post(&one, "row_version=2&acao=retirar");
    assert!(has_status(&deleted, 303), "{deleted}");
    assert!(desk.get(LIST).contains("No terminals yet."));
    assert!(has_status(&desk.get(&one), 404));
    let late = desk.post(&one, &typed("Sala", 2, "&row_version=2"));
    assert!(late.contains("feito=sumiu"), "{late}");

    let history = desk.get(&format!("{LIST}/historico"));
    for line in [
        "Self-check terminal “Entrada” added",
        "Self-check terminal “Sala” saved",
        "Self-check terminal “Sala” deleted",
        "3 entries",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
}

#[test]
fn a_terminal_that_cannot_be_is_refused_with_its_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::at(address, "chefe");
    let page = desk.get(LIST);
    assert!(page.contains("No machine can connect now"), "{page}");

    // An account that may not operate the desk is kept, and the list says what is wrong.
    assert!(has_status(&desk.post(NEW, &typed("Porta", 3, "")), 303));
    let page = desk.get(LIST);
    assert!(
        page.contains("its staff account may not operate the desk"),
        "{page}"
    );
    for (body, said, field) in [
        (typed("", 2, ""), "the name has 1 to 80 characters", "nome"),
        (
            typed("porta", 2, ""),
            "another terminal is already named porta",
            "nome",
        ),
        (
            typed("B", 3, ""),
            "this account is already of the terminal Porta",
            "conta",
        ),
        (
            typed("B", 99, ""),
            "this staff account no longer exists",
            "conta",
        ),
        (
            typed("B", 2, "&perdao=6"),
            "has two digits, such as 06, and what was typed is 6",
            "perdao",
        ),
        (
            typed("B", 2, "").replace("filial=1", "filial=9"),
            "this branch no longer exists",
            "filial",
        ),
    ] {
        let answer = desk.post(NEW, &body);
        assert!(has_status(&answer, 422), "{body}: {answer}");
        assert!(answer.contains(said), "{body}: {answer}");
        let (_, input) = answer.split_once(&format!("name=\"{field}\"")).unwrap();
        let input = input.lines().next().unwrap();
        assert!(input.contains("aria-invalid=\"true\""), "{body}: {input}");
    }
    assert!(has_status(&desk.post(NEW, "acao=retirar"), 400));
    assert!(has_status(
        &desk.post(NEW, &typed("B", 2, "").replace("fim=cr", "fim=lf")),
        400
    ));
    let forged = Desk {
        csrf: "other".to_owned(),
        session: desk.session.clone(),
        address,
    };
    assert!(has_status(&forged.post(NEW, &typed("B", 2, "")), 403));

    // Without the permission, the page that explains; without a session, the sign-in.
    let (session, _) = sign_in(address, "semfuncao", PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    let refused = request(address, "GET", LIST, &headers, "");
    assert!(has_status(&refused, 403), "{refused}");
    assert!(refused.contains("terminals"), "{refused}");
    assert!(has_status(&request(address, "GET", LIST, "", ""), 303));
}

/// Koha's file, with invented names: what is shown, what is added and what never appears.
#[test]
fn the_terminals_of_koha_are_pasted_seen_and_added_without_their_passwords() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::at(address, "chefe");
    let import = format!("{LIST}/importar");
    assert!(desk.get(LIST).contains(&format!("href=\"{import}\"")));
    let paste = |text: &str| {
        let text: String = url_encoded(text);
        desk.post(&import, &format!("acao=ler&texto={text}"))
    };
    let file = "<accounts>
        <login id=\"totem\" password=\"SEGREDO1\" institution=\"NORTE\" terminator=\"CR\"
               encoding=\"utf8\" disallow_overpayment=\"1\" payment_type_writeoff=\"06\"
               checked_in_ok=\"1\"/>
        <login id=\"semfuncao\" password=\"SEGREDO2\" institution=\"NORTE\"/>
        <login id=\"ninguem\" password=\"SEGREDO3\" institution=\"NORTE\"/>
        </accounts>";
    let page = paste(file);
    assert!(has_status(&page, 200), "{page}");
    for part in [
        "The text has 3 terminals.",
        "<td>NORTE</td>",
        "<code>checked_in_ok</code>",
        "value=\"1\" selected>Central<",
        "its staff account may not operate the desk",
        "No staff account has this login.",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(!page.contains("SEGREDO"), "{page}");
    assert!(desk.get(LIST).contains("No terminals yet."));

    // Text that is no such file is refused, and is not sent back either.
    for (text, said) in [
        (
            "<accounts><login password=\"SEGREDO4\"",
            "a piece of it is missing",
        ),
        ("SEGREDO5", "the text has no terminal"),
    ] {
        let page = paste(text);
        assert!(has_status(&page, 422), "{page}");
        assert!(page.contains(said), "{said}: {page}");
        assert!(!page.contains("SEGREDO"), "{page}");
    }

    let row = "login-0=totem&instituicao-0=NORTE&fim-0=cr&codificacao-0=utf-8\
               &excesso-0=recusar&perdao-0=06&sobra-0=checked_in_ok";
    let page = desk.post(
        &import,
        &format!("acao=incluir&{row}&incluir-0=sim&filial-0="),
    );
    assert!(has_status(&page, 422), "{page}");
    assert!(
        page.contains("choose the branch of the terminal totem"),
        "{page}"
    );
    assert!(page.contains("<code>checked_in_ok</code>"), "{page}");
    let page = desk.post(&import, &format!("acao=incluir&{row}&filial-0=1"));
    assert!(page.contains("no terminal is ticked"), "{page}");
    let odd = row.replace("fim-0=cr", "fim-0=lf");
    let page = desk.post(
        &import,
        &format!("acao=incluir&{odd}&incluir-0=sim&filial-0=1"),
    );
    assert!(has_status(&page, 400), "{page}");

    let added = format!("acao=incluir&{row}&incluir-0=sim&filial-0=1");
    assert!(desk.post(&import, &added).contains("feito=incluidos"));
    let page = desk.get(&format!("{LIST}/1"));
    for part in [
        "name=\"nome\" value=\"totem\"",
        "value=\"cr\" selected",
        "value=\"utf-8\" selected",
        "value=\"recusar\" selected",
        "name=\"perdao\" value=\"06\"",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let again = paste(file);
    assert!(
        again.contains("The terminal of this account is already here."),
        "{again}"
    );
    let history = desk.get(&format!("{LIST}/historico"));
    assert!(
        history.contains("Self-check terminal “totem” added"),
        "{history}"
    );
    assert!(!history.contains("SEGREDO"), "{history}");
}

/// `text` as a form sends it.
fn url_encoded(text: &str) -> String {
    let bytes: Vec<_> = text.bytes().map(|byte| format!("%{byte:02X}")).collect();
    bytes.concat()
}
