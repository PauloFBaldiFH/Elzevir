// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the local procedures in docs/specs/interface/contextual-help.md.

use crate::staff::{Permission, StaffAccount, StaffIdentity};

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
    /// A screen with no documented procedure.
    Other,
}

impl Topic {
    /// Require both the session grant and the current directory grant.
    #[must_use]
    pub fn allowed(self, operator: &StaffIdentity, account: &StaffAccount) -> bool {
        let granted = |right| operator.can(right) && account.permissions.contains(&right);
        account.active
            && operator.id == account.id
            && operator.login == account.login
            && granted(Permission::StaffInterface)
            && match self {
                Self::Search | Self::Advanced | Self::Other => true,
                Self::Photos | Self::Daily => granted(Permission::Cataloguing),
                Self::Settings => granted(Permission::Administration),
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staff::StaffId;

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
        let topic = Topic::Photos;
        assert!(topic.allowed(&operator, &account));
        account.permissions.remove(&Permission::Cataloguing);
        assert!(!topic.allowed(&operator, &account));
        account.permissions.insert(Permission::Cataloguing);
        operator.permissions.remove(&Permission::Cataloguing);
        assert!(!topic.allowed(&operator, &account));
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
