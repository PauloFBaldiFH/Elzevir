// SPDX-License-Identifier: GPL-3.0-or-later
//! The items Koha does not renew (`ItemsDeniedRenewal`), for the switch
//! (docs/specs/circulation/renewal.md, item 9b).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::KohaPlan;
use super::desk_statuses::lines;
use super::dump::{Row, Table};
use super::transfer_limits::preference;

/// The column of `items` a condition reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaNoRenewalField {
    /// `location`.
    Location,
    /// `ccode`.
    Collection,
    /// `itype`.
    ItemType,
    /// `itemlost`.
    Lost,
    /// `damaged`.
    Damaged,
    /// `withdrawn`.
    Withdrawn,
    /// `notforloan`.
    NotForLoan,
}

/// One value of one column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaNoRenewal {
    /// The column.
    pub field: KohaNoRenewalField,
    /// Its value; `None` for an item without one.
    pub value: Option<String>,
}

fn field(column: &str) -> Option<KohaNoRenewalField> {
    Some(match column {
        "location" => KohaNoRenewalField::Location,
        "ccode" => KohaNoRenewalField::Collection,
        "itype" => KohaNoRenewalField::ItemType,
        "itemlost" => KohaNoRenewalField::Lost,
        "damaged" => KohaNoRenewalField::Damaged,
        "withdrawn" => KohaNoRenewalField::Withdrawn,
        "notforloan" => KohaNoRenewalField::NotForLoan,
        _ => return None,
    })
}

/// A value of a YAML list: `null` and `~` are an item without one, unless quoted. `NULL`, as
/// Koha's own help writes it, is read by Koha as a code of that name, so it stays one here
/// and the report counts it as unknown (`koha-no-renewal-oracle.tsv`).
fn value(written: &str) -> Option<String> {
    match written {
        "" | "~" | "null" => None,
        _ => Some(written.trim_matches(['"', '\'']).to_owned()),
    }
}

/// Reads the preference, `column: [value, value]` or the same with one value on each line.
/// A line for another column, or that cannot be read, is counted for the report.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let Some(written) = preference(tables, "ItemsDeniedRenewal") else {
        return;
    };
    let mut open = None;
    for line in lines(&written) {
        let line = line.trim();
        if let Some(item) = line.strip_prefix('-') {
            match open {
                Some(field) => plan.no_renewals.push(KohaNoRenewal {
                    field,
                    value: value(item.trim()),
                }),
                None => plan.no_renewals_left += 1,
            }
            continue;
        }
        let Some((column, listed)) = line.split_once(':') else {
            plan.no_renewals_left += 1;
            continue;
        };
        let read = field(column.trim().trim_matches(['"', '\'']));
        let listed = listed.trim();
        open = read.filter(|_| listed.is_empty());
        let values = listed
            .strip_prefix('[')
            .and_then(|listed| listed.strip_suffix(']'));
        match (read, values) {
            (Some(field), Some(values)) if !values.trim().is_empty() => {
                plan.no_renewals
                    .extend(values.split(',').map(|written| KohaNoRenewal {
                        field,
                        value: value(written.trim()),
                    }));
            }
            (Some(_), Some(_)) => {}
            (Some(_), None) if listed.is_empty() => {}
            _ => plan.no_renewals_left += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    #[test]
    fn the_columns_known_here_come_and_the_others_are_counted() {
        let dump = "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
             INSERT INTO `systempreferences` VALUES ('ItemsDeniedRenewal',\
             'ccode: [NEWFIC,null,NULL,\\'DVD\\']\nwithdrawn: [1]\nlocation:\n  - PROC\n  - ~\n\
             itemnotes: [x]\nitype: []\ntexto\n');\n";
        let plan = plan(dump.as_bytes(), date(2026, 12, 22), &TimeZone::UTC).unwrap();
        let read: Vec<_> = plan
            .no_renewals
            .iter()
            .map(|condition| (condition.field, condition.value.as_deref()))
            .collect();
        assert_eq!(
            read,
            [
                (KohaNoRenewalField::Collection, Some("NEWFIC")),
                (KohaNoRenewalField::Collection, None),
                (KohaNoRenewalField::Collection, Some("NULL")),
                (KohaNoRenewalField::Collection, Some("DVD")),
                (KohaNoRenewalField::Withdrawn, Some("1")),
                (KohaNoRenewalField::Location, Some("PROC")),
                (KohaNoRenewalField::Location, None),
            ]
        );
        assert_eq!(plan.no_renewals_left, 2);
    }
}
