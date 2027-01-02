// SPDX-License-Identifier: GPL-3.0-or-later
//! Where Koha keeps an item once it passes the desk, and the items in a location they only
//! pass through, for the switch (docs/specs/circulation/lost-items.md, item 2b).

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::circulation::{KohaItem, row_item};
use super::desk_statuses::{lines, pair};
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, circulation, courses, text};
use crate::desk_statuses::DeskMoment;

/// The locations whose items keep their own one in Koha (`Koha::Item::store`).
pub(super) const IN_PASSING: [&str; 2] = ["CART", "PROC"];

/// The items a rule is about, by Koha's code of the location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaPlaceHad {
    /// `_ALL_`.
    Any,
    /// `_BLANK_`.
    Nowhere,
    /// A `LOC` value.
    At(String),
}

/// Where a rule sends them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaPlaceGiven {
    /// `_BLANK_`.
    Nowhere,
    /// `_PERM_`.
    Own,
    /// A `LOC` value.
    At(String),
    /// `CART` or `PROC`.
    Passing(String),
}

/// A rule of `UpdateItemLocationOnCheckin` or `UpdateItemLocationOnCheckout`, for every
/// branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaShelfRule {
    /// When.
    pub moment: DeskMoment,
    /// Which items.
    pub from: KohaPlaceHad,
    /// Where they go.
    pub to: KohaPlaceGiven,
}

/// An item in `CART` or `PROC` whose own location is another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaItemPassing {
    /// The item.
    pub item: KohaItem,
    /// `permanent_location`; `None` when it has none.
    pub own: Option<String>,
}

/// An item whose location of today is not its own, outside the locations above: somebody took
/// it there (docs/specs/catalog/temporary-places.md, section 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaItemTaken {
    /// The item.
    pub item: KohaItem,
    /// `permanent_location`.
    pub own: String,
    /// The day of the switch, when its days start: Koha keeps none.
    pub since: Date,
}

/// Reads both preferences and the items in passing. A line that cannot be read, or that
/// moves nothing, is counted for the report.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, today: Date, plan: &mut KohaPlan) {
    for (moment, name) in [
        (DeskMoment::CheckIn, "UpdateItemLocationOnCheckin"),
        (DeskMoment::CheckOut, "UpdateItemLocationOnCheckout"),
    ] {
        let Some(written) = preference(tables, name) else {
            continue;
        };
        for line in lines(&written) {
            match pair(line).filter(|(from, to)| !from.is_empty() && from != to) {
                Some((from, to)) if !to.is_empty() => plan.shelf_rules.push(KohaShelfRule {
                    moment,
                    from: had(from),
                    to: given(to),
                }),
                _ => plan.shelf_rules_left += 1,
            }
        }
    }
    let barcodes = circulation::barcodes(tables);
    // Koha gives the location of a course to `permanent_location` too.
    let mut own_locations = courses::own_locations(tables);
    for row in tables.get(&Table::Items).into_iter().flatten() {
        let (at, own) = (text(row, "location"), text(row, "permanent_location"));
        let passing = at.as_deref().is_some_and(|at| IN_PASSING.contains(&at));
        if passing
            && own != at
            && let Some(item) = row_item(row, &barcodes)
        {
            let own = own_locations.remove(&item.itemnumber).unwrap_or(own);
            plan.items_in_passing.push(KohaItemPassing {
                item,
                own: own.filter(|own| !own.is_empty()),
            });
        } else if let (Some(at), Some(own)) = (at, own)
            && !at.is_empty()
            && !own.is_empty()
            && at != own
            && let Some(item) = row_item(row, &barcodes)
            && !own_locations.contains_key(&item.itemnumber)
        {
            plan.items_taken.push(KohaItemTaken {
                item,
                own,
                since: today,
            });
        }
    }
}

fn had(code: &str) -> KohaPlaceHad {
    match code {
        "_ALL_" => KohaPlaceHad::Any,
        "_BLANK_" => KohaPlaceHad::Nowhere,
        code => KohaPlaceHad::At(code.to_owned()),
    }
}

fn given(code: &str) -> KohaPlaceGiven {
    match code {
        "_BLANK_" => KohaPlaceGiven::Nowhere,
        "_PERM_" => KohaPlaceGiven::Own,
        code if IN_PASSING.contains(&code) => KohaPlaceGiven::Passing(code.to_owned()),
        code => KohaPlaceGiven::At(code.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    #[test]
    fn the_rules_and_the_items_in_passing_come() {
        let dump = "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
             INSERT INTO `systempreferences` VALUES \
             ('UpdateItemLocationOnCheckin','_ALL_: CART\\n# nada\\nFIC: FIC\\ntexto\\n'),\
             ('UpdateItemLocationOnCheckout','PROC: _PERM_\\n_BLANK_: \\'NEW\\'\\nOLD: _BLANK_\\n');\n\
             CREATE TABLE `items` (`itemnumber` int, `barcode` varchar(20), \
             `location` varchar(80), `permanent_location` varchar(80));\n\
             INSERT INTO `items` VALUES (1,'0001','CART','FIC'),(2,'0002','CART','CART'),\
             (3,'0003','PROC',NULL),(4,'0004','FIC','GEN'),(5,'0005','FIC','FIC'),\
             (6,'0006','FIC',NULL);\n";
        let plan = plan(dump.as_bytes(), date(2026, 12, 22), &TimeZone::UTC).unwrap();
        let rule = |moment, from, to| KohaShelfRule { moment, from, to };
        assert_eq!(
            plan.shelf_rules,
            [
                rule(
                    DeskMoment::CheckIn,
                    KohaPlaceHad::Any,
                    KohaPlaceGiven::Passing("CART".to_owned())
                ),
                rule(
                    DeskMoment::CheckOut,
                    KohaPlaceHad::At("PROC".to_owned()),
                    KohaPlaceGiven::Own
                ),
                rule(
                    DeskMoment::CheckOut,
                    KohaPlaceHad::Nowhere,
                    KohaPlaceGiven::At("NEW".to_owned())
                ),
                rule(
                    DeskMoment::CheckOut,
                    KohaPlaceHad::At("OLD".to_owned()),
                    KohaPlaceGiven::Nowhere
                ),
            ]
        );
        assert_eq!(plan.shelf_rules_left, 2);
        let passing: Vec<_> = plan
            .items_in_passing
            .iter()
            .map(|passing| (passing.item.itemnumber, passing.own.as_deref()))
            .collect();
        assert_eq!(passing, [(1, Some("FIC")), (3, None)]);
        // The fourth was taken from `GEN` to `FIC`; the last two are in their own place.
        let taken: Vec<_> = (plan.items_taken.iter())
            .map(|taken| (taken.item.itemnumber, &*taken.own, taken.since))
            .collect();
        assert_eq!(taken, [(4, "GEN", date(2026, 12, 22))]);
    }
}
