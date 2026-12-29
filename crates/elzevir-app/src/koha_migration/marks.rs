// SPDX-License-Identifier: GPL-3.0-or-later
//! What stops a loan or a sign-in in Koha without being a restriction there: the marks of
//! the patron's record, the category that only counts use, and the locked accounts
//! (docs/specs/migration/koha-patrons.md, items 12c and 15b).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, KohaRestriction, KohaRestrictionKind, text};

/// A mark that stopped every loan of the patron in Koha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PatronMark {
    /// `borrowers.lost`: the card was reported lost.
    CardLost,
    /// `borrowers.gonenoaddress`: the address was found wrong.
    AddressWrong,
    /// A category of the type `X`, "statistical", whose card only counts use in the library:
    /// Koha never lent to it.
    CountsUseOnly,
}

/// What the marks need besides the patron's row.
pub(super) struct Marks {
    /// The categories of the type `X`.
    statistical: BTreeSet<String>,
    /// Wrong passwords after which Koha locked an account (`FailedLoginAttempts`).
    attempts: Option<i64>,
    /// When the restrictions start: Koha does not keep since when a mark is there.
    since: String,
}

impl Marks {
    pub(super) fn read(
        tables: &BTreeMap<Table, Vec<Row>>,
        today: Date,
        zone: &TimeZone,
    ) -> Self {
        let midnight = today.to_datetime(Time::midnight());
        Self {
            statistical: tables
                .get(&Table::Categories)
                .into_iter()
                .flatten()
                .filter(|row| text(row, "category_type").as_deref() == Some("X"))
                .filter_map(|row| text(row, "categorycode"))
                .collect(),
            attempts: preference(tables, "FailedLoginAttempts")
                .and_then(|attempts| attempts.trim().parse().ok())
                .filter(|attempts| *attempts > 0),
            since: midnight
                .to_zoned(zone.clone())
                .map_or_else(|_| midnight.to_string(), |at| at.to_string()),
        }
    }

    /// The restrictions the marks of a patron's row become, without end.
    ///
    /// Koha: `C4::Circulation::CanBookBeIssued` (`GNA`, `CARD_LOST` and `STATS`)
    pub(super) fn restrictions(&self, row: &Row) -> Vec<KohaRestriction> {
        let on = |column| text(row, column).is_some_and(|value| value != "0");
        let statistical =
            text(row, "categorycode").is_some_and(|code| self.statistical.contains(&code));
        [
            (PatronMark::CardLost, on("lost")),
            (PatronMark::AddressWrong, on("gonenoaddress")),
            (PatronMark::CountsUseOnly, statistical),
        ]
        .into_iter()
        .filter(|(_, marked)| *marked)
        .map(|(mark, _)| KohaRestriction {
            kind: KohaRestrictionKind::Marked(mark),
            expires: None,
            created_at: self.since.clone(),
            discharge: false,
        })
        .collect()
    }

    /// Whether Koha refused the right password of the account of `row`.
    ///
    /// Koha: `Koha::Patron::account_locked`
    pub(super) fn locked(&self, row: &Row) -> bool {
        text(row, "login_attempts")
            .and_then(|attempts| attempts.parse::<i64>().ok())
            .is_some_and(|attempts| {
                attempts < 0 || self.attempts.is_some_and(|limit| attempts >= limit)
            })
    }
}

impl KohaPlan {
    /// How many patrons come with each mark.
    #[must_use]
    pub fn marked(&self) -> BTreeMap<PatronMark, usize> {
        let mut marked = BTreeMap::new();
        let restrictions = self.patrons.iter().flat_map(|patron| &patron.restrictions);
        for restriction in restrictions {
            if let KohaRestrictionKind::Marked(mark) = restriction.kind {
                *marked.entry(mark).or_default() += 1;
            }
        }
        marked
    }

    /// Writes the restrictions of the marks as the ones the staff place, with `words` as the
    /// reason, which the staff and the patron read.
    pub fn word_marks(&mut self, words: impl Fn(PatronMark) -> String) {
        let restrictions = (self.patrons.iter_mut()).flat_map(|patron| &mut patron.restrictions);
        for restriction in restrictions {
            if let KohaRestrictionKind::Marked(mark) = restriction.kind {
                restriction.kind = KohaRestrictionKind::Manual {
                    type_name: None,
                    comment: Some(words(mark)),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::koha_migration::plan;

    /// Fictional patrons: `lost`, `gonenoaddress`, `login_attempts` and the category.
    fn read(attempts: &str, rows: &str) -> KohaPlan {
        const HASH: &str = "$2a$08$abcdefghijklmnopqrstuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuu";
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
             `surname` text, `branchcode` varchar(10), `categorycode` varchar(10), \
             `lost` tinyint, `gonenoaddress` tinyint, `login_attempts` int, `password` text, \
             `flags` int, `userid` varchar(75));\n\
             INSERT INTO `borrowers` VALUES {};\n\
             CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);\n\
             INSERT INTO `branches` VALUES ('CTR','Central');\n\
             CREATE TABLE `categories` (`categorycode` varchar(10), `description` text, \
             `category_type` varchar(1));\n\
             INSERT INTO `categories` VALUES ('ADU','Adulto','A'),('EST','Estatística','X');\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
             INSERT INTO `systempreferences` VALUES ('FailedLoginAttempts','{attempts}');\n",
            rows.replace("HASH", HASH)
        );
        plan(dump.as_bytes(), date(2026, 12, 28), &TimeZone::UTC).unwrap()
    }

    fn marks(plan: &KohaPlan, patron: usize) -> Vec<&KohaRestrictionKind> {
        let restrictions = &plan.patrons[patron].restrictions;
        assert!(
            restrictions
                .iter()
                .all(|restriction| restriction.expires.is_none())
        );
        restrictions.iter().map(|one| &one.kind).collect()
    }

    #[test]
    fn what_stopped_a_loan_in_koha_is_a_restriction_without_end() {
        let mut plan = read(
            "",
            "(1,'A1','Um','CTR','ADU',0,NULL,0,NULL,NULL,NULL),\
             (2,'A2','Dois','CTR','ADU',1,0,0,NULL,NULL,NULL),\
             (3,'A3','Três','CTR','ADU',1,1,0,NULL,NULL,NULL),\
             (4,'A4','Quatro','CTR','EST',0,0,0,NULL,NULL,NULL)",
        );
        let marked = KohaRestrictionKind::Marked;
        assert!(marks(&plan, 0).is_empty());
        assert_eq!(marks(&plan, 1), [&marked(PatronMark::CardLost)]);
        assert_eq!(
            marks(&plan, 2),
            [
                &marked(PatronMark::CardLost),
                &marked(PatronMark::AddressWrong)
            ]
        );
        assert_eq!(marks(&plan, 3), [&marked(PatronMark::CountsUseOnly)]);
        assert_eq!(
            plan.marked(),
            BTreeMap::from([
                (PatronMark::CardLost, 2),
                (PatronMark::AddressWrong, 1),
                (PatronMark::CountsUseOnly, 1),
            ])
        );
        plan.word_marks(|mark| format!("{mark:?}"));
        assert_eq!(
            marks(&plan, 1),
            [&KohaRestrictionKind::Manual {
                type_name: None,
                comment: Some("CardLost".to_owned()),
            }]
        );
        assert!(plan.marked().is_empty());
    }

    #[test]
    fn an_account_koha_locked_does_not_come_open() {
        let rows = "(1,'A1','Um','CTR','ADU',0,0,0,'HASH',4,'um'),\
             (2,'A2','Dois','CTR','ADU',0,0,3,'HASH',4,'dois'),\
             (3,'A3','Três','CTR','ADU',0,0,-1,'HASH',4,'tres'),\
             (4,'A4','Quatro','CTR','ADU',0,0,NULL,'HASH',NULL,NULL),\
             (5,'A5','Cinco','CTR','ADU',0,0,-1,'HASH',NULL,NULL)";
        let state = |attempts| {
            let plan = read(attempts, rows);
            let staff: Vec<_> = plan
                .staff_accounts
                .accounts
                .iter()
                .map(|account| (account.login.clone(), account.locked))
                .collect();
            let with_password: Vec<u64> = plan
                .patrons
                .iter()
                .filter(|patron| patron.password_hash.is_some())
                .map(|patron| patron.borrowernumber)
                .collect();
            (staff, with_password, plan.locked_patrons)
        };
        let staff = |dois| {
            vec![
                ("dois".to_owned(), dois),
                ("tres".to_owned(), true),
                ("um".to_owned(), false),
            ]
        };
        // Without a number of wrong passwords, only whom the staff locked.
        assert_eq!(state(""), (staff(false), vec![1, 2, 4], 2));
        assert_eq!(state("0"), (staff(false), vec![1, 2, 4], 2));
        assert_eq!(state("5"), (staff(false), vec![1, 2, 4], 2));
        assert_eq!(state("3"), (staff(true), vec![1, 4], 3));
    }
}
