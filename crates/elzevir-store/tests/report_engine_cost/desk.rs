// SPDX-License-Identifier: GPL-3.0-or-later
//! Measurement of card `RS8-02`, recorded in `docs/performance/reports-beside-the-desk.md`:
//! what a desk waits for the writer of the store while a schedule runs, and what memory a
//! file of the whole collection takes.
//!
//! Eight desks lend and take back with no pause, as in `T-MED-01`
//! (`docs/performance/t-med-01-writer-queue.md`), through the same queue. The schedule does
//! what the server does for it: it claims the day, reads the whole report, and keeps the
//! result, which is one long write.

use std::io::{BufWriter, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::WriteCommand;
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::compiler::Filled;
use elzevir_app::reports::definition::{Checked, open};
use elzevir_app::reports::delivery::Recipients;
use elzevir_app::reports::file::{FileCell, FileFormat, ReportFile};
use elzevir_app::reports::kept::{Answered, Keep, KeptReports, MOST_LINES, Origin};
use elzevir_app::reports::run::{Asked, Piece};
use elzevir_app::reports::schedule::{
    Days, NoteSchedule, Plan, ReportSchedules, ScheduleChange, ScheduleId, ScheduleRun, Weekdays,
    When,
};
use elzevir_app::reports::studio::{Cell, Draft};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, SubmitError};
use jiff::civil::{Date, date, time};
use jiff::{Timestamp, ToSpan, Zoned};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::{percentile, ready, seed, sizes};

const DESKS: i64 = 8;
/// How long the desks lend beside each load.
const WHILE: Duration = Duration::from_secs(30);
/// How long a desk waits after "busy", as in `T-MED-01`.
const RETRY: Duration = Duration::from_millis(10);
const AUTHOR: StaffId = StaffId(7);
const DAY: Date = date(2026, 12, 21);

/// What runs beside the desks.
struct Load {
    name: &'static str,
    /// The report of the schedule.
    schedule: Option<Value>,
    /// What a person reads in the other place, a page or a whole file, again and again.
    person: Option<Person>,
    /// Whether the desks lend at all.
    desks: bool,
}

#[derive(Clone, Copy)]
enum Person {
    Page,
    File,
}

/// The report with a limit on its lines.
fn limited(mut report: Value, lines: usize) -> Value {
    (report.as_object_mut().unwrap()).insert("limit".to_owned(), json!(lines));
    report
}

/// As many Items as a kept result can have.
fn full_result() -> Value {
    limited(ready("items"), MOST_LINES)
}

/// As many loans as a kept result can have, each with its patron, who is noted beside it.
fn full_of_patrons() -> Value {
    json!({
        "version": 2, "entity": "loan", "limit": MOST_LINES,
        "show": {"rows": {"columns": [
            {"field": "patron.name"}, {"field": "patron.card_number"},
            {"field": "item.barcode"}, {"field": "item.instance.title"}, {"field": "issued_on"}
        ]}}
    })
}

/// The Items lent most, which reads every loan there ever was.
fn every_loan() -> Value {
    json!({
        "version": 2, "entity": "item", "limit": 50,
        "show": {"rows": {"columns": [{"field": "barcode"}, {"field": "loan_count"}],
                          "order": [{"by": "loan_count", "descending": true}]}}
    })
}

fn library(items: i64) -> (tempfile::TempDir, ElzevirStore) {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("elzevir.db");
    let settings = StoreConfig::default();
    (ElzevirStore::open(&path, &settings, ElzevirHandler).unwrap())
        .shutdown()
        .unwrap();
    seed(&path, items);
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'author', 'x');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                (7, 'staff_interface'), (7, 'report_studio'), (7, 'report_export'),
                (7, 'cataloguing'), (7, 'operate_desk'), (7, 'see_patrons');
             INSERT INTO report_branch_grants (staff_id, branch_id) SELECT 7, id FROM branches;",
        )
        .unwrap();
    let store = ElzevirStore::open(&path, &settings, ElzevirHandler).unwrap();
    let values = [("maxissueqty", "1000"), ("issuelength", "14")]
        .into_iter()
        .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
        .collect();
    let rules = RuleChange {
        scope: RuleScopeKey::default(),
        values,
    };
    let rules = WriteCommand::Circulation(CirculationCommand::SetRules(rules));
    store.submit(rules).unwrap().wait().unwrap();
    (data, store)
}

/// The desk's writes alone and beside a schedule, through the store.
#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn schedules_beside_the_desk() {
    for items in sizes() {
        let (data, store) = library(items);
        let log = data.path().join("elzevir.db-wal");
        for load in [
            Load {
                name: "alone",
                schedule: None,
                person: None,
                desks: true,
            },
            Load {
                name: "beside a schedule that reads every loan",
                schedule: Some(every_loan()),
                person: None,
                desks: true,
            },
            Load {
                name: "beside a schedule that keeps 10,000 lines",
                schedule: Some(full_result()),
                person: None,
                desks: true,
            },
            Load {
                name: "beside a schedule that keeps 10,000 lines of patrons",
                schedule: Some(full_of_patrons()),
                person: None,
                desks: true,
            },
            Load {
                name: "beside that schedule and a person's page",
                schedule: Some(full_of_patrons()),
                person: Some(Person::Page),
                desks: true,
            },
            Load {
                name: "beside that schedule and a person's file of every Item",
                schedule: Some(full_of_patrons()),
                person: Some(Person::File),
                desks: true,
            },
            Load {
                name: "that schedule with no desk",
                schedule: Some(full_of_patrons()),
                person: None,
                desks: false,
            },
            Load {
                name: "the schedule that reads every loan with no desk",
                schedule: Some(every_loan()),
                person: None,
                desks: false,
            },
            Load {
                name: "alone again",
                schedule: None,
                person: None,
                desks: true,
            },
        ] {
            beside(&store, &log, items, &load);
        }
        store.shutdown().unwrap();
    }
}

fn beside(store: &ElzevirStore, log: &Path, items: i64, load: &Load) {
    let stop = AtomicBool::new(false);
    let schedule = load
        .schedule
        .as_ref()
        .map(|body| scheduled(store, load.name, body));
    let (mut checkouts, mut checkins, busy, runs, read) = std::thread::scope(|scope| {
        let running = schedule.as_ref().map(|schedule| {
            let stop = &stop;
            scope.spawn(move || run_again_and_again(store, log, schedule, stop))
        });
        let person = load.person.map(|person| {
            let stop = &stop;
            scope.spawn(move || read_again_and_again(store, person, stop))
        });
        if !load.desks {
            std::thread::sleep(WHILE);
        }
        let desks: Vec<_> = (0..if load.desks { DESKS } else { 0 })
            .map(|desk| scope.spawn(move || lend(store, items, desk)))
            .collect();
        let (mut out, mut back, mut busy) = (Vec::new(), Vec::new(), 0);
        for desk in desks {
            let (lent, returned, refused) = desk.join().unwrap();
            out.extend(lent);
            back.extend(returned);
            busy += refused;
        }
        stop.store(true, Ordering::Relaxed);
        let runs = running.map_or_else(Vec::new, |running| running.join().unwrap());
        let read = person.map_or(0, |person| person.join().unwrap());
        (out, back, busy, runs, read)
    });
    for (what, waits) in [("checkout", &mut checkouts), ("checkin", &mut checkins)] {
        waits.sort_unstable();
        println!(
            "RS8-02\t{what}\titems={items}\t{}\tcount={}\tp50_us={}\tp95_us={}\tp99_us={}\tmax_us={}",
            load.name,
            waits.len(),
            percentile(waits, 50),
            percentile(waits, 95),
            percentile(waits, 99),
            percentile(waits, 100)
        );
    }
    let largest_log = runs.iter().map(|run| run.log_kb).max().unwrap_or(0);
    let mut reading: Vec<_> = runs.iter().map(|run| run.reading).collect();
    let mut keeping: Vec<_> = runs.iter().map(|run| run.keeping).collect();
    reading.sort_unstable();
    keeping.sort_unstable();
    println!(
        "RS8-02\truns\titems={items}\t{}\tbusy={busy}\truns={}\tread_p50_us={}\tkeep_p50_us={}\
         \tkeep_max_us={}\tpersons_reads={read}\tlog_kb={largest_log}",
        load.name,
        reading.len(),
        percentile(&reading, 50),
        percentile(&keeping, 50),
        percentile(&keeping, 100),
    );
}

/// One desk, which lends Items of its own until the time ends. Gives the wait of each checkout
/// and of each checkin, and how often it was told to try again.
fn lend(store: &ElzevirStore, items: i64, desk: i64) -> (Vec<Duration>, Vec<Duration>, u64) {
    let (mut out, mut back, mut busy) = (Vec::new(), Vec::new(), 0);
    let started = Instant::now();
    for step in 0.. {
        if started.elapsed() > WHILE {
            break;
        }
        // An odd number is neither lent nor withdrawn in the seed, and no two desks have the same.
        let number = 1 + 2 * ((step * 7919 * DESKS + desk) % (items / 2));
        let barcode = format!("X{number:07}");
        let at = now();
        let checkout = || {
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: PatronId(1 + (step * DESKS + desk) % 10_000),
                barcode: barcode.clone(),
                desk: BranchId(1 + number % 20),
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                chosen_due: None,
                automatic_renewal: false,
                later_in_list: false,
                at: at.clone(),
            }))
        };
        out.push(until_done(store, checkout, &mut busy));
        let checkin = || {
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.clone(),
                desk: BranchId(1 + number % 20),
                at: at.clone(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            }))
        };
        back.push(until_done(store, checkin, &mut busy));
    }
    (out, back, busy)
}

fn now() -> Zoned {
    "2026-12-21T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn until_done(
    store: &ElzevirStore,
    command: impl Fn() -> WriteCommand,
    busy: &mut u64,
) -> Duration {
    let started = Instant::now();
    loop {
        match store.submit(command()) {
            Ok(pending) => {
                pending.wait().unwrap();
                return started.elapsed();
            }
            Err(SubmitError::Busy) => {
                *busy += 1;
                std::thread::sleep(RETRY);
            }
            closed @ Err(SubmitError::Closed) => drop(closed.unwrap()),
        }
    }
}

/// A report with a schedule.
struct Scheduled {
    id: ScheduleId,
    report_id: i64,
    body: String,
    report: Checked,
}

fn scheduled(store: &ElzevirStore, name: &str, body: &Value) -> Scheduled {
    let body = body.to_string();
    let draft = Draft {
        id: 0,
        revision: 0,
        name: name.to_owned(),
        mode: "blocks".to_owned(),
        body: body.clone(),
    };
    let report_id = store.save_draft(AUTHOR, draft).unwrap();
    let plan = Plan {
        name: "Night".to_owned(),
        when: When {
            days: Days::OfWeek(Weekdays::from_bits(0x7f).unwrap()),
            at: time(3, 0, 0, 0),
        },
        typed: Vec::new(),
        to: Recipients::default(),
    };
    let new = ScheduleChange::Make(plan);
    let at = now().timestamp();
    store.change_schedule(AUTHOR, report_id, new, at).unwrap();
    let made = store.schedules(AUTHOR, report_id).unwrap();
    Scheduled {
        id: made.first().unwrap().id,
        report_id,
        report: open(&body).unwrap(),
        body,
    }
}

fn filled(report: &Checked) -> Filled<'_> {
    Filled {
        report,
        answers: &[],
        today: DAY,
        funds: FundValues::default(),
    }
}

struct Ran {
    reading: Duration,
    keeping: Duration,
    /// The write-ahead log when the reading ended.
    log_kb: u64,
}

/// The runs of a schedule, one day after another with no pause.
fn run_again_and_again(
    store: &ElzevirStore,
    log: &Path,
    schedule: &Scheduled,
    stop: &AtomicBool,
) -> Vec<Ran> {
    let mut runs = Vec::new();
    let mut day = DAY;
    while !stop.load(Ordering::Relaxed) {
        day = day.checked_add(1.day()).unwrap();
        let claim = NoteSchedule {
            schedule: schedule.id,
            day,
            at: Timestamp::now(),
            run: ScheduleRun::Claim,
        };
        assert!(store.note_schedule(claim).unwrap());
        let start = Instant::now();
        let whole = store.read_whole(AUTHOR, filled(&schedule.report)).unwrap();
        let reading = start.elapsed();
        let log_kb = std::fs::metadata(log).map_or(0, |file| file.len() / 1000);
        let keep = Keep {
            report_id: schedule.report_id,
            revision: 1,
            name: "Every night".to_owned(),
            body: schedule.body.clone(),
            ran_on: DAY,
            answered: Answered::default(),
            whole,
            origin: Origin::Schedule(schedule.id),
        };
        let start = Instant::now();
        store.keep_result(AUTHOR, keep).unwrap();
        runs.push(Ran {
            reading,
            keeping: start.elapsed(),
            log_kb,
        });
    }
    runs
}

/// What a person reads in the other place, until the desks end.
fn read_again_and_again(store: &ElzevirStore, person: Person, stop: &AtomicBool) -> u32 {
    let report = open(&ready("items").to_string()).unwrap();
    let mut read = 0;
    while !stop.load(Ordering::Relaxed) {
        match person {
            Person::Page => {
                let asked = Asked {
                    filled: filled(&report),
                    skip: 0,
                    most: 50,
                };
                read += u32::from(store.run_report(AUTHOR, asked).is_ok());
            }
            Person::File => {
                // A file nobody waits for any more is left in the middle.
                let mut go_on = |_| {
                    if stop.load(Ordering::Relaxed) {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                };
                let visited = store.visit_report(AUTHOR, filled(&report), &mut go_on);
                read += u32::from(visited.is_ok() && !stop.load(Ordering::Relaxed));
            }
        }
    }
    read
}

/// The file of every Item in each format, written to the disk as the page writes it, and the
/// memory of the program at each tenth of it.
#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn memory_of_the_largest_files() {
    for items in sizes() {
        let (_data, store) = library(items);
        let sheet = usize::try_from(items).unwrap().min(1_000_000);
        for (name, format, lines) in [
            (
                "csv",
                FileFormat::Delimited {
                    separator: ',',
                    bom: false,
                },
                None,
            ),
            ("json", FileFormat::Json, None),
            ("ods", FileFormat::Ods, Some(sheet)),
            ("xlsx", FileFormat::Xlsx, Some(sheet)),
        ] {
            let body = match lines {
                Some(lines) => limited(ready("items"), lines),
                None => ready("items"),
            };
            let lines = lines.map_or(items, |lines| i64::try_from(lines).unwrap());
            whole_file(&store, items, (name, format), &body, lines);
        }
        store.shutdown().unwrap();
    }
}

fn whole_file(
    store: &ElzevirStore,
    items: i64,
    (name, format): (&str, FileFormat),
    body: &Value,
    expected: i64,
) {
    let report = open(&body.to_string()).unwrap();
    let out = BufWriter::new(tempfile::tempfile().unwrap());
    let headings: Vec<_> = (0..12).map(|column| format!("Column {column}")).collect();
    let mut file = ReportFile::new(out, format, "Items", &headings).unwrap();
    let before = memory_kb();
    let mut at_tenths = Vec::new();
    let mut lines = 0_i64;
    let start = Instant::now();
    let mut refused = None;
    let visited = store.visit_report(AUTHOR, filled(&report), &mut |piece| {
        let Piece::Line(line) = piece else {
            return ControlFlow::Continue(());
        };
        if let Err(error) = file.line(&cells(line)) {
            refused = Some(error);
            return ControlFlow::Break(());
        }
        lines += 1;
        if lines % (expected / 10) == 0 {
            at_tenths.push(memory_kb());
        }
        ControlFlow::Continue(())
    });
    let elapsed = start.elapsed();
    let ended = match (visited, refused) {
        (Err(error), _) => format!("refused: {error}"),
        (_, Some(error)) => format!("refused: {error}"),
        (Ok(_), None) => {
            assert_eq!(lines, expected);
            let (mut out, _) = file.finish().unwrap();
            out.flush().unwrap();
            let bytes = out.get_ref().metadata().unwrap().len();
            format!("mb={}", bytes / 1_000_000)
        }
    };
    println!(
        "RS8-02\tfile\titems={items}\t{name}\tlines={lines}\t{ended}\tms={}\tbefore_kb={before}\
         \tat_tenths_kb={at_tenths:?}",
        elapsed.as_millis()
    );
}

fn cells(line: Vec<Option<Cell>>) -> Vec<FileCell> {
    line.into_iter()
        .map(|cell| match cell {
            Some(Cell::Integer(number)) => FileCell::Number {
                shown: number.to_string(),
                plain: number.to_string(),
            },
            Some(Cell::Text(text)) => FileCell::Text(text),
            // This report has no amount and no fraction.
            None | Some(Cell::Amount(_) | Cell::Real(_)) => FileCell::Empty,
        })
        .collect()
}

/// The memory of the program itself, without the files the system keeps in its cache.
fn memory_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("RssAnon:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .unwrap()
}
