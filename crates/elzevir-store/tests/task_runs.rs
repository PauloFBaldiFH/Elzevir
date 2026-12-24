// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of the server's tasks over the real store (docs/specs/operations/tasks.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::tasks::{Task, TaskCommand, TaskEnd, TaskOutput, TaskRefusal, TaskRunId};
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

/// Item 7: a staff account does not write the history.
#[test]
fn only_the_server_records_a_run() {
    let library = Library::new();
    library
        .database()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'x');
             INSERT INTO staff_permissions (staff_id, permission)
                 VALUES (1, 'staff_interface'), (1, 'system');",
        )
        .unwrap();
    let begin = WriteCommand::Tasks(TaskCommand::Begin {
        task: Task::Fines,
        day: DAY,
        at: at(DAY).timestamp(),
    });
    let outcome = library.store.submit_as(1, begin).unwrap().wait();
    assert!(
        matches!(
            outcome,
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_)))
        ),
        "{outcome:?}"
    );
}
