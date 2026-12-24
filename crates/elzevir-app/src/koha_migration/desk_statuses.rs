// SPDX-License-Identifier: GPL-3.0-or-later
//! The status an item gets at the desk in Koha, for the switch
//! (docs/specs/circulation/lost-items.md, item 2a).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use crate::desk_statuses::{DeskMoment, DeskStatusRule, checked};

/// A rule of an item type, by Koha's code, or of every type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaDeskStatus {
    /// `itemtype`; `None` for `_ALL_`.
    pub item_type: Option<String>,
    /// The rule, still without its policy.
    pub rule: DeskStatusRule,
}

/// Reads `UpdateNotForLoanStatusOnCheckin`, by item type, and
/// `UpdateNotForLoanStatusOnCheckout`, one list for every item. What cannot be read is
/// counted, for the report.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    if let Some(written) = preference(tables, "UpdateNotForLoanStatusOnCheckin") {
        let mut item_type = None;
        for line in lines(&written) {
            let nested = line.starts_with([' ', '\t']);
            match pair(line) {
                Some((name, "")) if !nested => item_type = Some(name.to_owned()),
                Some((from, to)) if nested && item_type.is_some() => {
                    let item_type = item_type.clone().filter(|name| name != "_ALL_");
                    keep(plan, DeskMoment::CheckIn, item_type, (from, to));
                }
                _ => plan.desk_statuses_left += 1,
            }
        }
    }
    if let Some(written) = preference(tables, "UpdateNotForLoanStatusOnCheckout") {
        for line in lines(&written) {
            match pair(line) {
                Some(rule) => keep(plan, DeskMoment::CheckOut, None, rule),
                None => plan.desk_statuses_left += 1,
            }
        }
    }
}

/// The lines of the YAML mapping, without comments.
fn lines(written: &str) -> impl Iterator<Item = &str> {
    written.lines().filter(|line| {
        let line = line.trim();
        !(line.is_empty() || line.starts_with('#') || line == "---")
    })
}

/// `name: value`, each without quotes.
fn pair(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    Some((bare(name), bare(value)))
}

fn bare(text: &str) -> &str {
    text.trim().trim_matches(['"', '\''])
}

fn keep(
    plan: &mut KohaPlan,
    moment: DeskMoment,
    item_type: Option<String>,
    (from, to): (&str, &str),
) {
    let to = match to {
        "ONLYMESSAGE" => Some(None),
        number => number.parse().ok().map(Some),
    };
    let rule = from.parse().ok().zip(to).map(|(from, to)| DeskStatusRule {
        moment,
        policy: None,
        from,
        to,
    });
    match rule.filter(|rule| checked(rule).is_ok()) {
        Some(rule) => plan.desk_statuses.push(KohaDeskStatus { item_type, rule }),
        None => plan.desk_statuses_left += 1,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    fn read(check_in: &str, check_out: &str) -> KohaPlan {
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
             INSERT INTO `systempreferences` VALUES \
             ('UpdateNotForLoanStatusOnCheckin','{check_in}'),\
             ('UpdateNotForLoanStatusOnCheckout','{check_out}');\n"
        );
        plan(dump.as_bytes(), date(2026, 12, 22), &TimeZone::UTC).unwrap()
    }

    #[test]
    fn the_rules_come_by_item_type_and_for_all() {
        let plan = read(
            "_ALL_:\\n  -1: 0\\nLIV:\\n  2: 0\\n  \"3\": ONLYMESSAGE\\n",
            "-1: 0\\n",
        );
        let rule = |moment, item_type: Option<&str>, from, to| KohaDeskStatus {
            item_type: item_type.map(str::to_owned),
            rule: DeskStatusRule {
                moment,
                policy: None,
                from,
                to,
            },
        };
        assert_eq!(
            plan.desk_statuses,
            [
                rule(DeskMoment::CheckIn, None, -1, Some(0)),
                rule(DeskMoment::CheckIn, Some("LIV"), 2, Some(0)),
                rule(DeskMoment::CheckIn, Some("LIV"), 3, None),
                rule(DeskMoment::CheckOut, None, -1, Some(0)),
            ]
        );
        assert_eq!(plan.desk_statuses_left, 0);
    }

    #[test]
    fn what_cannot_be_read_is_counted() {
        let plan = read(
            "  1: 0\\n_ALL_:\\n  1: 1\\n  1: perdido\\ntexto\\n",
            "1: ONLYMESSAGE\\n# nada\\n",
        );
        assert_eq!(plan.desk_statuses, []);
        assert_eq!(plan.desk_statuses_left, 5);
        assert_eq!(read("", "").desk_statuses_left, 0);
    }
}
