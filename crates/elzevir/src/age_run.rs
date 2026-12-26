// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily change of the category of who grew past its ages, when the library chose that
//! Elzevir does it by itself (docs/specs/circulation/category-ages.md, items 16 to 21).
//!
//! It is part of the hourly run (`overdue_run`): a patron changes at most once a day, so an
//! hour after another finds only who a failed run left.

use std::sync::Arc;

use elzevir_app::age_moves::{AgeMovesDone, move_by_age};
use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{PatronCommand, PatronDeskError, PatronOutput};
use elzevir_app::self_registration::SelfRegistrations as _;
use elzevir_app::tasks::TaskEnd;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_store::ElzevirStore;

use crate::logging::{self, Event};

/// Moves them, if the library chose it; the choice is read at each run.
pub(crate) async fn run(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    waiting: Option<PatronCategoryId>,
    instance: &str,
) -> TaskEnd {
    let (store, at) = (Arc::clone(store), at.clone());
    let done = tokio::task::spawn_blocking(move || moved(&store, &at, waiting)).await;
    let Ok(Ok(done)) = done else {
        logging::emit(instance, Event::PatronsMovedByAge(None));
        return TaskEnd::FAILED;
    };
    // A run that moves nobody is the usual case and stays out of the log.
    if done.moved > 0 {
        logging::emit(instance, Event::PatronsMovedByAge(Some(done)));
    }
    TaskEnd::done(done.moved).leaving(done.staying)
}

fn moved(
    store: &ElzevirStore,
    at: &jiff::Zoned,
    waiting: Option<PatronCategoryId>,
) -> Result<AgeMovesDone, PatronDeskError> {
    let failed = |error: String| PatronDeskError::Unavailable(error);
    let policy = store
        .policy_in_force()
        .map_err(|error| failed(error.to_string()))?;
    if !policy.category_change_by_age().value {
        return Ok(AgeMovesDone::default());
    }
    let waiting = store
        .waiting_category()
        .map_err(|error| failed(error.to_string()))?
        .or(waiting);
    move_by_age(store, policy.category_move(), at, waiting, &mut |command| {
        let command = WriteCommand::Patrons(PatronCommand::Batch(command));
        let written = store
            .submit(command)
            .map_err(|error| failed(error.to_string()))?
            .wait();
        match written {
            Ok(WriteOutput::Patrons(PatronOutput::Batch(slice))) => Ok(slice),
            other => Err(failed(format!("a slice was not written: {other:?}"))),
        }
    })
}
