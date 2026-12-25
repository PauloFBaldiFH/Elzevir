// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a hold in the queue of its title (docs/specs/circulation/holds.md, items 55 to
//! 58).

use std::num::NonZeroU32;

use crate::hold::HoldId;

/// Why a hold does not move in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum QueueMoveRefusal {
    /// The hold is not in the queue: it was set aside, or it ended.
    #[error("the hold is not in the queue")]
    NotInQueue,
    /// The hold is no longer where the screen showed it: someone else changed the queue.
    #[error("the hold is now at position {now}")]
    Elsewhere {
        /// Its position now.
        now: u32,
    },
    /// The hold already has the position asked for.
    #[error("the hold is already at position {position}")]
    SamePosition {
        /// Its position.
        position: u32,
    },
    /// The queue has no such position.
    #[error("the queue ends at position {last}")]
    NoSuchPosition {
        /// Its last position.
        last: u32,
    },
}

/// The queue after a move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueMoved {
    /// Every hold of the queue, from the first position on.
    pub order: Vec<HoldId>,
    /// The other holds whose position changed, each by one, in the new order.
    pub passed: Vec<HoldId>,
}

/// Moves `hold` from position `from` to position `to` (both from 1) in `queue`, which
/// has the queue in its order, without the holds set aside.
///
/// Koha: `C4::Reserves::FixPriority` with `rank`, which `AlterPriority` and the REST API's
/// `update_priority` call. Koha's screen offers only the positions of the queue; its REST
/// API takes one past the end as the last, which here is refused, so that the log says the
/// position the hold got.
///
/// # Errors
///
/// [`QueueMoveRefusal`] when the hold is not in the queue, is not at `from`, or is already
/// at the position asked for, or when the queue has no such position.
pub fn move_in_queue(
    queue: &[HoldId],
    hold: HoldId,
    from: u32,
    to: u32,
) -> Result<QueueMoved, QueueMoveRefusal> {
    let position = |index: usize| u32::try_from(index + 1).unwrap_or(u32::MAX);
    let at = queue
        .iter()
        .position(|queued| *queued == hold)
        .ok_or(QueueMoveRefusal::NotInQueue)?;
    if position(at) != from {
        return Err(QueueMoveRefusal::Elsewhere { now: position(at) });
    }
    let last = position(queue.len() - 1);
    if !(1..=last).contains(&to) {
        return Err(QueueMoveRefusal::NoSuchPosition { last });
    }
    if to == from {
        return Err(QueueMoveRefusal::SamePosition { position: to });
    }
    let mut order: Vec<HoldId> = queue
        .iter()
        .copied()
        .filter(|queued| *queued != hold)
        .collect();
    // `to` is at most the queue's length, which is one more than `order`'s.
    order.insert((to as usize - 1).min(order.len()), hold);
    let passed = order
        .iter()
        .zip(queue)
        .filter(|(after, before)| after != before && **after != hold)
        .map(|(after, _)| *after)
        .collect();
    Ok(QueueMoved { order, passed })
}

/// Holds for each Item in circulation above which a queue calls for more Items, as the
/// library chose (docs/specs/circulation/holds.md, item 61). Never zero.
///
/// Koha: `HoldRatioDefault`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldsPerItem(NonZeroU32);

impl HoldsPerItem {
    /// The number chosen; zero stands for one.
    ///
    /// Koha: `circ/reserveratios.pl` ("prevent division by zero")
    #[must_use]
    pub const fn chosen(number: u32) -> Self {
        match NonZeroU32::new(number) {
            Some(number) => Self(number),
            None => Self(NonZeroU32::MIN),
        }
    }

    /// The number.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// How many Items, besides the `copies` in circulation, bring a queue of `queued` holds
/// down to `limit` for each; `None` when it is there already.
///
/// Koha: `circ/reserveratios.pl` (`copies_to_buy`)
#[must_use]
pub fn items_to_buy(queued: u32, copies: u32, limit: HoldsPerItem) -> Option<u32> {
    queued
        .div_ceil(limit.get())
        .checked_sub(copies)
        .filter(|more| *more > 0)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn ids(ids: &[i64]) -> Vec<HoldId> {
        ids.iter().copied().map(HoldId).collect()
    }

    #[test]
    fn a_hold_moves_and_those_it_passes_shift_by_one() {
        let queue = ids(&[10, 20, 30, 40]);
        let up = move_in_queue(&queue, HoldId(30), 3, 1).unwrap();
        assert_eq!(up.order, ids(&[30, 10, 20, 40]));
        assert_eq!(up.passed, ids(&[10, 20]));
        let down = move_in_queue(&queue, HoldId(10), 1, 3).unwrap();
        assert_eq!(down.order, ids(&[20, 30, 10, 40]));
        assert_eq!(down.passed, ids(&[20, 30]));
    }

    #[test]
    fn the_same_position_and_one_outside_the_queue_are_refused() {
        let queue = ids(&[10, 20, 30]);
        assert_eq!(
            move_in_queue(&queue, HoldId(30), 3, 3),
            Err(QueueMoveRefusal::SamePosition { position: 3 })
        );
        for to in [0, 4] {
            assert_eq!(
                move_in_queue(&queue, HoldId(10), 1, to),
                Err(QueueMoveRefusal::NoSuchPosition { last: 3 })
            );
        }
    }

    #[test]
    fn a_hold_that_moved_or_left_since_the_screen_was_read_stays() {
        let queue = ids(&[10, 20]);
        assert_eq!(
            move_in_queue(&queue, HoldId(20), 3, 1),
            Err(QueueMoveRefusal::Elsewhere { now: 2 })
        );
        assert_eq!(
            move_in_queue(&queue, HoldId(99), 1, 2),
            Err(QueueMoveRefusal::NotInQueue)
        );
        assert_eq!(
            move_in_queue(&[], HoldId(99), 1, 2),
            Err(QueueMoveRefusal::NotInQueue)
        );
    }

    #[test]
    fn a_queue_past_the_number_chosen_for_each_item_calls_for_more() {
        for (queued, copies, limit, more) in [
            (0, 0, 3, None),
            (1, 0, 3, Some(1)),
            (3, 1, 3, None),
            (4, 1, 3, Some(1)),
            (7, 1, 3, Some(2)),
            (6, 2, 3, None),
            (3, 5, 3, None),
            (4, 1, 5, None),
            (2, 1, 1, Some(1)),
            // Zero is read as one, as in Koha.
            (2, 1, 0, Some(1)),
            (2, 2, 0, None),
            (u32::MAX, 0, u32::MAX, Some(1)),
        ] {
            assert_eq!(
                items_to_buy(queued, copies, HoldsPerItem::chosen(limit)),
                more,
                "{queued} for {copies}, up to {limit}"
            );
        }
    }

    proptest! {
        #[test]
        fn the_items_to_buy_are_the_fewest_that_bring_the_queue_down(
            queued in 0_u32..500, copies in 0_u32..50, limit in 0_u32..20,
        ) {
            let limit = HoldsPerItem::chosen(limit);
            let enough = |items: u32| queued <= items * limit.get();
            match items_to_buy(queued, copies, limit) {
                None => prop_assert!(enough(copies)),
                Some(more) => {
                    prop_assert!(enough(copies + more));
                    prop_assert!(!enough(copies + more - 1));
                }
            }
        }

        #[test]
        fn a_move_keeps_every_hold_and_the_order_of_the_others(
            length in 1_u32..40, from in 1_u32..40, to in 0_u32..60,
        ) {
            prop_assume!(from <= length);
            let queue: Vec<HoldId> = (1..=i64::from(length)).map(HoldId).collect();
            let hold = HoldId(i64::from(from));
            if let Ok(moved) = move_in_queue(&queue, hold, from, to) {
                prop_assert_eq!(moved.order.len(), queue.len());
                prop_assert_eq!(moved.order.get(to as usize - 1), Some(&hold));
                let others = |order: &[HoldId]| {
                    order.iter().copied().filter(|id| *id != hold).collect::<Vec<_>>()
                };
                prop_assert_eq!(others(&moved.order), others(&queue));
                prop_assert_eq!(moved.passed.len(), to.abs_diff(from) as usize);
            }
        }
    }
}
