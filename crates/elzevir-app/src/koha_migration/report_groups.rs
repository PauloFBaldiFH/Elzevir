// SPDX-License-Identifier: GPL-3.0-or-later
//! The groups and subgroups of Koha's saved reports (`REPORT_GROUP` and `REPORT_SUBGROUP` in
//! `authorised_values`), which come by their names (docs/specs/operations/reports.md,
//! "Reports of the institution", item 8).

use std::collections::{BTreeMap, BTreeSet};

use super::dump::{Row, Table};
use super::{KohaPlan, text};
use crate::reports::institution::{GROUP_NAME, Shelf, group_name};

/// The name as Elzevir keeps it, cut when it is too long.
fn name(row: &Row) -> Option<String> {
    let whole = text(row, "lib")?;
    group_name(&whole.trim().chars().take(GROUP_NAME).collect::<String>())
}

/// Reads the groups into the plan, each before its subgroups. One without a name, or a
/// subgroup of a group that is not there, is only counted.
///
/// Koha: `C4::Reports::Guided::get_report_groups` (`lib_opac` of a subgroup is the code of
/// its group).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::AuthorisedValues)
        .map_or(&[][..], Vec::as_slice);
    let of = |category: &'static str| {
        rows.iter()
            .filter(move |row| text(row, "category").as_deref() == Some(category))
    };
    let mut groups = BTreeMap::new();
    let mut shelves = BTreeSet::new();
    for row in of("REPORT_GROUP") {
        let (Some(code), Some(group)) = (text(row, "authorised_value"), name(row)) else {
            plan.report_groups_left += 1;
            continue;
        };
        shelves.insert(Shelf {
            group: group.clone(),
            subgroup: None,
        });
        groups.insert(code, group);
    }
    for row in of("REPORT_SUBGROUP") {
        let group = text(row, "lib_opac").and_then(|code| groups.get(&code));
        match (group, name(row)) {
            (Some(group), Some(subgroup)) => {
                shelves.insert(Shelf {
                    group: group.clone(),
                    subgroup: Some(subgroup),
                });
            }
            _ => plan.report_groups_left += 1,
        }
    }
    plan.report_groups = shelves.into_iter().collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_of_reports_come_by_name_each_subgroup_in_its_group() {
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `authorised_values` (`id` int, `category` varchar(32), \
             `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));\n\
             INSERT INTO `authorised_values` VALUES \
             (1,'REPORT_SUBGROUP','W','Weekly','C'),(2,'REPORT_GROUP','C',' Circulation ',NULL),\
             (3,'REPORT_GROUP','E','',NULL),(4,'REPORT_SUBGROUP','X','Lost','NONE'),\
             (5,'REPORT_SUBGROUP','Y','Orphan',NULL),(6,'LOC','C','Shelves',NULL),\
             (7,'REPORT_GROUP','L','{long}',NULL);\n",
            long = "x".repeat(GROUP_NAME + 1),
        );
        let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
        let plan =
            super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 12, 3), &zone).unwrap();
        let shelf = |group: &str, subgroup: Option<&str>| Shelf {
            group: group.to_owned(),
            subgroup: subgroup.map(str::to_owned),
        };
        assert_eq!(
            plan.report_groups,
            [
                shelf("Circulation", None),
                shelf("Circulation", Some("Weekly")),
                shelf(&"x".repeat(GROUP_NAME), None),
            ]
        );
        assert_eq!(plan.report_groups_left, 3);
    }
}
