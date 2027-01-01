// SPDX-License-Identifier: GPL-3.0-or-later
//! One staff account and its report branches
//! (docs/specs/operations/staff-profiles.md, items 31 to 37).

use askama::Template;

use crate::{AccountSignIn, I18n, Notice};

/// The account, its report branches as boxes, and the confirmation of a revocation.
#[derive(Template)]
#[template(path = "staff_account.html")]
pub struct StaffAccountPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The account's id, for the addresses.
    pub id: i64,
    /// Its login.
    pub login: String,
    /// The profile it follows, or "own permissions", in words.
    pub profile: String,
    /// Whether it is enabled, in words.
    pub standing: String,
    /// Whether it is marked as emergency access (item 62).
    pub emergency: bool,
    /// Whether the library can count on it: marked, enabled and managing the staff accounts
    /// (item 63).
    pub way_in: bool,
    /// Its links to the institution's sign-in; `None` where none is offered
    /// (docs/specs/operations/institutional-login.md, items 18 and 19).
    pub sign_in: Option<AccountSignIn>,
    /// Its second factor; `None` where nobody uses one
    /// (docs/specs/operations/second-factor.md, item 16).
    pub code: Option<crate::AccountCode>,
    /// Where the account's permissions hold; `None` in an institution with one branch or
    /// none, where there is nothing to choose (item 42a).
    pub reach: Option<ReachView>,
    /// What the report branches change, and how many are granted.
    pub scope: String,
    /// Set when the account lacks circulation, which the report pages ask (item 32).
    pub without_circulation: Option<String>,
    /// Set on the session's own account: why its boxes cannot widen it (item 34).
    pub own: Option<String>,
    /// Every branch, by name.
    pub branches: Vec<BranchBox>,
    /// Branches a change would revoke, waiting for the confirmation (item 33).
    pub revoking: Vec<String>,
    /// What the last change did.
    pub notices: Vec<Notice>,
}

/// Where the account's permissions hold, and the form that changes it (item 42a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachView {
    /// Where they hold now, in words.
    pub now: String,
    /// Whether the account is limited to some branches.
    pub limited: bool,
    /// Every branch, by name, ticked when it is in the reach.
    pub branches: Vec<BranchBox>,
    /// Set on the session's own account, which cannot change it: why.
    pub own: Option<String>,
}

/// One branch and whether the account holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchBox {
    /// Branch id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Ticked: granted now, or kept ticked while a revocation waits for confirmation.
    pub ticked: bool,
}
