// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the rotations, and of what was refused.

use elzevir_app::rotations::{
    MAX_AT_A_TIME, MAX_ROTATION_NAME, MAX_ROTATION_NOTE, MAX_ROTATIONS, MAX_STAGES,
    RotationCommand, RotationOutput, RotationRefusal, SentOnPlan,
};
use elzevir_domain::rotation::{MAX_STAGE_DAYS, MoveReason};
use elzevir_web_templates::{I18n, Notice};

use crate::cash::counted;
use crate::circulation::{ok, refused};

/// Why an Item moves.
pub(super) fn moves(t: &I18n, why: MoveReason) -> String {
    t.get(match why {
        MoveReason::DaysOver => "transfer-reason-next-stage",
        MoveReason::OutOfPlace => "transfer-reason-to-stage",
    })
}

/// Why a command was refused: the fact, the value, and the next step.
pub(super) fn said(t: &I18n, refusal: &RotationRefusal) -> Notice {
    let most = |key: &str, most: usize| t.get_with(key, "most", &most.to_string());
    refused(match refusal {
        RotationRefusal::BadName => most("rotation-refused-bad-name", MAX_ROTATION_NAME),
        RotationRefusal::NameTaken => t.get("rotation-refused-name-taken"),
        RotationRefusal::LongNote => most("rotation-refused-long-note", MAX_ROTATION_NOTE),
        RotationRefusal::TooManyRotations => most("rotation-refused-too-many", MAX_ROTATIONS),
        RotationRefusal::UnknownRotation => t.get("rotation-refused-unknown"),
        RotationRefusal::Stale => t.get("rotation-refused-stale"),
        RotationRefusal::UnknownStage => t.get("rotation-refused-unknown-stage"),
        RotationRefusal::TooManyStages => most("rotation-refused-too-many-stages", MAX_STAGES),
        RotationRefusal::BadDays => most("rotation-refused-bad-days", usize::from(MAX_STAGE_DAYS)),
        RotationRefusal::StageInUse { branch, items } => t.get_texts(
            "rotation-refused-stage-in-use",
            &[("branch", branch), ("items", &items.to_string())],
        ),
        RotationRefusal::NoStage => t.get("rotation-refused-no-stage"),
        RotationRefusal::NoItems => t.get("rotation-refused-no-items"),
        RotationRefusal::TooManyItems => most("rotation-refused-too-many-items", MAX_AT_A_TIME),
        RotationRefusal::NotOnIt => t.get("rotation-refused-not-on-it"),
        RotationRefusal::NotArrived => t.get("rotation-refused-not-arrived"),
    })
}

/// What a command did; barcodes no Item has show as refused, so nobody misses them.
pub(super) fn done(t: &I18n, output: &RotationOutput, removed: bool) -> Notice {
    match output {
        RotationOutput::Rotation(_) if removed => ok(t.get("rotation-removed")),
        RotationOutput::Rotation(_) => ok(t.get("rotation-saved")),
        RotationOutput::Added { items, unknown } => {
            let added = counted(t, "rotation-added", items.len());
            if unknown.is_empty() {
                return ok(added);
            }
            let unknown = t.get_with("rotation-unknown-barcodes", "barcodes", &unknown.join(", "));
            refused(format!("{added} {unknown}"))
        }
        RotationOutput::Removed(items) => ok(counted(t, "rotation-taken-out", items.len())),
        RotationOutput::Kept(_) => ok(t.get("rotation-kept")),
        RotationOutput::Sent(sent) => ok(counted(t, "rotation-sent", sent.sent.len())),
    }
}

/// What sending did, each part on its own line.
pub(super) fn sent(t: &I18n, done: &SentOnPlan) -> Vec<Notice> {
    let count = |number: u32| usize::try_from(number).unwrap_or(usize::MAX);
    let mut notices = vec![ok(counted(t, "rotation-sent", done.sent.len()))];
    if !done.stayed.is_empty() {
        notices.push(ok(counted(t, "rotation-sent-stayed", done.stayed.len())));
    }
    for (key, number) in [
        ("rotation-sent-changed", done.changed),
        ("rotation-sent-held", done.held),
        ("rotation-sent-barred", done.barred),
    ] {
        if number > 0 {
            notices.push(ok(counted(t, key, count(number))));
        }
    }
    notices
}

/// What a command did, for the History (item 17).
pub(crate) fn logged(t: &I18n, command: &RotationCommand) -> String {
    match command {
        RotationCommand::Add(details) => {
            t.get_with("trail-rotation-added", "name", details.name.trim())
        }
        RotationCommand::Change { details, .. } => {
            t.get_with("trail-rotation-changed", "name", details.name.trim())
        }
        RotationCommand::Switch { on: true, .. } => t.get("trail-rotation-on"),
        RotationCommand::Switch { on: false, .. } => t.get("trail-rotation-off"),
        RotationCommand::SetStages { stages, .. } => {
            counted(t, "trail-rotation-stages", stages.len())
        }
        RotationCommand::Remove { .. } => t.get("trail-rotation-removed"),
        RotationCommand::AddItems { barcodes, .. } => {
            counted(t, "trail-rotation-items-added", barcodes.len())
        }
        RotationCommand::RemoveItems { items, .. } => {
            counted(t, "trail-rotation-items-removed", items.len())
        }
        RotationCommand::KeepLonger { .. } => t.get("trail-rotation-longer"),
        RotationCommand::Send { .. } => t.get("trail-rotation-sent"),
    }
}
