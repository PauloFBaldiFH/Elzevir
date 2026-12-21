// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the local procedures in docs/specs/interface/contextual-help.md.

use crate::staff::{Permission, StaffAccount, StaffIdentity};

/// Stages that share the guided circulation report access policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportStep {
    /// Describe a branch comparison.
    Request,
    /// Review columns, dates and the filter parameter.
    Editor,
    /// Read the last executed preview.
    Preview,
}

/// Procedures available to a cataloguer at the digital deposit desk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepositStep {
    /// Start a draft and check publication requirements.
    Publication,
    /// Choose the role and access of a logical file.
    File,
    /// Upload or withdraw a file version.
    Version,
    /// Associate the deposit with a digital collection.
    Collection,
}

/// A documented staff task or the explicit lack of guidance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Finding catalog entries from the staff bar.
    Search,
    /// Combining conditions in the advanced panel.
    Advanced,
    /// Preparing photographs for review.
    Photos,
    /// Continuing work after exhausting the daily allowance.
    Daily,
    /// Choosing an institution capture profile.
    Settings,
    /// Help for a circulation comparison. Also requires assigned branches.
    CirculationReport(ReportStep),
    /// Local instructions for the staff repository desk.
    Deposit(DepositStep),
    /// A screen with no documented procedure.
    Other,
}

impl Topic {
    /// Require both the session grant and the current directory grant.
    #[must_use]
    pub fn allowed(self, operator: &StaffIdentity, account: &StaffAccount) -> bool {
        let granted = |right| operator.can(right) && account.permissions.contains(&right);
        match self {
            Self::CirculationReport(_) => crate::reports::guided::allowed(operator, account),
            _ if !account.active
                || operator.id != account.id
                || operator.login != account.login
                || !granted(Permission::StaffInterface) =>
            {
                false
            }
            Self::Search | Self::Advanced | Self::Other => true,
            Self::Photos | Self::Daily | Self::Deposit(_) => granted(Permission::Cataloguing),
            Self::Settings => granted(Permission::Administration),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staff::StaffId;

    #[test]
    fn contextual_report_help_requires_every_grant_in_both_snapshots() {
        let mut operator = StaffIdentity {
            id: StaffId(8),
            login: "reporter".into(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::ReportStudio,
            ]
            .into(),
        };
        let mut account = StaffAccount {
            id: operator.id,
            login: operator.login.clone(),
            password_hash: String::new(),
            active: true,
            permissions: operator.permissions.clone(),
        };
        for step in [ReportStep::Request, ReportStep::Editor, ReportStep::Preview] {
            let topic = Topic::CirculationReport(step);
            assert!(topic.allowed(&operator, &account));
            for right in operator.permissions.clone() {
                account.permissions.remove(&right);
                assert!(!topic.allowed(&operator, &account));
                account.permissions.insert(right);
                operator.permissions.remove(&right);
                assert!(!topic.allowed(&operator, &account));
                operator.permissions.insert(right);
            }
            account.id = StaffId(9);
            assert!(!topic.allowed(&operator, &account));
            account.id = operator.id;
            account.active = false;
            assert!(!topic.allowed(&operator, &account));
            account.active = true;
        }
    }

    #[test]
    fn contextual_help_requires_the_same_active_account_and_both_grants() {
        let mut operator = StaffIdentity {
            id: StaffId(7),
            login: "desk".into(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        };
        let mut account = StaffAccount {
            id: operator.id,
            login: operator.login.clone(),
            password_hash: String::new(),
            active: true,
            permissions: operator.permissions.clone(),
        };
        for topic in [
            Topic::Photos,
            Topic::Daily,
            Topic::Deposit(DepositStep::Publication),
            Topic::Deposit(DepositStep::File),
            Topic::Deposit(DepositStep::Version),
            Topic::Deposit(DepositStep::Collection),
        ] {
            assert!(topic.allowed(&operator, &account));
            account.permissions.remove(&Permission::Cataloguing);
            assert!(!topic.allowed(&operator, &account));
            account.permissions.insert(Permission::Cataloguing);
            operator.permissions.remove(&Permission::Cataloguing);
            assert!(!topic.allowed(&operator, &account));
            operator.permissions.insert(Permission::Cataloguing);
            account.active = false;
            assert!(!topic.allowed(&operator, &account));
            account.active = true;
        }
        account.active = false;
        assert!(!Topic::Search.allowed(&operator, &account));
        account.active = true;
        account.id = StaffId(8);
        assert!(!Topic::Search.allowed(&operator, &account));
        account.id = operator.id;
        account.permissions.remove(&Permission::StaffInterface);
        assert!(!Topic::Search.allowed(&operator, &account));
    }
}
