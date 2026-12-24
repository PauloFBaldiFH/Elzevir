// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir draft-search` against local stand-in SRU and Z39.50 servers
//! (docs/specs/catalog/draft-sources.md, items 11 to 23, and cliente-z3950.md,
//! items 25 and 26).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const TWO_RECORDS: &str = include_str!("../../elzevir-sources/tests/data/sru-1.2-two-records.xml");
const AUTHORITIES: &str = include_str!("../../elzevir-sources/tests/data/sru-1.2-authorities.xml");
const Z3950_ANSWERS: [&[u8]; 3] = [
    include_bytes!("../../elzevir-sources/tests/data/z3950-init-accepted.ber"),
    include_bytes!("../../elzevir-sources/tests/data/z3950-search-found.ber"),
    include_bytes!("../../elzevir-sources/tests/data/z3950-present-records.ber"),
];

/// Reads one whole BER message from the client.
fn message(stream: &mut TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        if let Some(length) = elzevir_sources::ber::frame_length(&bytes).unwrap()
            && bytes.len() >= length
        {
            return bytes;
        }
        let mut byte = [0_u8; 1];
        stream.read_exact(&mut byte).unwrap();
        bytes.extend_from_slice(&byte);
    }
}

/// Starts a stand-in Z39.50 server that answers each message with the next recorded
/// one: its address and the first byte (the tag) of every message it received.
fn z3950() -> (std::net::SocketAddr, std::thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let seen = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut tags = Vec::new();
        for answer in Z3950_ANSWERS {
            let asked = message(&mut stream);
            tags.push(*asked.first().unwrap());
            stream.write_all(answer).unwrap();
        }
        // Asked for the rest of the page, it closes the connection.
        let rest = message(&mut stream);
        tags.push(*rest.first().unwrap());
        tags
    });
    (address, seen)
}

/// Answers every request with `body`, and keeps the request lines.
fn answer(stream: TcpStream, seen: &Mutex<Vec<String>>, body: &str) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim_end().is_empty() {
            break;
        }
    }
    seen.lock()
        .unwrap()
        .push(request_line.trim_end().to_owned());
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

/// Starts the stand-in on a free local port: its URL and the requests it saw.
fn sru() -> (String, Arc<Mutex<Vec<String>>>) {
    sru_answering(TWO_RECORDS)
}

/// A stand-in that answers every request with `body`.
fn sru_answering(body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/sru", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            answer(stream, &kept, body);
        }
    });
    (url, seen)
}

fn draft_search(data: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["draft-search", "--data-dir", data])
        .args(args)
        // The stand-in is local: no proxy between the two.
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_configured_servers_answer_from_the_command_line() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    let none = draft_search(data, &["--isbn", "9780000000002"]);
    assert!(!none.status.success());
    assert!(text(&none.stderr).contains("no draft source is in use"));

    let (url, seen) = sru();
    // A closed local port answers nothing. Windows takes two seconds to say so, which its
    // time has to allow.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_url = format!("http://{}/sru", closed.local_addr().unwrap());
    drop(closed);
    std::fs::write(
        dir.path().join("elzevir.toml"),
        format!(
            "[[draft_sources]]\nname = \"Local\"\nkind = \"sru\"\nurl = \"{url}\"\nown_network = true\n\
             [draft_sources.fields]\nisbn = \"bath.isbn\"\n\
             [[draft_sources]]\nname = \"Fechada\"\nkind = \"sru\"\nurl = \"{closed_url}\"\nown_network = true\n\
             timeout_seconds = 20\n"
        ),
    )
    .unwrap();
    let empty = draft_search(data, &["--title", "  "]);
    assert!(text(&empty.stderr).contains("fill in at least one field"));

    let found = draft_search(data, &["--isbn", "978-0-00-000000-2"]);
    assert!(found.status.success(), "{}", text(&found.stderr));
    assert_eq!(
        text(&found.stdout),
        "Local: 37 found\n  \
         O rio das águas claras : romance | Lemos, Teodora, 1950- | 2. ed | Curitiba · Editora Exemplo · 2020\n    \
         ISBN 9780000000002\n  \
         Contos do interior \"reunidos\"\n  \
         not readable: 1\n  \
         not sent by the server: 17\n\
         Fechada: no response: nothing answers on the port\n"
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "GET /sru?operation=searchRetrieve&version=1.2&query=bath.isbn%3D%229780000000002%22\
          &startRecord=1&maximumRecords=20&recordSchema=marcxml&recordPacking=xml HTTP/1.1",
            // The rest of the page, once: the stand-in repeats the same three records.
            "GET /sru?operation=searchRetrieve&version=1.2&query=bath.isbn%3D%229780000000002%22\
          &startRecord=4&maximumRecords=17&recordSchema=marcxml&recordPacking=xml HTTP/1.1"
        ]
    );
}

#[test]
fn the_list_in_the_database_is_asked_in_place_of_the_file_while_elzevir_runs() {
    use elzevir_app::source_servers::{
        ServerAccess, ServerCommand, ServerEntry, ServerLogin, ServerRecords, ServerState,
        SourceServers as _, SruAccess, SruVersion,
    };
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    let (url, _) = sru();
    std::fs::write(
        dir.path().join("elzevir.toml"),
        "[[draft_sources]]\nname = \"Of the file\"\nkind = \"sru\"\nurl = \"http://127.0.0.1:1\"\n",
    )
    .unwrap();
    let store = elzevir_store::ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let server = |name: &str, state| ServerEntry {
        name: name.to_owned(),
        records: ServerRecords::Bibliographic,
        access: ServerAccess::Sru(SruAccess {
            url: url.clone(),
            version: SruVersion::V1_2,
            record_schema: "marcxml".to_owned(),
            fields: std::collections::BTreeMap::new(),
        }),
        timeout_seconds: 5,
        country: None,
        state,
        login: ServerLogin::default(),
        own_network: true,
    };
    let listed = vec![
        server("Of the list", ServerState::InUse),
        server("Not asked", ServerState::Listed),
    ];
    store
        .change_server(None, ServerCommand::EnterFromFile(listed))
        .unwrap();
    let found = draft_search(data, &["--isbn", "9780000000002"]);
    assert!(found.status.success(), "{}", text(&found.stderr));
    let stdout = text(&found.stdout);
    assert!(stdout.starts_with("Of the list: 37 found"), "{stdout}");
    assert!(!stdout.contains("Not asked"), "{stdout}");
    assert!(!stdout.contains("Of the file"), "{stdout}");
}

#[test]
fn z3950_and_sru_servers_answer_together_in_the_configured_order() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    let (url, _) = sru();
    let (address, seen) = z3950();
    std::fs::write(
        dir.path().join("elzevir.toml"),
        format!(
            "[[draft_sources]]\nname = \"Z\"\nkind = \"z3950\"\nhost = \"{}\"\nport = {}\n\
             database = \"catalogo\"\ntimeout_seconds = 5\nown_network = true\n\
             [[draft_sources]]\nname = \"Local\"\nkind = \"sru\"\nurl = \"{url}\"\nown_network = true\n\
             [draft_sources.fields]\nisbn = \"bath.isbn\"\n",
            address.ip(),
            address.port()
        ),
    )
    .unwrap();
    let found = draft_search(data, &["--isbn", "978-0-00-000000-2"]);
    assert!(found.status.success(), "{}", text(&found.stderr));
    let stdout = text(&found.stdout);
    assert!(
        stdout.starts_with(
            "Z: 37 found\n  \
             O rio das águas claras : romance | Lemos, Teodora, 1950- | 2. ed | Curitiba · Editora Exemplo · 2020\n    \
             ISBN 9780000000002\n  \
             Contos do serta\u{303}o\n  \
             not readable: 2\n  \
             not sent by the server: 16\n\
             Local: 37 found\n"
        ),
        "{stdout}"
    );
    // Init [20], Search [22], Present [24] and the Present of the rest, as context-specific
    // constructed tags in their short form (0xB4 for 20).
    assert_eq!(seen.join().unwrap(), [0xB4, 0xB6, 0xB8, 0xB8]);
}

#[test]
fn the_authority_servers_answer_from_the_command_line() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    let (books, _) = sru();
    let (names, seen) = sru_answering(AUTHORITIES);
    std::fs::write(
        dir.path().join("elzevir.toml"),
        format!(
            "[[draft_sources]]\nname = \"Livros\"\nkind = \"sru\"\nurl = \"{books}\"\n\
             [[draft_sources]]\nname = \"Nomes\"\nkind = \"sru\"\nurl = \"{names}\"\n\
             records = \"authority\"\nown_network = true\n\
             [draft_sources.fields]\npersonal_name = \"local.personalName\"\n"
        ),
    )
    .unwrap();
    let wrong = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["authority-search", "--data-dir", data])
        .args(["--name", "Lemos", "--class", "author"])
        .output()
        .unwrap();
    assert!(text(&wrong.stderr).contains("unknown class author"));
    let found = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["authority-search", "--data-dir", data])
        .args(["--name", "Lemos", "--class", "person"])
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .output()
        .unwrap();
    assert!(found.status.success(), "{}", text(&found.stderr));
    assert_eq!(
        text(&found.stdout),
        "Nomes: 3 found\n  \
         Lemos, Teodora, 1950- | person | (XX-Ex)n  00000001\n    \
         see from: Teodora Lemos\n  \
         Lemos, Teodoro, 1901-1977 | person | (XX-Ex)n  00000002\n  \
         not readable: 1\n"
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "GET /sru?operation=searchRetrieve&version=1.2&query=local.personalName%3D%22Lemos%22\
          &startRecord=1&maximumRecords=20&recordSchema=marcxml&recordPacking=xml HTTP/1.1"
        ]
    );
}
