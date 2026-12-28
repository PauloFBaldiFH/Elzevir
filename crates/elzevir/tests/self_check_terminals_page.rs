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

/// Four wrong passwords after a first one, and then the right one, which is not looked at.
fn waits_after_five(connect: &dyn Fn() -> BufReader<TcpStream>, login: &str) {
    for _ in 0..4 {
        assert_eq!(say(&mut connect(), "9300CNtotem|COerrada|"), "94");
    }
    assert_eq!(say(&mut connect(), login), "94");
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
    waits_after_five(&connect, &login);
    desk.list_saying(
        "Correct the password in the machine; it signs in by itself within 15 minutes",
    );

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

/// A certificate for `localhost` that ends in `year`, and its key, as the files of the folder.
fn certificate(data: &Path, year: i32) -> Vec<u8> {
    let mut asked = rcgen::CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    asked.not_before = rcgen::date_time_ymd(2020, 1, 1);
    asked.not_after = rcgen::date_time_ymd(year, 1, 1);
    let key = rcgen::KeyPair::generate().unwrap();
    let signed = asked.self_signed(&key).unwrap();
    // The key first: the server reads both again when either changed.
    std::fs::write(data.join("sip2.key"), key.serialize_pem()).unwrap();
    std::fs::write(data.join("sip2.crt"), signed.pem()).unwrap();
    signed.der().to_vec()
}

/// What the machine that trusts `trusted` hears back to its login, or why it gave up.
fn login_securely(machines: SocketAddr, trusted: &[u8], login: &str) -> Result<String, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(trusted.to_vec().into()).unwrap();
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = "localhost".try_into().unwrap();
    let client = rustls::ClientConnection::new(std::sync::Arc::new(config), name).unwrap();
    let mut line = rustls::StreamOwned::new(client, TcpStream::connect(machines).unwrap());
    line.write_all(format!("{login}\r").as_bytes())
        .map_err(|error| error.to_string())?;
    let mut answer = Vec::new();
    BufReader::new(line)
        .read_until(b'\r', &mut answer)
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8(answer).unwrap().trim().to_owned())
}

/// The secure connection, its certificate that ends and the one that replaces it (item 43).
#[test]
fn the_connection_is_secure_when_the_library_has_a_certificate() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let ended = certificate(data.path(), 2021);
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[sip2]\nlisten = \"127.0.0.1:0\"\ncertificate = \"sip2.crt\"\nkey = \"sip2.key\"\n",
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
    let login = format!("9300CNtotem|CO{PASSWORD}|");
    let desk = Desk::at(address, "chefe");
    assert!(has_status(&desk.post(NEW, &typed("Entrada", 2, "")), 303));

    // An ended certificate does not keep the server from starting: the screen says it, and
    // the machine that checks refuses it.
    let page = desk.get(LIST);
    assert!(
        page.contains("The certificate of the secure connection ended on"),
        "{page}"
    );
    let refused = login_securely(machines, &ended, &login).unwrap_err();
    assert!(refused.contains("expired"), "{refused}");

    // The new certificate goes in the same files, with no restart.
    let good = certificate(data.path(), 2099);
    assert_eq!(
        login_securely(machines, &good, &login),
        Ok("941".to_owned())
    );
    let page = desk.list_saying("The connection is secure (TLS).");
    assert!(
        page.contains("Sign-in of the machine, answered, "),
        "{page}"
    );

    // Files that are wrong leave the one in use.
    std::fs::write(data.path().join("sip2.crt"), "half a cert").unwrap();
    assert_eq!(
        login_securely(machines, &good, &login),
        Ok("941".to_owned())
    );

    // A machine without TLS hears nothing, and its password goes nowhere.
    let mut open = TcpStream::connect(machines).unwrap();
    open.write_all(format!("{login}\r").as_bytes()).unwrap();
    let mut heard = Vec::new();
    // The server may close with a reset, which is an answer too: nothing was said in clear.
    drop(std::io::Read::read_to_end(&mut open, &mut heard));
    assert!(!heard.starts_with(b"94"), "{heard:?}");
}

/// The bins of a sorter: a rule is written, refused, raised and deleted, each time saying so.
#[test]
fn the_bins_of_a_sorter_are_kept_on_the_screen() {
    const BINS: &str = "/equipe/admin/autoatendimento/separacao";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::at(address, "chefe");
    let new = format!("{BINS}/nova");
    assert!(desk.get(LIST).contains(&format!("href=\"{BINS}\"")));
    let page = desk.get(BINS);
    assert!(page.contains("No rules yet"), "{page}");
    let page = desk.get(&new);
    assert!(page.contains(">Terminals of Central<"), "{page}");

    let rule = |bin: &str, from: &str, to: &str| {
        format!(
            "alvo=f1&caixa={bin}&politica-e=sim&politica=&colecao-e=sim&colecao=&local-e=sim\
             &local=&filial-e=nao&filial=&de={from}&de-inclui=sim&ate={to}&acao=salvar"
        )
    };
    for (typed, why) in [
        (rule("1", "", ""), "the rule asks for nothing of the Item"),
        (rule("1", "R 8", ""), "R 8 is not a class number"),
        (rule("1", "400", "300"), "no class number is in this range"),
        (rule("1%7C2", "300", ""), "without the | sign"),
        (
            rule("1", "300", "").replace("alvo=f1", "alvo="),
            "choose the terminals",
        ),
    ] {
        let page = desk.post(&new, &typed);
        assert!(has_status(&page, 422), "{page}");
        assert!(page.contains(why), "{why}: {page}");
    }
    let page = desk.post(&new, &rule("7", "R 8", ""));
    for kept in [
        "value=\"7\"",
        "value=\"R 8\"",
        "aria-invalid=\"true\" autofocus",
    ] {
        assert!(page.contains(kept), "{kept}: {page}");
    }
    assert!(has_status(&desk.post(&new, &rule("1", "300", "400")), 303));
    let of_branch = rule("2", "", "").replace("&filial=&", "&filial=1&");
    assert!(has_status(&desk.post(&new, &of_branch), 303));
    let page = desk.get(&format!("{BINS}?feito=salvo"));
    for part in [
        "Rule saved.",
        "2 rules",
        "Class number from 300",
        "Class number before 400",
        "Branch the Item belongs to: any other than Central",
        "Move up the rule 2, of bin 2",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let second = format!("{BINS}/2");
    let raised = desk.post(&second, "row_version=1&acao=subir");
    assert!(raised.contains("?feito=subiu"), "{raised}");
    assert!(desk.get(BINS).contains("Move up the rule 2, of bin 1"));
    // The page of before the move no longer changes anything, and what was typed stays.
    let stale = desk.post(&second, "row_version=1&acao=subir");
    assert!(stale.contains("?feito=mudou"), "{stale}");
    let changed = format!("{}&row_version=1", rule("5", "100", ""));
    let conflict = desk.post(&second, &changed);
    assert!(has_status(&conflict, 422), "{conflict}");
    assert!(
        conflict.contains("someone changed this rule meanwhile"),
        "{conflict}"
    );
    assert!(conflict.contains("value=\"100\""), "{conflict}");
    let removed = desk.post(&second, "row_version=2&acao=retirar");
    assert!(removed.contains("?feito=retirado"), "{removed}");
    assert!(
        desk.post(&second, "row_version=2&acao=retirar")
            .contains("?feito=sumiu")
    );
    let history = desk.get("/equipe/admin/autoatendimento/historico");
    for part in ["“2” moved up", "“2” deleted", "“1” added"] {
        assert!(history.contains(part), "{part}: {history}");
    }
    let other = Desk::at(address, "semfuncao");
    assert!(has_status(&other.get(BINS), 403));
}

/// Files that cannot be used stop the server at the start, which says why and not the key.
#[test]
fn the_server_does_not_start_with_a_certificate_it_cannot_read() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    certificate(data.path(), 2099);
    let key = std::fs::read_to_string(data.path().join("sip2.key")).unwrap();
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[sip2]\nlisten = \"127.0.0.1:0\"\ncertificate = \"sip2.crt\"\nkey = \"sip2.key\"\n",
    )
    .unwrap();
    let told = || {
        let done = std::process::Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data.path())
            .args(["--listen", "127.0.0.1:0"])
            .output()
            .unwrap();
        assert!(!done.status.success());
        String::from_utf8_lossy(&done.stderr).into_owned()
    };
    // The key of another certificate.
    let other = tempfile::tempdir().unwrap();
    certificate(other.path(), 2099);
    std::fs::copy(other.path().join("sip2.key"), data.path().join("sip2.key")).unwrap();
    let error = told();
    assert!(
        error.contains("the certificate and its key do not match"),
        "{error}"
    );
    std::fs::write(data.path().join("sip2.key"), key.replace("BEGIN", "BEGAN")).unwrap();
    let error = told();
    assert!(error.contains("not a private key in PEM"), "{error}");
    let secret = key.lines().nth(1).unwrap();
    assert!(!error.contains(secret), "{error}");
    std::fs::remove_file(data.path().join("sip2.crt")).unwrap();
    assert!(told().contains("sip2.crt"));
}

/// `text` as a form sends it.
fn url_encoded(text: &str) -> String {
    let bytes: Vec<_> = text.bytes().map(|byte| format!("%{byte:02X}")).collect();
    bytes.concat()
}
