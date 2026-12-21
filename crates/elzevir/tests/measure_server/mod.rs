// SPDX-License-Identifier: GPL-3.0-or-later
//! The real server for the measurements of the evolution roadmap (`T-MED-02`, `T-MED-03`,
//! `T-MED-05`): started over a seeded data directory, signed in, and asked pages that are
//! timed from the client on the loopback interface.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// The server, stopped when the test ends.
pub(crate) struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

pub(crate) fn start(data: &Path) -> (Server, SocketAddr) {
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

pub(crate) fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> String {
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

fn after<'a>(text: &'a str, start: &str, end: char) -> &'a str {
    text.split_once(start).unwrap().1.split_once(end).unwrap().0
}

/// Signs in and returns the `Cookie:` header line of the session.
pub(crate) fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = format!(
        "elzevir_login_csrf={}",
        after(&page, "elzevir_login_csrf=", ';')
    );
    let csrf = after(&page, "name=\"csrf\" value=\"", '"');
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!("login={login}&password=synthetic-password&csrf={csrf}"),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!(
        "Cookie: elzevir_session={}\r\n",
        after(&signed, "elzevir_session=", ';')
    )
}

/// Median, 95th percentile and maximum of 30 requests of `path`, in microseconds, with the
/// body size and how often `marker` occurs in the last answer.
pub(crate) fn measure_page(
    address: SocketAddr,
    cookie: &str,
    label: &str,
    path: &str,
    marker: &str,
) {
    let mut micros = Vec::new();
    let mut last = String::new();
    for _ in 0..30 {
        let one = Instant::now();
        last = request(address, "GET", path, cookie, "");
        micros.push(one.elapsed().as_micros());
    }
    micros.sort_unstable();
    let status = last.split(' ').nth(1).unwrap_or("?").to_owned();
    let body = last
        .split_once("\r\n\r\n")
        .map_or(0, |(_, body)| body.len());
    println!(
        "P3W\t{label}\tstatus={status}\tp50_us={}\tp95_us={}\tmax_us={}\tbody_bytes={body}\tmarker_count={}",
        micros.get(micros.len() / 2).unwrap(),
        micros.get(micros.len() * 95 / 100).unwrap(),
        micros.last().unwrap(),
        last.matches(marker).count()
    );
}
