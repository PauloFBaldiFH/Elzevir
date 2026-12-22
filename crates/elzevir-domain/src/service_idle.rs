// SPDX-License-Identifier: GPL-3.0-or-later
//! How long a service in progress at the desk lasts without activity
//! (docs/specs/operations/policy-choices.md, item 32).

/// The times the library chooses from. A closed list, because the value guards patron data
/// left on an unattended screen: zero or a whole day would defeat it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceIdle {
    /// Five minutes.
    Minutes5,
    /// Ten minutes.
    Minutes10,
    /// A quarter of an hour, Elzevir's default.
    Minutes15,
    /// Half an hour.
    Minutes30,
    /// One hour.
    Minutes60,
}

impl ServiceIdle {
    /// The name the choice is stored under and the registry declares.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Minutes5 => "minutes_5",
            Self::Minutes10 => "minutes_10",
            Self::Minutes15 => "minutes_15",
            Self::Minutes30 => "minutes_30",
            Self::Minutes60 => "minutes_60",
        }
    }

    /// The time named `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"minutes_5" => Some(Self::Minutes5),
            b"minutes_10" => Some(Self::Minutes10),
            b"minutes_15" => Some(Self::Minutes15),
            b"minutes_30" => Some(Self::Minutes30),
            b"minutes_60" => Some(Self::Minutes60),
            _ => None,
        }
    }

    /// The time in minutes.
    #[must_use]
    pub const fn minutes(self) -> u64 {
        match self {
            Self::Minutes5 => 5,
            Self::Minutes10 => 10,
            Self::Minutes15 => 15,
            Self::Minutes30 => 30,
            Self::Minutes60 => 60,
        }
    }
}

#[cfg(test)]
mod tests {
    use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};

    use super::ServiceIdle;

    #[test]
    fn every_name_of_the_registry_is_a_time_and_comes_back() {
        let ChoiceType::Options { values, .. } = ChoiceKey::ServiceIdle.info().value else {
            panic!("the choice is a list");
        };
        for name in values {
            let idle = ServiceIdle::from_name(name).unwrap();
            assert_eq!(idle.name(), *name);
            assert_eq!(*name, format!("minutes_{}", idle.minutes()));
        }
        assert_eq!(ServiceIdle::from_name("minutes_0"), None);
    }
}
