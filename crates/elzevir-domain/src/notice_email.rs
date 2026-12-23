// SPDX-License-Identifier: GPL-3.0-or-later
//! Which of a patron's two e-mail addresses the notices go to
//! (docs/specs/circulation/patrons.md, items 76 and 77).

/// The library's choice (Koha: `EmailFieldPrimary`, `EmailFieldPrecedence` and
/// `EmailFieldSelection`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NoticeEmail {
    /// The first address, or the second when there is no first.
    #[default]
    FirstThenSecond,
    /// The second address, or the first when there is no second.
    SecondThenFirst,
    /// The first address only.
    First,
    /// The second address only.
    Second,
    /// Both, in one message.
    Both,
}

impl NoticeEmail {
    /// Every value, in the order the choice lists them.
    pub const ALL: [Self; 5] = [
        Self::FirstThenSecond,
        Self::SecondThenFirst,
        Self::First,
        Self::Second,
        Self::Both,
    ];

    /// The value's name in the choice registry and in the institution row.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FirstThenSecond => "first_then_second",
            Self::SecondThenFirst => "second_then_first",
            Self::First => "first",
            Self::Second => "second",
            Self::Both => "both",
        }
    }

    /// The value named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.name() == name)
    }

    /// The value in force when the institution row holds `name`: a library that saved none
    /// has the first of the two.
    #[must_use]
    pub fn saved(name: Option<&str>) -> Self {
        name.and_then(Self::from_name).unwrap_or_default()
    }

    /// The address a notice goes to, from the patron's `first` and `second`: `None` when the
    /// choice finds none, and two joined by a comma when it is both.
    ///
    /// Koha: `Koha::Patron::notice_email_address` and `first_valid_email_address`.
    #[must_use]
    pub fn pick(self, first: Option<&str>, second: Option<&str>) -> Option<String> {
        let given = |address: Option<&str>| {
            address
                .map(str::trim)
                .filter(|address| !address.is_empty())
                .map(str::to_owned)
        };
        let (first, second) = (given(first), given(second));
        match self {
            Self::FirstThenSecond => first.or(second),
            Self::SecondThenFirst => second.or(first),
            Self::First => first,
            Self::Second => second,
            Self::Both => match (first, second) {
                (Some(first), Some(second)) => Some(format!("{first}, {second}")),
                (first, second) => first.or(second),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NoticeEmail::{Both, First, FirstThenSecond, Second, SecondThenFirst};

    const HOME: Option<&str> = Some("ana@home.example");
    const WORK: Option<&str> = Some("ana@work.example");

    #[test]
    fn each_value_picks_as_koha_does() {
        for (choice, both, only_first, only_second) in [
            (FirstThenSecond, HOME, HOME, WORK),
            (SecondThenFirst, WORK, HOME, WORK),
            (First, HOME, HOME, None),
            (Second, WORK, None, WORK),
            (Both, Some("ana@home.example, ana@work.example"), HOME, WORK),
        ] {
            assert_eq!(choice.pick(HOME, WORK).as_deref(), both, "{choice:?}");
            assert_eq!(choice.pick(HOME, None).as_deref(), only_first, "{choice:?}");
            assert_eq!(
                choice.pick(None, WORK).as_deref(),
                only_second,
                "{choice:?}"
            );
            assert_eq!(choice.pick(None, Some("  ")), None, "{choice:?}");
        }
    }

    #[test]
    fn the_names_come_back() {
        for value in NoticeEmail::ALL {
            assert_eq!(NoticeEmail::from_name(value.name()), Some(value));
        }
        assert_eq!(NoticeEmail::from_name("MULTI"), None);
    }
}
