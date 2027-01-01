// SPDX-License-Identifier: GPL-3.0-or-later
//! What a save of a staff profile gave and took away
//! (docs/specs/catalog/history.md, section 10, item 4).

use crate::commands::{StaffCommand, WriteCommand};
use crate::staff::Permission;
use crate::staff_profiles::ProfileCommand;

use super::{Part, PartChange, TrailEntry, What};

/// The kind of command that holds the whole of a staff profile.
pub const PROFILE_RECORD_KINDS: [&str; 1] = ["staff.save_profile"];

/// A part of a staff profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePart {
    /// Its name.
    Name,
    /// One permission, `on` or `off`.
    Permission(Permission),
    /// Whether it requires a second factor, `on` or `off`.
    SecondFactor,
}

/// The line of a save of a profile: each thing that is not as the save before it left it,
/// or all it allows when there is none; `None` for another command.
pub(super) fn line(staff: &StaffCommand, earlier: Option<&TrailEntry>) -> Option<What> {
    let StaffCommand::Profile(ProfileCommand::Save {
        name,
        permissions,
        second_factor,
        ..
    }) = staff
    else {
        return None;
    };
    let before = earlier.and_then(|entry| serde_json::from_str(&entry.command).ok());
    let Some(WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
        name: was_name,
        permissions: was_permissions,
        second_factor: was_second_factor,
        ..
    }))) = before
    else {
        return Some(What::ProfileSaved {
            permissions: permissions.clone(),
        });
    };
    let on = |yes: bool| if yes { "on" } else { "off" }.to_owned();
    let mut changes = Vec::new();
    if was_name != *name {
        changes.push(PartChange {
            part: Part::Profile(ProfilePart::Name),
            values: Some((was_name.as_str().to_owned(), name.as_str().to_owned())),
        });
    }
    changes.extend(
        permissions
            .symmetric_difference(&was_permissions)
            .map(|permission| {
                let given = permissions.contains(permission);
                PartChange {
                    part: Part::Profile(ProfilePart::Permission(*permission)),
                    values: Some((on(!given), on(given))),
                }
            }),
    );
    // A save that left it as it was does not say how it was.
    if let (Some(was), Some(is)) = (was_second_factor, second_factor)
        && was != *is
    {
        changes.push(PartChange {
            part: Part::Profile(ProfilePart::SecondFactor),
            values: Some((on(was), on(*is))),
        });
    }
    Some(What::Changed(changes))
}
