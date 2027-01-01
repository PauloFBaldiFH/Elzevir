// SPDX-License-Identifier: GPL-3.0-or-later
//! Every task the server runs by itself goes through here, so that its history says when it
//! ran and with what result (docs/specs/operations/tasks.md, items 5 to 11).

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::tasks::{Task, TaskCommand, TaskEnd, TaskOutput, TaskRefusal};
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::{SignedDuration, Timestamp, Zoned};

use crate::logging::{self, Event};

/// What became of a task the server tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tried {
    /// It ran, and the history has it.
    Ran(TaskEnd),
    /// A daily task that was already done today; its work did not run.
    DoneToday,
    /// The library turned it off, or never chose it; its work did not run.
    Off,
    /// The date of the computer is in doubt, so its work did not run
    /// (docs/specs/operations/clock.md, item 4).
    Held,
    /// The history could not be written, so its work did not run; the next try is in an hour.
    NotBegun,
}

/// Runs the tasks and records each run.
#[derive(Clone)]
pub(crate) struct Tasks {
    store: Arc<ElzevirStore>,
    instance: String,
}

impl Tasks {
    /// Closes the runs a stopped server left open (item 10).
    pub(crate) fn open(store: Arc<ElzevirStore>, instance: String) -> Self {
        let tasks = Self { store, instance };
        let left = tasks
            .store
            .submit(WriteCommand::Tasks(TaskCommand::Interrupted {
                at: Timestamp::now(),
            }))
            .map(elzevir_store::Pending::wait);
        match left {
            Ok(
                Ok(_) | Err(CommandFailed::Rejected(WriteRefusal::Tasks(TaskRefusal::NothingOpen))),
            ) => {}
            // The next run of each task closes what this could not (item 10).
            _ => logging::emit(&tasks.instance, Event::TaskNotRecorded(None)),
        }
        tasks
    }

    /// Runs `work` as a run of `task` at `at`, in the library's time zone, unless it is a
    /// daily task already done on that day. `staff` is who asked for it, when a person did.
    pub(crate) async fn run(
        &self,
        task: Task,
        at: &Zoned,
        staff: Option<StaffId>,
        work: impl Future<Output = TaskEnd>,
    ) -> Tried {
        let (day, now) = (at.date(), at.timestamp());
        let begin = match staff {
            None => TaskCommand::Begin { task, day, at: now },
            Some(_) => TaskCommand::Ask { task, day, at: now },
        };
        let run = match self.submit(staff, begin).await {
            Ok(TaskOutput::Begun(run)) => run,
            Err(Some(TaskRefusal::DoneToday)) => return Tried::DoneToday,
            _ => {
                logging::emit(&self.instance, Event::TaskNotRecorded(Some(task)));
                return Tried::NotBegun;
            }
        };
        let started = Instant::now();
        let end = work.await;
        let finish = TaskCommand::Finish {
            run,
            // The clock of the start, moved by what the work took.
            at: SignedDuration::try_from(started.elapsed())
                .ok()
                .and_then(|took| at.timestamp().checked_add(took).ok())
                .unwrap_or_else(|| at.timestamp()),
            end,
        };
        if self.submit(None, finish).await.is_err() {
            logging::emit(&self.instance, Event::TaskNotRecorded(Some(task)));
        }
        Tried::Ran(end)
    }

    /// Writes to the history; `Err(None)` when the writer could not.
    async fn submit(
        &self,
        staff: Option<StaffId>,
        command: TaskCommand,
    ) -> Result<TaskOutput, Option<TaskRefusal>> {
        let command = WriteCommand::Tasks(command);
        let pending = match staff {
            None => self.store.submit(command),
            Some(staff) => self.store.submit_as(staff.0, command),
        }
        .map_err(|_| None)?;
        match pending.outcome().await {
            Ok(WriteOutput::Tasks(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Tasks(refusal))) => Err(Some(refusal)),
            Ok(_) | Err(_) => Err(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tasks(dir: &tempfile::TempDir) -> Tasks {
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        Tasks::open(Arc::new(store), "test".to_owned())
    }

    fn at(text: &str) -> Zoned {
        text.parse().unwrap()
    }

    #[test]
    fn a_daily_task_done_today_does_not_do_its_work_again() {
        let dir = tempfile::tempdir().unwrap();
        // Opened before the runtime, as the server does: it waits for the writer.
        let tasks = tasks(&dir);
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(tried_twice(&tasks));
    }

    async fn tried_twice(tasks: &Tasks) {
        let worked = std::cell::Cell::new(0);
        let work = |end| {
            let worked = &worked;
            async move {
                worked.set(worked.get() + 1);
                end
            }
        };
        let morning = at("2026-12-23T00:30:00[America/Sao_Paulo]");
        let task = Task::OverdueNotices;
        // The day that failed is tried again, and the day that was done is not.
        assert_eq!(
            tasks.run(task, &morning, None, work(TaskEnd::FAILED)).await,
            Tried::Ran(TaskEnd::FAILED)
        );
        let done = TaskEnd::done(4);
        assert_eq!(
            tasks.run(task, &morning, None, work(done)).await,
            Tried::Ran(done)
        );
        // Still the same day at the library, and another one in UTC.
        let night = at("2026-12-23T23:30:00[America/Sao_Paulo]");
        assert_eq!(
            tasks.run(task, &night, None, work(done)).await,
            Tried::DoneToday
        );
        assert_eq!(worked.get(), 2);
        let tomorrow = at("2026-12-24T00:30:00[America/Sao_Paulo]");
        assert_eq!(
            tasks.run(task, &tomorrow, None, work(done)).await,
            Tried::Ran(done)
        );
        // An hourly task runs whenever it is tried.
        for _ in 0..2 {
            let tried = tasks.run(Task::Fines, &night, None, work(done)).await;
            assert_eq!(tried, Tried::Ran(done));
        }
    }
}
