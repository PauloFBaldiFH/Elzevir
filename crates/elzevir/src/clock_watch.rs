// SPDX-License-Identifier: GPL-3.0-or-later
//! Watches the date of the computer (docs/specs/operations/clock.md): when it goes back, or
//! jumps too far, what charges, tells, ends or deletes by the date waits for a person.

use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use elzevir_app::clock_hold::{ClockHold, ClockWatch, LoansInDoubt, StoredClock as _};
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::tasks::{TaskCommand, TaskRefusal};
use elzevir_domain::clock::ClockDoubt;
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::Timestamp;

use crate::logging::{self, Event};

/// How long between two looks at the clock.
pub(crate) const EACH_LOOK: Duration = Duration::from_mins(1);

/// The date of the computer, and whether it is in doubt.
pub(crate) struct Clock {
    store: Arc<ElzevirStore>,
    instance: String,
    /// What the audit log says, kept because every staff page asks.
    held: RwLock<Option<ClockHold>>,
    /// Told when the date is trusted again, for the round of the tasks, its only listener.
    trusted: tokio::sync::Notify,
}

impl Clock {
    /// Looks at the clock before anything else of a server that starts. It blocks.
    pub(crate) fn open(store: Arc<ElzevirStore>, instance: String) -> Arc<Self> {
        let clock = Self {
            store,
            instance,
            held: RwLock::default(),
            trusted: tokio::sync::Notify::new(),
        };
        clock.look(Timestamp::now());
        Arc::new(clock)
    }

    /// Whether what depends on the date waits now, after one more look at the clock. It
    /// blocks.
    pub(crate) fn is_held(&self) -> bool {
        self.look(Timestamp::now());
        self.held().is_some()
    }

    /// Waits until a date that was in doubt is trusted again.
    pub(crate) async fn trusted_again(&self) {
        self.trusted.notified().await;
    }

    /// Holds the date when `now` is in doubt, and lets it go when it came right before anybody
    /// worked with the wrong one. What cannot be read changes nothing until the next look.
    fn look(&self, now: Timestamp) {
        let Ok(recorded) = self.store.clock_hold() else {
            return;
        };
        let held = match recorded {
            Some(hold) => {
                let right = hold.doubt(now).is_none()
                    && self.store.worked_while_held().is_ok_and(|worked| !worked)
                    && self.record(None, TaskCommand::ClockCameRight);
                if right {
                    logging::emit(&self.instance, Event::ClockTrusted { by: "itself" });
                }
                (!right).then_some(hold)
            }
            None => match self.store.clock_doubt(now) {
                Ok(Some(hold)) => {
                    // Held in memory even when it cannot be recorded: the next look tries again.
                    if self.record(None, TaskCommand::HoldForClock(hold)) {
                        let why = match hold.doubt(now) {
                            Some(ClockDoubt::Back) => "back",
                            _ => "ahead",
                        };
                        logging::emit(&self.instance, Event::ClockDoubted { why });
                    }
                    Some(hold)
                }
                Ok(None) => None,
                Err(_) => return,
            },
        };
        self.set(held);
    }

    fn set(&self, held: Option<ClockHold>) {
        let before = std::mem::replace(
            &mut *self.held.write().unwrap_or_else(PoisonError::into_inner),
            held,
        );
        if before.is_some() && held.is_none() {
            self.trusted.notify_one();
        }
    }

    /// Writes `command` as `staff`, or as the server; whether what it says is so now.
    fn record(&self, staff: Option<StaffId>, command: TaskCommand) -> bool {
        let command = WriteCommand::Tasks(command);
        let sent = match staff {
            None => self.store.submit(command),
            Some(staff) => self.store.submit_as(staff.0, command),
        };
        matches!(
            sent.map(elzevir_store::Pending::wait),
            // Somebody else settled it a moment before.
            Ok(Ok(_)
                | Err(CommandFailed::Rejected(WriteRefusal::Tasks(
                    TaskRefusal::ClockNotHeld
                ))))
        )
    }
}

impl ClockWatch for Clock {
    fn held(&self) -> Option<ClockHold> {
        *self.held.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn loans(&self, hold: &ClockHold) -> Option<LoansInDoubt> {
        self.store.loans_in_doubt(hold).ok()
    }

    fn confirm(&self, staff: StaffId) -> bool {
        let at = Timestamp::now();
        let confirmed = self.record(Some(staff), TaskCommand::ConfirmClock { at });
        if confirmed {
            logging::emit(&self.instance, Event::ClockTrusted { by: "staff" });
            self.set(None);
        }
        confirmed
    }
}

#[cfg(test)]
mod tests {
    use elzevir_store::{ElzevirHandler, StoreConfig};
    use jiff::{SignedDuration, ToSpan as _};

    use super::*;

    fn clock(dir: &tempfile::TempDir) -> Arc<Clock> {
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Clock::open(Arc::new(store), "test".to_owned())
    }

    /// A task that begins now, as the server's own do every hour.
    fn a_task_begins(clock: &Clock) {
        let now = Timestamp::now().to_zoned(jiff::tz::TimeZone::UTC);
        assert!(clock.record(
            None,
            TaskCommand::Begin {
                task: elzevir_app::tasks::Task::Fines,
                day: now.date(),
                at: now.timestamp(),
            },
        ));
    }

    #[test]
    fn a_wrong_date_is_held_until_it_comes_right_or_somebody_confirms_it() {
        let dir = tempfile::tempdir().unwrap();
        let clock = clock(&dir);
        assert_eq!(clock.held(), None, "a new library recorded nothing yet");
        a_task_begins(&clock);
        let now = Timestamp::now();
        let past = now - SignedDuration::from_hours(24 * 365 * 17);
        let future = now + SignedDuration::from_hours(24 * 365 * 10);

        for wrong in [past, future] {
            clock.look(wrong);
            let hold = clock.held().unwrap();
            assert_eq!(hold.found, wrong);
            assert!(hold.last.duration_since(now).abs() < SignedDuration::from_mins(1));
            // A start in the wrong date finds it held, and does not take it for the usual one.
            clock.look(wrong + 1.hour());
            assert_eq!(clock.held(), Some(hold));
            // The network set the clock right, and nobody had worked.
            clock.look(now + 1.hour());
            assert_eq!(clock.held(), None);
        }

        clock.look(future);
        // Somebody worked meanwhile: only a person lets it go.
        let desk = WriteCommand::Tasks(TaskCommand::AskCopy {
            task: elzevir_app::tasks::Task::Backup,
            at: now,
        });
        clock.store.submit_as(1, desk).unwrap().wait().unwrap();
        clock.look(now + 1.hour());
        assert!(clock.held().is_some());
        assert!(clock.confirm(StaffId(1)));
        assert_eq!(clock.held(), None);
        clock.look(now + 2.hours());
        assert_eq!(clock.held(), None);
        // Two people at the same page.
        assert!(clock.confirm(StaffId(1)));
    }

    #[test]
    fn a_long_holiday_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let clock = clock(&dir);
        a_task_begins(&clock);
        clock.look(Timestamp::now() + SignedDuration::from_hours(24 * 89));
        assert_eq!(clock.held(), None);
    }
}
