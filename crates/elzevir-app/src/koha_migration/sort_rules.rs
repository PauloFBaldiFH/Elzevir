// SPDX-License-Identifier: GPL-3.0-or-later
//! The bins of the sorter (`SIP2SortBinMapping`), read for the switch
//! (docs/specs/circulation/sip2.md, item 52).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use crate::sort_bins::{ClassEnd, ClassNumber, MAX_BIN_NAME};

/// What an item is asked for, by Koha's code; `false` asks for another one.
pub type KohaTest = (bool, String);

/// A line of `SIP2SortBinMapping`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSortRule {
    /// The branch of the terminals.
    pub branch: String,
    /// The bin.
    pub bin: String,
    /// `itype`.
    pub item_type: Option<KohaTest>,
    /// `ccode`.
    pub collection: Option<KohaTest>,
    /// `location` or `permanent_location`.
    pub location: Option<KohaTest>,
    /// `homebranch`.
    pub home: Option<KohaTest>,
    /// `itemcallnumber` with `>=` or `>`.
    pub from: Option<ClassEnd>,
    /// `itemcallnumber` with `<=` or `<`.
    pub to: Option<ClassEnd>,
}

/// Reads the rules, in their order. A line Koha skips is skipped; one Koha follows and that
/// asks for what is not known here is counted for the report.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let written = preference(tables, "SIP2SortBinMapping").unwrap_or_default();
    for line in written.lines() {
        let blank = line.trim_start();
        if blank.is_empty() || blank.starts_with('#') {
            continue;
        }
        match rule(line.trim_end()) {
            Some(rule) => plan.sort_rules.push(rule),
            None => plan.sort_rules_left += 1,
        }
    }
}

fn rule(line: &str) -> Option<KohaSortRule> {
    let fields: Vec<&str> = line.split(':').collect();
    let [branch, tests @ .., bin] = fields.as_slice() else {
        return None;
    };
    let (tests, rest) = tests.as_chunks::<3>();
    if tests.is_empty() || !rest.is_empty() || bin.is_empty() || bin.chars().count() > MAX_BIN_NAME
    {
        return None;
    }
    let mut rule = KohaSortRule {
        branch: (*branch).to_owned(),
        bin: (*bin).to_owned(),
        ..KohaSortRule::default()
    };
    for [field, comparator, value] in tests {
        let is = match *comparator {
            "eq" | "=" => Some(true),
            "ne" | "!=" => Some(false),
            _ => None,
        };
        let named = || match value.strip_prefix('$') {
            None if !value.is_empty() => Some((is?, (*value).to_owned())),
            // What was just returned is at the branch of the terminal.
            Some("holdingbranch") if *field == "homebranch" => Some((is?, (*branch).to_owned())),
            _ => None,
        };
        // Two tests of one thing have no place in a rule here.
        let kept = match *field {
            "itype" => rule.item_type.replace(named()?).is_none(),
            "ccode" => rule.collection.replace(named()?).is_none(),
            "location" | "permanent_location" => rule.location.replace(named()?).is_none(),
            "homebranch" => rule.home.replace(named()?).is_none(),
            "itemcallnumber" => {
                let end = |included| {
                    let number = ClassNumber::parse(value).ok()?;
                    Some(ClassEnd { number, included })
                };
                match *comparator {
                    ">=" => rule.from.replace(end(true)?).is_none(),
                    ">" => rule.from.replace(end(false)?).is_none(),
                    "<=" => rule.to.replace(end(true)?).is_none(),
                    "<" => rule.to.replace(end(false)?).is_none(),
                    _ => return None,
                }
            }
            _ => return None,
        };
        if !kept {
            return None;
        }
    }
    Some(rule)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    #[test]
    fn the_lines_known_here_come_in_order() {
        let dump = "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
             INSERT INTO `systempreferences` VALUES ('SIP2SortBinMapping',\
             '# caixas\\r\\n\\r\\nNORTH:itype:eq:BK:ccode:ne:TEEN:1\\r\\n\
             NORTH:itemcallnumber:>=:339.6:itemcallnumber:<:400:2\\r\\n\
             SOUTH:homebranch:ne:$holdingbranch:X\\r\\n\
             NORTH:itype:eq:3\\nNORTH:price:>:10:4\\nNORTH:itype:<:10:4\\n\
             NORTH:itype:ne:BK:itype:ne:CD:5\\nNORTH:itemcallnumber:<:R 8:6\\n\
             NORTH:1\\nNORTH:location:eq::7\\n');\n";
        let plan = plan(dump.as_bytes(), date(2026, 12, 26), &TimeZone::UTC).unwrap();
        let test = |is, code: &str| Some((is, code.to_owned()));
        let end = |number: &str, included| {
            Some(ClassEnd {
                number: ClassNumber::parse(number).unwrap(),
                included,
            })
        };
        let rule = |branch: &str, bin: &str| KohaSortRule {
            branch: branch.to_owned(),
            bin: bin.to_owned(),
            ..KohaSortRule::default()
        };
        assert_eq!(
            plan.sort_rules,
            [
                KohaSortRule {
                    item_type: test(true, "BK"),
                    collection: test(false, "TEEN"),
                    ..rule("NORTH", "1")
                },
                KohaSortRule {
                    from: end("339.6", true),
                    to: end("400", false),
                    ..rule("NORTH", "2")
                },
                KohaSortRule {
                    home: test(false, "SOUTH"),
                    ..rule("SOUTH", "X")
                },
            ]
        );
        assert_eq!(plan.sort_rules_left, 7);
    }
}
