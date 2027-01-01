// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff profiles page (docs/specs/operations/staff-profiles.md, item 8).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The profiles, a form for a new one, and the profile each account follows.
#[derive(Template)]
#[template(path = "staff_profiles.html")]
pub struct StaffProfilesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Every profile, by name.
    pub profiles: Vec<ProfileView>,
    /// The profiles with a permission that no person chose yet (item 44).
    pub undecided: Vec<UndecidedView>,
    /// The boxes of a new profile, none ticked.
    pub blank: Vec<PermissionBox>,
    /// Every staff account, by login.
    pub members: Vec<MemberView>,
    /// What the last change did.
    pub notices: Vec<Notice>,
}

/// One profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileView {
    /// Profile id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// One box per permission.
    pub boxes: Vec<PermissionBox>,
    /// How many accounts follow it, as shown.
    pub accounts: String,
    /// The mark of the profile as read, which the form sends back.
    pub read: String,
    /// Whether it requires the second factor; `None` when the library uses none, or asks
    /// everybody (docs/specs/operations/second-factor.md, item 2).
    pub second_factor: Option<bool>,
}

/// A profile that got a permission without anyone's choice (item 44).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndecidedView {
    /// Profile id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// The permissions, as shown.
    pub permissions: String,
}

/// One permission as a box to tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionBox {
    /// The stored name, sent by the form.
    pub value: &'static str,
    /// The name shown.
    pub label: String,
    /// What it allows, on which screens, and its risk (item 45).
    pub about: String,
    /// Whether it is ticked.
    pub checked: bool,
    /// Whether it is of a module that is off: the form keeps it, and shows nothing.
    pub hidden: bool,
}

/// One staff account and the profiles it may follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberView {
    /// Account id.
    pub id: i64,
    /// Login name.
    pub login: String,
    /// Whether it keeps its own permissions, with no profile.
    pub own: bool,
    /// The profiles, the one it follows selected.
    pub profiles: Vec<DeskOption>,
    /// What it may do now, as shown.
    pub permissions: String,
    /// Whether it may log in.
    pub active: bool,
    /// Whether it is marked as emergency access.
    pub emergency: bool,
}
