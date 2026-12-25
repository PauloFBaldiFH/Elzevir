// SPDX-License-Identifier: GPL-3.0-or-later
//! The groups of reports in `switch-from-koha`: Koha's groups and subgroups come by name, so
//! the reports of the institution have their shelves (docs/specs/operations/reports.md,
//! "Reports of the institution", item 8).

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::KohaPlan;
use elzevir_store::ElzevirStore;

/// Creates the groups and tells what came. The reports themselves stay in Koha.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let brought = if plan.report_groups.is_empty() {
        0
    } else {
        let answer = store
            .submit(WriteCommand::BringReportGroups(plan.report_groups.clone()))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::ReportGroupsBrought(brought) = answer else {
            return Err(format!("unexpected answer {answer:?}"));
        };
        brought
    };
    Ok(format!(
        "groups of reports: {brought} brought from Koha by name, {} already here, {} without a \
         name or a group left out\n",
        plan.report_groups.len().saturating_sub(brought),
        plan.report_groups_left
    ))
}
