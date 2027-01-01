// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of the server's tasks over the real store (docs/specs/operations/tasks.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::tasks::{
    RUNS_PER_PAGE, RunsAsk, Task, TaskCommand, TaskEnd, TaskHistory as _, TaskOutcome, TaskOutput,
    TaskRefusal, TaskRunId,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::{Date, date};
use rusqlite::Connection;

const DAY: Date = date(2026, 12, 23);
const DONE: TaskEnd = TaskEnd {
    done: true,
    handled: 4,
    left_out: 1,
};

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn at(day: Date) -> Zoned {
    day.at(10, 0, 0, 0).in_tz("America/Sao_Paulo").unwrap()
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Self { dir, store }
    }

    fn submit(&self, command: TaskCommand) -> Result<TaskOutput, TaskRefusal> {
        let outcome = self
            .store
            .submit(WriteCommand::Tasks(command))
            .unwrap()
            .wait();
        match outcome {
            Ok(WriteOutput::Tasks(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Tasks(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn begin(&self, task: Task, day: Date) -> Result<TaskRunId, TaskRefusal> {
        let at = at(day).timestamp();
        match self.submit(TaskCommand::Begin { task, day, at })? {
            TaskOutput::Begun(run) => Ok(run),
            other => panic!("{other:?}"),
        }
    }

    fn finish(&self, run: TaskRunId, end: TaskEnd) -> Result<TaskOutput, TaskRefusal> {
        let at = at(DAY).timestamp();
        self.submit(TaskCommand::Finish { run, at, end })
    }

    fn run(&self, task: Task, day: Date, end: TaskEnd) {
        let run = self.begin(task, day).unwrap();
        assert_eq!(self.finish(run, end), Ok(TaskOutput::Finished));
    }

    /// The day, the outcome and the counts of each run of the task, the oldest first.
    fn history(&self, task: Task) -> Vec<(String, Option<String>, i64, i64)> {
        self.database()
            .prepare("SELECT day, outcome, handled, left_out FROM task_runs WHERE task = ?1")
            .unwrap()
            .query_map([task.as_str()], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn outcomes(&self, task: Task) -> Vec<Option<String>> {
        self.history(task).into_iter().map(|run| run.1).collect()
    }

    fn database(&self) -> Connection {
        Connection::open(self.dir.path().join("library.db")).unwrap()
    }

    fn logged(&self) -> i64 {
        self.database()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE kind GLOB 'tasks.*'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }
}

/// Items 5 to 7: a run is open until it ends, and ends once.
#[test]
fn a_run_says_what_it_did() {
    let library = Library::new();
    let run = library.begin(Task::Fines, DAY).unwrap();
    assert_eq!(library.outcomes(Task::Fines), [None]);
    library.finish(run, DONE).unwrap();
    assert_eq!(
        library.history(Task::Fines),
        [("2026-12-23".to_owned(), Some("done".to_owned()), 4, 1)]
    );
    assert_eq!(library.finish(run, DONE), Err(TaskRefusal::NotOpen));
    // An hourly task has as many runs a day as the server makes.
    library.run(Task::Fines, DAY, TaskEnd::done(0));
    assert_eq!(library.history(Task::Fines).len(), 2);
}

/// Items 8 and 9: once done, not again on the day; a failure is tried again.
#[test]
fn a_daily_task_is_done_once_a_day_and_tried_again_after_a_failure() {
    let library = Library::new();
    let task = Task::ImportBatches;
    library.run(task, DAY, TaskEnd::FAILED);
    library.run(task, DAY, DONE);
    let logged = library.logged();
    assert_eq!(library.begin(task, DAY), Err(TaskRefusal::DoneToday));
    assert_eq!(library.logged(), logged, "a refusal writes nothing");
    let outcomes = library.outcomes(task);
    assert_eq!(outcomes, [Some("failed".into()), Some("done".into())]);
    library.run(task, DAY.tomorrow().unwrap(), DONE);
}

/// Item 8 and edge cases 2 and 5: the day a task claimed with its work holds even without a
/// line of the history that says it was done.
#[test]
fn a_task_that_claimed_the_day_does_not_begin_again() {
    let library = Library::new();
    let task = Task::OverdueNotices;
    library.begin(task, DAY).unwrap();
    // The work is committed, and the server stops before the end is recorded.
    library
        .store
        .submit(WriteCommand::Circulation(
            CirculationCommand::QueueOverdueNotices { at: at(DAY) },
        ))
        .unwrap()
        .wait()
        .unwrap();
    let found = library.submit(TaskCommand::Interrupted {
        at: at(DAY).timestamp(),
    });
    assert_eq!(found, Ok(TaskOutput::Interrupted(1)));
    assert_eq!(library.outcomes(task), [Some("interrupted".into())]);
    assert_eq!(library.begin(task, DAY), Err(TaskRefusal::DoneToday));
    assert!(library.begin(task, DAY.tomorrow().unwrap()).is_ok());
}

/// Item 10 and edge case 3: a run cut before its work was committed runs again.
#[test]
fn a_run_left_open_is_interrupted_and_the_task_runs_again() {
    let library = Library::new();
    let moment = at(DAY).timestamp();
    let none = library.submit(TaskCommand::Interrupted { at: moment });
    assert_eq!(none, Err(TaskRefusal::NothingOpen));
    assert_eq!(library.logged(), 0, "an ordinary start leaves nothing");
    for task in [Task::Retention, Task::Fines] {
        let cut = library.begin(task, DAY).unwrap();
        // Without a restart, the next run of the task closes it.
        library.run(task, DAY, DONE);
        assert_eq!(library.finish(cut, DONE), Err(TaskRefusal::NotOpen));
        let outcomes = library.outcomes(task);
        assert_eq!(outcomes, [Some("interrupted".into()), Some("done".into())]);
    }
}

/// Item 12: ninety days, for the task that ran; the others wait for their own runs.
#[test]
fn old_runs_go_when_a_later_one_ends() {
    let library = Library::new();
    let first = date(2026, 9, 23);
    for task in [Task::Fines, Task::ImportBatches] {
        library.run(task, first, DONE);
        library.run(task, date(2026, 9, 24), DONE);
    }
    library.run(Task::Fines, DAY, DONE);
    let days: Vec<String> = library
        .history(Task::Fines)
        .into_iter()
        .map(|run| run.0)
        .collect();
    assert_eq!(days, ["2026-09-24", "2026-12-23"]);
    assert_eq!(library.history(Task::ImportBatches).len(), 2);
}

impl Library {
    /// Ana, who may see and run the tasks.
    fn with_ana(self) -> Self {
        self.database()
            .execute_batch(
                "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'x');
                 INSERT INTO staff_permissions (staff_id, permission)
                     VALUES (1, 'staff_interface'), (1, 'tasks');",
            )
            .unwrap();
        self
    }

    /// Ana sends a command.
    fn ana(&self, command: TaskCommand) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        let command = WriteCommand::Tasks(command);
        self.store.submit_as(1, command).unwrap().wait()
    }

    fn ask(&self, task: Task, day: Date) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        let at = at(day).timestamp();
        self.ana(TaskCommand::Ask { task, day, at })
    }
}

/// Item 7: a staff account does not write the history.
#[test]
fn only_the_server_records_a_run() {
    let library = Library::new().with_ana();
    let run = library.begin(Task::Fines, DAY).unwrap();
    let at = at(DAY).timestamp();
    for command in [
        TaskCommand::Begin {
            task: Task::Fines,
            day: DAY,
            at,
        },
        TaskCommand::Finish { run, at, end: DONE },
        TaskCommand::Interrupted { at },
    ] {
        let outcome = library.ana(command);
        assert!(
            matches!(
                outcome,
                Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_)))
            ),
            "{outcome:?}"
        );
    }
    assert_eq!(library.outcomes(Task::Fines), [None]);
}

/// Items 17, 18 and 20: a run a person asks for follows the same rule of the day, keeps who
/// asked, and needs the permission.
#[test]
fn a_run_that_was_asked_for_keeps_who_asked() {
    let library = Library::new().with_ana();
    let task = Task::ImportBatches;
    let Ok(WriteOutput::Tasks(TaskOutput::Begun(run))) = library.ask(task, DAY) else {
        panic!("the task was not done today");
    };
    library.finish(run, DONE).unwrap();
    let past = library.store.past(task).unwrap();
    let last = past.last.unwrap();
    assert_eq!(last.asked_by.as_deref(), Some("ana"));
    assert_eq!(last.outcome, Some(TaskOutcome::Done));
    assert_eq!((last.handled, last.left_out), (4, 1));
    assert_eq!(past.last_done, Some(DAY));
    assert_eq!(past.first_try, Some(DAY));
    let again = library.ask(task, DAY);
    assert!(
        matches!(
            again,
            Err(CommandFailed::Rejected(WriteRefusal::Tasks(
                TaskRefusal::DoneToday
            )))
        ),
        "{again:?}"
    );
    library
        .database()
        .execute(
            "DELETE FROM staff_permissions WHERE permission = 'tasks'",
            [],
        )
        .unwrap();
    let denied = library.ask(Task::Fines, DAY);
    assert!(
        matches!(
            denied,
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_)))
        ),
        "{denied:?}"
    );
}

/// Item 21: a copy that was asked for leaves who asked, and no run.
#[test]
fn a_copy_that_was_asked_for_leaves_only_who_asked() {
    let library = Library::new().with_ana();
    let at = at(DAY).timestamp();
    let ask = |task| library.ana(TaskCommand::AskCopy { task, at });
    assert!(matches!(
        ask(Task::Backup),
        Ok(WriteOutput::Tasks(TaskOutput::Asked))
    ));
    assert_eq!(library.logged(), 1);
    assert!(library.history(Task::Backup).is_empty());
    // A task of the server cannot be marked as asked for without its run.
    let fines = ask(Task::Fines);
    assert!(
        matches!(
            fines,
            Err(CommandFailed::Rejected(WriteRefusal::Tasks(
                TaskRefusal::HasRuns
            )))
        ),
        "{fines:?}"
    );
}

/// Item 14: what the page says of a task before the history has a run of it.
#[test]
fn the_day_a_task_claimed_counts_before_the_history_begins() {
    let library = Library::new();
    let past = library.store.past(Task::OverdueNotices).unwrap();
    assert_eq!((past.last, past.last_done), (None, None));
    let queue = CirculationCommand::QueueOverdueNotices { at: at(DAY) };
    let queue = library.store.submit(WriteCommand::Circulation(queue));
    queue.unwrap().wait().unwrap();
    let past = library.store.past(Task::OverdueNotices).unwrap();
    assert_eq!((past.last, past.last_done), (None, Some(DAY)));
}

/// Item 16: pages of fifty, the newest first, and the filter with a total of its own.
#[test]
fn the_runs_come_in_pages_and_without_those_that_did_nothing() {
    let library = Library::new();
    let task = Task::Fines;
    library.run(task, DAY, DONE);
    library.run(task, DAY, TaskEnd::FAILED);
    library.run(task, DAY, TaskEnd::done(0).leaving(2));
    library.begin(task, DAY).unwrap();
    // Closes the open one, which counts as something to see.
    for _ in 0..RUNS_PER_PAGE {
        library.run(task, DAY, TaskEnd::done(0));
    }
    library.run(Task::SuspendedHolds, DAY, DONE);
    let page = |eventful, page| {
        let ask = RunsAsk {
            task,
            eventful,
            page,
        };
        library.store.runs(&ask).unwrap()
    };
    let first = page(false, 1);
    assert_eq!((first.kept, first.eventful), (RUNS_PER_PAGE + 4, 4));
    assert_eq!(first.runs.len(), RUNS_PER_PAGE);
    assert!(first.runs.iter().all(|run| run.handled + run.left_out == 0));
    let outcomes = |runs: elzevir_app::tasks::RunsPage| -> Vec<_> {
        runs.runs
            .iter()
            .map(|run| (run.outcome.unwrap(), run.handled, run.left_out))
            .collect()
    };
    let rest = [
        (TaskOutcome::Interrupted, 0, 0),
        (TaskOutcome::Done, 0, 2),
        (TaskOutcome::Failed, 0, 0),
        (TaskOutcome::Done, 4, 1),
    ];
    assert_eq!(outcomes(page(false, 2)), rest);
    assert_eq!(outcomes(page(true, 1)), rest);
    assert!(page(true, 2).runs.is_empty());
}

/// Item 20: whoever looked after the installation keeps it, and nobody else gets it.
#[test]
fn whoever_held_system_sees_the_tasks_after_the_migration() {
    let library = Library::new();
    library.store.shutdown().unwrap();
    let path = library.dir.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'ana', 'x'), (2, 'caio', 'x');
         INSERT INTO staff_permissions (staff_id, permission)
             VALUES (1, 'system'), (2, 'operate_desk');
         INSERT INTO staff_profiles (id, name) VALUES (9, 'Settings');
         INSERT INTO staff_profile_permissions VALUES (9, 'system');",
    )
    .unwrap();
    // The migration before the permission's, whatever came after it.
    db.pragma_update(None, "user_version", 313).unwrap();
    drop(db);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    store.shutdown().unwrap();
    let db = Connection::open(&path).unwrap();
    let held = |table: &str, who: &str| -> Vec<i64> {
        db.prepare(&format!(
            "SELECT {who} FROM {table} WHERE permission = 'tasks'"
        ))
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    };
    assert_eq!(held("staff_permissions", "staff_id"), [1]);
    assert_eq!(held("staff_profile_permissions", "profile_id"), [9]);
}
