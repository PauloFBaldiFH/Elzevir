// SPDX-License-Identifier: GPL-3.0-or-later
//! Chooses again the branch that pulls for the holds of a title, in a library where one
//! branch does (docs/specs/circulation/holds-to-pull.md, item 18): seconds after a command
//! touches the title, and every title once an hour, so that a rule, a limit or a day that
//! changed what serves a hold costs an hour and not a hold.
//!
//! What changed is looked for in a reading, so a quiet library writes nothing.

use std::sync::Arc;
use std::time::{Duration, Instant};

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use crate::logging::{self, Event};

/// How long between two looks at what the commands did.
const EVERY: Duration = Duration::from_secs(3);

/// How long between two readings of every title.
const WHOLE_EVERY: Duration = Duration::from_hours(1);

/// The most titles of one command: the desk writes between two of them.
const TITLES: usize = 50;

/// Where the reading of the effects is.
#[derive(Debug, Default)]
struct Reader {
    /// The last effect read.
    through: i64,
    /// When every title was last read; `None` before the first time, and while every branch
    /// pulls.
    whole: Option<Instant>,
}

/// A look that failed; the next one reads the same effects again.
#[derive(Debug)]
struct Failed;

impl Reader {
    /// Looks once at `at`, on the clock of the library and on the one of the machine.
    fn look(&mut self, store: &ElzevirStore, at: (&Zoned, Instant)) -> Result<(), Failed> {
        let (at, now) = at;
        if !store.one_branch_pulls().map_err(|_| Failed)? {
            self.whole = None;
            return Ok(());
        }
        let due = |last: Instant| now.duration_since(last) >= WHOLE_EVERY;
        let whole = self.whole.is_none_or(due);
        let (through, titles) = if whole {
            // Read first: what is written meanwhile is seen again after it.
            let through = store.last_effect().map_err(|_| Failed)?;
            (through, store.titles_with_holds().map_err(|_| Failed)?)
        } else {
            let named = store.titles_named_after(self.through).map_err(|_| Failed)?;
            (named.through, named.titles)
        };
        for titles in titles.chunks(TITLES) {
            designate(store, titles, at)?;
        }
        self.through = through;
        if whole {
            self.whole = Some(now);
        }
        Ok(())
    }
}

/// Writes the branches of those of `titles` where one changed.
fn designate(store: &ElzevirStore, titles: &[InstanceId], at: &Zoned) -> Result<(), Failed> {
    let instances = store
        .titles_to_designate(titles, at.date())
        .map_err(|_| Failed)?;
    if instances.is_empty() {
        return Ok(());
    }
    let command = CirculationCommand::DesignateHolds {
        instances,
        at: at.clone(),
    };
    let written = store
        .submit(WriteCommand::Circulation(command))
        .map_err(|_| Failed)?
        .wait();
    match written {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldsDesignated { .. })) => Ok(()),
        _ => Err(Failed),
    }
}

/// Looks every few seconds until `shutdown` turns true.
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    zone: TimeZone,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
    instance: String,
) {
    let mut reader = Reader::default();
    let mut failing = false;
    loop {
        let (held, at) = (Arc::clone(&store), Timestamp::now().to_zoned(zone.clone()));
        let looked = tokio::task::spawn_blocking(move || {
            let result = reader.look(&held, (&at, Instant::now()));
            (reader, result)
        })
        .await;
        let failed = if let Ok((back, result)) = looked {
            reader = back;
            result.is_err()
        } else {
            // A look that panicked begins again from every title.
            reader = Reader::default();
            true
        };
        // Said once, and not every few seconds while the cause lasts.
        if failed && !failing {
            logging::emit(&instance, Event::DesignationsFailed);
        }
        failing = failed;
        tokio::select! {
            () = tokio::time::sleep(EVERY) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
    }
}
