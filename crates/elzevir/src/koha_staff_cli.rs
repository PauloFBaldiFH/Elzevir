// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff of `migrate-koha` and `switch-from-koha`: Koha's staff accounts and the
//! profiles they follow (docs/specs/operations/staff-profiles.md, items 16 to 20).

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaStaffMigrated, StaffLeftover};
use elzevir_store::ElzevirStore;

/// The accounts and profiles, in one command.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<KohaStaffMigrated, String> {
    let answer = store
        .submit(WriteCommand::Staff(StaffCommand::MigrateKoha(Box::new(
            plan.staff_accounts.clone(),
        ))))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::KohaStaffMigrated(done) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok(done)
}

/// The report: counts only, no login (item 20).
pub(crate) fn report(plan: &KohaPlan, done: &KohaStaffMigrated) -> String {
    let left = |why| plan.staff_left.get(&why).copied().unwrap_or(0);
    format!(
        "staff accounts: {} migrated ({} without a password, {} with their own permissions \
         past the profile limit), {} left out for a login in use, {} without Koha's staff \
         interface, {} without a login, {} with a login the Elzevir does not accept\n\
         staff profiles: {} created, {} existing used\n\
         report branches: {} granted from Koha's home library\n",
        done.accounts,
        done.without_password,
        done.own_permissions,
        done.logins_taken,
        left(StaffLeftover::NoStaffInterface),
        left(StaffLeftover::NoLogin),
        left(StaffLeftover::InvalidLogin),
        done.profiles_created,
        done.profiles_reused,
        done.report_branches,
    )
}
