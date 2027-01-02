// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's housebound patrons, read for the migration
//! (docs/specs/circulation/home-delivery.md, items 18 and 19).

use std::collections::BTreeMap;

use elzevir_domain::home_delivery::{DayPart, Frequency, weekday_from_koha};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, date, number, text};
use crate::home_delivery::{MAX_TEXT, Plan};

/// Most patrons in one write command.
pub const AT_HOME_PER_COMMAND: usize = 500;

/// A visit (`housebound_visit`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHomeVisit {
    /// `appointment_date`.
    pub day: Date,
    /// `day_segment`, by its name.
    pub part: String,
    /// `chooser_brwnumber`.
    pub chooser: Option<u64>,
    /// `deliverer_brwnumber`.
    pub deliverer: Option<u64>,
}

/// A patron in the service (`housebound_profile`), with the visits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHomePatron {
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// What the library kept of them, but `referral`.
    pub plan: Plan,
    /// The visits.
    pub visits: Vec<KohaHomeVisit>,
}

/// Somebody who helps (`housebound_role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHomeHelper {
    /// `borrowernumber_id`.
    pub borrowernumber: u64,
    /// `housebound_chooser`.
    pub chooses: bool,
    /// `housebound_deliverer`.
    pub delivers: bool,
}

/// One write of the service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHomeBatch {
    /// Who helps; they go first, because the visits name them.
    pub helpers: Vec<KohaHomeHelper>,
    /// The patrons.
    pub patrons: Vec<KohaHomePatron>,
}

impl KohaHomeBatch {
    /// How many rows it writes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.helpers.len() + self.patrons.len()
    }

    /// Whether it writes nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a write of them did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaHomeMigrated {
    /// Patrons added to the service.
    pub patrons: usize,
    /// Patrons who were in it here already.
    pub patrons_existing: usize,
    /// Patrons, or who helps, whose record did not come.
    pub patrons_left: usize,
    /// Who helps, added.
    pub helpers: usize,
    /// Visits added.
    pub visits: usize,
    /// Visits left out: older than the library keeps, or repeated.
    pub visits_left: usize,
}

impl KohaHomeMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.patrons += other.patrons;
        self.patrons_existing += other.patrons_existing;
        self.patrons_left += other.patrons_left;
        self.helpers += other.helpers;
        self.visits += other.visits;
        self.visits_left += other.visits_left;
    }
}

/// The service of a Koha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaHomeDelivery {
    /// `HouseboundModule`.
    pub used: bool,
    /// Who helps.
    pub helpers: Vec<KohaHomeHelper>,
    /// The patrons.
    pub patrons: Vec<KohaHomePatron>,
    /// How many have a frequency that is a text of the library, and come as "only when the
    /// patron asks".
    pub other_frequencies: usize,
    /// How many texts were longer than what is kept.
    pub shortened: usize,
    /// Visits with no day, or no part of it.
    pub visits_incomplete: usize,
}

/// Reads the service into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let numbered = |row: &Row, column: &str| number(text(row, column).as_deref());
    let mut read = KohaHomeDelivery {
        used: preference(tables, "HouseboundModule").as_deref() == Some("1"),
        ..KohaHomeDelivery::default()
    };
    let mut visits: BTreeMap<u64, Vec<KohaHomeVisit>> = BTreeMap::new();
    for row in rows(Table::HomeVisits) {
        let part = text(row, "day_segment").filter(|part| DayPart::from_name(part).is_some());
        let (Some(patron), Some(day), Some(part)) = (
            numbered(row, "borrowernumber"),
            date(text(row, "appointment_date").as_deref()),
            part,
        ) else {
            read.visits_incomplete += 1;
            continue;
        };
        visits.entry(patron).or_default().push(KohaHomeVisit {
            day,
            part,
            chooser: numbered(row, "chooser_brwnumber"),
            deliverer: numbered(row, "deliverer_brwnumber"),
        });
    }
    for row in rows(Table::HomeProfiles) {
        let Some(borrowernumber) = numbered(row, "borrowernumber") else {
            continue;
        };
        let frequency = text(row, "frequency").unwrap_or_default();
        let weeks = Frequency::from_koha(&frequency).weeks();
        read.other_frequencies += usize::from(weeks == 0);
        let mut kept = |column: &str| {
            let all = text(row, column).unwrap_or_default();
            let kept: String = all.trim().chars().take(MAX_TEXT).collect();
            read.shortened += usize::from(kept.len() < all.trim().len());
            kept
        };
        let day = text(row, "day").unwrap_or_default();
        let plan = Plan {
            weekday: weekday_from_koha(&day).map(jiff::civil::Weekday::to_monday_one_offset),
            weeks,
            materials: kept("fav_itemtypes"),
            subjects: kept("fav_subjects"),
            authors: kept("fav_authors"),
            note: kept("notes"),
        };
        read.patrons.push(KohaHomePatron {
            borrowernumber,
            plan,
            visits: visits.remove(&borrowernumber).unwrap_or_default(),
        });
    }
    let is_on = |row: &Row, column: &str| text(row, column).as_deref() == Some("1");
    read.helpers = rows(Table::HomeHelpers)
        .iter()
        .filter_map(|row| {
            Some(KohaHomeHelper {
                borrowernumber: numbered(row, "borrowernumber_id")?,
                chooses: is_on(row, "housebound_chooser"),
                delivers: is_on(row, "housebound_deliverer"),
            })
        })
        .filter(|helper| helper.chooses || helper.delivers)
        .collect();
    plan.home_delivery = read;
}

impl KohaPlan {
    /// The writes of the service, who helps first.
    #[must_use]
    pub fn home_batches(&self) -> Vec<KohaHomeBatch> {
        let helpers = self.home_delivery.helpers.chunks(AT_HOME_PER_COMMAND);
        let patrons = self.home_delivery.patrons.chunks(AT_HOME_PER_COMMAND);
        helpers
            .map(|helpers| KohaHomeBatch {
                helpers: helpers.to_vec(),
                patrons: Vec::new(),
            })
            .chain(patrons.map(|patrons| KohaHomeBatch {
                helpers: Vec::new(),
                patrons: patrons.to_vec(),
            }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    /// Fictional patrons.
    const DUMP: &str = "\
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('HouseboundModule','1');
CREATE TABLE `housebound_profile` (`borrowernumber` int, `day` mediumtext,
  `frequency` mediumtext, `fav_itemtypes` mediumtext, `fav_subjects` mediumtext,
  `fav_authors` mediumtext, `referral` mediumtext, `notes` mediumtext);
INSERT INTO `housebound_profile` VALUES
  (1,'friday','EW','Letra grande','Jardins',NULL,'Veio pela vizinha','Portão azul'),
  (2,'any','MENSAL','','','',NULL,'');
CREATE TABLE `housebound_role` (`borrowernumber_id` int, `housebound_chooser` tinyint(1),
  `housebound_deliverer` tinyint(1));
INSERT INTO `housebound_role` VALUES (3,1,1),(4,0,0);
CREATE TABLE `housebound_visit` (`id` int, `borrowernumber` int, `appointment_date` date,
  `day_segment` varchar(10), `chooser_brwnumber` int, `deliverer_brwnumber` int);
INSERT INTO `housebound_visit` VALUES (1,1,'2027-01-08','morning',3,3),
  (2,1,NULL,'morning',3,3),(3,1,'2027-01-15','afternoon',NULL,NULL);
";

    #[test]
    fn who_gets_books_at_home_comes_with_the_visits_and_without_how_they_came() {
        let zone = TimeZone::UTC;
        let day = jiff::civil::date(2027, 1, 1);
        let plan = crate::koha_migration::plan(DUMP.as_bytes(), day, &zone).unwrap();
        let read = &plan.home_delivery;
        assert!(read.used);
        let weeks: Vec<_> = (read.patrons.iter())
            .map(|one| (one.borrowernumber, one.plan.weekday, one.plan.weeks))
            .collect();
        assert_eq!(weeks, [(1, Some(5), 1), (2, None, 0)]);
        assert_eq!(read.patrons[0].plan.note, "Portão azul");
        assert_eq!(read.patrons[0].visits.len(), 2);
        assert_eq!(read.other_frequencies, 1);
        assert_eq!((read.visits_incomplete, read.helpers.len()), (1, 1));
        assert_eq!(plan.home_batches().len(), 2);
        let all = format!("{read:?}");
        assert!(!all.contains("vizinha"), "how they came stays in Koha");
    }
}
