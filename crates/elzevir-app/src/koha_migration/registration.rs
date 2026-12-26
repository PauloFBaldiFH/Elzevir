// SPDX-License-Identifier: GPL-3.0-or-later
//! Where new patrons who enrol themselves on the OPAC wait and which branches they choose
//! among, from Koha's codes to marks on the category and on the branches
//! (docs/specs/opac/patron-account.md, item 35).

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;

/// Marks the category of `PatronSelfRegistrationDefaultCategory` and the branches of
/// `PatronSelfRegistrationLibraryList`, only when Koha took registrations: otherwise the
/// category may be one of ordinary patrons, who would show as waiting for the staff.
///
/// Koha: `opac-memberentry.pl`, which finds the codes in the database, where case does not
/// count, and splits the list on `|`.
pub(super) fn read(rows: &std::collections::BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let value = |name| preference(rows, name).unwrap_or_default();
    if value("PatronSelfRegistration") != "1" {
        return;
    }
    let waits = value("PatronSelfRegistrationDefaultCategory");
    let waits = waits.trim();
    if waits.is_empty() {
        return;
    }
    for category in &mut plan.categories {
        category.registration_waits = category.code.eq_ignore_ascii_case(waits);
    }
    let listed = value("PatronSelfRegistrationLibraryList");
    for branch in &mut plan.branches {
        branch.registration_offered = listed
            .split('|')
            .any(|code| code.trim().eq_ignore_ascii_case(&branch.code));
    }
}
