// SPDX-License-Identifier: GPL-3.0-or-later
//! Which bin of the sorter a returned Item falls in
//! (docs/specs/circulation/sip2.md, items 49 to 52).

use serde::{Deserialize, Serialize};

use crate::catalog::{BranchId, CollectionId, PolicyId, SublocationId};

/// The longest name of a bin, in characters.
pub const MAX_BIN_NAME: usize = 20;
/// The most digits on each side of the point of a class number.
const MAX_DIGITS: usize = 30;

/// A test of what the Item has: it is `value`, or it has another one. An Item that has none
/// meets neither, as in Koha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Test<T> {
    /// Whether the Item has `value`; `false` when it has another one.
    pub is: bool,
    /// What is looked for.
    pub value: T,
}

impl<T> Test<T> {
    /// Whether an Item that has all of `had` meets the test.
    fn meets(&self, had: &[T]) -> bool
    where
        T: PartialEq,
    {
        !had.is_empty() && had.contains(&self.value) == self.is
    }
}

/// The number a call number starts with, compared as a number: `339.6` is `339.60`, and
/// `1000` comes after `999`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ClassNumber {
    /// How many digits the whole part has, so that longer ones come after.
    length: usize,
    /// The whole part, without zeros in front.
    whole: String,
    /// What follows the point, without zeros at the end.
    fraction: String,
}

/// The text is not a class number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a number")]
pub struct NotANumber;

impl ClassNumber {
    /// The number `call_number` starts with: `339.6 A1` has `339.6`, and `R 869` has none.
    #[must_use]
    pub fn of(call_number: &str) -> Option<Self> {
        Self::split(call_number.trim_start()).map(|(number, _)| number)
    }

    /// Reads a number typed by a person, with a point or a comma.
    ///
    /// # Errors
    ///
    /// Something else is in the text.
    pub fn parse(typed: &str) -> Result<Self, NotANumber> {
        let typed = typed.trim().replace(',', ".");
        match Self::split(&typed) {
            Some((number, "")) => Ok(number),
            _ => Err(NotANumber),
        }
    }

    fn split(text: &str) -> Option<(Self, &str)> {
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let (whole, rest) = text.split_at_checked(digits(text))?;
        let (fraction, rest) = match rest.strip_prefix('.') {
            Some(after) if digits(after) > 0 => after.split_at_checked(digits(after))?,
            _ => ("", rest),
        };
        if whole.is_empty() || whole.len() > MAX_DIGITS || fraction.len() > MAX_DIGITS {
            return None;
        }
        let whole = whole.trim_start_matches('0');
        let number = Self {
            length: whole.len(),
            whole: whole.to_owned(),
            fraction: fraction.trim_end_matches('0').to_owned(),
        };
        Some((number, rest))
    }
}

impl std::fmt::Display for ClassNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.whole.is_empty() {
            "0"
        } else {
            &self.whole
        })?;
        if !self.fraction.is_empty() {
            write!(f, ".{}", self.fraction)?;
        }
        Ok(())
    }
}

impl TryFrom<String> for ClassNumber {
    type Error = NotANumber;

    fn try_from(text: String) -> Result<Self, NotANumber> {
        Self::parse(&text)
    }
}

impl From<ClassNumber> for String {
    fn from(number: ClassNumber) -> Self {
        number.to_string()
    }
}

/// An end of a range of class numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassEnd {
    /// The number.
    pub number: ClassNumber,
    /// Whether the range has the number itself.
    pub included: bool,
}

/// What an Item must have to fall in a bin: everything that is said, and at least one thing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortTests {
    /// Its circulation policy (Koha: `itype`).
    pub policy: Option<Test<PolicyId>>,
    /// Its collection, or the one with the same name in another branch (Koha: `ccode`).
    pub collection: Option<Test<CollectionId>>,
    /// Its own location, or the one with the same name in another branch (Koha: `location`).
    pub location: Option<Test<SublocationId>>,
    /// Its home branch (Koha: `homebranch`).
    pub home: Option<Test<BranchId>>,
    /// The lowest class number (Koha: `itemcallnumber` with `>=` or `>`).
    pub from: Option<ClassEnd>,
    /// The highest class number (Koha: `itemcallnumber` with `<=` or `<`).
    pub to: Option<ClassEnd>,
}

impl SortTests {
    /// Whether nothing is said, which no Item meets.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether no number is in the range of class numbers.
    #[must_use]
    pub fn has_empty_range(&self) -> bool {
        match (&self.from, &self.to) {
            (Some(from), Some(to)) => {
                from.number > to.number
                    || from.number == to.number && !(from.included && to.included)
            }
            _ => false,
        }
    }

    /// Whether `item` meets everything that is said.
    #[must_use]
    pub fn meets(&self, item: &SortedItem) -> bool {
        let after = |end: &ClassEnd| {
            item.class
                .as_ref()
                .is_some_and(|class| *class > end.number || end.included && *class == end.number)
        };
        let before = |end: &ClassEnd| {
            item.class
                .as_ref()
                .is_some_and(|class| *class < end.number || end.included && *class == end.number)
        };
        !self.is_empty()
            && self
                .policy
                .is_none_or(|test| test.meets(item.policy.as_slice()))
            && self
                .collection
                .is_none_or(|test| test.meets(&item.collections))
            && self.location.is_none_or(|test| test.meets(&item.locations))
            && self.home.is_none_or(|test| test.meets(&[item.home]))
            && self.from.as_ref().is_none_or(after)
            && self.to.as_ref().is_none_or(before)
    }
}

/// A returned Item, as the rules see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortedItem {
    /// Its circulation policy.
    pub policy: Option<PolicyId>,
    /// The collections with the name of its own, in any branch.
    pub collections: Vec<CollectionId>,
    /// The locations with the name of its own, in any branch.
    pub locations: Vec<SublocationId>,
    /// Its home branch.
    pub home: BranchId,
    /// The number its call number starts with.
    pub class: Option<ClassNumber>,
}

/// The bin of `item`: that of the first of `rules` it meets.
///
/// Koha: `C4::SIP::ILS::Transaction::Checkin::_get_sort_bin`.
#[must_use]
pub fn bin_of<'a>(rules: &'a [(String, SortTests)], item: &SortedItem) -> Option<&'a str> {
    rules
        .iter()
        .find(|(_, tests)| tests.meets(item))
        .map(|(bin, _)| bin.as_str())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn number(text: &str) -> ClassNumber {
        ClassNumber::parse(text).unwrap()
    }

    fn item() -> SortedItem {
        SortedItem {
            policy: Some(PolicyId(1)),
            collections: vec![CollectionId(2), CollectionId(3)],
            locations: Vec::new(),
            home: BranchId(4),
            class: ClassNumber::of("339.6 A1"),
        }
    }

    const fn test<T>(is: bool, value: T) -> Test<T> {
        Test { is, value }
    }

    #[test]
    fn the_number_is_what_the_call_number_starts_with() {
        for (call_number, read) in [
            ("339.6 A1", Some("339.6")),
            ("  028.5M", Some("28.5")),
            ("340 M123", Some("340")),
            ("869.0(81)", Some("869")),
            ("339.", Some("339")),
            ("000", Some("0")),
            ("R 869", None),
            ("", None),
            (".5", None),
            ("é1", None),
        ] {
            let ours = ClassNumber::of(call_number).map(|number| number.to_string());
            assert_eq!(ours.as_deref(), read, "{call_number}");
        }
        assert_eq!(ClassNumber::of(&"9".repeat(31)), None);
        assert_eq!(number(" 339,60 "), number("339.6"));
        for typed in ["", "abc", "339.6 A", "1.2.3", "-1"] {
            assert_eq!(ClassNumber::parse(typed), Err(NotANumber), "{typed}");
        }
        let kept = serde_json::to_string(&number("339.6")).unwrap();
        assert_eq!(kept, "\"339.6\"");
        assert_eq!(
            serde_json::from_str::<ClassNumber>(&kept).unwrap(),
            number("339.6")
        );
    }

    #[test]
    fn an_item_meets_everything_that_is_said() {
        let meets = |tests: SortTests| tests.meets(&item());
        assert!(!meets(SortTests::default()));
        assert!(meets(SortTests {
            policy: Some(test(true, PolicyId(1))),
            collection: Some(test(true, CollectionId(3))),
            home: Some(test(false, BranchId(5))),
            ..SortTests::default()
        }));
        assert!(!meets(SortTests {
            policy: Some(test(true, PolicyId(1))),
            collection: Some(test(false, CollectionId(3))),
            ..SortTests::default()
        }));
        // It has no location: it meets neither.
        for is in [true, false] {
            assert!(!meets(SortTests {
                location: Some(test(is, SublocationId(9))),
                ..SortTests::default()
            }));
        }
    }

    #[test]
    fn a_range_has_its_ends_when_it_says_so() {
        let end = |text: &str, included| {
            Some(ClassEnd {
                number: number(text),
                included,
            })
        };
        let range = |from, to| SortTests {
            from,
            to,
            ..SortTests::default()
        };
        assert!(range(end("339.6", true), end("340", false)).meets(&item()));
        assert!(range(None, end("339.6", true)).meets(&item()));
        assert!(!range(None, end("339.6", false)).meets(&item()));
        assert!(!range(end("339.6", false), None).meets(&item()));
        let mut unclassed = item();
        unclassed.class = ClassNumber::of("R 869");
        assert!(!range(None, end("999", true)).meets(&unclassed));
        assert!(range(end("2", true), end("1", true)).has_empty_range());
        assert!(range(end("1", true), end("1", false)).has_empty_range());
        assert!(!range(end("1", true), end("1", true)).has_empty_range());
    }

    #[test]
    fn the_first_rule_met_gives_the_bin() {
        let rule = |bin: &str, policy| {
            let tests = SortTests {
                policy: Some(test(true, PolicyId(policy))),
                ..SortTests::default()
            };
            (bin.to_owned(), tests)
        };
        let rules = [rule("1", 7), rule("2", 1), rule("3", 1)];
        assert_eq!(bin_of(&rules, &item()), Some("2"));
        assert_eq!(bin_of(&rules[..1], &item()), None);
    }

    proptest! {
        #[test]
        fn class_numbers_compare_as_numbers(a in 0_u32..100_000, b in 0_u32..100_000) {
            let written = |value: u32| number(&format!("{}.{:02}", value / 100, value % 100));
            prop_assert_eq!(written(a).cmp(&written(b)), a.cmp(&b));
            prop_assert_eq!(number(&written(a).to_string()), written(a));
        }
    }
}
