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
    // Profile names are the switch's own or the library's, never a person's.
    let to_confirm: Vec<String> = done
        .to_confirm
        .iter()
        .map(|(profile, permissions)| {
            let names: Vec<&str> = permissions.iter().map(|one| one.as_str()).collect();
            format!(
                "to confirm on the staff profiles page: {profile} got {}\n",
                names.join(", ")
            )
        })
        .collect();
    let to_confirm = to_confirm.concat();
    format!(
        "staff accounts: {} migrated ({} without a password, {} with their own permissions \
         past the profile limit), {} left out for a login in use, {} without Koha's staff \
         interface, {} without a login, {} with a login the Elzevir does not accept\n\
         staff profiles: {} created, {} existing used\n\
         report branches: {} granted from Koha's home library\n\
         accounts that work only at Koha's home library: {}\n\
         accounts Koha had locked, which come disabled: {}\n{to_confirm}",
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
        done.limited,
        done.locked,
    )
}
