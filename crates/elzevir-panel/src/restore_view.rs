// SPDX-License-Identifier: GPL-3.0-or-later
//! Review and durable receipts for restoration on the selected institution.
use crate::{
    Form, Operation, Panel, ServerAction, ServerStatus, Snapshot,
    backup_center::{Command, Controls, block, inner, key, line, pager, row, sample},
    dashboard::text,
    ui::{Action, Intent, Variant, theme},
};
use ratatui::layout::Rect;

pub(super) fn recovery_action(panel: &Panel, id: &str, folder: &str) -> Option<Operation> {
    let ops = &sample(panel)?.operations;
    if crate::webdav_view::worker_blocked(panel).is_some()
        || selected_receipt(&ops.recovery_copies, panel.backups.recovery_id.as_deref())?.0 != id
    {
        return None;
    }
    let (destination, binding) = ops.object_destination.clone()?;
    Some(Operation::Cloud(crate::CloudOperation::RecoverObject {
        id: id.into(),
        destination,
        binding,
        folder: folder.into(),
    }))
}

/// Looks in the remote folder at once: it only reads, so there is nothing to confirm.
pub(super) fn find(panel: &mut Panel) {
    if crate::webdav_view::worker_blocked(panel).is_some() {
        return;
    }
    let Some((_, binding)) = sample(panel).and_then(|s| s.operations.object_destination.clone())
    else {
        return;
    };
    panel.access_notice = None;
    panel.backups.recovery_id = None;
    panel.diagnostics.requested = Some(crate::ObservationRequest::Operate(Operation::Cloud(
        crate::CloudOperation::FindCopies { binding },
    )));
    panel.diagnostics.pending = true;
}

pub(super) fn recover(panel: &mut Panel, token: u128, command: Command) {
    let Some(ops) = sample(panel).map(|s| &s.operations) else {
        return;
    };
    let id = format!("{token:032x}");
    let result = ops.recovery_result.as_ref().filter(|r| r.archive == id);
    let action = match command {
        Command::RecoverObject(_) => recovery_action(panel, &id, ""),
        Command::RetryRecovery(_) => result
            .and_then(|r| r.retry.as_ref())
            .cloned()
            .map(Operation::Cloud)
            .filter(|op| crate::webdav_view::obsolete(panel, op).is_none()),
        Command::OpenRecovered(_) if !panel.diagnostics.pending => result
            .filter(|r| {
                r.state == "op-completed"
                    && selected_receipt(&ops.recovery_copies, panel.backups.recovery_id.as_deref())
                        .is_some_and(|(current, _)| *current == id)
            })
            .map(|r| Operation::Restore {
                input: r.path.clone(),
                key: String::new(),
            }),
        _ => None,
    };
    if let Some(action) = action {
        panel.backups.recovery_id = Some(id);
        panel.access_notice = None;
        panel.form = Some(Form::new(action));
    } else {
        panel.access_notice = Some("dav-review-again");
    }
}

pub(super) fn downloaded(panel: &Panel) -> Option<(u128, u128, &str)> {
    let view = sample(panel)?.operations.cloud.as_ref()?;
    let plan = view
        .plans
        .get(panel.cloud_plan)
        .or_else(|| view.plans.first())?;
    let (target, path) = view.download.as_ref()?;
    if *target != plan.target() {
        return None;
    }
    let (id, _) = crate::BackupFormat::parse_filename(path.file_name()?.to_str()?)?;
    Some((
        u128::from_str_radix(&plan.id, 16).ok()?,
        u128::from_str_radix(id, 16).ok()?,
        path.to_str()?,
    ))
}

pub(super) fn open_download(panel: &mut Panel, plan: u128, file: u128) {
    if !panel.diagnostics.pending
        && let Some((p, f, path)) = downloaded(panel)
        && (p, f) == (plan, file)
    {
        panel.form = Some(Form::new(Operation::Restore {
            input: path.into(),
            key: String::new(),
        }));
    }
}

pub(super) fn review(panel: &mut Panel, token: u128) {
    if panel.diagnostics.pending {
        return;
    }
    if let Some(review) = sample(panel)
        .and_then(|s| s.operations.review.as_ref())
        .filter(|r| u128::from_str_radix(&r.token, 16) == Ok(token))
    {
        panel.form = Some(Form::new(Operation::ApplyRestore(review.clone())));
    }
}

/// Asks before the copies past retention are deleted.
pub(super) fn remove_expired(panel: &mut Panel) {
    let any = sample(panel).is_some_and(|s| s.operations.expired_previous_copies > 0);
    if any && !panel.diagnostics.pending {
        panel.form = Some(Form::new(Operation::RemoveExpiredCopies));
    }
}

/// Whether the open review only waits for the server of a personal library to stop.
pub(super) fn waits_for_stop(panel: &Panel) -> bool {
    panel
        .form
        .as_ref()
        .is_some_and(|form| matches!(form.operation, Operation::ApplyRestore(_)))
        && panel.backups.checked.is_some()
        && !panel.service_unavailable(&Operation::Server(ServerAction::Stop))
}

/// Remembers which backup is being checked, and that a stop asked here belongs to its restore.
pub(super) fn follow_submission(panel: &mut Panel, operation: Option<&Operation>) {
    match operation {
        Some(Operation::Restore { input, key }) => {
            panel.backups.checked = Some((input.clone(), key.clone()));
        }
        Some(Operation::Server(ServerAction::Stop)) => {
            panel.backups.resume_check = on_restore_page(panel);
        }
        _ => {}
    }
}

fn on_restore_page(panel: &Panel) -> bool {
    panel.section == crate::Section::Backup
        && panel.backups.page == crate::BackupPage::Restore
        && panel.backups.checked.is_some()
}

/// Checks the same backup again once the server has stopped. It only reads: the restore still
/// waits for the operator's choice.
pub(super) fn resume_check(panel: &mut Panel) {
    if !panel.backups.resume_check || panel.diagnostics.pending {
        return;
    }
    let stopped = sample(panel).is_some_and(|s| matches!(s.status, ServerStatus::Stopped));
    let asked = sample(panel).is_some_and(|s| s.operations.result == Some("op-server-done"));
    if !stopped && asked && on_restore_page(panel) {
        // The stop was done, and the next observation says so.
        return;
    }
    panel.backups.resume_check = false;
    if stopped
        && on_restore_page(panel)
        && panel.form.is_none()
        && let Some((input, key)) = panel.backups.checked.clone()
    {
        panel.diagnostics.requested =
            Some(crate::ObservationRequest::Operate(Operation::Restore {
                input,
                key,
            }));
        panel.diagnostics.pending = true;
    }
}

pub(super) fn service_state(obs: Option<&Snapshot>) -> &'static str {
    match obs.map(|s| &s.status) {
        Some(ServerStatus::Running(_)) => "panel-state-running",
        Some(ServerStatus::Degraded(_)) => "panel-state-degraded",
        Some(ServerStatus::Stopped) => "panel-state-stopped",
        _ => "panel-unknown",
    }
}

fn source_notice(pending: bool, result: Option<&str>) -> &str {
    if pending {
        return "op-pending";
    }
    match result {
        Some(
            reason @ ("restore-offline-done"
            | "previous-removed"
            | "previous-not-removed"
            | "previous-administrator"
            | "restore-stale"
            | "restore-administrator"
            | "restore-invalid"
            | "restore-input-unavailable"
            | "restore-temp-unavailable"
            | "restore-temp-full"
            | "restore-newer"
            | "restore-checksum"
            | "restore-password-needed"
            | "restore-password-wrong"
            | "storage-recovered-changed"
            | "restore-invalid-key"
            | "restore-private-key"
            | "restore-refused-key"),
        ) => reason,
        _ => "restore-select-source",
    }
}

/// The checked file, or what the last check found.
fn source_status(
    m: &crate::Messages,
    panel: &Panel,
    ops: Option<&crate::Operations>,
    review: Option<&crate::RestoreReview>,
    width: u16,
) -> String {
    let Some(review) = review else {
        return m.get(source_notice(
            panel.diagnostics.pending,
            ops.and_then(|o| o.result),
        ));
    };
    let label = m.values("restore-authenticated", &[("value", String::new())]);
    let used = u16::try_from(ratatui::text::Line::from(label).width()).unwrap_or(u16::MAX);
    let file = crate::restore_paths::label(&review.file, width.saturating_sub(used));
    m.values("restore-authenticated", &[("value", file)])
}

pub(super) fn draw(ui: &mut Controls<'_, '_>, area: Rect, panel: &Panel, obs: Option<&Snapshot>) {
    let m = ui.m;
    let ops = obs.map(|s| &s.operations);
    let review = ops
        .and_then(|o| o.review.as_ref())
        .filter(|_| !panel.diagnostics.pending);
    let token = review.and_then(|r| u128::from_str_radix(&r.token, 16).ok());
    let r = inner(area);
    block(ui.f, area, m.get("restore-source"));
    line(
        ui.f,
        row(r, 1, 1),
        m.values(
            "restore-target-service",
            &[("value", m.get(service_state(obs)))],
        ),
        theme::TEXT,
        false,
    );
    let status = source_status(m, panel, ops, review, r.width);
    line(ui.f, row(r, 2, 1), status, theme::TEXT, true);
    let restored = ops.and_then(|o| o.result) == Some("restore-offline-done")
        && !panel.service_unavailable(&Operation::Server(ServerAction::Start));
    ui.buttons(
        row(r, 3, 1),
        &[
            (
                "restore-select",
                key('o'),
                Variant::Secondary,
                obs.is_some() && !panel.diagnostics.pending,
            ),
            if restored {
                (
                    "restore-start",
                    Action::Launch(Intent::Start),
                    Variant::Primary,
                    true,
                )
            } else {
                (
                    "restore-review",
                    Action::Backup(Command::ReviewRestore(token.unwrap_or_default())),
                    Variant::Primary,
                    token.is_some(),
                )
            },
        ],
    );
    let top = webdav(ui, r, panel, ops);
    let top = previous_copy(ui, r, top, ops, panel.diagnostics.pending);
    let history = row(area, top, area.height.saturating_sub(top));
    block(ui.f, history, m.get("restore-history"));
    let jobs: Vec<_> = ops
        .into_iter()
        .flat_map(|o| &o.jobs)
        .filter(|j| j.action == "op-restore")
        .collect();
    if jobs.is_empty() {
        line(
            ui.f,
            row(inner(history), 1, 1),
            m.get("restore-no-receipt"),
            theme::MUTED,
            false,
        );
    }
    let capacity = usize::from(history.height.saturating_sub(2));
    let start = panel
        .backups
        .offset
        .min(jobs.len().saturating_sub(capacity));
    if jobs.len() > capacity {
        pager(
            ui,
            row(inner(history), history.height.saturating_sub(1), 1),
            start,
            jobs.len(),
            capacity,
        );
    }
    for (job, y) in jobs.iter().skip(start).take(capacity).zip(1u16..) {
        line(
            ui.f,
            row(inner(history), y, 1),
            format!("{}  ·  {}", m.time(&job.at), m.get(job.state)),
            theme::TEXT,
            false,
        );
    }
}

/// Says where the newest previous copy is and until when it is kept, and how many are
/// past retention, with the button that deletes them, below the source; returns the next free row.
fn previous_copy(
    ui: &mut Controls<'_, '_>,
    r: Rect,
    top: u16,
    ops: Option<&crate::operations::Operations>,
    pending: bool,
) -> u16 {
    let m = ui.m;
    let mut top = top;
    if let Some((path, date)) = ops.and_then(|o| o.previous_copy.as_ref()) {
        // The day comes first, and a long folder is shortened, so that both can be read.
        let said = |path: String| {
            m.values(
                "restore-previous-copy",
                &[("path", path), ("date", date.clone())],
            )
        };
        let used = ratatui::text::Line::from(said(String::new())).width();
        let room = r
            .width
            .saturating_sub(u16::try_from(used).unwrap_or(u16::MAX));
        let text = said(crate::restore_paths::label(path, room));
        line(ui.f, row(r, top, 1), text, theme::TEXT, false);
        top += 1;
    }
    if let Some(count) = ops
        .map(|o| o.expired_previous_copies)
        .filter(|count| *count > 0)
    {
        let text = m.values(
            "restore-previous-copies-expired",
            &[("count", count.to_string())],
        );
        line(ui.f, row(r, top, 1), text, theme::WARNING, false);
        ui.buttons(
            row(r, top + 1, 1),
            &[(
                "previous-remove-old",
                Action::Backup(Command::RemoveExpired),
                Variant::Secondary,
                !pending,
            )],
        );
        top += 2;
    }
    top
}

fn webdav(
    ui: &mut Controls<'_, '_>,
    r: Rect,
    panel: &Panel,
    ops: Option<&crate::Operations>,
) -> u16 {
    let m = ui.m;
    let mut top = found(ui, r, 5, panel, ops);
    if let Some(ops) = ops
        && let Some((id, at)) =
            selected_receipt(&ops.recovery_copies, panel.backups.recovery_id.as_deref())
        && let Ok(token) = u128::from_str_radix(id, 16)
    {
        let blocked = crate::webdav_view::worker_blocked(panel);
        let result = ops.recovery_result.as_ref().filter(|r| &r.archive == id);
        let previous = ops
            .webdav_recoveries
            .iter()
            .find(|a| &a.archive == id)
            .filter(|_| result.is_none() && ops.result != Some("storage-recovered-changed"))
            .map(|a| a.state);
        let retry = previous
            .is_some_and(|state| !matches!(state, "op-completed" | "op-queued" | "op-running"));
        line(
            ui.f,
            row(r, top, 1),
            m.values(
                "storage-receipt",
                &[("value", format!("{} · {}", m.time(at), text(id)))],
            ),
            theme::TEXT,
            true,
        );
        ui.buttons(
            row(r, top + 1, 1),
            &[
                (
                    "bc-prev",
                    Action::Backup(Command::RecoverySelect(token, false)),
                    Variant::Quiet,
                    ops.recovery_copies.len() > 1,
                ),
                (
                    if retry {
                        "storage-download-again"
                    } else {
                        "storage-recover"
                    },
                    Action::Backup(Command::RecoverObject(token)),
                    Variant::Primary,
                    blocked.is_none(),
                ),
                (
                    "bc-next",
                    Action::Backup(Command::RecoverySelect(token, true)),
                    Variant::Quiet,
                    ops.recovery_copies.len() > 1,
                ),
            ],
        );
        top += 2;
        if let Some(reason) = blocked {
            line(ui.f, row(r, top, 1), m.get(reason), theme::MUTED, false);
            top += 1;
        }
        if let Some(state) = previous {
            let hint = match state {
                "op-interrupted" => "storage-download-interrupted",
                "op-completed" => "storage-download-completed",
                "op-failed" => "storage-recovery-retry",
                other => other,
            };
            line(
                ui.f,
                row(r, top, 1),
                m.get(hint),
                if retry { theme::WARNING } else { theme::TEXT },
                true,
            );
            top += 1;
        }
        if let Some(result) = result {
            return current_download(ui, r, top, panel, token, result);
        }
    }
    top
}

/// The remote folder and what the last look in it gave.
fn found(
    ui: &mut Controls<'_, '_>,
    r: Rect,
    top: u16,
    panel: &Panel,
    ops: Option<&crate::Operations>,
) -> u16 {
    let Some(ops) = ops.filter(|o| o.object_destination.is_some()) else {
        return top;
    };
    let state = ops
        .result
        .filter(|state| FOLDER_STATES.contains(state))
        .or_else(|| {
            ops.recovery_copies
                .is_empty()
                .then_some("storage-find-help")
        });
    // Another code of the same Google account sees an empty folder.
    let state = state.map(|state| match state {
        "storage-found-none" if crate::google_view::saved(panel) => "storage-found-none-google",
        other => other,
    });
    ui.buttons(
        row(r, top, 1),
        &[(
            "storage-find",
            Action::Backup(Command::FindCopies),
            if ops.recovery_copies.is_empty() {
                Variant::Primary
            } else {
                Variant::Secondary
            },
            crate::webdav_view::worker_blocked(panel).is_none(),
        )],
    );
    let Some(state) = state else {
        return top + 1;
    };
    let tint = match state {
        "storage-found" => theme::SUCCESS,
        "storage-find-help" | "dav-checking" => theme::MUTED,
        _ => theme::WARNING,
    };
    line(ui.f, row(r, top + 1, 1), ui.m.get(state), tint, false);
    top + 2
}

const FOLDER_STATES: [&str; 6] = [
    "storage-found",
    "storage-found-none",
    "dav-checking",
    "dav-denied",
    "dav-missing",
    "dav-failed",
];

fn current_download(
    ui: &mut Controls<'_, '_>,
    r: Rect,
    mut top: u16,
    panel: &Panel,
    token: u128,
    result: &crate::WebdavRecovery,
) -> u16 {
    let m = ui.m;
    let state = result.state;
    line(
        ui.f,
        row(r, top, 1),
        recovery_line(&m.get(state), &result.path, r.width),
        theme::TEXT,
        true,
    );
    top += 1;
    if matches!(state, "op-failed" | "op-interrupted") {
        line(
            ui.f,
            row(r, top, 1),
            m.get(if state == "op-interrupted" {
                "storage-download-interrupted"
            } else {
                "storage-recovery-retry"
            }),
            theme::TEXT,
            true,
        );
        top += 1;
    }
    if result.retry.is_some() {
        ui.buttons(
            row(r, top, 1),
            &[(
                "storage-review-retry",
                Action::Backup(Command::RetryRecovery(token)),
                Variant::Secondary,
                crate::webdav_view::worker_blocked(panel).is_none(),
            )],
        );
        top += 1;
    }
    if state == "op-completed" {
        ui.buttons(
            row(r, top, 1),
            &[(
                "storage-open-recovered",
                Action::Backup(Command::OpenRecovered(token)),
                Variant::Secondary,
                !panel.diagnostics.pending,
            )],
        );
        top += 1;
    }
    top
}

fn recovery_line(state: &str, path: &str, width: u16) -> String {
    let fits = |line: &str| ratatui::text::Line::from(line).width() <= usize::from(width);
    let full = format!("{state} · {}", text(path));
    if fits(&full) {
        return full;
    }
    if let Some((_, filename)) = path.rsplit_once(['/', '\\']) {
        let short = format!("{state} · ...{}", text(filename));
        if fits(&short) {
            return short;
        }
    }
    state.to_owned()
}

fn selected_receipt<'a>(
    copies: &'a [(String, String)],
    selected: Option<&str>,
) -> Option<&'a (String, String)> {
    selected
        .and_then(|selected| copies.iter().find(|(id, _)| id == selected))
        .or_else(|| copies.first())
}

#[cfg(test)]
mod tests {
    use super::selected_receipt;

    #[test]
    fn history_opens_the_exact_receipt_and_cannot_follow_a_stale_link() {
        use crate::{BackupPage, Institution, Mode, Panel, Snapshot, WebdavAttempt};
        fn operations(panel: &mut Panel) -> Option<&mut crate::Operations> {
            let Mode::Live(state) = &mut panel.mode else {
                return None;
            };
            Some(
                &mut state
                    .snapshot
                    .get_or_insert_with(Snapshot::default)
                    .operations,
            )
        }
        let mut panel = Panel::live(Institution::default());
        panel.backups.page = BackupPage::History;
        let ops = operations(&mut panel).unwrap();
        let selected = "b".repeat(32);
        ops.recovery_copies = vec![
            ("a".repeat(32), String::new()),
            (selected.clone(), String::new()),
        ];
        ops.webdav_recoveries.push(WebdavAttempt {
            job: format!("{:032x}", 7),
            archive: selected.clone(),
            state: "op-interrupted",
            damaged: None,
        });
        let open = |panel: &mut Panel| {
            crate::backup_center::apply(
                super::Command::RecoveryDetails(7),
                panel,
                &mut crate::access_actions::Actions::default(),
                0,
            );
        };
        open(&mut panel);
        assert_eq!(panel.backups.page, BackupPage::Restore);
        assert_eq!(panel.backups.recovery_id, Some(selected));
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
        panel.backups.page = BackupPage::History;
        operations(&mut panel).unwrap().recovery_copies.pop();
        open(&mut panel);
        assert_eq!(panel.backups.page, BackupPage::History);
        assert_eq!(panel.access_notice, Some("dav-review-again"));
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
    }

    #[test]
    fn a_new_computer_can_look_for_its_backups_in_the_remote_folder() {
        use crate::{BackupPage, Institution, Messages, Mode, Panel, ServerStatus, Snapshot};
        use ratatui::{Terminal, backend::TestBackend};
        let mut panel = Panel::live(Institution::default());
        panel.section = crate::Section::Backup;
        panel.backups.page = BackupPage::Restore;
        let set = |panel: &mut Panel, folder: &str, status, result, copies: &[(String, String)]| {
            if let Mode::Live(live) = &mut panel.mode {
                let sample = live.snapshot.get_or_insert_with(Snapshot::default);
                sample.status = status;
                sample.operations.keep = Some(7);
                sample.operations.object_destination =
                    Some((format!("{folder} · library"), "folder".into()));
                sample.operations.result = result;
                sample.operations.recovery_copies = copies.to_vec();
            }
        };
        let screen = |panel: &Panel, m: &Messages, width, height| {
            let mut scene = crate::ui::Scene::default();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            scene
                .draw(&mut terminal, |f, scene| {
                    crate::view::interactive(f, panel, m, true, scene);
                })
                .unwrap();
            terminal.backend().to_string()
        };
        let running = || {
            ServerStatus::Running(crate::Details {
                version: "test".into(),
                pid: 1,
                uptime_seconds: 1,
                database: crate::Component::Ok,
                indexer: crate::Component::Ok,
                listen: None,
            })
        };
        let copy = [("a".repeat(32), "2026-12-22 13:28 UTC".to_owned())];
        for language in ["en", "pt-BR"] {
            let m = Messages::new(language).unwrap();
            for (width, height) in [(80, 24), (160, 50)] {
                for (folder, state, copies, shown) in [
                    ("WebDAV", None, &copy[..0], "storage-find-help"),
                    (
                        "WebDAV",
                        Some("storage-found-none"),
                        &copy[..0],
                        "storage-found-none",
                    ),
                    ("WebDAV", Some("dav-denied"), &copy[..0], "dav-denied"),
                    ("WebDAV", Some("storage-found"), &copy[..], "storage-found"),
                    (
                        "Google Drive",
                        Some("storage-found-none"),
                        &copy[..0],
                        "storage-found-none-google",
                    ),
                ] {
                    set(&mut panel, folder, running(), state, copies);
                    let text = screen(&panel, &m, width, height);
                    for key in [shown, "storage-find"] {
                        assert!(text.contains(&m.get(key)), "{key} {width}\n{text}");
                    }
                    assert_eq!(text.contains(&m.get("storage-recover")), !copies.is_empty());
                    assert!(!text.contains("UTC"), "{text}");
                }
            }
        }

        // A stopped service has nobody to look, so nothing is asked.
        set(&mut panel, "WebDAV", ServerStatus::Stopped, None, &[]);
        super::find(&mut panel);
        assert!(panel.diagnostics.requested.is_none() && !panel.diagnostics.pending);
        set(&mut panel, "WebDAV", running(), None, &[]);
        super::find(&mut panel);
        assert!(panel.form.is_none() && panel.diagnostics.pending);
        assert!(matches!(
            &panel.diagnostics.requested,
            Some(crate::ObservationRequest::Operate(crate::Operation::Cloud(
                crate::CloudOperation::FindCopies { binding }
            ))) if binding == "folder"
        ));
    }

    #[test]
    fn compact_recovery_preserves_the_status_and_archive_extension() {
        let file = format!("elzevir-{}.elzevir.zst", "a".repeat(32));
        for folder in [r"C:\Library\Backups\", "/library/backups/"] {
            let path = format!("{folder}{file}");
            let result = super::recovery_line("Completed", &path, 76);
            assert!(result.starts_with("Completed"));
            assert!(result.ends_with(&file));
            assert!(ratatui::text::Line::from(result).width() <= 76);
            assert_eq!(
                super::recovery_line("Completed", &path, 140),
                format!("Completed · {path}")
            );
        }
    }

    #[test]
    fn receipt_selection_survives_newer_copies_and_handles_removal() {
        let mut copies = vec![("selected".into(), String::new())];
        copies.insert(0, ("newer".into(), String::new()));
        assert_eq!(
            selected_receipt(&copies, Some("selected")).unwrap().0,
            "selected"
        );
        copies.pop();
        assert_eq!(
            selected_receipt(&copies, Some("selected")).unwrap().0,
            "newer"
        );
        assert!(selected_receipt(&[], Some("selected")).is_none());
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;
    use crate::{
        BackupFormat, BackupPage, BackupScope, Component, Details, Institution, Messages, Mode,
        ObservationRequest, RestoreReview, Section,
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    };

    const FILE: &str = "/media/usb/library.elzevir.zst";

    fn restore() -> Operation {
        Operation::Restore {
            input: FILE.into(),
            key: String::new(),
        }
    }

    fn running() -> ServerStatus {
        ServerStatus::Running(Details {
            version: "0.1.0".into(),
            pid: 42,
            uptime_seconds: 60,
            database: Component::Ok,
            indexer: Component::Ok,
            listen: None,
        })
    }

    fn observe(panel: &mut Panel, status: ServerStatus, result: Option<&'static str>) {
        let mut sample = Snapshot {
            status,
            ..Snapshot::default()
        };
        sample.operations.result = result;
        if let Mode::Live(live) = &mut panel.mode {
            live.snapshot = Some(sample);
        }
        panel.diagnostics.requested = None;
        panel.diagnostics.pending = false;
    }

    /// The review of a backup while the server of the library still runs.
    fn reviewing() -> Panel {
        let mut panel = Panel::live(Institution::default());
        panel.section = Section::Backup;
        panel.backups.page = BackupPage::Restore;
        observe(&mut panel, running(), None);
        follow_submission(&mut panel, Some(&restore()));
        panel.form = Some(Form::new(Operation::ApplyRestore(RestoreReview {
            token: "a".repeat(32),
            library: Some("Biblioteca Horizonte".into()),
            cloud: true,
            id: "b".repeat(32),
            format: BackupFormat::Zstandard,
            file: "library.elzevir.zst".into(),
            created: "2026-12-20T18:00:00Z".into(),
            scope: BackupScope::Full,
            personal_offline: false,
            managed: false,
        })));
        panel
    }

    fn press(panel: &mut Panel, code: KeyCode) {
        panel.handle(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), 80, 24);
    }

    fn screen(panel: &Panel, lang: &str, (width, height): (u16, u16)) -> String {
        let messages = Messages::new(lang).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| crate::draw(frame, panel, &messages, true))
            .unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn a_running_library_stops_and_checks_again_without_leaving_the_restore() {
        let mut panel = reviewing();
        for size in [(80, 18), (80, 24), (160, 45)] {
            for (lang, stop, name, next) in [
                (
                    "en",
                    "Stop the server",
                    "Library: Biblioteca Horizonte",
                    "then asks you.",
                ),
                (
                    "pt-BR",
                    "Parar o servidor",
                    "Biblioteca: Biblioteca Horizonte",
                    "pergunta.",
                ),
            ] {
                let shown = screen(&panel, lang, size);
                for text in [stop, name, next] {
                    assert!(shown.contains(text), "{shown}");
                }
            }
        }
        // The stop keeps its own confirmation, and then the check goes on by itself.
        press(&mut panel, KeyCode::Enter);
        assert!(panel.diagnostics.requested.is_none());
        panel.submit_form();
        assert_eq!(
            panel.diagnostics.requested,
            Some(ObservationRequest::Operate(Operation::Server(
                ServerAction::Stop
            )))
        );
        // The observation that ends the stop can still carry the state from before it.
        observe(&mut panel, running(), Some("op-server-done"));
        resume_check(&mut panel);
        assert!(panel.diagnostics.requested.is_none());
        observe(&mut panel, ServerStatus::Stopped, None);
        resume_check(&mut panel);
        assert_eq!(
            panel.diagnostics.requested,
            Some(ObservationRequest::Operate(restore()))
        );
        // Only once: a later observation checks nothing.
        observe(&mut panel, ServerStatus::Stopped, None);
        resume_check(&mut panel);
        assert!(panel.diagnostics.requested.is_none());
    }

    fn with_expired_copies(count: usize) -> Panel {
        let mut panel = Panel::live(Institution::default());
        panel.section = Section::Backup;
        panel.backups.page = BackupPage::Restore;
        observe(&mut panel, ServerStatus::Stopped, None);
        if let Mode::Live(live) = &mut panel.mode
            && let Some(sample) = &mut live.snapshot
        {
            sample.operations.expired_previous_copies = count;
        }
        panel
    }

    #[test]
    fn old_copies_are_deleted_from_the_page_only_after_a_confirmation() {
        for size in [(80, 18), (80, 24), (160, 45)] {
            for (lang, button, asked) in [
                ("en", "Delete old copies", "cannot be undone"),
                ("pt-BR", "Apagar cópias antigas", "não pode ser desfeito"),
            ] {
                let mut panel = with_expired_copies(2);
                assert!(screen(&panel, lang, size).contains(button));
                remove_expired(&mut panel);
                assert!(panel.diagnostics.requested.is_none());
                let shown = screen(&panel, lang, size);
                let flat = shown.replace(['|', '"', '\n'], " ");
                let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(flat.contains(asked), "{shown}");
            }
        }
        let mut panel = with_expired_copies(2);
        remove_expired(&mut panel);
        // Leaving deletes nothing.
        press(&mut panel, KeyCode::Esc);
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
        remove_expired(&mut panel);
        panel.submit_form();
        assert_eq!(
            panel.diagnostics.requested,
            Some(ObservationRequest::Operate(Operation::RemoveExpiredCopies))
        );
        // Without old copies there is nothing to ask.
        let mut panel = with_expired_copies(0);
        remove_expired(&mut panel);
        assert!(panel.form.is_none());
    }

    #[test]
    fn the_review_speaks_of_the_cloud_only_when_the_backup_has_one() {
        let mut panel = reviewing();
        assert!(screen(&panel, "en", (80, 24)).contains("Authorize cloud"));
        if let Some(Form {
            operation: Operation::ApplyRestore(review),
            ..
        }) = &mut panel.form
        {
            review.cloud = false;
        }
        let shown = screen(&panel, "en", (80, 24));
        assert!(
            shown.contains("Library:") && !shown.contains("cloud"),
            "{shown}"
        );
    }

    #[test]
    fn a_stop_that_was_refused_or_asked_elsewhere_checks_nothing() {
        let mut panel = reviewing();
        press(&mut panel, KeyCode::Enter);
        press(&mut panel, KeyCode::Esc);
        assert!(panel.form.is_none() && !panel.backups.resume_check);

        // The server did not stop.
        follow_submission(&mut panel, Some(&Operation::Server(ServerAction::Stop)));
        resume_check(&mut panel);
        assert!(panel.diagnostics.requested.is_none());

        // The operator went to Service and stopped the server there.
        panel.section = Section::Restart;
        follow_submission(&mut panel, Some(&Operation::Server(ServerAction::Stop)));
        observe(&mut panel, ServerStatus::Stopped, None);
        resume_check(&mut panel);
        assert!(panel.diagnostics.requested.is_none());
    }

    #[test]
    fn a_finished_restore_offers_to_start_the_server() {
        let mut panel = reviewing();
        panel.form = None;
        let done = Some("restore-offline-done");
        for (lang, start) in [("en", "Start the server"), ("pt-BR", "Iniciar o servidor")] {
            observe(&mut panel, ServerStatus::Stopped, done);
            let shown = screen(&panel, lang, (80, 24));
            assert!(shown.contains(start), "{shown}");
            observe(&mut panel, running(), done);
            assert!(!screen(&panel, lang, (80, 24)).contains(start));
        }
    }
}
