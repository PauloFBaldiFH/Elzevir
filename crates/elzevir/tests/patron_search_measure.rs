// SPDX-License-Identifier: GPL-3.0-or-later
//! The Pass 3 measurement of the staff pages (v7.5 audit, document 80, M-1), kept as a
//! bench for W1-20: a real server over libraries of three sizes, seeded with fictional rows.
//! The "patron search by card" line must stay below 5 ms in every size
//! (docs/specs/circulation/patrons.md, item 10). It prints numbers and asserts nothing
//! about speed, because machines vary; run it with
//! `cargo test --release -p elzevir --test patron_search_measure -- --ignored --nocapture`.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// The server, stopped when the test ends.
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

fn after<'a>(text: &'a str, start: &str, end: char) -> &'a str {
    text.split_once(start).unwrap().1.split_once(end).unwrap().0
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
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

/// One account, then `patrons` fictional patrons and `patrons / 10` vendors written
/// straight to the database after the store closed, as a bulk import leaves it: the
/// planner's statistics still describe the empty library. Returns the first patron's id.
fn seed(data: &Path, patrons: u32) -> i64 {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "med".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::Circulation,
                    Permission::Patrons,
                    Permission::Vendors,
                ]
                .into(),
            ),
        }))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO branches (name) VALUES ('Biblioteca Central');
             INSERT INTO patron_categories (name, enrolment_months) VALUES ('Estudante', 12);",
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
             SELECT printf('V%06d', i), 'Volume' || (i % 97), 'Leitor ' || i, 1, 1,
                    '2026-01-31', '2027-01-31'
             FROM n",
            [patrons],
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO vendors (name, active, notes)
             SELECT printf('Fornecedor %06d', i), 1, '' FROM n",
            [patrons / 10],
        )
        .unwrap();
    connection
        .query_row("SELECT min(id) FROM patrons", [], |row| row.get(0))
        .unwrap()
}

/// Median, 95th percentile and maximum of 30 requests of `path`, in microseconds, with the
/// body size and how often `marker` occurs in the last answer.
fn measure_page(address: SocketAddr, cookie: &str, label: &str, path: &str, marker: &str) {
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

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn p3_measure_staff_pages() {
    for patrons in [1_000_u32, 20_000, 100_000] {
        let data = tempfile::tempdir().unwrap();
        let seeding = Instant::now();
        let first = seed(data.path(), patrons);
        println!(
            "P3W\tseed\tpatrons={patrons}\tvendors={}\tseed_ms={}",
            patrons / 10,
            seeding.elapsed().as_millis()
        );
        let (_server, address) = start(data.path());
        let cookie = sign_in(address, "med");
        let size = format!("{patrons} patrons");
        let pages = [
            ("staff home", "/equipe".to_owned(), "<a "),
            (
                "patron search by card",
                format!("/equipe/leitores?q=V{:06}", patrons / 2),
                "/equipe/leitores/",
            ),
            (
                "patron search by a name every patron has",
                "/equipe/leitores?q=Leitor".to_owned(),
                "/equipe/leitores/",
            ),
            (
                "patron search by a name one patron has",
                format!("/equipe/leitores?q=Leitor+{}", patrons - 1),
                "/equipe/leitores/",
            ),
            (
                "patron record",
                format!("/equipe/leitores/{first}"),
                "<section",
            ),
        ];
        for (label, path, marker) in pages {
            measure_page(address, &cookie, &format!("{size}: {label}"), &path, marker);
        }
        measure_page(
            address,
            &cookie,
            &format!("{} vendors: vendor list", patrons / 10),
            "/equipe/aquisicao/fornecedores",
            "/equipe/aquisicao/fornecedores/",
        );
    }
}
