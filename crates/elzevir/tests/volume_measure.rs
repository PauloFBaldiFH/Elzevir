// SPDX-License-Identifier: GPL-3.0-or-later
//! `T-MED-05` of the evolution roadmap, the part a cloud container reaches: the Pass 3
//! measurements again with 2 million Items and a network of 20 branches with 3 desks each
//! (Pass 3, document 80, sections 1 and 7). It prints numbers and asserts only that every
//! command succeeded, because machines vary. The results are in
//! `docs/performance/t-med-05-volume.md`. Run it with
//! `cargo test --release -p elzevir --test volume_measure -- --ignored --nocapture`;
//! `ELZEVIR_MEASURE_ITEMS` sets the number of Items (default 2,000,000).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, SubmitError};
use jiff::Zoned;
use measure_server::{measure_page, sign_in, start};

mod measure_server;

/// Branches of the network.
const BRANCHES: u32 = 20;
/// Desks at each branch.
const DESKS_PER_BRANCH: u32 = 3;
/// Items each desk lends in turn: Items of its own branch.
const DESK_ITEMS: u32 = 100;
/// Checkouts each desk makes, each followed by its checkin.
const ROUNDS: u32 = 200;
/// Patrons of the network.
const PATRONS: u32 = 100_000;
/// Items per Instance, as a public library with many copies of what it lends most.
const ITEMS_PER_INSTANCE: u32 = 10;

fn items_asked() -> u32 {
    std::env::var("ELZEVIR_MEASURE_ITEMS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2_000_000)
}

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn t_med_05_measure_volume_and_network() {
    let items = items_asked();
    let data = tempfile::tempdir().unwrap();
    prepare(data.path());
    let seeding = Instant::now();
    let loans = seed(data.path(), items);
    let bytes = std::fs::metadata(data.path().join("elzevir.db"))
        .unwrap()
        .len();
    println!(
        "T-MED-05\tseed\titems={items}\tinstances={}\tpatrons={PATRONS}\tbranches={BRANCHES}\
         \topen_loans={loans}\tdb_mb={}\tseed_s={}",
        items / ITEMS_PER_INSTANCE,
        bytes / 1_000_000,
        seeding.elapsed().as_secs()
    );
    for label in ["open after the bulk load", "open again"] {
        let opening = Instant::now();
        let store = open(data.path());
        println!(
            "T-MED-05\t{label}\topen_ms={}",
            opening.elapsed().as_millis()
        );
        store.shutdown().unwrap();
    }
    desks(data.path());
    pages(data.path());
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

/// One account with the desk's permissions and rules that let a patron borrow many Items,
/// through the store; the rest is written straight to the database.
fn prepare(data: &Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "med".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::OperateDesk,
                    Permission::EditPatrons,
                ]
                .into(),
            ),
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
    store.shutdown().unwrap();
}

/// `items` fictional Items of [`ITEMS_PER_INSTANCE`] per Instance, spread over
/// [`BRANCHES`] branches, [`PATRONS`] patrons, and one open loan per 20 Items, written
/// straight to the database as a bulk import leaves it. The first [`DESK_ITEMS`] Items of
/// each desk stay on the shelf. Returns the number of open loans.
fn seed(data: &Path, items: u32) -> u32 {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO branches (id, name) SELECT i, printf('Unidade %02d', i) FROM n",
            [BRANCHES],
        )
        .unwrap();
    connection
        .execute_batch(
            "INSERT INTO circulation_policies (id, name) VALUES (1, 'Geral');
             INSERT INTO patron_categories (id, name, enrolment_months)
             VALUES (1, 'Estudante', 12);",
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
             SELECT i, printf('V%06d', i), 'Volume' || (i % 97), 'Leitor ' || i,
                    1 + i % ?2, 1, '2026-01-31', '2027-12-31'
             FROM n",
            [PATRONS, BRANCHES],
        )
        .unwrap();
    let instances = items / ITEMS_PER_INSTANCE;
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO works (id, title) SELECT i, printf('Obra de medida %07d', i) FROM n",
            [instances],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO instances (id, work_id, title)
             SELECT id, id, title FROM works",
            [],
        )
        .unwrap();
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch,
                                policy_id, call_number)
             SELECT i, 1 + (i - 1) / ?2, printf('X%07d', i), 1 + i % ?3, 1 + i % ?3, 1,
                    printf('869.3 M%05d', i % 99991)
             FROM n",
            [items, ITEMS_PER_INSTANCE, BRANCHES],
        )
        .unwrap();
    // Every 20th Item is on loan, except the desks' own Items (the first ones).
    let kept = BRANCHES * DESKS_PER_BRANCH * DESK_ITEMS;
    connection
        .execute(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, 1 + id % ?1, holding_branch,
                    '2026-11-05T10:00:00-03:00[America/Sao_Paulo]',
                    CASE WHEN id % 40 = 0 THEN '2026-11-19T23:59:00-03:00[America/Sao_Paulo]'
                         ELSE '2099-01-19T23:59:00-03:00[America/Sao_Paulo]' END, 0
             FROM items WHERE id % 20 = 0 AND id > ?2",
            [PATRONS, kept],
        )
        .unwrap();
    connection
        .query_row("SELECT count(*) FROM loans", [], |row| row.get(0))
        .unwrap()
}

/// The barcode of the `number`th shelf Item of `branch` (1-based), as [`seed`] numbers
/// them: Item `i` belongs to branch `1 + i % BRANCHES`.
fn shelf_item(branch: u32, number: u32) -> String {
    let id = number * BRANCHES + (branch - 1);
    format!("X{id:07}")
}

/// Sixty desks, three at each of 20 branches, lending their branch's Items and taking them
/// back without pause, through the store.
fn desks(data: &Path) {
    let store = open(data);
    let busy = AtomicU64::new(0);
    let started = Instant::now();
    let mut waits: Vec<Duration> = std::thread::scope(|scope| {
        let desks: Vec<_> = (1..=BRANCHES)
            .flat_map(|branch| (0..DESKS_PER_BRANCH).map(move |desk| (branch, desk)))
            .map(|(branch, desk)| {
                let (store, busy) = (&store, &busy);
                scope.spawn(move || {
                    let mut waits = Vec::with_capacity(ROUNDS as usize);
                    for round in 0..ROUNDS {
                        let number = desk * DESK_ITEMS + 1 + round % DESK_ITEMS;
                        let barcode = shelf_item(branch, number);
                        let patron = PatronId(i64::from(1 + (branch * 1000 + round) % PATRONS));
                        let at = now();
                        let (wait, refused) = until_done(store, || {
                            WriteCommand::Circulation(CirculationCommand::Checkout(
                                CheckoutRequest {
                                    patron,
                                    barcode: barcode.clone(),
                                    desk: BranchId(i64::from(branch)),
                                    on_site: false,
                                    confirmed: true,
                                    exception: None,
                                    keep_loan_period: false,
                                    later_in_list: false,
                                    chosen_due: None,
                                    automatic_renewal: false,
                                    at: at.clone(),
                                },
                            ))
                        });
                        waits.push(wait);
                        let (_, refused_back) = until_done(store, || {
                            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                                barcode: barcode.clone(),
                                desk: BranchId(i64::from(branch)),
                                at: at.clone(),
                                returned: None,
                                at_desk: false,
                                parts_checked: false,
                                fill_hold: false,
                                branch_desk: None,
                            }))
                        });
                        busy.fetch_add(refused + refused_back, Ordering::Relaxed);
                    }
                    waits
                })
            })
            .collect();
        desks
            .into_iter()
            .flat_map(|desk| desk.join().unwrap())
            .collect()
    });
    let wall = started.elapsed();
    waits.sort_unstable();
    let at = |per_mille: usize| {
        let place = (waits.len() * per_mille / 1000).min(waits.len() - 1);
        waits.get(place).unwrap().as_micros()
    };
    println!(
        "T-MED-05\tcheckout, {} desks at {BRANCHES} branches\tn={}\tp50_us={}\tp95_us={}\
         \tp99_us={}\tmax_us={}\tbusy={}\twall_ms={}",
        BRANCHES * DESKS_PER_BRANCH,
        waits.len(),
        at(500),
        at(950),
        at(990),
        at(1000),
        busy.load(Ordering::Relaxed),
        wall.as_millis()
    );
    store.shutdown().unwrap();
}

/// Submits until the writer takes the command; the wait counts from the first attempt.
fn until_done(store: &ElzevirStore, command: impl Fn() -> WriteCommand) -> (Duration, u64) {
    let started = Instant::now();
    let mut refused = 0;
    loop {
        match store.submit(command()) {
            Ok(pending) => {
                pending.wait().unwrap();
                return (started.elapsed(), refused);
            }
            Err(SubmitError::Busy) => {
                refused += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(SubmitError::Closed) => panic!("the writer stopped"),
        }
    }
}

/// A fixed open day, so every run lends the same way whatever the date.
fn now() -> Zoned {
    "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

/// The staff pages of Pass 3 that read Items or loans, over the whole network.
fn pages(data: &Path) {
    let (_server, address) = start(data);
    let cookie = sign_in(address, "med");
    // Loan `i` goes to patron `1 + i % PATRONS`, so patron 21 holds Items 100,020,
    // 200,020 and so on: one loan per 100,000 Items.
    let with_loans = 21;
    let items = items_asked();
    let middle = items / 2;
    let pages = [
        ("staff home", "/equipe".to_owned(), "<a "),
        (
            "patron record with loans",
            format!("/equipe/leitores/{with_loans}"),
            "<section",
        ),
        (
            "Item page by barcode",
            format!("/equipe/circulacao/exemplar?codigo=X{middle:07}"),
            "<section",
        ),
        (
            "patron search by card (redirects to the record)",
            format!("/equipe/leitores?q=V{:06}", PATRONS / 2),
            "/equipe/leitores/",
        ),
        (
            "patron search by surname (about 1,030 matches)",
            "/equipe/leitores?q=Volume42".to_owned(),
            "/equipe/leitores/",
        ),
    ];
    for (label, path, marker) in pages {
        measure_page(
            address,
            &cookie,
            &format!("{items} Items: {label}"),
            &path,
            marker,
        );
    }
}
