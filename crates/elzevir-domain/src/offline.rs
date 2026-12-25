// SPDX-License-Identifier: GPL-3.0-or-later
//! What was done at a desk while the server was out, line by line, and what makes two lines
//! the same one (docs/specs/circulation/offline.md, items 1 to 5).

use std::collections::HashMap;

use jiff::civil::DateTime;

use crate::catalog::{BranchId, Money};

/// What a person did at the desk. Cards and barcodes are as they were read: whether the
/// library has them is asked only when the line is applied.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum OfflineAct {
    /// The patron took the Item (Koha: `issue`).
    Checkout {
        /// The patron's card number.
        card: String,
        /// The Item's barcode.
        barcode: String,
    },
    /// The Item came back (Koha: `return`).
    Return {
        /// The Item's barcode.
        barcode: String,
    },
    /// The patron paid (Koha: `payment`).
    Payment {
        /// The patron's card number.
        card: String,
        /// How much, always more than zero.
        amount: Money,
    },
}

/// One line of a file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OfflineLine {
    /// When it happened, by the clock of the machine that wrote it, to the second.
    pub at: DateTime,
    /// What happened.
    pub act: OfflineAct,
}

/// What makes a line the same line in every file that has it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LineIdentity {
    /// Where it happened.
    pub branch: BranchId,
    /// When and what.
    pub line: OfflineLine,
    /// Which one it is among the lines of the file equal in all of that, from 1.
    pub occurrence: u32,
}

impl LineIdentity {
    /// Whether the file already had an equal line. It may be the same act written twice (a
    /// file joined to a copy of itself) or two acts in the same second, and only a person
    /// can tell.
    #[must_use]
    pub const fn is_repeat(&self) -> bool {
        self.occurrence > 1
    }
}

/// The lines of one file, each with its identity, in the order they are applied: by time,
/// and as the file has them within the same second.
#[must_use]
pub fn identified(branch: BranchId, lines: Vec<OfflineLine>) -> Vec<LineIdentity> {
    let mut seen: HashMap<OfflineLine, u32> = HashMap::new();
    let mut lines: Vec<_> = lines
        .into_iter()
        .map(|line| {
            let occurrence = seen.entry(line.clone()).or_default();
            *occurrence = occurrence.saturating_add(1);
            LineIdentity {
                branch,
                occurrence: *occurrence,
                line,
            }
        })
        .collect();
    lines.sort_by_key(|identity| identity.line.at);
    lines
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;

    const DESK: BranchId = BranchId(1);

    fn checkout(minute: i8, card: &str, barcode: &str) -> OfflineLine {
        OfflineLine {
            at: date(2026, 12, 7).at(10, minute, 0, 0),
            act: OfflineAct::Checkout {
                card: card.to_owned(),
                barcode: barcode.to_owned(),
            },
        }
    }

    fn payment(minute: i8, cents: i64) -> OfflineLine {
        OfflineLine {
            at: date(2026, 12, 7).at(10, minute, 0, 0),
            act: OfflineAct::Payment {
                card: "A".to_owned(),
                amount: Money(cents),
            },
        }
    }

    #[test]
    fn lines_go_by_time_and_then_as_the_file_has_them() {
        let lines = vec![
            checkout(30, "A", "1"),
            checkout(10, "B", "2"),
            checkout(30, "A", "0"),
        ];
        let order: Vec<_> = identified(DESK, lines.clone())
            .into_iter()
            .map(|identity| identity.line)
            .collect();
        let [late, early, also_late] = <[_; 3]>::try_from(lines).unwrap();
        assert_eq!(order, [early, late, also_late]);
    }

    #[test]
    fn equal_lines_of_one_file_are_told_apart() {
        let lines = identified(
            DESK,
            vec![payment(5, 300), payment(5, 300), payment(5, 301)],
        );
        let repeats: Vec<_> = lines.iter().map(LineIdentity::is_repeat).collect();
        assert_eq!(repeats, [false, true, false]);
    }

    #[test]
    fn the_same_line_at_another_branch_is_another_line() {
        let lines = vec![payment(5, 300)];
        assert_ne!(
            identified(DESK, lines.clone()),
            identified(BranchId(2), lines)
        );
    }

    fn any_line() -> impl Strategy<Value = OfflineLine> {
        // Few values, so that equal lines are common.
        let (card, barcode) = (0..3_u8, 0..3_u8);
        (0..4_i8, 0..3_u8, card, barcode).prop_map(|(minute, act, card, barcode)| OfflineLine {
            at: date(2026, 12, 7).at(10, minute, 0, 0),
            act: match act {
                0 => OfflineAct::Checkout {
                    card: card.to_string(),
                    barcode: barcode.to_string(),
                },
                1 => OfflineAct::Return {
                    barcode: barcode.to_string(),
                },
                _ => OfflineAct::Payment {
                    card: card.to_string(),
                    amount: Money(100 * i64::from(barcode + 1)),
                },
            },
        })
    }

    /// What a library keeps after receiving these files, one after the other.
    fn received(files: &[Vec<OfflineLine>]) -> HashSet<LineIdentity> {
        files
            .iter()
            .flat_map(|file| identified(DESK, file.clone()))
            .collect()
    }

    fn applied_alone(kept: &HashSet<LineIdentity>) -> HashSet<&OfflineLine> {
        kept.iter()
            .filter(|identity| !identity.is_repeat())
            .map(|identity| &identity.line)
            .collect()
    }

    proptest! {
        /// Sent any number of times, whole or cut in two at any line, a file is received once.
        #[test]
        fn a_file_is_received_once(
            file in prop::collection::vec(any_line(), 0..40),
            cut in any::<prop::sample::Index>(),
            times in 1..4_usize,
        ) {
            let once = received(std::slice::from_ref(&file));
            prop_assert_eq!(once.len(), file.len());
            let (head, tail) = file.split_at(cut.index(file.len() + 1));
            let mut sent = vec![head.to_vec(), tail.to_vec()];
            sent.extend(vec![file.clone(); times]);
            prop_assert_eq!(received(&sent), once);
        }

        /// Joined to another file, or to a copy of itself, a file brings no line that is
        /// applied without a person besides those of the two files.
        #[test]
        fn joining_files_repeats_nothing(
            one in prop::collection::vec(any_line(), 0..30),
            other in prop::collection::vec(any_line(), 0..30),
        ) {
            let apart = received(&[one.clone(), other.clone()]);
            let joined = [one.clone(), other, one].concat();
            let together = received(&[joined]);
            prop_assert!(together.is_superset(&apart));
            prop_assert_eq!(applied_alone(&together), applied_alone(&apart));
        }
    }
}
