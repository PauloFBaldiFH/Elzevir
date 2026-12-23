// SPDX-License-Identifier: GPL-3.0-or-later
//! What the assistant prepared and a person may confirm (docs/specs/interface/
//! assistant.md, section 7). Only [`Proposal::confirm`] gives the content out to be done,
//! and it gives it once.

use jiff::{SignedDuration, Timestamp};

/// How long a proposal may be confirmed.
pub const VALID_FOR: SignedDuration = SignedDuration::from_mins(10);

/// Where a proposal is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Standing {
    /// It waits for the person.
    Waiting,
    /// Its time passed, and nothing was done.
    Expired,
    /// The person gave it up, and nothing was done.
    Discarded,
    /// It is being done.
    Running,
    /// It was done, as far as its outcome says.
    Done,
}

/// An operation shown to a person. No Debug, since the content may say who a patron is.
#[derive(Clone)]
pub struct Proposal<T> {
    content: T,
    made: Timestamp,
    standing: Standing,
}

impl<T> Proposal<T> {
    /// A proposal of what was read at `made`.
    pub const fn new(content: T, made: Timestamp) -> Self {
        Self {
            content,
            made,
            standing: Standing::Waiting,
        }
    }

    /// What it proposes.
    pub const fn content(&self) -> &T {
        &self.content
    }

    /// Where it is at `now`.
    pub fn standing(&self, now: Timestamp) -> Standing {
        let old = now.duration_since(self.made) >= VALID_FOR;
        match self.standing {
            Standing::Waiting if old => Standing::Expired,
            standing => standing,
        }
    }

    /// Takes the person's word. The content comes out for the first one only, while the
    /// proposal is valid.
    pub fn confirm(&mut self, now: Timestamp) -> Option<&T> {
        if self.standing(now) != Standing::Waiting {
            return None;
        }
        self.standing = Standing::Running;
        Some(&self.content)
    }

    /// Gives it up. One that was confirmed goes on.
    pub fn discard(&mut self, now: Timestamp) {
        if self.standing(now) == Standing::Waiting {
            self.standing = Standing::Discarded;
        }
    }

    /// Ends what [`Self::confirm`] began.
    pub fn finish(&mut self) {
        if self.standing == Standing::Running {
            self.standing = Standing::Done;
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_700_000_000 + seconds).unwrap()
    }

    #[test]
    fn it_can_be_confirmed_for_ten_minutes_and_expires_without_doing_anything() {
        let mut late = Proposal::new((), at(0));
        assert_eq!(late.standing(at(599)), Standing::Waiting);
        assert_eq!(late.standing(at(600)), Standing::Expired);
        assert!(late.confirm(at(600)).is_none());
        // Once confirmed, the time that passes takes nothing back.
        let mut kept = Proposal::new((), at(0));
        assert!(kept.confirm(at(599)).is_some());
        assert_eq!(kept.standing(at(6_000)), Standing::Running);
        kept.finish();
        assert_eq!(kept.standing(at(6_000)), Standing::Done);
    }

    proptest! {
        /// Whatever the person presses, and however often, it is done at most once, and
        /// never after it was given up.
        #[test]
        fn it_is_done_at_most_once(presses in prop::collection::vec((0..3_u8, 0..200_i64), 0..12)) {
            let mut proposal = Proposal::new((), at(0));
            let (mut now, mut done, mut given_up) = (0, 0, false);
            for (press, wait) in presses {
                now += wait;
                match press {
                    0 => {
                        let taken = proposal.confirm(at(now)).is_some();
                        prop_assert!(!taken || (!given_up && now < 600));
                        done += u32::from(taken);
                    }
                    1 => {
                        proposal.discard(at(now));
                        given_up |= proposal.standing(at(now)) == Standing::Discarded;
                    }
                    _ => proposal.finish(),
                }
            }
            prop_assert!(done <= 1);
            prop_assert!(!(given_up && done > 0));
        }
    }
}
