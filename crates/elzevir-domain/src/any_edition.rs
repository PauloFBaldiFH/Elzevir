// SPDX-License-Identifier: GPL-3.0-or-later
//! Holding any edition of a Work: one request with a hold in the queue of each edition that
//! serves (docs/specs/circulation/any-edition.md,
//! docs/adr/0034-holding-any-edition-of-a-work.md).

use std::cmp::Reverse;

use crate::catalog::InstanceId;
use crate::hold::HoldRefusal;

/// An edition of the Work, as the request looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edition {
    /// The Instance.
    pub instance: InstanceId,
    /// Whether the patron sees it in the OPAC.
    pub seen: bool,
    /// Whether it is a serial.
    pub serial: bool,
    /// Whether it, or one of its Items, is a volume or another part of the whole.
    pub in_parts: bool,
    /// Whether this patron may hold one of its Items, by the rules of an ordinary hold.
    pub holdable: Result<(), HoldRefusal>,
}

/// The editions a request holds, and those it leaves out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editions {
    /// Those that serve, at least two, in the order given.
    pub serving: Vec<InstanceId>,
    /// Those the patron sees and may not hold, each with why.
    pub left_out: Vec<(InstanceId, HoldRefusal)>,
}

/// Why "any edition" is not offered for a Work, or refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AnyEditionRefusal {
    /// The library does not take these requests.
    #[error("the library takes no request for any edition")]
    Off,
    /// An edition is a serial: each issue is a different thing to read.
    #[error("the Work is a serial")]
    Serial,
    /// An edition comes in volumes: any of them would not do.
    #[error("an edition of the Work comes in volumes")]
    InParts,
    /// Fewer than two editions serve; one alone is an ordinary hold.
    #[error("only {serving} edition of the Work serves")]
    TooFew {
        /// How many serve.
        serving: usize,
        /// Why the last of the others does not, if any is left out.
        refusal: Option<HoldRefusal>,
    },
}

/// The editions of a Work that serve a patron who wants any of them (item 2).
///
/// An edition the patron does not see is not mentioned: the OPAC does not say it exists.
///
/// # Errors
///
/// [`AnyEditionRefusal`] when the Work is a serial or comes in volumes, and when fewer than
/// two editions serve.
pub fn editions_that_serve(editions: &[Edition]) -> Result<Editions, AnyEditionRefusal> {
    let seen = || editions.iter().filter(|edition| edition.seen);
    if seen().any(|edition| edition.serial) {
        return Err(AnyEditionRefusal::Serial);
    }
    if seen().any(|edition| edition.in_parts) {
        return Err(AnyEditionRefusal::InParts);
    }
    let mut found = Editions {
        serving: Vec::new(),
        left_out: Vec::new(),
    };
    for edition in seen() {
        match edition.holdable {
            Ok(()) => found.serving.push(edition.instance),
            Err(refusal) => found.left_out.push((edition.instance, refusal)),
        }
    }
    if found.serving.len() < 2 {
        return Err(AnyEditionRefusal::TooFew {
            serving: found.serving.len(),
            refusal: found.left_out.last().map(|(_, refusal)| *refusal),
        });
    }
    Ok(found)
}

/// An edition of a request with an Item on the shelf that can be pulled for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// The Instance.
    pub instance: InstanceId,
    /// The place of the request's hold in the queue of that edition.
    pub position: u32,
    /// The year of the edition, when known.
    pub year: Option<i16>,
}

/// The one edition on which the list of holds to pull shows a request (item 9): the one with
/// fewest people ahead, then the most recent, then the one cataloged last.
#[must_use]
pub fn edition_to_pull(candidates: &[Candidate]) -> Option<InstanceId> {
    candidates
        .iter()
        .min_by_key(|edition| {
            (
                edition.position,
                Reverse(edition.year),
                Reverse(edition.instance),
            )
        })
        .map(|edition| edition.instance)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edition(id: i64) -> Edition {
        Edition {
            instance: InstanceId(id),
            seen: true,
            serial: false,
            in_parts: false,
            holdable: Ok(()),
        }
    }

    #[test]
    fn every_edition_the_patron_may_hold_serves_and_the_others_say_why() {
        let refused = Edition {
            holdable: Err(HoldRefusal::OutOfCirculation),
            ..edition(2)
        };
        let hidden = Edition {
            seen: false,
            serial: true,
            in_parts: true,
            ..edition(4)
        };
        assert_eq!(
            editions_that_serve(&[edition(1), refused, edition(3), hidden]),
            Ok(Editions {
                serving: vec![InstanceId(1), InstanceId(3)],
                left_out: vec![(InstanceId(2), HoldRefusal::OutOfCirculation)],
            })
        );
    }

    #[test]
    fn a_serial_and_a_work_in_volumes_are_never_offered() {
        let serial = Edition {
            serial: true,
            ..edition(3)
        };
        let volumes = Edition {
            in_parts: true,
            holdable: Err(HoldRefusal::OutOfCirculation),
            ..edition(3)
        };
        assert_eq!(
            editions_that_serve(&[edition(1), edition(2), serial]),
            Err(AnyEditionRefusal::Serial)
        );
        assert_eq!(
            editions_that_serve(&[edition(1), edition(2), volumes]),
            Err(AnyEditionRefusal::InParts)
        );
    }

    #[test]
    fn one_edition_alone_is_an_ordinary_hold() {
        let refused = Edition {
            holdable: Err(HoldRefusal::OnShelf),
            ..edition(2)
        };
        assert_eq!(
            editions_that_serve(&[edition(1), refused]),
            Err(AnyEditionRefusal::TooFew {
                serving: 1,
                refusal: Some(HoldRefusal::OnShelf)
            })
        );
        assert_eq!(
            editions_that_serve(&[]),
            Err(AnyEditionRefusal::TooFew {
                serving: 0,
                refusal: None
            })
        );
    }

    #[test]
    fn a_request_is_pulled_where_fewest_people_wait_then_from_the_newest_edition() {
        let candidate = |id, position, year| Candidate {
            instance: InstanceId(id),
            position,
            year,
        };
        let pulled = |candidates: &[Candidate]| edition_to_pull(candidates).map(|id| id.0);
        let old = candidate(1, 1, Some(1985));
        assert_eq!(pulled(&[candidate(2, 2, Some(2019)), old]), Some(1));
        assert_eq!(pulled(&[old, candidate(2, 1, Some(2019))]), Some(2));
        assert_eq!(pulled(&[candidate(2, 1, None), old]), Some(1));
        assert_eq!(pulled(&[old, candidate(2, 1, Some(1985))]), Some(2));
        assert_eq!(pulled(&[]), None);
    }
}
