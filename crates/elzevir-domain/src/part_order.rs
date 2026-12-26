// SPDX-License-Identifier: GPL-3.0-or-later
//! The order the parts of a host are listed in (docs/specs/catalog/parts-and-host.md, item
//! 20a).

use std::cmp::Ordering;

use crate::catalog::InstanceId;

/// The order of a host's parts. Koha: `ComponentSortField` with `ComponentSortOrder`; the
/// place is Elzevir's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PartOrder {
    /// By title, A to Z: Koha's default.
    #[default]
    Title,
    /// By title, Z to A.
    TitleDesc,
    /// By the place each part gives in its host, as people count: page 9 before page 10.
    Place,
    /// By the place, from the end: the last issue first.
    PlaceDesc,
    /// By the main contributor, A to Z.
    Author,
    /// By the main contributor, Z to A.
    AuthorDesc,
    /// By year of publication, newest first.
    Date,
    /// By year of publication, oldest first.
    DateAsc,
    /// By the shelf key of the first Item's call number.
    CallNumber,
    /// By the shelf key, from the end of the shelf.
    CallNumberDesc,
    /// By the oldest Item's acquisition date, oldest first.
    Acquired,
    /// By the newest Item's acquisition date, newest first.
    AcquiredDesc,
    /// The records catalogued or imported last first.
    Newest,
    /// The records catalogued or imported first come first.
    Oldest,
}

/// A part as the order sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderedPart {
    /// The part.
    pub part: InstanceId,
    /// Its title's filing key, which decides between equals.
    pub title: String,
    /// What the order compares, in a form that sorts as text; `None` when the part does not
    /// say it. Empty for the orders that need only the fields above.
    pub key: Option<String>,
}

impl PartOrder {
    /// Every order, as the choice lists them.
    pub const ALL: [Self; 14] = [
        Self::Title,
        Self::TitleDesc,
        Self::Place,
        Self::PlaceDesc,
        Self::Author,
        Self::AuthorDesc,
        Self::Date,
        Self::DateAsc,
        Self::CallNumber,
        Self::CallNumberDesc,
        Self::Acquired,
        Self::AcquiredDesc,
        Self::Newest,
        Self::Oldest,
    ];

    /// The name of the option.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::TitleDesc => "title-desc",
            Self::Place => "place",
            Self::PlaceDesc => "place-desc",
            Self::Author => "author",
            Self::AuthorDesc => "author-desc",
            Self::Date => "date",
            Self::DateAsc => "date-asc",
            Self::CallNumber => "call-number",
            Self::CallNumberDesc => "call-number-desc",
            Self::Acquired => "acquired",
            Self::AcquiredDesc => "acquired-desc",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
        }
    }

    /// The order named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|order| order.name() == name)
    }

    /// Whether the order reads its key from the end.
    const fn descends(self) -> bool {
        matches!(
            self,
            Self::TitleDesc
                | Self::PlaceDesc
                | Self::AuthorDesc
                | Self::Date
                | Self::CallNumberDesc
                | Self::AcquiredDesc
                | Self::Newest
        )
    }

    /// Puts `parts` in this order. A part without the key comes last either way, and equal
    /// parts follow their titles, then the order they were catalogued in.
    pub fn arrange(self, parts: &mut [OrderedPart]) {
        let turned = |order: Ordering| {
            if self.descends() {
                order.reverse()
            } else {
                order
            }
        };
        parts.sort_by(|a, b| {
            let own = match self {
                Self::Title | Self::TitleDesc => turned(a.title.cmp(&b.title)),
                Self::Newest | Self::Oldest => turned(a.part.0.cmp(&b.part.0)),
                _ => match (&a.key, &b.key) {
                    (Some(a), Some(b)) => turned(a.cmp(b)),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                },
            };
            own.then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.part.0.cmp(&b.part.0))
        });
    }
}

/// The longest number a place is compared by; a longer one is compared by its last digits
/// alone, which no volume, issue or page reaches.
const PLACE_DIGITS: usize = 20;

/// A place in a host in a form that sorts as people count: letters without case, each number
/// by its value, and whatever separates them as one space. `None` for a place without a
/// letter or a digit.
#[must_use]
pub fn place_key(place: &str) -> Option<String> {
    let mut key = String::with_capacity(place.len() + PLACE_DIGITS);
    let mut digits = String::new();
    let mut apart = false;
    let number = |key: &mut String, digits: &mut String| {
        if !digits.is_empty() {
            let value = digits.trim_start_matches('0');
            let from = value.len().saturating_sub(PLACE_DIGITS);
            let value = value.get(from..).unwrap_or(value);
            key.extend(std::iter::repeat_n(
                '0',
                PLACE_DIGITS.saturating_sub(value.chars().count()),
            ));
            key.push_str(value);
            digits.clear();
        }
    };
    for letter in place.chars() {
        if letter.is_alphanumeric() && apart {
            number(&mut key, &mut digits);
            if !key.is_empty() {
                key.push(' ');
            }
            apart = false;
        }
        if letter.is_ascii_digit() {
            digits.push(letter);
        } else if letter.is_alphanumeric() {
            number(&mut key, &mut digits);
            key.extend(letter.to_lowercase());
        } else {
            apart = true;
        }
    }
    number(&mut key, &mut digits);
    (!key.is_empty()).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: i64, title: &str, key: Option<&str>) -> OrderedPart {
        OrderedPart {
            part: InstanceId(id),
            title: title.to_owned(),
            key: key.map(str::to_owned),
        }
    }

    fn arranged(order: PartOrder, parts: &[OrderedPart]) -> Vec<i64> {
        let mut parts = parts.to_vec();
        order.arrange(&mut parts);
        parts.iter().map(|part| part.part.0).collect()
    }

    #[test]
    fn places_sort_as_people_count() {
        let places = [
            "",
            "p. 9",
            "p. 10-19",
            "p. 100",
            "v. 1, p. 3",
            "v. 1, p. 20",
            "V.2, p. 1",
            "v. 10",
        ];
        let keys: Vec<Option<String>> = places.iter().map(|place| place_key(place)).collect();
        assert_eq!(keys[0], None);
        for pair in keys[1..].windows(2) {
            assert!(pair[0] < pair[1], "{pair:?}");
        }
        assert_eq!(place_key("v.1,p.3"), place_key("V. 01 - P. 3"));
        assert_eq!(place_key(" ... "), None);
        // No number is too long to compare.
        assert!(place_key(&"9".repeat(500)).is_some());
    }

    #[test]
    fn a_part_that_does_not_say_comes_last_either_way() {
        let parts = [
            part(1, "c", Some("2")),
            part(2, "b", None),
            part(3, "a", None),
            part(4, "d", Some("1")),
            part(5, "a", Some("2")),
        ];
        assert_eq!(arranged(PartOrder::Place, &parts), [4, 5, 1, 3, 2]);
        assert_eq!(arranged(PartOrder::PlaceDesc, &parts), [5, 1, 4, 3, 2]);
        assert_eq!(arranged(PartOrder::Title, &parts), [3, 5, 2, 1, 4]);
        assert_eq!(arranged(PartOrder::TitleDesc, &parts), [4, 1, 2, 3, 5]);
        assert_eq!(arranged(PartOrder::Newest, &parts), [5, 4, 3, 2, 1]);
        assert_eq!(arranged(PartOrder::Oldest, &parts), [1, 2, 3, 4, 5]);
        for order in PartOrder::ALL {
            assert_eq!(PartOrder::from_name(order.name()), Some(order));
        }
    }
}
