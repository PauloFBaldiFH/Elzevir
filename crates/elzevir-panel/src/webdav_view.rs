// SPDX-License-Identifier: GPL-3.0-or-later
//! Show the current folder separately from local verification and file exports.
use crate::{
    BackupArtifact, CloudOperation, Operation, Operations, Panel, ServerStatus,
    backup_center::{Command, Controls, entry, line, row, sample},
    ui::{Action, Button, Variant, theme},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Color,
};

pub(super) fn status(ops: &Operations, id: &str) -> &'static str {
    if let Some(attempt) = ops.webdav_attempts.iter().find(|a| a.archive == id) {
        return attempt.state;
    }
    if ops.recovery_copies.iter().any(|(archive, _)| archive == id) {
        "dav-receipt"
    } else if ops.keep.is_none() {
        "panel-unknown"
    } else {
        "dav-none"
    }
}

pub(super) fn tint(state: &str) -> Color {
    match state {
        "dav-confirmed" => theme::SUCCESS,
        "op-queued" | "dav-sending" => theme::ACCENT,
        "dav-none" | "dav-receipt" | "panel-unknown" => theme::MUTED,
        _ => theme::WARNING,
    }
}

pub(super) fn worker_blocked(panel: &Panel) -> Option<&'static str> {
    let Some(snapshot) = sample(panel).filter(|s| {
        s.operations.keep.is_some()
            && matches!(
                s.status,
                ServerStatus::Running(_) | ServerStatus::Degraded(_)
            )
    }) else {
        return Some("dav-help-offline");
    };
    if panel.diagnostics.pending
        || snapshot
            .operations
            .jobs
            .iter()
            .any(|job| matches!(job.state, "op-running" | "op-queued"))
    {
        return Some("dav-help-busy");
    }
    None
}

fn blocked(panel: &Panel, artifact: &BackupArtifact) -> Option<&'static str> {
    if artifact.bytes.is_none() || artifact.recheck == Some("op-failed") {
        return Some("dav-not-ready");
    }
    if artifact.bytes.is_some_and(|n| n > crate::WEBDAV_LIMIT) {
        return Some("storage-large");
    }
    worker_blocked(panel)
}

pub(super) fn review(panel: &Panel, id: &str) -> Option<Operation> {
    let ops = &sample(panel)?.operations;
    let archive = ops.artifacts.iter().find(|a| a.id == id)?;
    if blocked(panel, archive).is_some() {
        return None;
    }
    let (destination, binding) = ops.object_destination.clone()?;
    Some(Operation::Cloud(CloudOperation::StoreObject {
        id: id.into(),
        format: archive.format,
        destination,
        binding,
    }))
}

pub(super) fn obsolete(panel: &Panel, op: &Operation) -> Option<&'static str> {
    let current = match op {
        Operation::Cloud(CloudOperation::StoreObject { id, .. }) => review(panel, id),
        Operation::Cloud(CloudOperation::RecoverObject { id, folder, .. }) => {
            crate::restore_view::recovery_action(panel, id, folder)
        }
        _ => return None,
    };
    (current.as_ref() != Some(op)).then_some("dav-review-again")
}

pub(super) fn transfer(
    ui: &mut Controls<'_, '_>,
    area: Rect,
    panel: &Panel,
    ops: &Operations,
    artifact: &BackupArtifact,
    id: u128,
) {
    let state = status(ops, &artifact.id);
    let blocked = blocked(panel, artifact);
    let retry = matches!(
        state,
        "dav-unconfirmed"
            | "dav-interrupted"
            | "dav-denied-upload"
            | "dav-limit"
            | "dav-full"
            | "dav-slow"
            | "dav-corrupt"
    );
    let label = if retry && blocked.is_none() {
        "dav-resend"
    } else {
        "storage-copy"
    };
    ui.buttons(
        row(area, 0, 1),
        &[(
            label,
            Action::Backup(Command::StoreObject(id)),
            Variant::Secondary,
            blocked.is_none(),
        )],
    );
    line(
        ui.f,
        row(area, 1, 1),
        ui.m.values("dav-status", &[("value", ui.m.get(state))]),
        tint(state),
        true,
    );
    let help = blocked.or(match state {
        "dav-confirmed" => Some("dav-help-sent"),
        "dav-receipt" => Some("dav-help-receipt"),
        "dav-denied-upload" => Some("dav-help-denied"),
        "dav-limit" => Some("dav-help-limit"),
        "dav-full" => Some("dav-help-full"),
        "dav-slow" => Some("dav-help-slow"),
        "dav-corrupt" => Some("dav-help-corrupt"),
        "dav-unconfirmed" | "dav-interrupted" => Some("dav-help-unconfirmed"),
        "dav-none" => Some("dav-help-idle"),
        _ => None,
    });
    if let Some(key) = help {
        let damaged = damaged(ops, &artifact.id).filter(|_| key == "dav-help-corrupt");
        let text = damaged.map_or_else(
            || ui.m.get(key),
            |name| {
                ui.m.values("dav-help-delete", &[("file", short_name(name))])
            },
        );
        line(ui.f, row(area, 2, 1), text, theme::MUTED, false);
    }
}

/// The object that the last transfer of this archive found damaged.
fn damaged<'a>(ops: &'a Operations, archive: &str) -> Option<&'a str> {
    let attempt = ops.webdav_attempts.iter().find(|a| a.archive == archive)?;
    attempt.damaged.as_deref()
}

/// A name that fits the line: the beginning of the archive's digest, which sixty-four
/// letters write, and its end, which tells the parts from one another.
fn short_name(name: &str) -> String {
    match name.get(..8).zip(name.get(64..)) {
        Some((start, end)) => format!("{start}…{end}"),
        None => name.to_owned(),
    }
}

pub(super) fn download_receipt(ops: &Operations, job: u128) -> Option<&str> {
    let attempt = ops
        .webdav_recoveries
        .iter()
        .find(|a| u128::from_str_radix(&a.job, 16) == Ok(job))?;
    ops.recovery_copies
        .iter()
        .find(|(id, _)| *id == attempt.archive)
        .map(|(id, _)| id.as_str())
}

pub(super) fn history(ui: &mut Controls<'_, '_>, area: Rect, ops: &Operations, job: &crate::Job) {
    let attempt = ops.webdav_attempts.iter().find(|a| a.job == job.id);
    let state = if job.action == "dav-download" {
        let recovery = ops.webdav_recoveries.iter().find(|a| a.job == job.id);
        match recovery.map(|a| a.state) {
            Some("storage-publication-uncertain") => "dav-unconfirmed",
            Some("storage-folder-full") => "dav-no-space",
            Some("storage-folder-unavailable") => "dav-folder-error",
            Some("storage-folder-unwritable") => "dav-write-failed",
            Some("storage-failed-occupied") => "dav-file-exists",
            _ => job.state,
        }
    } else {
        attempt.map_or(job.state, |a| a.state)
    };
    let action = match job.action {
        "schedule-webdav-copy" => "dav-daily",
        "dav-download" => "dav-download",
        _ => "dav-upload",
    };
    let [info, link] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(20)])
        .spacing(1)
        .areas(area);
    line(
        ui.f,
        info,
        format!(
            "{}  {:14}  {}",
            ui.m.time(&job.at),
            ui.m.get(action),
            ui.m.get(state)
        ),
        tint(state),
        false,
    );
    if job.action == "dav-download" {
        if let Ok(token) = u128::from_str_radix(&job.id, 16)
            && let Some(id) = download_receipt(ops, token)
        {
            Button::new(
                format!(
                    "{} {}",
                    ui.m.get("dav-open-recovery"),
                    id.get(..6).unwrap_or_default()
                ),
                Action::Backup(Command::RecoveryDetails(token)),
                Variant::Secondary,
            )
            .draw(ui.f, link, ui.scene);
        } else {
            line(ui.f, link, ui.m.get("dav-unavailable"), theme::MUTED, false);
        }
    } else if let Some(attempt) = attempt {
        if let Ok(id) = u128::from_str_radix(&attempt.archive, 16)
            && entry(ops, id).is_some()
        {
            Button::new(
                format!(
                    "{} {}",
                    ui.m.get("dav-open"),
                    attempt.archive.get(..6).unwrap_or_default()
                ),
                Action::Backup(Command::Details(id)),
                Variant::Secondary,
            )
            .draw(ui.f, link, ui.scene);
        } else {
            line(ui.f, link, ui.m.get("dav-unavailable"), theme::MUTED, false);
        }
    } else {
        line(ui.f, link, ui.m.get("dav-previous"), theme::MUTED, false);
    }
}
