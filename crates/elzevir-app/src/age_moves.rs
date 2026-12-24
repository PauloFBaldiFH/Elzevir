// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving who grew past the ages of their category to the next one, by itself, when the
//! library chose it (docs/specs/circulation/category-ages.md, items 16 to 21).

use elzevir_domain::category_move::{CategoryMove, Decision, Taken};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use jiff::Zoned;

use crate::patron_batches::{BatchSlice, NewCategory, PatronBatchCommand, PatronChange, send_all};
use crate::patrons::PatronDeskError;

/// The patrons to move out of one category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgeMove {
    /// The category they are over the ages of.
    pub from: PatronCategoryId,
    /// The one they go to.
    pub to: PatronCategoryId,
    /// How long the enrolment of the next category lasts.
    pub enrolment: Enrolment,
    /// The patrons, as many as a batch takes.
    pub patrons: Vec<PatronId>,
    /// How many stay for the staff: they have a guarantor the next category does not take,
    /// would not fit its ages either, came back from an undone batch, or already moved
    /// today (items 15, 19 and 20, and edge case 4).
    pub staying: u64,
}

/// Reads who moves by itself.
pub trait AgeMovesReader: Send + Sync {
    /// The patrons of every branch who are over the ages of a category that has a next one,
    /// on the day of `at`; registrations in `waiting` are not patrons yet.
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn age_moves(
        &self,
        at: &Zoned,
        waiting: Option<PatronCategoryId>,
    ) -> Result<Vec<AgeMove>, PatronDeskError>;
}

/// What a run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgeMovesDone {
    /// The patrons moved.
    pub moved: u64,
    /// The patrons over the ages who stay for the staff.
    pub staying: u64,
}

/// Moves them, one numbered batch for each category, with `send` writing each slice.
///
/// Koha: `misc/cronjobs/update_patrons_category.pl`, `--too_old`.
///
/// # Errors
/// [`PatronDeskError`] when storage fails; the slices before it stay, and the next run
/// takes the others.
pub fn move_by_age(
    reader: &dyn AgeMovesReader,
    moves: CategoryMove,
    at: &Zoned,
    waiting: Option<PatronCategoryId>,
    send: &mut dyn FnMut(PatronBatchCommand) -> Result<BatchSlice, PatronDeskError>,
) -> Result<AgeMovesDone, PatronDeskError> {
    let mut done = AgeMovesDone::default();
    for one in reader.age_moves(at, waiting)? {
        let ends = one.enrolment.expiry(at.date());
        // Where the library asks each time, nobody is here to answer: the patron keeps
        // what they have (item 18).
        let taken = match moves.decide(ends.is_none(), Some(Taken::default())) {
            Decision::Save(taken) => taken,
            Decision::Ask(_) => Taken::default(),
        };
        let change = PatronChange::Category(NewCategory {
            category: one.to,
            expires: ends.filter(|_| taken.expiry),
            notices: taken.notices,
            waiting,
        });
        done.staying += one.staying;
        if let Some((_, moved)) = send_all(&one.patrons, change, at.timestamp(), send)? {
            done.moved += u64::try_from(moved).unwrap_or(u64::MAX);
        }
    }
    Ok(done)
}
