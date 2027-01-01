// SPDX-License-Identifier: GPL-3.0-or-later
//! The running server, asked over HTTP: start it on a data directory, sign a staff account
//! in, and list every address the web crate routes. Shared by the tests of the private areas
//! (`private_pages.rs`), of the patron boundary (`patron_boundary.rs`) and of the patron's own
//! password (`own_password_page.rs`).
#![allow(
    dead_code,
    reason = "each test binary that declares this module uses only part of it"
)]

#[path = "../after_post/mod.rs"]
mod after_post;
#[path = "../index_ready/mod.rs"]
mod index_ready;

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// The server process, stopped when dropped.
pub(crate) struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

/// Starts `elzevir serve` on `data` and waits for its address.
pub(crate) fn start(data: &Path) -> (Server, SocketAddr) {
    start_with(data, &[])
}

/// Starts `elzevir serve` on `data` with more arguments, and waits for its address.
pub(crate) fn start_with(data: &Path, more: &[&str]) -> (Server, SocketAddr) {
    start_where(data, more, |_| {})
}

/// Starts `elzevir serve` on `data` with more arguments, in the environment that `set`
/// makes, and waits for its address.
pub(crate) fn start_where(
    data: &Path,
    more: &[&str],
    set: impl FnOnce(&mut Command),
) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    command
        .args(["serve", "--data-dir"])
        .arg(data)
        .args(["--listen", "127.0.0.1:0"])
        .args(more)
        .stdout(output.try_clone().unwrap())
        .stderr(output);
    set(&mut command);
    let mut server = Server(command.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            index_ready::wait(&path);
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until the automatic tasks that run as the server on `data` starts have ended.
pub(crate) fn first_round(data: &Path) {
    index_ready::first_round(data);
}

/// One HTTP/1.0 request; the whole answer, headers included. An operation that was done
/// goes on to its page, as a browser does.
pub(crate) fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> String {
    let response = send(address, method, path, headers, body);
    if method != "POST" {
        return response;
    }
    after_post::shown(path, response, |page| {
        send(address, "GET", page, headers, "")
    })
}

/// Windows answers this when every local port is in use or still closing (`WSAENOBUFS`).
const NO_LOCAL_PORT: i32 = 10_055;

/// Opens a connection. Each request opens its own, so a test that walks every address can
/// use up the local ports of Windows, which come back within minutes of being closed. Only
/// that answer is waited out; every other refusal fails the test at once.
fn connect(address: SocketAddr) -> TcpStream {
    let deadline = Instant::now() + Duration::from_mins(4);
    loop {
        match TcpStream::connect_timeout(&address, Duration::from_secs(5)) {
            Err(error)
                if cfg!(windows)
                    && error.raw_os_error() == Some(NO_LOCAL_PORT)
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_secs(1));
            }
            answer => return answer.unwrap(),
        }
    }
}

/// Sends one request and reads its answer.
fn send(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = connect(address);
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    // A download may not be text; the headers and the pages checked here are.
    String::from_utf8_lossy(&response).into_owned()
}

/// The text after `before` up to `after`.
pub(crate) fn between<'a>(text: &'a str, before: &str, after: char) -> &'a str {
    text.split_once(before)
        .unwrap()
        .1
        .split_once(after)
        .unwrap()
        .0
}

/// The value of the answer header `name`.
pub(crate) fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
    response
        .split("\r\n\r\n")
        .next()
        .unwrap()
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(": ")?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
}

/// Signs `login` in and returns the `Cookie:` header line of the session and its form token.
pub(crate) fn sign_in(address: SocketAddr, login: &str, password: &str) -> (String, String) {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "login={login}&password={password}&csrf={}",
            between(&page, "name=\"csrf\" value=\"", '"')
        ),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    let session = signed
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .starts_with("set-cookie: elzevir_session=")
                .then(|| between(line, ": ", ';').to_owned())
        })
        .unwrap();
    let session = format!("Cookie: {session}\r\n");
    let home = request(address, "GET", "/equipe/acervo", &session, "");
    let csrf = between(&home, "name=\"csrf\" value=\"", '"').to_owned();
    (session, csrf)
}

/// Every address the web crate routes: the text after `.route(` and each address kept in
/// a constant, with `1` in place of each parameter.
pub(crate) fn routed_addresses() -> BTreeSet<String> {
    fn walk(directory: &Path, found: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for marker in [".route(", ": &str = "] {
                    for rest in source.split(marker).skip(1) {
                        let Some(address) = rest.trim_start().strip_prefix("\"/") else {
                            continue;
                        };
                        let address = address.split('"').next().unwrap();
                        found.insert(filled(&format!("/{address}")));
                    }
                }
            }
        }
    }
    let mut found = BTreeSet::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../elzevir-web/src"),
        &mut found,
    );
    found
}

/// `address` with `1` for each `{parameter}`.
pub(crate) fn filled(address: &str) -> String {
    let mut filled = String::new();
    let mut rest = address;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        filled.push('1');
        rest = after.split_once('}').map_or("", |(_, rest)| rest);
    }
    filled.push_str(rest);
    filled
}
