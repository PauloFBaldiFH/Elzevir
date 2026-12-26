// SPDX-License-Identifier: GPL-3.0-or-later
//! What counts as a patron using the library, for the day the record says they were last
//! active (docs/specs/circulation/lgpd.md, items 61 to 65).

use serde::{Deserialize, Serialize};

/// Something that shows a patron is using the library (Koha: an activity of
/// `TrackLastPatronActivityTriggers`). Koha's `article`, a request for an article, is left
/// out: Elzevir has no such requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Activity {
    /// The enrolment (`creation`).
    Creation,
    /// A sign-in to the account on the OPAC (`login`).
    Login,
    /// The card read at a self-check machine or another SIP2 terminal (`connection`).
    Connection,
    /// A checkout (`check_out`).
    CheckOut,
    /// A renewal, also the automatic one (`renewal`).
    Renewal,
    /// A check-in (`check_in`).
    CheckIn,
    /// A hold placed (`hold`).
    Hold,
    /// A sign-in through the API (`api_verify`).
    ApiVerify,
}

impl Activity {
    /// Every activity, in the order of the choice.
    pub const ALL: [Self; 8] = [
        Self::Creation,
        Self::Login,
        Self::Connection,
        Self::CheckOut,
        Self::Renewal,
        Self::CheckIn,
        Self::Hold,
        Self::ApiVerify,
    ];

    /// The activity for Koha's name; `const` so the registry's default resolves at compile
    /// time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"creation" => Some(Self::Creation),
            b"login" => Some(Self::Login),
            b"connection" => Some(Self::Connection),
            b"check_out" => Some(Self::CheckOut),
            b"renewal" => Some(Self::Renewal),
            b"check_in" => Some(Self::CheckIn),
            b"hold" => Some(Self::Hold),
            b"api_verify" => Some(Self::ApiVerify),
            _ => None,
        }
    }

    /// Koha's name of the activity.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Creation => "creation",
            Self::Login => "login",
            Self::Connection => "connection",
            Self::CheckOut => "check_out",
            Self::Renewal => "renewal",
            Self::CheckIn => "check_in",
            Self::Hold => "hold",
            Self::ApiVerify => "api_verify",
        }
    }
}

/// The activities the library chose to count, one bit each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activities(u8);

impl Activities {
    /// None: Koha's default, where the day is not kept.
    pub const NONE: Self = Self(0);

    /// The set with `activity` added.
    #[must_use]
    pub const fn with(self, activity: Activity) -> Self {
        Self(self.0 | (1 << activity as u8))
    }

    /// Whether `activity` is in the set.
    #[must_use]
    pub const fn contains(self, activity: Activity) -> bool {
        self.0 & (1 << activity as u8) != 0
    }

    /// Whether the library counts nothing, so the day is not kept.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The activities of the set, in order.
    pub fn iter(self) -> impl Iterator<Item = Activity> {
        Activity::ALL
            .into_iter()
            .filter(move |activity| self.contains(*activity))
    }

    /// The set of Koha's `names`, one each; a name Elzevir does not know is left out.
    #[must_use]
    pub const fn from_names(names: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = names;
        while let [name, others @ ..] = rest {
            if let Some(activity) = Activity::from_koha(name) {
                set = set.with(activity);
            }
            rest = others;
        }
        set
    }

    /// The set for Koha's text: names joined by commas, with spaces around them or not, in
    /// any case (Koha: `Koha::Patron::update_lastseen`).
    #[must_use]
    pub fn from_koha(value: &str) -> Self {
        value
            .split(',')
            .filter_map(|name| Activity::from_koha(&name.trim().to_ascii_lowercase()))
            .fold(Self::NONE, Self::with)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kohas_text_gives_the_activities_elzevir_has() {
        let some = Activities::NONE
            .with(Activity::Login)
            .with(Activity::CheckIn);
        for text in [
            "login,check_in",
            "Check_In , LOGIN",
            "article,login,check_in",
        ] {
            assert_eq!(Activities::from_koha(text), some, "{text}");
        }
        for text in ["", "article", "1", "logins"] {
            assert!(Activities::from_koha(text).is_empty(), "{text}");
        }
        assert!(some.iter().eq([Activity::Login, Activity::CheckIn]));
    }

    #[test]
    fn every_activity_is_its_own_member_and_its_own_name() {
        for one in Activity::ALL {
            assert_eq!(Activity::from_koha(one.koha_name()), Some(one));
            let set = Activities::from_names(&[one.koha_name()]);
            assert!(set.iter().eq([one]), "{one:?}");
        }
    }
}
