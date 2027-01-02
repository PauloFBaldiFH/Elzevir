// SPDX-License-Identifier: GPL-3.0-or-later
//! Books taken to patrons at home: who is in the service, who helps, and the visits
//! (docs/specs/circulation/home-delivery.md).
//!
//! Koha: `members/housebound.pl`, `Koha::Patron::HouseboundProfile`, `HouseboundVisit` and
//! `HouseboundRole`.

use elzevir_domain::catalog::BranchId;
use elzevir_domain::home_delivery::{DayPart, Frequency, weekday};
use elzevir_domain::patron::PatronId;
use jiff::civil::{Date, Weekday};
use serde::{Deserialize, Serialize};

use crate::staff::{Permission, StaffId};

/// Most characters of each text about what a patron likes, and of the note (item 3).
pub const MAX_TEXT: usize = 1_000;
/// Most visits ahead of one patron.
pub const MAX_VISITS: usize = 100;
/// Most days of the period of the list (item 13).
pub const MAX_DAYS: i32 = 92;

/// A visit to a patron's home.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VisitId(pub i64);

/// What the library keeps of a patron in the service (item 3). The texts are never in the
/// audit log (item 16).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The day of the week they like, from 1, Monday; `None` for any.
    pub weekday: Option<i8>,
    /// Every so many weeks; 0 is only when they ask.
    pub weeks: u8,
    /// The kinds of material they like.
    #[serde(skip)]
    pub materials: String,
    /// The subjects they like.
    #[serde(skip)]
    pub subjects: String,
    /// The authors they like.
    #[serde(skip)]
    pub authors: String,
    /// A note for whoever goes there.
    #[serde(skip)]
    pub note: String,
}

impl Plan {
    /// The day of the week they like.
    #[must_use]
    pub fn day(&self) -> Option<Weekday> {
        self.weekday.and_then(weekday)
    }

    /// How often they are visited.
    #[must_use]
    pub fn frequency(&self) -> Frequency {
        Frequency::new(self.weeks).unwrap_or(Frequency::WhenAsked)
    }

    /// The plan with its texts trimmed, when everything in it fits.
    fn checked(mut self) -> Result<Self, HomeDeliveryRefusal> {
        if self.weekday.is_some_and(|number| weekday(number).is_none()) {
            return Err(HomeDeliveryRefusal::BadDay);
        }
        if Frequency::new(self.weeks).is_none() {
            return Err(HomeDeliveryRefusal::BadWeeks);
        }
        for text in [
            &mut self.materials,
            &mut self.subjects,
            &mut self.authors,
            &mut self.note,
        ] {
            *text = text.trim().replace("\r\n", "\n");
            if text.chars().count() > MAX_TEXT {
                return Err(HomeDeliveryRefusal::TextTooLong);
            }
        }
        Ok(self)
    }
}

/// What is said of a visit (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitDetails {
    /// The day.
    pub day: Date,
    /// The part of it, by its name.
    pub part: String,
    /// The helper who chooses the books.
    pub chooser: Option<PatronId>,
    /// The helper who takes them.
    pub deliverer: Option<PatronId>,
}

impl VisitDetails {
    /// The part of the day.
    ///
    /// # Errors
    ///
    /// There is no such part.
    pub fn day_part(&self) -> Result<DayPart, HomeDeliveryRefusal> {
        DayPart::from_name(&self.part).ok_or(HomeDeliveryRefusal::BadPart)
    }
}

/// A change of the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeDeliveryCommand {
    /// A patron joins, who agreed to it (items 3 and 4).
    Join {
        /// The patron.
        patron: PatronId,
        /// What the library keeps.
        plan: Plan,
        /// Whether they agreed.
        agreed: bool,
    },
    /// What the library keeps of them changes.
    Change {
        /// The patron.
        patron: PatronId,
        /// The version the person read.
        row_version: i64,
        /// What the library keeps.
        plan: Plan,
    },
    /// They agreed, again or for the first time after the switch from Koha (items 5 and 19).
    Agree {
        /// The patron.
        patron: PatronId,
        /// The version the person read.
        row_version: i64,
    },
    /// They leave, and everything goes (item 6).
    End {
        /// The patron.
        patron: PatronId,
        /// The version the person read.
        row_version: i64,
    },
    /// A patron helps, in this from now on (item 8).
    Help {
        /// The helper.
        patron: PatronId,
        /// Whether they choose the books.
        chooses: bool,
        /// Whether they take them.
        delivers: bool,
    },
    /// A patron helps no more.
    StopHelping {
        /// The helper.
        patron: PatronId,
    },
    /// A visit is added (item 9).
    AddVisit {
        /// The patron.
        patron: PatronId,
        /// What is said of it.
        visit: VisitDetails,
    },
    /// A visit changes.
    ChangeVisit {
        /// The patron.
        patron: PatronId,
        /// The visit.
        id: VisitId,
        /// The version the person read.
        row_version: i64,
        /// What is said of it.
        visit: VisitDetails,
    },
    /// A visit is taken out.
    RemoveVisit {
        /// The patron.
        patron: PatronId,
        /// The visit.
        id: VisitId,
        /// The version the person read.
        row_version: i64,
    },
}

impl HomeDeliveryCommand {
    /// Its name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Join { .. } => "home_delivery.join",
            Self::Change { .. } => "home_delivery.change",
            Self::Agree { .. } => "home_delivery.agree",
            Self::End { .. } => "home_delivery.end",
            Self::Help { .. } => "home_delivery.help",
            Self::StopHelping { .. } => "home_delivery.stop_helping",
            Self::AddVisit { .. } => "home_delivery.add_visit",
            Self::ChangeVisit { .. } => "home_delivery.change_visit",
            Self::RemoveVisit { .. } => "home_delivery.remove_visit",
        }
    }

    /// The permission it needs (item 2).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        Permission::HomeDelivery
    }

    /// The patron in the service, or the helper, it is about.
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::Join { patron, .. }
            | Self::Change { patron, .. }
            | Self::Agree { patron, .. }
            | Self::End { patron, .. }
            | Self::Help { patron, .. }
            | Self::StopHelping { patron }
            | Self::AddVisit { patron, .. }
            | Self::ChangeVisit { patron, .. }
            | Self::RemoveVisit { patron, .. } => *patron,
        }
    }

    /// Whether it is about who helps, and not about who is in the service.
    #[must_use]
    pub const fn of_helpers(&self) -> bool {
        matches!(self, Self::Help { .. } | Self::StopHelping { .. })
    }

    /// The command as it is applied, when what it says can be.
    ///
    /// # Errors
    ///
    /// A text is too long, a number does not fit, or the patron did not agree.
    pub fn checked(&self) -> Result<Self, HomeDeliveryRefusal> {
        let mut checked = self.clone();
        match &mut checked {
            Self::Join { plan, agreed, .. } => {
                if !*agreed {
                    return Err(HomeDeliveryRefusal::NotAgreed);
                }
                *plan = std::mem::take(plan).checked()?;
            }
            Self::Change { plan, .. } => *plan = std::mem::take(plan).checked()?,
            Self::Help {
                chooses, delivers, ..
            } if !*chooses && !*delivers => return Err(HomeDeliveryRefusal::HelpsInNothing),
            Self::AddVisit { visit, .. } | Self::ChangeVisit { visit, .. } => {
                visit.day_part()?;
            }
            Self::Agree { .. }
            | Self::End { .. }
            | Self::Help { .. }
            | Self::StopHelping { .. }
            | Self::RemoveVisit { .. } => {}
        }
        Ok(checked)
    }
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeDeliveryOutput {
    /// Something of a patron in the service.
    Service(PatronId),
    /// The patron left, with so many visits ahead.
    Ended {
        /// The patron.
        patron: PatronId,
        /// The visits that were ahead.
        visits: u64,
    },
    /// Somebody helps in this.
    Helps(PatronId),
    /// Somebody helps no more, and so many visits ahead lost them.
    HelpsNoMore {
        /// The helper.
        patron: PatronId,
        /// The visits.
        visits: u64,
    },
}

/// Why a change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HomeDeliveryRefusal {
    /// The patron did not agree.
    #[error("the patron did not agree")]
    NotAgreed,
    /// There is no such day of the week.
    #[error("no such day of the week")]
    BadDay,
    /// The weeks do not fit.
    #[error("the weeks are 0 to {}", elzevir_domain::home_delivery::MAX_WEEKS)]
    BadWeeks,
    /// The day of a visit does not read.
    #[error("the day of the visit does not read")]
    BadDate,
    /// There is no such part of a day.
    #[error("no such part of a day")]
    BadPart,
    /// A text is too long.
    #[error("each text has at most {MAX_TEXT} characters")]
    TextTooLong,
    /// There is no such patron, or the record was anonymized.
    #[error("there is no such patron")]
    UnknownPatron,
    /// The patron is in the service already.
    #[error("the patron is in the service already")]
    AlreadyIn,
    /// The patron is not in the service.
    #[error("the patron is not in the service")]
    NotIn,
    /// Somebody changed it since it was read.
    #[error("changed by someone else")]
    Stale,
    /// Who helps does one of the two things at least.
    #[error("a helper chooses or delivers")]
    HelpsInNothing,
    /// The person is not a helper who does that.
    #[error("the person does not help in that")]
    NotAHelper,
    /// The patron was not asked yet whether they agree (item 19).
    #[error("the patron was not asked yet")]
    AskFirst,
    /// The visit is older than what the library keeps (item 11).
    #[error("a visit is at most {days} days old")]
    TooOld {
        /// The days of the library's choice.
        days: u32,
    },
    /// The visit is after the end of the agreement.
    #[error("the agreement ends on {until}")]
    AfterTheEnd {
        /// Its last day.
        until: Date,
    },
    /// The patron has a visit then.
    #[error("the patron has a visit then")]
    Taken,
    /// There are too many visits.
    #[error("at most {MAX_VISITS} visits")]
    TooManyVisits,
    /// There is no such visit.
    #[error("there is no such visit")]
    UnknownVisit,
}

/// Somebody named in a visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// The patron.
    pub patron: PatronId,
    /// Their name.
    pub name: String,
}

/// A visit, as it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    /// The visit.
    pub id: VisitId,
    /// Its version.
    pub row_version: i64,
    /// The day.
    pub day: Date,
    /// The part of it.
    pub part: DayPart,
    /// Who chooses the books.
    pub chooser: Option<Person>,
    /// Who takes them.
    pub deliverer: Option<Person>,
}

/// A patron in the service, as their page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// The version.
    pub row_version: i64,
    /// What the library keeps.
    pub plan: Plan,
    /// The day they agreed; `None` while they were not asked (item 19).
    pub agreed_on: Option<Date>,
    /// The last day it is kept.
    pub until: Date,
    /// The visits, the next ones first and then the past ones.
    pub visits: Vec<Visit>,
}

/// Somebody who helps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Helper {
    /// The helper.
    pub person: Person,
    /// Their card.
    pub card: String,
    /// Whether they choose the books.
    pub chooses: bool,
    /// Whether they take them.
    pub delivers: bool,
    /// How many visits ahead count on them.
    pub visits: u64,
}

/// A visit on the list of everybody (item 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisitLine {
    /// The patron.
    pub person: Person,
    /// Their address.
    pub address: Option<String>,
    /// Their telephones.
    pub phones: Vec<String>,
    /// The note for whoever goes there.
    pub note: String,
    /// The visit.
    pub visit: Visit,
}

/// A patron somebody has to think of (item 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// The patron.
    pub person: Person,
    /// The last day what the library keeps is kept.
    pub until: Date,
    /// Whether they are still to be asked.
    pub to_ask: bool,
    /// The next day that fits them, when no visit is ahead.
    pub no_visit: Option<Date>,
    /// Whether the agreement is ending.
    pub ending: bool,
    /// Whether the enrolment in the library ended.
    pub expired: bool,
}

/// The period of the list, and the helper it is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// The first day.
    pub from: Date,
    /// The last one.
    pub to: Date,
    /// Of one helper only.
    pub helper: Option<PatronId>,
}

/// The list of everybody.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rounds {
    /// The visits of the period, by day and part of the day.
    pub visits: Vec<VisitLine>,
    /// Who somebody has to think of.
    pub waiting: Vec<Waiting>,
}

/// The service could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HomeDeliveryError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] HomeDeliveryRefusal),
    /// The patron is of a branch the account does not work with.
    #[error("the patron is of the branch {}", .0.0)]
    OutOfSight(BranchId),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("home delivery unavailable: {0}")]
    Unavailable(String),
}

/// Port: the service of books at home. The store implements it. What it reads leaves out the
/// patrons of branches the account does not work with.
pub trait HomeDelivery: Send + Sync {
    /// The patron, when they are in the service.
    ///
    /// # Errors
    ///
    /// Storage failed.
    fn service(&self, patron: PatronId, today: Date) -> Result<Option<Service>, HomeDeliveryError>;

    /// Who helps, by name.
    ///
    /// # Errors
    ///
    /// Storage failed.
    fn helpers(&self, actor: StaffId, today: Date) -> Result<Vec<Helper>, HomeDeliveryError>;

    /// The visits of a period, and who somebody has to think of.
    ///
    /// # Errors
    ///
    /// Storage failed.
    fn rounds(
        &self,
        actor: StaffId,
        period: Period,
        today: Date,
    ) -> Result<Rounds, HomeDeliveryError>;

    /// The patron with this card.
    ///
    /// # Errors
    ///
    /// Storage failed.
    fn holder(&self, actor: StaffId, card: &str) -> Result<Option<PatronId>, HomeDeliveryError>;

    /// Changes the service.
    ///
    /// # Errors
    ///
    /// The change was refused, the account may not do it, or storage failed.
    fn change_home_delivery(
        &self,
        actor: StaffId,
        command: HomeDeliveryCommand,
    ) -> Result<HomeDeliveryOutput, HomeDeliveryError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const ANA: PatronId = PatronId(1);

    fn join(plan: Plan, agreed: bool) -> Result<HomeDeliveryCommand, HomeDeliveryRefusal> {
        HomeDeliveryCommand::Join {
            patron: ANA,
            plan,
            agreed,
        }
        .checked()
    }

    #[test]
    fn nobody_joins_without_agreeing_or_with_what_does_not_fit() {
        let plan = |weekday, weeks, note: &str| Plan {
            weekday,
            weeks,
            note: note.to_owned(),
            ..Plan::default()
        };
        let fits = || plan(Some(5), 2, " rings twice \r\n blue door ");
        assert_eq!(join(fits(), false), Err(HomeDeliveryRefusal::NotAgreed));
        let Ok(HomeDeliveryCommand::Join { plan: kept, .. }) = join(fits(), true) else {
            panic!("it fits");
        };
        assert_eq!(kept.note, "rings twice \n blue door");
        assert_eq!(kept.day(), Some(Weekday::Friday));
        let refused = |plan| join(plan, true).unwrap_err();
        assert_eq!(refused(plan(Some(8), 2, "")), HomeDeliveryRefusal::BadDay);
        assert_eq!(refused(plan(None, 53, "")), HomeDeliveryRefusal::BadWeeks);
        assert_eq!(
            refused(plan(None, 1, &"x".repeat(MAX_TEXT + 1))),
            HomeDeliveryRefusal::TextTooLong
        );
    }

    #[test]
    fn the_audit_log_has_no_text_about_the_patron() {
        let command = HomeDeliveryCommand::Join {
            patron: ANA,
            plan: Plan {
                weekday: None,
                weeks: 1,
                materials: "large print".to_owned(),
                subjects: "gardens".to_owned(),
                authors: "Somebody".to_owned(),
                note: "second floor".to_owned(),
            },
            agreed: true,
        };
        let logged = serde_json::to_string(&command).unwrap();
        for text in ["large", "gardens", "Somebody", "floor"] {
            assert!(!logged.contains(text), "{logged}");
        }
        let read: HomeDeliveryCommand = serde_json::from_str(&logged).unwrap();
        assert_eq!(read.patron(), ANA);
    }

    #[test]
    fn a_helper_helps_in_something_and_a_visit_is_at_a_part_of_the_day() {
        let help = HomeDeliveryCommand::Help {
            patron: ANA,
            chooses: false,
            delivers: false,
        };
        assert_eq!(help.checked(), Err(HomeDeliveryRefusal::HelpsInNothing));
        let visit = |part: &str| HomeDeliveryCommand::AddVisit {
            patron: ANA,
            visit: VisitDetails {
                day: date(2027, 1, 8),
                part: part.to_owned(),
                chooser: None,
                deliverer: None,
            },
        };
        assert_eq!(visit("night").checked(), Err(HomeDeliveryRefusal::BadPart));
        assert!(visit("morning").checked().is_ok());
    }
}
