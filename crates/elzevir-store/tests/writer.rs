// SPDX-License-Identifier: GPL-3.0-or-later
//! Writer-thread behaviour (task 0.6): no `SQLITE_BUSY` under concurrency, the audit log
//! reproduces the state, rejected commands leave no trace, effects ride with their change.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use elzevir_app::failures::{Failure, FailureCause, READING, StoreFailure};
use elzevir_store::{
    CommandFailed, CommandHandler, HasCause, Pending, Store, StoreConfig, SubmitError, WriteTx,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Command {
    Add {
        key: String,
        by: i64,
    },
    WriteThenRefuse {
        key: String,
    },
    /// Large, so it goes alone; it answers 1 when it has the transaction for itself.
    Page {
        key: String,
        refuse: bool,
    },
    /// Holds the writer until this one of [`GATES`] opens.
    WaitForGate(usize),
    /// Breaks a rule of the database that nothing checked before.
    BreakRule,
    /// Leaves the database no more than a few pages to grow, as a disk almost full.
    AlmostFull,
    /// Writes more than [`Command::AlmostFull`] left, after a line of its own.
    FillDisk,
    Panic,
    PanicInAudit,
    PanicInBatchChoice,
}

/// One for each test that fills the queue, which opens it: until then, `WaitForGate` holds
/// the writer, so the test does not depend on how fast the machine is.
static GATES: [AtomicBool; 10] = [const { AtomicBool::new(false) }; 10];

#[derive(Debug, PartialEq, Eq)]
struct Refused;

struct Counters;

impl CommandHandler for Counters {
    type Command = Command;
    type Output = i64;
    type Rejection = Refused;

    fn kind(command: &Command) -> &'static str {
        match command {
            Command::Add { .. } => "add",
            Command::WriteThenRefuse { .. } => "write_then_refuse",
            Command::Page { .. } => "page",
            Command::WaitForGate(_) => "wait_for_gate",
            Command::BreakRule => "break_rule",
            Command::AlmostFull => "almost_full",
            Command::FillDisk => "fill_disk",
            Command::Panic | Command::PanicInAudit | Command::PanicInBatchChoice => "panic",
        }
    }

    fn audit_payload(command: &Command) -> impl Serialize {
        assert_ne!(command, &Command::PanicInAudit);
        command
    }

    fn alone(command: &Command) -> bool {
        assert_ne!(command, &Command::PanicInBatchChoice);
        matches!(
            command,
            Command::Page { .. } | Command::WaitForGate(_) | Command::AlmostFull
        )
    }

    fn apply(
        &mut self,
        tx: &WriteTx<'_>,
        command: &Command,
    ) -> Result<i64, CommandFailed<Refused>> {
        match command {
            Command::Add { key, by } => {
                let value: i64 = tx
                    .connection()
                    .query_row(
                        "INSERT INTO counters (key, value) VALUES (?1, ?2)
                         ON CONFLICT (key) DO UPDATE SET value = value + excluded.value
                         RETURNING value",
                        params![key, by],
                        |row| row.get(0),
                    )
                    .map_err(|e| CommandFailed::Storage(e.into()))?;
                tx.emit_effect("counter_changed", &(key, value))?;
                Ok(value)
            }
            Command::WriteThenRefuse { key } => {
                tx.connection()
                    .execute(
                        "INSERT INTO counters (key, value) VALUES (?1, 1)",
                        params![key],
                    )
                    .map_err(|e| CommandFailed::Storage(e.into()))?;
                tx.emit_effect("counter_changed", key)?;
                Err(CommandFailed::Rejected(Refused))
            }
            Command::Page { key, refuse } => {
                let shared = tx.connection().execute_batch("ROLLBACK TO elzevir_command");
                tx.connection()
                    .execute(
                        "INSERT INTO counters (key, value) VALUES (?1, 1)",
                        params![key],
                    )
                    .map_err(|e| CommandFailed::Storage(e.into()))?;
                tx.emit_effect("counter_changed", key)?;
                if *refuse {
                    return Err(CommandFailed::Rejected(Refused));
                }
                Ok(i64::from(shared.is_err()))
            }
            Command::Panic => {
                self.apply(
                    tx,
                    &Command::Add {
                        key: "ghost".into(),
                        by: 1,
                    },
                )?;
                panic!("failure after a write");
            }
            Command::PanicInAudit | Command::PanicInBatchChoice => Ok(0),
            Command::BreakRule => {
                tx.connection()
                    .execute("INSERT INTO counters (key, value) VALUES ('x', NULL)", [])
                    .map_err(|e| CommandFailed::Storage(e.into()))?;
                Ok(0)
            }
            Command::AlmostFull => tx
                .connection()
                .query_row("PRAGMA page_count", [], |row| row.get::<_, i64>(0))
                .and_then(|pages| {
                    let most = format!("PRAGMA max_page_count = {}", pages + 20);
                    tx.connection().query_row(&most, [], |row| row.get(0))
                })
                .map_err(|e| CommandFailed::Storage(e.into())),
            Command::FillDisk => {
                let add = "INSERT INTO counters (key, value) VALUES (?1, 1)";
                tx.connection()
                    .execute(add, ["filled"])
                    .and_then(|_| tx.connection().execute(add, ["x".repeat(4_000_000)]))
                    .map_err(|e| CommandFailed::Storage(e.into()))?;
                Ok(0)
            }
            Command::WaitForGate(gate) => {
                while !GATES.get(*gate).unwrap().load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(0)
            }
        }
    }
}

fn open(path: &Path, config: &StoreConfig) -> Store<Counters> {
    let setup = Connection::open(path).unwrap();
    setup
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS counters (key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT",
        )
        .unwrap();
    drop(setup);
    Store::open(path, config, Counters).unwrap()
}

fn counters(store: &Store<Counters>) -> BTreeMap<String, i64> {
    store
        .readers()
        .read(|c| {
            let mut stmt = c.prepare("SELECT key, value FROM counters")?;
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<BTreeMap<_, _>, _>>()
        })
        .unwrap()
}

fn audit(store: &Store<Counters>) -> Vec<Command> {
    store
        .readers()
        .read(|c| {
            let mut stmt = c.prepare("SELECT command FROM audit_log ORDER BY seq")?;
            stmt.query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect()
}

#[test]
fn diagnostic_hooks_can_cancel_reads_without_enabling_writes() {
    let directory = tempfile::tempdir().unwrap();
    let config = StoreConfig {
        readers: NonZeroUsize::new(1).unwrap(),
        ..StoreConfig::default()
    };
    let store = open(&directory.path().join("elzevir.db"), &config);
    store
        .readers()
        .read_with_hooks(|connection| {
            connection.progress_handler(1, Some(|| true))?;
            assert!(
                connection
                    .query_row("SELECT COUNT(*) FROM sqlite_schema", [], |row| row
                        .get::<_, i64>(0))
                    .is_err()
            );
            connection.progress_handler(0, None::<fn() -> bool>)?;
            let error = connection
                .execute("CREATE TABLE forbidden (id INTEGER)", [])
                .unwrap_err();
            assert_eq!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::ReadOnly)
            );
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
    assert!(
        store
            .readers()
            .read(
                |c| c.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |row| row
                    .get::<_, i64>(0))
            )
            .unwrap()
            > 0
    );
}

#[test]
fn fifty_concurrent_writers_never_hit_busy_and_the_audit_log_replays_the_state() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
    ));
    let start = Arc::new(Barrier::new(51));
    let done = Arc::new(AtomicBool::new(false));

    // A reader running the whole time must never see a lock error either.
    let reader = {
        let store = Arc::clone(&store);
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            let mut reads = 0_u32;
            while !done.load(Ordering::Relaxed) {
                store
                    .readers()
                    .read(|c| {
                        c.query_row("SELECT count(*) FROM audit_log", [], |r| r.get::<_, i64>(0))
                    })
                    .unwrap();
                reads += 1;
            }
            reads
        })
    };

    let writers: Vec<_> = (0..50_i64)
        .map(|writer| {
            let store = Arc::clone(&store);
            let start = Arc::clone(&start);
            std::thread::spawn(move || {
                start.wait();
                for step in 0..20_i64 {
                    let command = Command::Add {
                        key: format!("k{}", (writer + step) % 7),
                        by: writer * 100 + step,
                    };
                    store.submit(command).unwrap().wait().unwrap();
                }
            })
        })
        .collect();
    start.wait();
    for writer in writers {
        writer.join().unwrap();
    }
    done.store(true, Ordering::Relaxed);
    assert!(reader.join().unwrap() > 0);

    let log = audit(&store);
    assert_eq!(log.len(), 1000);
    let mut replayed = BTreeMap::new();
    for command in log {
        let Command::Add { key, by } = command else {
            panic!("unexpected command in the log: {command:?}");
        };
        *replayed.entry(key).or_insert(0) += by;
    }
    assert_eq!(replayed, counters(&store));
}

#[test]
fn a_refused_command_leaves_no_trace_and_does_not_affect_its_batch() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());

    // Queued back to back so the writer takes them as one batch.
    let before = store
        .submit(Command::Add {
            key: "a".into(),
            by: 1,
        })
        .unwrap();
    let refused = store
        .submit(Command::WriteThenRefuse {
            key: "ghost".into(),
        })
        .unwrap();
    let after = store
        .submit(Command::Add {
            key: "b".into(),
            by: 2,
        })
        .unwrap();

    assert_eq!(before.wait(), Ok(1));
    assert_eq!(refused.wait(), Err(CommandFailed::Rejected(Refused)));
    assert_eq!(after.wait(), Ok(2));

    assert_eq!(
        counters(&store),
        BTreeMap::from([("a".to_owned(), 1), ("b".to_owned(), 2)])
    );
    assert_eq!(audit(&store).len(), 2);
    assert_eq!(effect_count(&store), 2);
}

/// docs/specs/operations/operational-logs.md, items 7 and 8.
/// A full disk makes SQLite undo the whole transaction by itself, with the commands of the
/// batch that had gone well. Every command still answers what became of it.
#[test]
fn a_disk_full_in_a_batch_fails_only_the_command_that_filled_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());
    // Where in the batch the disk fills: at each position, and twice.
    let fills: [&[usize]; 5] = [&[0], &[1], &[2], &[3], &[1, 3]];
    for (case, fills) in fills.into_iter().enumerate() {
        let of = |key: &str| format!("{key}{case}");
        let mut batch: Vec<Command> = ["a", "b", "a"]
            .map(|key| Command::Add {
                key: of(key),
                by: 1,
            })
            .into();
        for at in fills {
            batch.insert(*at, Command::FillDisk);
        }
        store.submit(Command::AlmostFull).unwrap().wait().unwrap();
        let held = store.submit(Command::WaitForGate(5 + case)).unwrap();
        let (listed, effects) = (audit(&store).len(), effect_count(&store));
        let answers: Vec<_> = batch
            .iter()
            .map(|command| store.submit(command.clone()).unwrap())
            .collect();
        GATES.get(5 + case).unwrap().store(true, Ordering::SeqCst);
        held.wait().unwrap();
        let mut went_well = Vec::new();
        for (at, answer) in answers.into_iter().enumerate() {
            match answer.wait() {
                Ok(value) => went_well.push(value),
                Err(CommandFailed::Storage(error)) => {
                    assert!(fills.contains(&at), "{at} of {fills:?}: {error}");
                    assert_eq!(error.cause(), Some(FailureCause::DiskFull));
                }
                Err(other) => panic!("{other:?}"),
            }
        }
        assert_eq!(went_well, [1, 1, 2], "{fills:?}");
        let kept = counters(&store);
        assert_eq!(kept.get(&of("a")), Some(&2), "{fills:?}");
        assert_eq!(kept.get(&of("b")), Some(&1), "{fills:?}");
        assert_eq!(kept.len(), 2 * (case + 1), "{fills:?}");
        batch.retain(|command| *command != Command::FillDisk);
        // The line of the wait comes first.
        assert_eq!(audit(&store).split_off(listed + 1), batch, "{fills:?}");
        assert_eq!(effect_count(&store), effects + 3, "{fills:?}");
    }
}

#[test]
fn what_failed_is_told_with_its_cause_and_a_refusal_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let config = StoreConfig::default();
    let store = open(&dir.path().join("elzevir.db"), &config);
    let told = Arc::new(Mutex::new(Vec::new()));
    let hears = Arc::clone(&told);
    config.failures.report_to(move |failure| {
        if let Failure::Store(StoreFailure { cause, operation }) = failure {
            hears.lock().unwrap().push((*cause, *operation));
        }
    });
    let refuse = Command::WriteThenRefuse {
        key: "a".to_owned(),
    };
    store.submit(refuse).unwrap().wait().unwrap_err();
    store
        .submit(Command::BreakRule)
        .unwrap()
        .wait()
        .unwrap_err();
    store.submit(Command::Panic).unwrap().wait().unwrap_err();
    store
        .readers()
        .read(|db| {
            db.query_row("SELECT value FROM no_such_table", [], |row| {
                row.get::<_, i64>(0)
            })
        })
        .unwrap_err();
    store
        .readers()
        .read(|db| db.query_row("SELECT 'text'", [], |row| row.get::<_, i64>(0)))
        .unwrap_err();
    assert_eq!(
        *told.lock().unwrap(),
        [
            (FailureCause::DatabaseRule, "break_rule"),
            (FailureCause::Program, "panic"),
            (FailureCause::Program, READING),
            (FailureCause::UnreadableValue, READING),
        ]
    );
}

fn effect_count(store: &Store<Counters>) -> i64 {
    store
        .readers()
        .read(|c| c.query_row("SELECT count(*) FROM effect_outbox", [], |r| r.get(0)))
        .unwrap()
}

#[test]
fn effects_point_at_the_command_that_caused_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());
    store
        .submit(Command::Add {
            key: "x".into(),
            by: 5,
        })
        .unwrap()
        .wait()
        .unwrap();

    let (kind, payload, command): (String, String, String) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT e.kind, e.payload, a.command
                 FROM effect_outbox e JOIN audit_log a ON a.seq = e.audit_seq",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
        })
        .unwrap();
    assert_eq!(kind, "counter_changed");
    assert_eq!(payload, r#"["x",5]"#);
    assert_eq!(command, r#"{"Add":{"key":"x","by":5}}"#);
}

#[test]
fn a_full_queue_answers_busy_instead_of_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let config = StoreConfig {
        queue_capacity: NonZeroUsize::MIN,
        // A batch of more than one would let the writer take the queued command too, and
        // leave room for the third.
        max_batch: NonZeroUsize::MIN,
        ..StoreConfig::default()
    };
    let store = open(&dir.path().join("elzevir.db"), &config);

    let results: Vec<_> = (0..3)
        .map(|_| store.submit(Command::WaitForGate(0)))
        .collect();
    // The writer holds at most one command and the queue one more: the third is refused
    // however slowly the submits run.
    assert!(
        results.iter().any(|r| matches!(r, Err(SubmitError::Busy))),
        "with one slot and a held writer, at least one submit must be refused"
    );
    GATES[0].store(true, Ordering::SeqCst);
    for pending in results.into_iter().flatten() {
        assert_eq!(pending.wait(), Ok(0));
    }
}

/// A writer that holds its first command, so that what comes after stays in the queue.
fn held(path: &Path, gate: usize, window: usize) -> Store<Counters> {
    let config = StoreConfig {
        bulk_window: NonZeroUsize::new(window).unwrap(),
        max_batch: NonZeroUsize::MIN,
        ..StoreConfig::default()
    };
    let store = open(path, &config);
    drop(store.submit(Command::WaitForGate(gate)).unwrap());
    store
}

/// How many additions were written before the desk's.
fn before_the_desk(store: &Store<Counters>) -> i64 {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log WHERE kind = 'add' AND seq <
                 (SELECT seq FROM audit_log WHERE command LIKE '%desk%')",
                [],
                |row| row.get(0),
            )
        })
        .unwrap()
}

#[test]
fn a_desk_waits_behind_no_more_bulk_work_than_the_window() {
    const WINDOW: usize = 8;
    let dir = tempfile::tempdir().unwrap();
    let store = held(&dir.path().join("elzevir.db"), 1, WINDOW);
    let queued = AtomicUsize::new(0);
    let add = |key: &str| Command::Add {
        key: key.to_owned(),
        by: 1,
    };
    std::thread::scope(|scope| {
        // Two imports share the window.
        let imports: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    let pending: Vec<_> = (0..100)
                        .map(|_| {
                            let pending = store.submit_waiting(add("import")).unwrap();
                            queued.fetch_add(1, Ordering::SeqCst);
                            pending
                        })
                        .collect();
                    pending.into_iter().all(|one| one.wait().is_ok())
                })
            })
            .collect();
        while queued.load(Ordering::SeqCst) < WINDOW {
            std::thread::yield_now();
        }
        let desk = store.submit(add("desk")).unwrap();
        GATES[1].store(true, Ordering::SeqCst);
        assert_eq!(desk.wait(), Ok(1));
        assert!(imports.into_iter().all(|import| import.join().unwrap()));
    });
    let before = before_the_desk(&store);
    assert_eq!(before, 8, "as many as the window");
    assert_eq!(counters(&store)["import"], 200);
}

#[test]
fn a_desk_waits_behind_no_more_than_one_write_of_other_systems() {
    const SYSTEMS: i64 = 10;
    let dir = tempfile::tempdir().unwrap();
    let store = held(&dir.path().join("elzevir.db"), 4, 8);
    let add = |key: &str| Command::Add {
        key: key.to_owned(),
        by: 1,
    };
    let asking = Barrier::new(11);
    std::thread::scope(|scope| {
        let systems: Vec<_> = (0..SYSTEMS)
            .map(|system| {
                let (store, asking) = (&store, &asking);
                scope.spawn(move || {
                    asking.wait();
                    store.write_in_turn(system, add("system"))
                })
            })
            .collect();
        asking.wait();
        // Time for every one of them to queue, if anything let them.
        std::thread::sleep(Duration::from_millis(100));
        let desk = store.submit(add("desk")).unwrap();
        GATES[4].store(true, Ordering::SeqCst);
        assert_eq!(desk.wait(), Ok(1));
        for system in systems {
            assert!(matches!(system.join().unwrap(), Ok(Ok(_))));
        }
    });
    assert!(before_the_desk(&store) <= 1, "one system at a time");
    assert_eq!(counters(&store)["system"], SYSTEMS);
}

#[test]
fn a_panicking_command_rolls_back_and_the_writer_takes_more_work() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());
    for command in [
        Command::Panic,
        Command::PanicInAudit,
        Command::PanicInBatchChoice,
    ] {
        let failed = store.submit_waiting(command).unwrap().wait();
        assert!(
            matches!(failed, Err(CommandFailed::Storage(_))),
            "{failed:?}"
        );
    }
    let next = Command::Add {
        key: "next".into(),
        by: 3,
    };
    assert_eq!(store.submit(next.clone()).unwrap().wait(), Ok(3));
    assert_eq!(audit(&store), vec![next]);
    assert_eq!(counters(&store), BTreeMap::from([("next".into(), 3)]));
    assert_eq!(effect_count(&store), 1);
    store.shutdown().unwrap();
}

#[test]
fn a_panicking_command_does_not_undo_its_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());
    let gate = Command::WaitForGate(2);
    drop(store.submit(gate.clone()).unwrap());
    let add = Command::Add {
        key: "batch".into(),
        by: 1,
    };
    let before = store.submit(add.clone()).unwrap();
    let failed = store.submit(Command::Panic).unwrap();
    let after = store.submit(add.clone()).unwrap();
    let choice = store.submit(Command::PanicInBatchChoice).unwrap();
    GATES[2].store(true, Ordering::SeqCst);
    assert_eq!(before.wait(), Ok(1));
    assert!(matches!(failed.wait(), Err(CommandFailed::Storage(_))));
    assert!(matches!(choice.wait(), Err(CommandFailed::Storage(_))));
    assert_eq!(after.wait(), Ok(2));
    assert_eq!(audit(&store), vec![gate, add.clone(), add]);
    assert_eq!(counters(&store), BTreeMap::from([("batch".into(), 2)]));
    assert_eq!(effect_count(&store), 2);
}

#[test]
fn a_page_has_a_transaction_of_its_own_and_a_refused_one_leaves_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());
    let add = |key: &str| Command::Add {
        key: key.to_owned(),
        by: 1,
    };
    let page = |key: &str, refuse| Command::Page {
        key: key.to_owned(),
        refuse,
    };
    let commands = [
        Command::WaitForGate(3),
        add("before"),
        page("page", false),
        add("between"),
        page("refused", true),
        page("last", false),
        add("after"),
    ];
    // All of them are in the queue before the writer can take the second.
    let pending: Vec<_> = commands
        .iter()
        .map(|command| store.submit(command.clone()).unwrap())
        .collect();
    GATES[3].store(true, Ordering::SeqCst);
    let answers: Vec<_> = pending.into_iter().map(Pending::wait).collect();
    assert_eq!(
        answers,
        [
            Ok(0),
            Ok(1),
            Ok(1),
            Ok(1),
            Err(CommandFailed::Rejected(Refused)),
            Ok(1),
            Ok(1),
        ]
    );
    let kept: Vec<_> = counters(&store).into_keys().collect();
    assert_eq!(kept, ["after", "before", "between", "last", "page"]);
    // In the order they came, without the refused one.
    let mut expected = commands.to_vec();
    expected.remove(4);
    assert_eq!(audit(&store), expected);
}

#[test]
fn closing_the_store_finishes_queued_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = open(&path, &StoreConfig::default());
    let pending: Vec<_> = (1..=10)
        .map(|by| {
            store
                .submit(Command::Add {
                    key: "n".into(),
                    by,
                })
                .unwrap()
        })
        .collect();
    drop(store);

    let last = pending.into_iter().map(|p| p.wait().unwrap()).max();
    assert_eq!(last, Some(55));
    let reopened = open(&path, &StoreConfig::default());
    assert_eq!(counters(&reopened)["n"], 55);
}

#[test]
fn explicit_shutdown_drains_commands_and_truncates_the_wal() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("elzevir.db");
    let store = open(&path, &StoreConfig::default());
    let pending = store
        .submit(Command::Add {
            key: "shutdown".to_owned(),
            by: 42,
        })
        .unwrap();
    store.shutdown().unwrap();
    assert_eq!(pending.wait(), Ok(42));
    let wal = root.path().join("elzevir.db-wal");
    assert!(std::fs::metadata(wal).map_or(true, |m| m.len() == 0));
    let reopened = open(&path, &StoreConfig::default());
    assert_eq!(counters(&reopened)["shutdown"], 42);
}

#[test]
fn explicit_shutdown_reports_an_external_reader_blocking_checkpoint() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("elzevir.db");
    let store = open(&path, &StoreConfig::default());
    let observer =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    observer
        .execute_batch("BEGIN; SELECT * FROM counters;")
        .unwrap();
    store
        .submit(Command::Add {
            key: "new".to_owned(),
            by: 1,
        })
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        store.shutdown(),
        Err(elzevir_store::StoreError::CheckpointBusy)
    );
    observer.execute_batch("ROLLBACK").unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn outcomes_can_be_awaited_from_async_code() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir.path().join("elzevir.db"), &StoreConfig::default());
    let pending = store
        .submit(Command::Add {
            key: "async".into(),
            by: 3,
        })
        .unwrap();
    assert_eq!(pending.outcome().await, Ok(3));
}
