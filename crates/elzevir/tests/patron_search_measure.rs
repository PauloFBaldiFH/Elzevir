// SPDX-License-Identifier: GPL-3.0-or-later
//! The Pass 3 measurement of the staff pages (v7.5 audit, document 80, M-1), kept as a
//! bench for W1-20: a real server over libraries of three sizes, seeded with fictional rows.
//! The "patron search by card" line must stay below 5 ms in every size
//! (docs/specs/circulation/patrons.md, item 10). It prints numbers and asserts nothing
//! about speed, because machines vary; run it with
//! `cargo test --release -p elzevir --test patron_search_measure -- --ignored --nocapture`.
//!
//! `t_med_02_measure_desk_pending` is the measurement the evolution roadmap asks for before
//! the hub pages (`T-MED-02`): the staff home and the desk's work lists with open loans.
//! Its numbers and what they decide are in `docs/performance/t-med-02-desk-pending.md`.
//!
//! `w1_5b_measure_authority_lists` measures the authority work lists before their counts
//! go on the Authorities hub page (W1-5b; `docs/performance/w1-5b-authority-lists.md`).
//!
//! The "patron record" line is the proof of `T-MED-03`: it must not grow with the library
//! when the statistics describe a library of one patron
//! (`docs/performance/t-med-03-patron-record.md`).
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
/// planner's statistics still describe the empty library, or, with `statistics_of_one`,
/// the library when it had one patron, as in the Pass 3 measurement (T-MED-03). Returns
/// the first patron's id.
fn seed(data: &Path, patrons: u32, statistics_of_one: bool) -> i64 {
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
                    Permission::Cataloguing,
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
    if statistics_of_one {
        connection
            .execute_batch(
                "INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                                      enrolled, expires)
                 VALUES ('V000000', 'Volume', 'Leitor 0', 1, 1, '2026-01-31', '2027-01-31');
                 ANALYZE;",
            )
            .unwrap();
    }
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
        let first = seed(data.path(), patrons, true);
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

/// What a busy desk leaves in a library seeded by [`seed`]: `loans` open loans, half of them
/// overdue, and one twentieth of that number each of holds waiting for pickup, holds to
/// pull, and notices to print. One fictional Item per row, written as [`seed`] writes. The
/// holds to pull are placed today, so the list and the hub's count read them as they open.
fn seed_desk(data: &Path, first_patron: i64, patrons: u32, loans: u32) {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let each = loans / 20;
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap())
        .date()
        .to_string();
    connection
        .execute_batch(
            "INSERT INTO circulation_policies (name) VALUES ('Geral');
             INSERT INTO works (title) VALUES ('Obra de medida');",
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO instances (id, work_id, title)
             SELECT i, 1, printf('Volume de medida %06d', i) FROM n",
            [loans + 2 * each],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT id, id, printf('M%07d', id), 1, 1, 1 FROM instances",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, ?1 + (id % ?2), 1, '2026-01-05T10:00:00-03:00[America/Sao_Paulo]',
                    CASE WHEN id % 2 = 0 THEN '2026-01-19T23:59:00-03:00[America/Sao_Paulo]'
                         ELSE '2099-01-19T23:59:00-03:00[America/Sao_Paulo]' END, 0
             FROM items WHERE id <= ?3",
            rusqlite::params![first_patron, patrons, loans],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found, waiting_since)
             SELECT ?1 + (id % ?2), id, CASE WHEN id <= ?3 + ?4 THEN id END, 1,
                    CASE WHEN id <= ?3 + ?4 THEN 0 ELSE 1 END,
                    CASE WHEN id <= ?3 + ?4 THEN '2026-01-05' ELSE ?5 END,
                    '2026-01-05T10:00:00-03:00[America/Sao_Paulo]',
                    CASE WHEN id <= ?3 + ?4 THEN 'W' END,
                    CASE WHEN id <= ?3 + ?4 THEN '2026-01-06' END
             FROM items WHERE id > ?3",
            rusqlite::params![first_patron, patrons, loans, each, today],
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?3)
             INSERT INTO notices (patron_id, kind, level, branch_id, transport, day, created_at)
             SELECT ?1 + (i % ?2), 'OVERDUE', 1, 1, 'print', '2026-01-20',
                    '2026-01-20T08:00:00-03:00[America/Sao_Paulo]'
             FROM n",
            rusqlite::params![first_patron, patrons, each],
        )
        .unwrap();
}

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn t_med_02_measure_desk_pending() {
    let patrons = 100_000_u32;
    for loans in [0_u32, 10_000, 100_000] {
        let data = tempfile::tempdir().unwrap();
        let first = seed(data.path(), patrons, false);
        if loans > 0 {
            seed_desk(data.path(), first, patrons, loans);
        }
        let (_server, address) = start(data.path());
        let cookie = sign_in(address, "med");
        let pages = [
            ("staff home", "/equipe", "<a "),
            (
                "holds waiting for pickup",
                "/equipe/circulacao/aguardando",
                "<tr",
            ),
            ("holds to pull", "/equipe/circulacao/separar", "<tr"),
            ("notices to print", "/equipe/circulacao/avisos", "<tr"),
            (
                "transfers to receive",
                "/equipe/circulacao/transferencias",
                "<tr",
            ),
            // The hub pages read the counts of their lists (interface §22 item 19).
            ("Circulation hub page", "/equipe/modulo/circulacao", "<li>"),
            ("Patrons hub page", "/equipe/modulo/leitores", "<li>"),
        ];
        for (label, path, marker) in pages {
            measure_page(
                address,
                &cookie,
                &format!("{patrons} patrons, {loans} open loans: {label}"),
                path,
                marker,
            );
        }
    }
}

/// A catalog of `works` Works: two contributions each over `works / 2` agents (one in
/// twenty without Works, one in fifty with a near-duplicate heading), one subject each over
/// `works / 10` subjects, and an authority record for one subject in twenty, with a variant.
fn seed_catalog(data: &Path, works: u32) {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let agents = works / 2;
    let subjects = works / 10;
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO works (title) SELECT printf('Obra %07d', i) FROM n",
            [works],
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO agents (kind, heading)
             SELECT 1, printf('Autor %07d', i)
             FROM n",
            [agents],
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 50 UNION ALL SELECT i + 50 FROM n WHERE i + 50 <= ?1)
             INSERT INTO agents (kind, heading) SELECT 1, printf('Autor %07d, 1950-', i) FROM n",
            [agents],
        )
        .unwrap();
    // Agents whose number is a multiple of 20 get no Work: their share goes to the one before.
    connection
        .execute(
            "INSERT INTO contributions (work_id, position, agent_id, is_primary)
             SELECT work, position, CASE WHEN agent % 20 = 0 THEN agent - 1 ELSE agent END,
                    position = 0
             FROM (SELECT w.id AS work, p.position, 1 + (w.id * p.step) % ?1 AS agent
                   FROM works w, (SELECT 0 AS position, 1 AS step UNION ALL SELECT 1, 7) p)",
            [agents],
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO subjects (kind, heading) SELECT 1, printf('Assunto %07d', i) FROM n",
            [subjects],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO work_subjects (work_id, position, subject_id)
             SELECT id, 0, 1 + id % ?1 FROM works",
            [subjects],
        )
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, projection,
                                          subject_version)
             SELECT 'measure', 'XX', printf('n%07d', id), id, '{}', 1
             FROM subjects WHERE id % 20 = 0;
             INSERT INTO authority_variants (node_id, position, kind, heading, form)
             SELECT id, 0, 1, printf('Variante %07d', id), '' FROM authority_nodes;
             ANALYZE;",
        )
        .unwrap();
}

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn w1_5b_measure_authority_lists() {
    for works in [10_000_u32, 100_000] {
        let data = tempfile::tempdir().unwrap();
        seed(data.path(), 1_000, false);
        seed_catalog(data.path(), works);
        let (_server, address) = start(data.path());
        let cookie = sign_in(address, "med");
        let pages = [
            (
                "duplicate authorities",
                "/equipe/acervo/autoridades/duplicadas",
                "<li",
            ),
            (
                "authorities without Works",
                "/equipe/acervo/autoridades/sem-uso",
                "<tr",
            ),
            (
                "headings to link",
                "/equipe/acervo/autoridades/ligar",
                "<li",
            ),
            ("Authorities hub page", "/equipe/modulo/autoridades", "<li>"),
        ];
        for (label, path, marker) in pages {
            measure_page(
                address,
                &cookie,
                &format!("{works} Works: {label}"),
                path,
                marker,
            );
        }
    }
}
