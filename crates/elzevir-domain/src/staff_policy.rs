// SPDX-License-Identifier: GPL-3.0-or-later
//! How the library guards its staff accounts, as it chose: the `staff` domain of the choice
//! registry, resolved once for every reader (ADR 0021, items 1, 2 and 4;
//! docs/specs/operations/policy-choices.md, item 42).

use elzevir_data::policy_choice::ChoiceKey;

use crate::policy::{Resolved, Source, koha_boolean};

/// The institution row of the domain, `staff_settings`: a column per choice, `None` where the
/// library saved nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaffRow {
    /// `staff.accounts.protect_system_accounts` (Koha: `ProtectSuperlibrarianPrivileges`).
    pub protect_system_accounts: Option<bool>,
    /// `staff.accounts.record_sign_ins` (Koha: `AuthSuccessLog`).
    pub record_sign_ins: Option<bool>,
    /// The version of the row, raised by each change.
    pub row_version: i64,
}

impl StaffRow {
    /// A row where the library saved nothing.
    pub const EMPTY: Self = Self {
        protect_system_accounts: None,
        record_sign_ins: None,
        row_version: 0,
    };

    /// The value saved in `column`, with the row's version as its source, or `koha`.
    const fn saved_or(&self, column: Option<bool>, koha: bool) -> Resolved<bool> {
        match column {
            Some(value) => Resolved {
                value,
                source: Source::Institution {
                    row_version: self.row_version,
                },
            },
            None => Resolved::koha_default(koha),
        }
    }
}

/// The policy of the staff accounts in force, each value with its source. `elzevir.toml` has
/// no key for these choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaffPolicy {
    protect_system_accounts: Resolved<bool>,
    record_sign_ins: Resolved<bool>,
}

impl StaffPolicy {
    /// The row's value, or Koha's default where the library saved nothing.
    #[must_use]
    pub const fn resolve(row: &StaffRow) -> Self {
        Self {
            protect_system_accounts: row.saved_or(
                row.protect_system_accounts,
                koha_boolean(ChoiceKey::ProtectSystemAccounts),
            ),
            record_sign_ins: row.saved_or(
                row.record_sign_ins,
                koha_boolean(ChoiceKey::RecordSignIns),
            ),
        }
    }

    /// Koha's defaults, with nothing saved.
    #[must_use]
    pub const fn koha_defaults() -> Self {
        Self::resolve(&StaffRow::EMPTY)
    }

    /// Whether only who administers the system changes the accounts that administer it
    /// (Koha: `ProtectSuperlibrarianPrivileges`, on).
    #[must_use]
    pub const fn protect_system_accounts(&self) -> Resolved<bool> {
        self.protect_system_accounts
    }

    /// Whether a staff sign-in that works is recorded (Koha: `AuthSuccessLog`, off).
    #[must_use]
    pub const fn record_sign_ins(&self) -> Resolved<bool> {
        self.record_sign_ins
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koha_guards_who_administers_and_records_no_sign_in() {
        let policy = StaffPolicy::koha_defaults();
        assert_eq!(
            policy.protect_system_accounts(),
            Resolved::koha_default(true)
        );
        assert_eq!(policy.record_sign_ins(), Resolved::koha_default(false));
    }

    #[test]
    fn a_saved_value_wins_with_the_rows_version() {
        let policy = StaffPolicy::resolve(&StaffRow {
            protect_system_accounts: Some(false),
            row_version: 3,
            ..StaffRow::EMPTY
        });
        let held = policy.protect_system_accounts();
        assert_eq!(
            (held.value, held.source),
            (false, Source::Institution { row_version: 3 })
        );
        assert_eq!(policy.record_sign_ins(), Resolved::koha_default(false));
    }
}
