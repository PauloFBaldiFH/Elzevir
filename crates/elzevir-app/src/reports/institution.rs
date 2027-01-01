// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of the institution and their groups (docs/specs/operations/reports.md, "Reports
//! of the institution").

use std::collections::BTreeSet;

use super::studio::SavedReport;
use crate::staff::Permission;

/// The most reports the institution keeps.
pub const MOST_REPORTS: usize = 1000;
/// The longest name of a group, in characters.
pub const GROUP_NAME: usize = 60;

/// Whether an account with these permissions runs the reports of the institution. Whoever writes
/// reports runs them.
#[must_use]
pub fn may_run(granted: &BTreeSet<Permission>) -> bool {
    granted.contains(&Permission::RunReports) || granted.contains(&Permission::ReportStudio)
}

/// Where a report stands among those of the institution: two levels, as in Koha.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shelf {
    /// The name of the group.
    pub group: String,
    /// The name of the subgroup inside it, if the report is in one.
    pub subgroup: Option<String>,
}

impl Shelf {
    /// The shelf a person wrote: nowhere without a group, whose subgroup would hang from
    /// nothing. `None` when a name does not fit.
    #[must_use]
    pub fn written(group: &str, subgroup: &str) -> Option<Option<Self>> {
        match (group.trim(), subgroup.trim()) {
            ("", "") => Some(None),
            ("", _) => None,
            (group, subgroup) => {
                let subgroup = (!subgroup.is_empty())
                    .then(|| group_name(subgroup).ok_or(()))
                    .transpose()
                    .ok()?;
                Some(Some(Self {
                    group: group_name(group)?,
                    subgroup,
                }))
            }
        }
    }
}

/// The name of a group as it is kept, or nothing when it is empty, too long, or not one line.
#[must_use]
pub fn group_name(name: &str) -> Option<String> {
    let name = name.trim();
    let fits = !name.is_empty()
        && name.chars().count() <= GROUP_NAME
        && !name.chars().any(char::is_control);
    fits.then(|| name.to_owned())
}

/// The number of a group or of a subgroup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub i64);

/// A group or a subgroup, with a report or without.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Its number.
    pub id: GroupId,
    /// The group a subgroup is in.
    pub parent: Option<GroupId>,
    /// Its name.
    pub name: String,
    /// How many reports stand in it, those of its subgroups included.
    pub reports: u64,
}

/// A change to a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupChange {
    /// Gives it another name. A name already in the same place joins the two.
    Rename(String),
    /// Removes it with its subgroups; their reports stay, with no group.
    Remove,
}

/// A report of the institution as it is listed.
#[derive(Clone, Debug, PartialEq)]
pub struct InstitutionReport {
    /// The report. Its category is empty: a shelf takes the place of one.
    pub saved: SavedReport,
    /// Where it stands.
    pub shelf: Option<Shelf>,
}

/// Why a change to a report was not made, when the person can do something about it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReportRefusal {
    /// Another revision was saved since this one was opened.
    #[error("a newer revision was saved at {at}")]
    Behind {
        /// The login of who saved it, if the account is still there.
        by: Option<String>,
        /// When, in UTC.
        at: String,
    },
    /// A report of the same place has this title.
    #[error("another report has this title")]
    Taken,
    /// The institution, or the person, already has as many reports as there can be.
    #[error("there are already {most} reports")]
    Full {
        /// How many there can be.
        most: usize,
    },
    /// The report has as many kept results as it can.
    #[error("{most} results of this report are kept")]
    ManyKept {
        /// How many there can be.
        most: usize,
    },
    /// The account has as many keys as it can.
    #[error("the account already has {most} keys")]
    ManyKeys {
        /// How many there can be.
        most: usize,
    },
    /// The report has as many schedules as it can.
    #[error("the report already has {most} schedules")]
    ManySchedules {
        /// How many there can be.
        most: usize,
    },
    /// A destination has this name.
    #[error("another destination has this name")]
    TakenDestination,
    /// Someone else changed it since the form was opened.
    #[error("someone else changed it since it was read")]
    Stale,
    /// The institution has as many destinations as it can.
    #[error("there are already {most} destinations")]
    ManyDestinations {
        /// How many there can be.
        most: usize,
    },
    /// The report reads what the public may not.
    #[error("the report cannot be public")]
    NotPublic(super::address::NotPublic),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shelf_needs_a_group_and_names_that_fit() {
        let written = |group: &str, subgroup: &str| Shelf::written(group, subgroup);
        assert_eq!(written(" ", ""), Some(None));
        assert_eq!(
            written(" Desk ", " Fines "),
            Some(Some(Shelf {
                group: "Desk".to_owned(),
                subgroup: Some("Fines".to_owned()),
            }))
        );
        assert_eq!(
            written("Desk", " "),
            Some(Some(Shelf {
                group: "Desk".to_owned(),
                subgroup: None,
            }))
        );
        let long = "é".repeat(GROUP_NAME);
        assert!(written(&long, &long).is_some());
        for (group, subgroup) in [
            ("", "Fines"),
            ("Two\nlines", ""),
            ("Desk", "Two\nlines"),
            (&*format!("{long}é"), ""),
        ] {
            assert_eq!(written(group, subgroup), None, "{group:?} {subgroup:?}");
        }
    }
}
