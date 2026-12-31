// SPDX-License-Identifier: GPL-3.0-or-later
//! How far the catalog's index went, as each commit writes it
//! (docs/specs/catalog/search.md, items 8 and 11c).

use elzevir_app::search::SearchError;
use elzevir_domain::catalog::InstanceId;

/// The position of the index in the outbox, and the Instances it had to leave behind. Both
/// are in the commit itself, so they never disagree with its documents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reached {
    /// The last effect the index has.
    pub cursor: i64,
    /// The Instances whose last change could not be read.
    pub unread: Vec<InstanceId>,
}

impl Reached {
    /// As the commit keeps it: the cursor, and after it the numbers left behind. With none
    /// it is the cursor alone, as before there could be any.
    pub(crate) fn payload(&self) -> String {
        std::iter::once(self.cursor)
            .chain(self.unread.iter().map(|instance| instance.0))
            .map(|number| number.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// What [`Self::payload`] wrote.
    pub(crate) fn read(payload: &str) -> Result<Self, SearchError> {
        let mut numbers = payload.split(' ').map(|number| {
            number
                .parse()
                .map_err(|_| SearchError(format!("index cursor `{payload}` is not a number")))
        });
        Ok(Self {
            cursor: numbers.next().unwrap_or(Ok(0))?,
            unread: numbers
                .map(|number| number.map(InstanceId))
                .collect::<Result<_, _>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_reached_survives_the_commit() {
        for (reached, payload) in [
            (Reached::default(), "0"),
            (
                Reached {
                    cursor: 42,
                    unread: vec![InstanceId(7), InstanceId(9)],
                },
                "42 7 9",
            ),
        ] {
            assert_eq!(reached.payload(), payload);
            assert_eq!(Reached::read(payload).unwrap(), reached);
        }
        for damaged in ["", "x", "4 x", "4  5"] {
            assert!(Reached::read(damaged).is_err(), "{damaged:?}");
        }
    }
}
