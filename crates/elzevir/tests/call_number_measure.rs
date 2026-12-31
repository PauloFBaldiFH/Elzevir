// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-19 of the call number roadmap: what the generator costs in a collection of 100,000
//! records and 200,000 Items, and what a batch of 20,000 numbers does to the desks that lend
//! at the same time. It prints numbers and asserts only that everything answered, because
//! machines vary. The results are in `docs/performance/cn-19-call-numbers.md`. Run it with
//! `cargo test --release -p elzevir --test call_number_measure -- --ignored --nocapture`;
//! `ELZEVIR_MEASURE_RECORDS` sets the number of records (default 100,000).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use elzevir_app::call_batches::{NewNumber, apply_all, undo_all};
use elzevir_app::call_number::ShelfArea;
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_domain::catalog::{BatchId, BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, SubmitError};
use jiff::{Timestamp, Zoned};
use measure_server::{measure_page, request, sign_in, start};

mod measure_server;

/// Desks that lend while the batch writes.
const DESKS: u32 = 12;
/// Items of each desk.
const DESK_ITEMS: u32 = 100;
/// Items of the batch: the most one may have.
const BATCH: u32 = 20_000;
/// The one account of the measurement.
const CLERK: StaffId = StaffId(1);

fn records_asked() -> u32 {
    std::env::var("ELZEVIR_MEASURE_RECORDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100_000)
}

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn cn_19_measure_call_numbers() {
    let records = records_asked();
    let data = tempfile::tempdir().unwrap();
    let started = Instant::now();
    seed(data.path(), records);
    let bytes = std::fs::metadata(data.path().join("elzevir.db"))
        .unwrap()
        .len();
    println!(
        "CN-19\tseed\trecords={records}\titems={}\tdb_mb={}\tseed_s={}",
        records * 2,
        bytes / 1_000_000,
        started.elapsed().as_secs()
    );
    create_profile(data.path());
    batch_beside_the_desks(data.path());
    pages(data.path(), records);
}

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) {
    store.submit(command).unwrap().wait().unwrap();
}

/// A MARC21 record of these fields.
fn marc(fields: &[(&str, String)]) -> Vec<u8> {
    let (mut directory, mut body) = (String::new(), String::new());
    for (tag, data) in fields {
        let data = format!("{data}\x1e");
        write!(directory, "{tag}{:04}{:05}", data.len(), body.len()).unwrap();
        body.push_str(&data);
    }
    let base = 24 + directory.len() + 1;
    let total = base + body.len() + 1;
    format!("{total:05}nam a22{base:05} a 4500{directory}\x1e{body}\x1d").into_bytes()
}

/// A fictitious surname for `number`, spread over the alphabet.
fn surname(number: u32) -> String {
    let (first, vowel, middle) = (b"ABCDEFGHJLMNOPQRSTUVXZ", b"aeiou", b"bcdlmnrstv");
    let at = |set: &[u8], place: u32| {
        let place = usize::try_from(place).unwrap() % set.len();
        char::from(*set.get(place).unwrap())
    };
    [
        at(first, number),
        at(vowel, number / 7),
        at(middle, number / 3),
        at(vowel, number / 11),
        at(middle, number / 13),
        'o',
    ]
    .iter()
    .collect()
}

/// `records` records through the real import, each with a Dewey number and an author, two
/// Items with a number written by another rule, and patrons and rules for the desks.
fn seed(data: &Path, records: u32) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "med".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into_iter().collect(),
        }),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("maxissueqty", "1000"), ("issuelength", "14")]
                .into_iter()
                .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
                .collect(),
        })),
    );
    let mut file = Vec::new();
    for number in 1..=records {
        let (class, tenth) = (100 + number % 900, number % 7);
        // One book in ten is fiction, with nothing but `F` on the spine, as small libraries do.
        let kind = if number > records / 10 * 9 {
            "Conto"
        } else {
            "Obra"
        };
        file.extend(marc(&[
            ("001", format!("m{number}")),
            ("082", format!("04\x1fa{class}.{tenth}\x1f223")),
            ("100", format!("1 \x1fa{}, Ana", surname(number))),
            ("245", format!("10\x1fa{kind} de medida {number:07}")),
        ]));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Centro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Geral');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000)
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
             SELECT i, printf('V%06d', i), 'Medida', 'Leitor ' || i, 1, 1, '2026-01-31',
                    '2099-12-31' FROM n;
         INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode,
                            call_number)
             SELECT id, 1, 1, 1, printf('X%07d', id * 2 - 1), CASE WHEN title LIKE 'Conto%' THEN 'F'
                        ELSE printf('Est. %03d %d', id % 997, id) END
             FROM instances ORDER BY id;
         INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode,
                            call_number)
             SELECT id, 1, 1, 1, printf('X%07d', id * 2), CASE WHEN title LIKE 'Conto%' THEN 'F'
                        ELSE printf('Est. %03d %d', id % 997, id) END
             FROM instances ORDER BY id;",
    )
    .unwrap();
}

/// The profile every Item takes, created as a person does.
fn create_profile(data: &Path) {
    let (_server, address) = start(data);
    let cookie = sign_in(address, "med");
    let token = csrf(address, &cookie);
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!(
        "csrf={token}&row_version=1&name=Main&action=create&scope=*&scheme=ddc&method=letters\
         &mark=one&shelf=library&edition=never&copy=never&layout=%7Bclass%7D%3B%7Bnotation%7D\
         &separator=%20"
    );
    let path = "/equipe/admin/catalogo/chamada";
    let answer = request(address, "POST", path, &headers, &body);
    assert!(answer.starts_with("HTTP/1.0 303 "), "{answer}");
}

fn csrf(address: SocketAddr, cookie: &str) -> String {
    let page = request(address, "GET", "/equipe/admin/catalogo", cookie, "");
    let after = page.split_once("name=\"csrf\" value=\"").unwrap().1;
    after.split_once('"').unwrap().0.to_owned()
}

/// A reviewed number for each Item of the batch, all different.
fn reviewed(data: &Path) -> Vec<(InstanceId, NewNumber)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut query = db
        .prepare(
            "SELECT i.instance_id, i.id, i.row_version, n.row_version
             FROM items i JOIN instances n ON n.id = i.instance_id
             WHERE i.id > ?1 ORDER BY i.id LIMIT ?2",
        )
        .unwrap();
    let rows = query
        .query_map([DESKS * DESK_ITEMS, BATCH], |row| {
            let item: i64 = row.get(1)?;
            Ok((
                InstanceId(row.get(0)?),
                NewNumber {
                    item: ItemId(item),
                    item_version: row.get(2)?,
                    record_version: row.get(3)?,
                    number: format!("{}.{} M{item}", 100 + item % 900, item % 10),
                    shelf: ShelfArea::Library,
                },
            ))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// The desks alone, beside a batch that writes and beside its undoing.
fn batch_beside_the_desks(data: &Path) {
    let numbers = reviewed(data);
    let store = open(data);
    desks_during(&store, "desks alone", || {
        std::thread::sleep(Duration::from_secs(10));
    });
    let mut batch = BatchId(0);
    desks_during(&store, "desks beside the batch", || {
        batch = apply(&store, &numbers);
    });
    desks_during(&store, "desks beside the undoing", || {
        undo_all(&store, CLERK, batch, Timestamp::now()).unwrap();
    });
    let started = Instant::now();
    store.shutdown().unwrap();
    // Again, with no desk, for the pages that follow; the versions went up with the first one.
    let numbers = reviewed(data);
    let store = open(data);
    let alone = Instant::now();
    apply(&store, &numbers);
    println!(
        "CN-19\tbatch with no desk\titems={}\twall_ms={}\tshutdown_and_open_ms={}",
        numbers.len(),
        alone.elapsed().as_millis(),
        alone.duration_since(started).as_millis()
    );
    store.shutdown().unwrap();
}

fn apply(store: &ElzevirStore, numbers: &[(InstanceId, NewNumber)]) -> BatchId {
    apply_all(store, CLERK, "4f53cda18c2b", numbers, Timestamp::now()).unwrap()
}

/// Runs `work` while the desks lend and take back, and prints how long each checkout waited.
fn desks_during(store: &ElzevirStore, label: &str, work: impl FnOnce()) {
    let done = AtomicBool::new(false);
    let started = Instant::now();
    let (mut waits, wall) = std::thread::scope(|scope| {
        let desks: Vec<_> = (0..DESKS)
            .map(|desk| {
                let done = &done;
                scope.spawn(move || lend(store, desk, done))
            })
            .collect();
        work();
        let wall = started.elapsed();
        done.store(true, Ordering::Relaxed);
        let waits: Vec<Duration> = desks
            .into_iter()
            .flat_map(|desk| desk.join().unwrap())
            .collect();
        (waits, wall)
    });
    print_waits(label, &mut waits, wall);
}

fn print_waits(label: &str, waits: &mut [Duration], wall: Duration) {
    waits.sort_unstable();
    let at = |per_mille: usize| {
        let place = (waits.len() * per_mille / 1000).min(waits.len() - 1);
        waits.get(place).unwrap().as_micros()
    };
    println!(
        "CN-19\t{label}\tn={}\tp50_us={}\tp95_us={}\tp99_us={}\tmax_us={}\twall_ms={}",
        waits.len(),
        at(500),
        at(950),
        at(990),
        at(1000),
        wall.as_millis()
    );
}

/// One desk lending its Items and taking them back until `done`, a person's pause apart.
fn lend(store: &ElzevirStore, desk: u32, done: &AtomicBool) -> Vec<Duration> {
    let at: Zoned = "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    let mut waits = Vec::new();
    let mut round = 0;
    while !done.load(Ordering::Relaxed) {
        let barcode = format!("X{:07}", item_barcode(desk, round % DESK_ITEMS));
        waits.push(until_done(store, || {
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: PatronId(i64::from(1 + (desk * 50 + round) % 1000)),
                barcode: barcode.clone(),
                desk: BranchId(1),
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                automatic_renewal: false,
                later_in_list: false,
                chosen_due: None,
                at: at.clone(),
            }))
        }));
        until_done(store, || {
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.clone(),
                desk: BranchId(1),
                at: at.clone(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            }))
        });
        round += 1;
        std::thread::sleep(Duration::from_millis(20));
    }
    waits
}

/// The first Items of the collection are the desks', and no batch has them.
fn item_barcode(desk: u32, place: u32) -> u32 {
    2 * (desk * DESK_ITEMS + place) + 1
}

/// Submits until the writer takes the command; the wait counts from the first attempt.
fn until_done(store: &ElzevirStore, command: impl Fn() -> WriteCommand) -> Duration {
    let started = Instant::now();
    loop {
        match store.submit(command()) {
            Ok(pending) => {
                pending.wait().unwrap();
                return started.elapsed();
            }
            Err(SubmitError::Busy) => std::thread::sleep(Duration::from_millis(10)),
            Err(SubmitError::Closed) => panic!("the writer stopped"),
        }
    }
}

/// The pages of the generator on the running server, one client at a time and then the
/// preview of the grid by four at once, with the most memory the server took.
fn pages(data: &Path, records: u32) {
    let (_server, address) = start(data);
    let cookie = sign_in(address, "med");
    let items = records * 2;
    let audit = "/equipe/acervo/exemplares/conferencia";
    wait_for_the_index(address, &cookie, &format!("{audit}?q=conto"), records);
    for (label, path, marker) in [
        (
            "check of the whole list, first 1,000",
            audit.to_owned(),
            "<tr",
        ),
        (
            "check of 1,000 of the books numbered `F`",
            format!("{audit}?q=conto"),
            "<tr",
        ),
        (
            "check of one record by its title",
            format!("{audit}?q=medida+{:07}", records / 2),
            "<tr",
        ),
        (
            "batches of call numbers",
            "/equipe/acervo/exemplares/numeros".to_owned(),
            "<tr",
        ),
        (
            "labels to replace, 20,000 waiting",
            "/equipe/etiquetas/trocar".to_owned(),
            "<tr",
        ),
    ] {
        measure_page(
            address,
            &cookie,
            &format!("{items} Items: {label}"),
            &path,
            marker,
        );
    }
    let started = Instant::now();
    let file = request(address, "GET", &format!("{audit}?formato=csv"), &cookie, "");
    println!(
        "CN-19\twhole check as a file\tlines={}\tbytes={}\twall_ms={}",
        file.lines().count(),
        file.len(),
        started.elapsed().as_millis()
    );
    let token = csrf(address, &cookie);
    for clients in [1, 4] {
        previews(address, &cookie, &token, clients, records);
    }
    println!("CN-19\tserver peak memory\tkb={}", peak_memory(data));
}

/// The server fills its search index after it starts, and nothing is measured before it is
/// whole and the server is quiet: until then every reading takes about ten times as long.
fn wait_for_the_index(address: SocketAddr, cookie: &str, path: &str, records: u32) {
    let started = Instant::now();
    // Two Items for each of the books numbered `F`, less the part read.
    let left = format!(
        "Still to read: {}.",
        (records - records / 10 * 9) * 2 - 1000
    );
    while !request(address, "GET", path, cookie, "").contains(&left) {
        assert!(started.elapsed() < Duration::from_mins(5), "no index");
        std::thread::sleep(Duration::from_millis(500));
    }
    println!(
        "CN-19\tthe search has every record\twait_ms={}",
        started.elapsed().as_millis()
    );
    std::thread::sleep(Duration::from_secs(30));
}

/// The preview of the grid for one row, with its neighbors on the shelf.
fn previews(address: SocketAddr, cookie: &str, token: &str, clients: u32, records: u32) {
    let headers = format!("{cookie}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let started = Instant::now();
    let mut waits: Vec<Duration> = std::thread::scope(|scope| {
        let clients: Vec<_> = (0..clients)
            .map(|client| {
                let headers = &headers;
                scope.spawn(move || {
                    let one = |round: u32| {
                        let record = 1 + (client * 7919 + round * 104_729) % records;
                        preview(address, headers, record)
                    };
                    (0..50).map(one).collect::<Vec<_>>()
                })
            })
            .collect();
        clients
            .into_iter()
            .flat_map(|client| client.join().unwrap())
            .collect()
    });
    let label = format!("preview in the grid, {clients} at once");
    print_waits(&label, &mut waits, started.elapsed());
}

fn preview(address: SocketAddr, headers: &str, record: u32) -> Duration {
    let path = format!("/equipe/acervo/instancia/{record}/exemplares/chamada");
    let body = format!(
        "{{\"name\":\"Main\",\"choice\":\"\",\"volume\":\"\",\
         \"rows\":[{{\"copy\":\"\",\"inventory\":\"\",\"home\":\"1\",\"item\":{record}}}]}}"
    );
    let started = Instant::now();
    let answer = request(address, "POST", &path, headers, &body);
    assert!(answer.starts_with("HTTP/1.0 200 "), "{answer}");
    started.elapsed()
}

/// The most memory the server of `data` had resident, in kilobytes (Linux).
fn peak_memory(data: &Path) -> String {
    let data = data.to_str().unwrap();
    for process in std::fs::read_dir("/proc").unwrap().flatten() {
        let path = process.path();
        let command = std::fs::read_to_string(path.join("cmdline")).unwrap_or_default();
        if command.contains("serve") && command.contains(data) {
            let status = std::fs::read_to_string(path.join("status")).unwrap_or_default();
            if let Some(line) = status.lines().find_map(|line| line.strip_prefix("VmHWM:")) {
                return line.trim().trim_end_matches(" kB").to_owned();
            }
        }
    }
    "unknown".to_owned()
}
