// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a shelf book by book (docs/specs/catalog/inventory.md, section 6): which call
//! numbers a stretch of shelf holds, and whether the book just read stands after the one
//! read before it. Both use the one shelf order of [`crate::shelf_order`].

use crate::shelf_order::{Placement, ShelfMark, ShelfScheme};

/// A stretch of shelf, from a call number to another, in the order of one scheme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfRange {
    scheme: ShelfScheme,
    from: Option<Bound>,
    to: Option<Bound>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Bound {
    mark: ShelfMark,
    start: String,
}

impl Bound {
    fn of(call_number: &str, scheme: ShelfScheme) -> Option<Self> {
        ShelfMark::read(call_number, scheme).map(|mark| Self {
            start: letters(mark.text()),
            mark,
        })
    }

    /// Whether `text` starts like this bound: `869` starts `869.93 A848`. In the Library
    /// of Congress classification a number is whole, so `QA7` does not start `QA76`.
    fn starts(&self, text: &str, scheme: ShelfScheme) -> bool {
        letters(text).strip_prefix(&self.start).is_some_and(|rest| {
            scheme != ShelfScheme::LibraryOfCongress
                || !self.start.ends_with(|c: char| c.is_ascii_digit())
                || !rest.starts_with(|c: char| c.is_ascii_digit())
        })
    }
}

/// The text compared by [`Bound::starts`]: capitals, without spaces.
fn letters(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_uppercase()
}

/// Whether `a` stands at or before `b`. Two call numbers compare only when both read by
/// the scheme: the place of any other is not certain.
fn at_or_before(a: &ShelfMark, b: &ShelfMark) -> bool {
    a.placement() == Placement::ByScheme && b.placement() == Placement::ByScheme && a <= b
}

impl ShelfRange {
    /// The stretch from `from` to `to`; a blank end is open.
    #[must_use]
    pub fn of(from: Option<&str>, to: Option<&str>, scheme: ShelfScheme) -> Self {
        let bound = |text: Option<&str>| text.and_then(|text| Bound::of(text, scheme));
        Self {
            scheme,
            from: bound(from),
            to: bound(to),
        }
    }

    /// Whether the last call number stands before the first one, so that no book is in it.
    #[must_use]
    pub fn is_backwards(&self) -> bool {
        match (&self.from, &self.to) {
            (Some(from), Some(to)) => {
                at_or_before(&to.mark, &from.mark)
                    && to.mark != from.mark
                    && !to.starts(from.mark.text(), self.scheme)
            }
            _ => false,
        }
    }

    /// Whether a book with `call_number` belongs to the stretch. Everything that starts
    /// like an end belongs to it, so `869` to `869` takes in `869.93`; with only the first
    /// call number, the stretch is what starts like it. A book without a call number, or
    /// with one that does not read by the scheme, belongs only to a stretch with no ends
    /// or, the second, to one whose end it starts like.
    ///
    /// Koha: `tools/inventory.pl` (`maxlocation` is `minlocation` and `Z`).
    #[must_use]
    pub fn holds(&self, call_number: Option<&str>) -> bool {
        if self.from.is_none() && self.to.is_none() {
            return true;
        }
        let Some(mark) = call_number.and_then(|text| ShelfMark::read(text, self.scheme)) else {
            return false;
        };
        let starts = |bound: &Option<Bound>| {
            bound
                .as_ref()
                .is_some_and(|bound| bound.starts(mark.text(), self.scheme))
        };
        if starts(&self.from) || starts(&self.to) {
            return true;
        }
        match (&self.from, &self.to) {
            (Some(from), Some(to)) => {
                at_or_before(&from.mark, &mark) && at_or_before(&mark, &to.mark)
            }
            (None, Some(to)) => at_or_before(&mark, &to.mark),
            _ => false,
        }
    }
}

/// Whether the book with `call_number`, read right after the one with `before`, stands
/// where it should not. `false` when either place is not certain.
///
/// Koha: `tools/inventory.pl` (`out_of_order`), which compares each book with both its
/// neighbours once every reading is made.
#[must_use]
pub fn out_of_order(before: &str, call_number: &str, scheme: ShelfScheme) -> bool {
    match (
        ShelfMark::read(before, scheme),
        ShelfMark::read(call_number, scheme),
    ) {
        (Some(before), Some(mark)) => mark != before && at_or_before(&mark, &before),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn dewey(from: &str, to: &str) -> ShelfRange {
        let end = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        ShelfRange::of(end(from).as_deref(), end(to).as_deref(), ShelfScheme::Dewey)
    }

    #[test]
    fn a_stretch_takes_in_what_starts_like_its_ends() {
        let only_first = dewey("869", "");
        assert!(only_first.holds(Some("869 A848")));
        assert!(only_first.holds(Some("869.93 A848d")));
        assert!(!only_first.holds(Some("870 A1")));
        assert!(!only_first.holds(Some("REF 869 A1")));
        let both = dewey("860", "869");
        for inside in ["860 B1", "863.4 C2", "869.93 A848d"] {
            assert!(both.holds(Some(inside)), "{inside}");
        }
        assert!(!both.holds(Some("859.9 A1")));
        assert!(!both.holds(Some("870 A1")));
        let until = dewey("", "100");
        assert!(until.holds(Some("028 A1")));
        assert!(!until.holds(Some("101 A1")));
    }

    #[test]
    fn a_book_without_a_certain_place_is_only_in_an_open_stretch() {
        assert!(dewey("", "").holds(None));
        assert!(dewey("", "").holds(Some("  ")));
        assert!(!dewey("869", "").holds(None));
        // `82-31` does not read as Dewey.
        assert!(!dewey("800", "899").holds(Some("82-31 A1")));
        assert!(dewey("82", "").holds(Some("82-31 A1")));
    }

    #[test]
    fn whole_numbers_and_udc_signs_follow_their_scheme() {
        let lcc = ShelfRange::of(Some("QA7"), None, ShelfScheme::LibraryOfCongress);
        assert!(lcc.holds(Some("QA7 .B5")));
        assert!(!lcc.holds(Some("QA76 .B5")));
        let udc = ShelfRange::of(Some("821.1"), Some("821.134.3"), ShelfScheme::Udc);
        assert!(udc.holds(Some("821.134.3(81)-31 A848d")));
        assert!(udc.holds(Some("821.111 S1")));
        assert!(!udc.holds(Some("821.2 A1")));
    }

    #[test]
    fn a_stretch_that_ends_before_it_starts_is_backwards() {
        assert!(dewey("869", "860").is_backwards());
        assert!(!dewey("860", "869").is_backwards());
        assert!(!dewey("869", "869").is_backwards());
        assert!(!dewey("869.9", "869").is_backwards());
        assert!(!dewey("869", "").is_backwards());
    }

    #[test]
    fn a_book_is_out_of_order_only_when_both_places_are_certain() {
        let dewey = ShelfScheme::Dewey;
        assert!(out_of_order("869.3 A9", "869.1 B1", dewey));
        assert!(!out_of_order("869.1 B1", "869.3 A9", dewey));
        assert!(!out_of_order("869.1 B1", "869.1 B1", dewey));
        assert!(!out_of_order("869.3 A9", "82-31 A1", dewey));
        assert!(!out_of_order("869.3 A9", "", dewey));
        assert!(!out_of_order("B", "A", ShelfScheme::Other));
    }

    proptest! {
        #[test]
        fn a_shelf_in_order_has_nothing_out_of_order(
            mut numbers in proptest::collection::vec(0_u16..1000, 1..20)
        ) {
            numbers.sort_unstable();
            let shelf: Vec<String> = numbers.iter().map(|n| format!("{n:03} A1")).collect();
            for pair in shelf.windows(2) {
                if let [before, after] = pair {
                    prop_assert!(!out_of_order(before, after, ShelfScheme::Dewey));
                }
            }
        }
    }
}
