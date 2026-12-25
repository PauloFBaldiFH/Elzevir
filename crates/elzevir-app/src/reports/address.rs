// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports that answer at an address of the API (docs/specs/operations/reports.md, "Reports by
//! address"): which ones, for how long an answer is given again, and with which keys.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::totals::FundValues;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};

use super::ReportError;
use super::compiler::{Access, any_answers, compile};
use super::definition::{Checked, Read, Show, Shown};
use super::kept::{KeptPage, OpenError};
use super::model::EntityId;
use super::studio::{Draft, PreviewError};
use crate::staff::{Permission, StaffId};

/// The most keys of one account.
pub const MOST_KEYS: usize = 10;
/// The most results kept by address of one report.
pub const MOST_ANSWERS: usize = 20;
/// The longest name of a key, in characters.
pub const KEY_NAME: usize = 60;

/// For how long an answer is given again before the report runs anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    /// Five minutes.
    Minutes5,
    /// A quarter of an hour.
    Minutes15,
    /// One hour.
    Hour1,
    /// Six hours.
    Hours6,
    /// One day.
    Day1,
    /// One week.
    Days7,
}

impl Validity {
    /// Every one, the shortest first.
    pub const ALL: [Self; 6] = [
        Self::Minutes5,
        Self::Minutes15,
        Self::Hour1,
        Self::Hours6,
        Self::Day1,
        Self::Days7,
    ];

    /// How many minutes it is, which is what is stored.
    #[must_use]
    pub const fn minutes(self) -> i64 {
        match self {
            Self::Minutes5 => 5,
            Self::Minutes15 => 15,
            Self::Hour1 => 60,
            Self::Hours6 => 360,
            Self::Day1 => 1440,
            Self::Days7 => 10_080,
        }
    }

    /// The one of so many minutes, if any.
    #[must_use]
    pub fn of_minutes(minutes: i64) -> Option<Self> {
        (Self::ALL.into_iter()).find(|validity| validity.minutes() == minutes)
    }

    /// The first instant whose results still answer at `now`.
    #[must_use]
    pub fn since(self, now: Timestamp) -> Timestamp {
        // Only the beginning of time is before the earliest instant there is.
        now.checked_sub(self.minutes().minutes())
            .unwrap_or(Timestamp::MIN)
    }
}

/// The days a key can last.
pub const KEY_DAYS: [i64; 3] = [30, 90, 365];

/// The number of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId(pub i64);

/// A key of an account, without the key itself, which nobody has but who made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportKey {
    /// Its number.
    pub id: KeyId,
    /// What its owner calls it.
    pub name: String,
    /// The day it was made.
    pub made_on: Date,
    /// The first day it no longer works.
    pub until: Date,
    /// The day of the last run asked with it.
    pub last_run_on: Option<Date>,
}

/// A key to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewKey {
    /// What its owner calls it.
    pub name: String,
    /// The SHA-256 of the key, in hexadecimal.
    pub key_hash: String,
    /// The day it is made.
    pub made_on: Date,
    /// The first day it no longer works.
    pub until: Date,
}

impl NewKey {
    /// The key a person asked for. `None` when its name does not fit or its days are not among
    /// those offered.
    #[must_use]
    pub fn asked(name: &str, days: i64, today: Date, key_hash: String) -> Option<Self> {
        let name = name.trim();
        let fits = !name.is_empty()
            && name.chars().count() <= KEY_NAME
            && !name.chars().any(char::is_control);
        (fits && KEY_DAYS.contains(&days)).then(|| Self {
            name: name.to_owned(),
            key_hash,
            made_on: today,
            until: today.saturating_add(days.days()),
        })
    }
}

/// A change to what answers by address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressChange {
    /// Marks a report of the institution, or takes the mark away.
    Mark {
        /// The report.
        report_id: i64,
        /// For how long an answer is given again.
        validity: Option<Validity>,
    },
    /// Lets the public read a marked report, or no longer.
    Publish {
        /// The report.
        report_id: i64,
        /// Whether it is public from now on.
        public: bool,
    },
    /// Makes a key for the account that asks.
    NewKey(NewKey),
    /// Deletes a key of the account that asks.
    DeleteKey {
        /// The key.
        key: KeyId,
        /// Its name, which the History keeps.
        name: String,
    },
}

impl AddressChange {
    /// The name of the change in the History.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Mark {
                validity: Some(_), ..
            } => "reports.address",
            Self::Mark { .. } => "reports.address_off",
            Self::Publish { public: true, .. } => "reports.public",
            Self::Publish { .. } => "reports.public_off",
            Self::NewKey(_) => "reports.new_key",
            Self::DeleteKey { .. } => "reports.delete_key",
        }
    }

    /// The permission the change needs: a key of one's own, that of running reports; what
    /// anybody may read, that of the whole system; the rest, that of writing reports.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::NewKey(_) | Self::DeleteKey { .. } => Permission::RunReports,
            Self::Publish { public: true, .. } => Permission::System,
            Self::Mark { .. } | Self::Publish { .. } => Permission::ReportStudio,
        }
    }
}

/// How a report is marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    /// For how long an answer is given again.
    pub validity: Validity,
    /// The login of the administrator who made it public, when it is.
    pub public_by: Option<String>,
}

/// A report about to answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Addressed {
    /// The account it is read as.
    pub operator: StaffId,
    /// What that account is permitted.
    pub permissions: BTreeSet<Permission>,
    /// The report.
    pub draft: Draft,
    /// For how long an answer is given again.
    pub validity: Validity,
}

/// What an answer was for: the same is not run again within the validity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByAddress {
    /// The SHA-256 of the answers, in hexadecimal: they may name a patron.
    pub asked: String,
    /// The key it was asked with.
    pub key: Option<KeyId>,
}

/// Why a report cannot be public.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPublic {
    /// It reads this personal field of a patron, by its label.
    Field(&'static str),
    /// Each of its lines is of one patron: the label of what it lists.
    Lines(&'static str),
}

/// What keeps a report from the public, if anything does.
#[must_use]
pub fn not_public(report: &Checked) -> Option<NotPublic> {
    let entity = report.definition().entity.entity();
    if let Show::Rows(rows) = &report.definition().show {
        let listed = (rows.columns.iter()).filter_map(|column| match column {
            Shown::List(column) if matches!(column.read, Read::Joined(_)) => {
                Some(column.list.of.many.target.entity())
            }
            _ => None,
        });
        let of_patrons = |entity: &&'static super::model::Entity| entity.person().is_some();
        if let Some(entity) = std::iter::once(entity).chain(listed).find(of_patrons) {
            return Some(NotPublic::Lines(entity.label));
        }
    }
    let permissions: BTreeSet<_> = Permission::ALL.iter().copied().collect();
    let everything = Access {
        branches: &[],
        permissions: &permissions,
        funds: &[],
    };
    let answers = any_answers(report);
    let query = compile(
        super::compiler::Filled {
            report,
            answers: &answers,
            today: Date::default(),
            funds: FundValues::default(),
        },
        everything,
    );
    let patron = EntityId::Patron.entity();
    match query {
        Ok(query) => (query.personal().first())
            .map(|name| NotPublic::Field(patron.field(name).map_or(patron.label, |f| f.label))),
        // Nothing is closed to every permission, so a report that does not compile is not read.
        Err(_) => Some(NotPublic::Lines(entity.label)),
    }
}

/// The reports that answer by address, and the keys.
pub trait ReportAddresses: Send + Sync {
    /// How a report is marked, if it is.
    ///
    /// # Errors
    /// On a storage failure.
    fn marked(&self, report_id: i64) -> Result<Option<Marked>, ReportError>;

    /// The keys of an account that still work, the newest first.
    ///
    /// # Errors
    /// On a storage failure.
    fn report_keys(&self, account: StaffId, today: Date) -> Result<Vec<ReportKey>, ReportError>;

    /// Whose key this is, by its hash, while it works.
    ///
    /// # Errors
    /// On a storage failure.
    fn key_of(&self, key_hash: &str, today: Date) -> Result<Option<(KeyId, StaffId)>, ReportError>;

    /// The report that answers this account, or anybody when there is none.
    ///
    /// # Errors
    /// On a storage failure.
    fn addressed(
        &self,
        report_id: i64,
        caller: Option<StaffId>,
    ) -> Result<Option<Addressed>, ReportError>;

    /// The whole result kept for the same question since an instant, if this account may read
    /// it and it was read with the same branches and funds.
    ///
    /// # Errors
    /// When the account may not read it, or on a storage failure.
    fn kept_answer(
        &self,
        addressed: &Addressed,
        asked: &str,
        since: Timestamp,
        today: Date,
    ) -> Result<Option<KeptPage>, OpenError>;

    /// Makes a change.
    ///
    /// # Errors
    /// [`PreviewError::Told`] when a limit is reached or the report cannot be public, and a
    /// refusal when it is gone or not for this account.
    fn change_address(&self, by: StaffId, change: AddressChange) -> Result<(), PreviewError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::reports::definition::open;

    #[test]
    fn a_validity_is_stored_by_its_minutes() {
        for validity in Validity::ALL {
            assert_eq!(Validity::of_minutes(validity.minutes()), Some(validity));
        }
        assert_eq!(Validity::of_minutes(7), None);
        let now: Timestamp = "2026-03-01T00:10:00Z".parse().unwrap();
        let since = Validity::Minutes15.since(now);
        assert_eq!(since.to_string(), "2026-02-28T23:55:00Z");
    }

    #[test]
    fn a_key_has_a_name_and_one_of_the_days_offered() {
        let today = date(2026, 12, 23);
        let asked = |name: &str, days| NewKey::asked(name, days, today, String::new());
        let key = asked(" Site ", 30).unwrap();
        assert_eq!((&*key.name, key.until), ("Site", date(2027, 1, 22)));
        assert_eq!(asked("Site", 31), None);
        for name in ["", " ", "a\nb", &"x".repeat(61)] {
            assert_eq!(asked(name, 30), None, "{name:?}");
        }
    }

    #[test]
    fn what_is_of_one_patron_or_names_one_is_not_public() {
        let why = |body: &str| not_public(&open(body).unwrap());
        assert_eq!(
            why(
                r#"{"version":2,"entity":"item","show":{"rows":{"columns":[{"field":"barcode"}]}}}"#
            ),
            None
        );
        // A loan without a name is still of somebody; how many there were is of nobody.
        let loan = EntityId::Loan.entity().label;
        assert_eq!(
            why(r#"{"version":2,"entity":"loan","show":{"rows":{"columns":[{"field":"id"}]}}}"#),
            Some(NotPublic::Lines(loan))
        );
        let count = r#""show":{"summary":{"groups":[],"measures":[{"of":{"count":"id"}}]}}"#;
        assert_eq!(
            why(&format!(r#"{{"version":2,"entity":"loan",{count}}}"#)),
            None
        );
        // Not even to count who has a name.
        let named = r#""filter":{"where":{"field":"patron.surname","is":{"equal":{"text":"A"}}}}"#;
        let surname = EntityId::Patron.entity().field("surname").unwrap().label;
        assert_eq!(
            why(&format!(
                r#"{{"version":2,"entity":"loan",{count},{named}}}"#
            )),
            Some(NotPublic::Field(surname))
        );
    }
}
