// SPDX-License-Identifier: GPL-3.0-or-later
//! Operational forms and job history; only recognized presentation keys are localized.
use crate::dashboard::{row, text};
use crate::ui::{Action, Button, Variant, theme};
use crate::{Messages, Panel, Snapshot};
use ratatui::{
    Frame,
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Clear, Paragraph, Wrap},
};

pub(crate) fn rows(
    snapshot: Option<&Snapshot>,
    panel: &Panel,
    messages: &Messages,
) -> Vec<Line<'static>> {
    let operations = snapshot.map(|snapshot| &snapshot.operations);
    let mut rows = backup_rows(operations, panel, messages);
    if panel.diagnostics.pending {
        rows.push(Line::from(messages.get("op-pending")));
    }
    rows.push(Line::default());
    if let Some(operations) = operations {
        for job in operations.jobs.iter().filter(|job| {
            let listed = matches!(
                job.action,
                "op-backup-now"
                    | "op-backup-export"
                    | "op-backup-verify"
                    | "op-restore"
                    | "cloud-operation"
                    | "cloud-backup"
            );
            let everything = panel.cloud_tab == 3 || operations.cloud.is_none();
            listed && (everything || matches!(job.state, "op-queued" | "op-running"))
        }) {
            rows.push(Line::from(format!(
                "{} {} {}",
                messages.time(&job.at),
                messages.get(job.action),
                messages.get(job.state)
            )));
            if let Some(phase) = job.phase {
                rows.push(Line::from(messages.get(phase)));
            }
            rows.push(Line::from(text(&job.id)));
        }
    }
    rows
}

fn backup_rows(
    operations: Option<&crate::Operations>,
    panel: &Panel,
    m: &Messages,
) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    if operations.is_some_and(|ops| ops.review.is_some()) {
        rows.push(Line::from(m.get("restore-ready")));
    }
    let Some(view) = operations.and_then(|o| o.cloud.as_ref()) else {
        rows.push(Line::from(m.get("schedule-cloud-unknown")));
        return rows;
    };
    let plan = view
        .plans
        .get(panel.cloud_plan)
        .or_else(|| view.plans.first());
    if let Some(plan) = plan
        && panel.cloud_tab != 0
    {
        rows.push(Line::from(format!(
            "{} · {} / {}",
            text(&plan.name),
            connection_name(view, &plan.connection),
            text(&plan.folder)
        )));
    }
    if panel.cloud_tab == 1
        && let Some(plan) = plan
        && panel.cloud_targets.contains(&plan.target())
    {
        rows.push(Line::from(m.get("cloud-marked")));
    }
    match panel.cloud_tab {
        0 => connection_rows(&mut rows, view, operations, panel, m),
        1 => {
            if !view.connections.iter().any(|c| c.ready) {
                rows.push(Line::from(m.get("cc-no-ready")));
            }
            rows.push(Line::from(m.get("cloud-plan-help")));
            rows.push(Line::from(m.get("cloud-send-keys")));
            if let Some(plan) = plan {
                let (attempt, requested) =
                    crate::schedule_view::attempt_details(operations, plan, m);
                rows.push(Line::from(attempt));
                rows.extend(requested.map(Line::from));
                rows.push(row(m, "cloud-plan-id", Some(text(&plan.id))));
                rows.push(row(m, "op-retention", Some(plan.keep.to_string())));
                rows.push(row(
                    m,
                    "op-daily",
                    Some(if plan.previous_daily.is_some() {
                        m.get("schedule-paused-zst")
                    } else {
                        plan.daily.as_deref().map_or_else(
                            || m.get("op-disabled"),
                            |daily| plan.days.cadence(daily, m),
                        )
                    }),
                ));
                if plan.retention_pending {
                    rows.push(Line::from(m.get("cloud-retention-pending")));
                }
            } else {
                rows.push(Line::from(m.get("cloud-no-plans")));
            }
        }
        2 => file_rows(&mut rows, view, plan, panel.cloud_file.as_ref(), m),
        _ => {
            rows.push(Line::from(m.get("cloud-send-keys")));
            for (target, id, state) in &view.transfers {
                rows.push(Line::from(format!(
                    "{} · {} / {}",
                    m.get(state),
                    connection_name(view, &target.connection),
                    text(&target.folder)
                )));
                rows.push(Line::from(text(id)));
            }
        }
    }
    rows
}
fn connection_rows(
    rows: &mut Vec<Line<'static>>,
    view: &crate::CloudView,
    operations: Option<&crate::Operations>,
    panel: &Panel,
    m: &Messages,
) {
    // A Google link has a window of its own; this one is of `rclone`.
    if let Some(uri) = operations
        .filter(|o| !crate::google_view::waits(o))
        .and_then(|o| o.cloud_authorization_uri.as_deref())
    {
        let guide = if panel.access_help == Some("address-desktop") {
            "cc-oauth-desktop"
        } else {
            "cc-oauth-terminal"
        };
        rows.push(Line::from(m.get(guide)));
        rows.push(Line::from(crate::dashboard::safe_text(uri, 1024)));
    }
    if !view.connections.is_empty() {
        rows.push(Line::from(m.get("cc-advanced")));
    }
    if let Some((destination, _)) = operations.and_then(|o| o.object_destination.as_ref()) {
        rows.push(row(m, "storage-destination", Some(text(destination))));
        rows.push(Line::from(m.get("storage-destination-help")));
    } else if view.connections.is_empty() {
        rows.push(Line::from(m.get("cloud-no-connections")));
    }
    for c in &view.connections {
        rows.push(Line::from(format!(
            "{} ({}) · {}",
            text(&c.name),
            text(&c.provider),
            m.get(if c.test_failed {
                "cloud-test-failed"
            } else if c.ready {
                "cloud-ready"
            } else {
                "cloud-auth-pending"
            })
        )));
        rows.push(Line::from(text(&c.id)));
        rows.push(row(
            m,
            "cloud-tested",
            c.tested_at.as_deref().map(|at| m.time(at)),
        ));
    }
    if let Some(q) = &view.question {
        rows.push(row(m, "cloud-question", Some(text(&q.name))));
        if q.refused {
            rows.push(Line::from(m.get("cloud-refused")));
        }
        rows.push(Line::from(text(&q.help)));
        for (v, h) in &q.examples {
            rows.push(Line::from(format!("{} · {}", text(v), text(h))));
        }
        rows.push(Line::from(m.get("cloud-answer-help")));
    }
    if view.connections.is_empty() {
        for (name, desc) in &view.providers {
            rows.push(Line::from(format!("{} · {}", text(name), text(desc))));
        }
    }
}
fn file_rows(
    rows: &mut Vec<Line<'static>>,
    view: &crate::CloudView,
    plan: Option<&crate::CloudPlan>,
    selected: Option<&(crate::CloudTarget, String)>,
    m: &Messages,
) {
    rows.push(Line::from(m.get("cloud-file-keys")));
    if let Some((target, key)) = &view.notice
        && plan.is_some_and(|p| p.target() == *target)
    {
        rows.push(Line::from(m.get(key)));
    }
    if let Some((target, path)) = &view.download
        && plan.is_some_and(|p| p.target() == *target)
    {
        rows.push(Line::from(format!("O · {}", text(&path.to_string_lossy()))));
    }
    if let Some(r) = view
        .remote
        .as_ref()
        .filter(|r| plan.is_some_and(|p| p.target() == r.target))
    {
        rows.push(row(
            m,
            "cloud-page",
            Some(format!("{} / {}", r.page, r.pages)),
        ));
        rows.push(row(
            m,
            "cloud-quota",
            Some(
                r.free
                    .map_or_else(|| m.get("cloud-unavailable"), |size| format!("{size} B")),
            ),
        ));
        if r.files.is_empty() {
            rows.push(Line::from(m.get("cloud-folder-empty")));
        }
        let index = r.selected_index(selected);
        if selected.is_some() && index.is_none() {
            rows.push(Line::from(m.get("cloud-reselect")));
        }
        for (i, (id, size)) in r.files.iter().enumerate() {
            let marker = if Some(i) == index { ">" } else { " " };
            rows.push(Line::from(format!(
                "{marker} {}   {size} B",
                r.filename(&text(id))
            )));
        }
    } else {
        rows.push(Line::from(m.get("cloud-list-first")));
    }
}
fn connection_name(view: &crate::CloudView, id: &str) -> String {
    view.connections
        .iter()
        .find(|c| c.id == id)
        .map_or_else(|| text(id), |c| text(&c.name))
}

pub(crate) fn form(
    frame: &mut Frame,
    panel: &Panel,
    messages: &Messages,
    ascii: bool,
    scene: &mut crate::ui::Scene,
) {
    let Some(form) = &panel.form else {
        return;
    };
    if crate::google_view::draw(frame, panel, messages, ascii, scene)
        || crate::zone_view::draw(frame, panel, messages, ascii, scene)
    {
        return;
    }
    let area = frame.area();
    let width = area.width.min(76).saturating_sub(4).max(1);
    let header = form_header(panel, form, messages, width);
    let personal_review = panel.restore_read_only(&form.operation);
    let read_only = personal_review || panel.service_changed(form);
    // Keep every review item on screen, including scope and outage, even for a long filename.
    let lines = header.len();
    let summary = Paragraph::new(header);
    let (summary, rows) = if matches!(form.operation, crate::Operation::ApplyRestore(_)) {
        (summary, lines)
    } else {
        // Measure the same wrapped text we render, including long account names and URLs.
        let summary = summary.wrap(Wrap { trim: false });
        let rows = summary.line_count(width);
        (summary, rows)
    };
    let (popup, header_rows, button_height) = form_layout(
        area,
        rows,
        (form.field_count(), field_rows(form)),
        read_only,
    );
    frame.render_widget(Clear, popup);
    let action = messages.get(if personal_review {
        "restore-review"
    } else {
        form.operation.key()
    });
    let title = crate::ui::page::short(&action);
    let block = crate::view::block(format!(" {title} "), ascii)
        .title_style(Style::new().fg(theme::TEXT).add_modifier(Modifier::BOLD));
    let inner = block.inner(popup).inner(ratatui::layout::Margin::new(1, 0));
    frame.render_widget(block, popup);
    frame.render_widget(
        summary,
        Rect::new(inner.x, inner.y, inner.width, header_rows),
    );
    let buttons = Rect::new(
        inner.x,
        inner.bottom().saturating_sub(button_height),
        inner.width,
        button_height,
    );
    if read_only {
        review_buttons(frame, panel, messages, scene, buttons);
        return;
    }
    fields(
        frame,
        form,
        Rect::new(
            inner.x,
            inner.y + header_rows + 1,
            inner.width,
            inner.height.saturating_sub(header_rows + 3 + button_height),
        ),
        messages,
        scene,
    );
    let help = Rect::new(
        inner.x,
        inner.bottom().saturating_sub(2 + button_height),
        inner.width,
        1,
    );
    frame.render_widget(
        Paragraph::new(messages.get(
            if matches!(
                form.operation,
                crate::Operation::ApplyRestore(_)
                    | crate::Operation::Publication(crate::PublicationAction::Publish(_))
            ) {
                "restore-confirm-help"
            } else if form.labels.is_empty() {
                "op-confirm"
            } else {
                "op-edit-help"
            },
        ))
        .style(Style::new().fg(theme::MUTED)),
        help,
    );
    form_buttons(frame, form, messages, scene, buttons);
}

/// The rows of the fields, each with its name above it. Answers too long to stand side by
/// side are one below the other.
fn field_rows(form: &crate::Form) -> u16 {
    let fields = u16::try_from(form.field_count()).unwrap_or(8);
    form.labels.iter().fold(2 * fields, |rows, label| {
        rows + answer_rows(label).saturating_sub(1)
    })
}

fn answer_rows(label: &str) -> u16 {
    if label == crate::network_view::REACH {
        u16::try_from(crate::network_view::CHOICES.len()).unwrap_or(1)
    } else {
        1
    }
}

fn form_layout(
    area: Rect,
    header_len: usize,
    (fields, field_rows): (usize, u16),
    read_only: bool,
) -> (Rect, u16, u16) {
    let button_height = if area.height >= 24 { 3 } else { 1 };
    let reserved = if read_only {
        3 + button_height
    } else if fields == 1 {
        // Keep the input, folder picker, help and buttons visible when a URL wraps.
        5 + field_rows + button_height
    } else {
        8
    };
    let header_rows = u16::try_from(header_len)
        .unwrap_or(4)
        .min(area.height.saturating_sub(reserved));
    let height = if read_only {
        header_rows + reserved
    } else {
        header_rows + field_rows + 5 + button_height
    }
    .min(area.height);
    let popup = Rect::new(
        area.x + area.width.saturating_sub(76) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        area.width.min(76),
        height,
    );
    (popup, header_rows, button_height)
}

/// A review that cannot be confirmed now: the way back and, for a restore, the step it waits for.
fn review_buttons(
    frame: &mut Frame,
    panel: &Panel,
    messages: &Messages,
    scene: &mut crate::ui::Scene,
    buttons: Rect,
) {
    let back = Button::new(
        messages.get("restore-back"),
        Action::Key(KeyCode::Esc),
        Variant::Secondary,
    );
    if !crate::restore_view::waits_for_stop(panel) {
        back.draw(frame, buttons, scene);
        return;
    }
    let [stop, cancel] =
        ratatui::layout::Layout::horizontal([ratatui::layout::Constraint::Fill(1); 2])
            .spacing(1)
            .areas(buttons);
    Button::new(
        messages.get("restore-stop"),
        Action::Submit,
        Variant::Primary,
    )
    .draw(frame, stop, scene);
    back.draw(frame, cancel, scene);
}

fn form_buttons(
    frame: &mut Frame,
    form: &crate::Form,
    messages: &Messages,
    scene: &mut crate::ui::Scene,
    buttons: Rect,
) {
    let [confirm, cancel] =
        ratatui::layout::Layout::horizontal([ratatui::layout::Constraint::Fill(1); 2])
            .spacing(1)
            .areas(buttons);
    let (key, variant) = match form.operation {
        crate::Operation::Restore { .. } => ("restore-validate", Variant::Primary),
        crate::Operation::ApplyRestore(_)
        | crate::Operation::Publication(crate::PublicationAction::Publish(_)) => {
            ("restore-confirm", Variant::Danger)
        }
        crate::Operation::Publication(crate::PublicationAction::Edit(_)) => {
            ("publish-continue", Variant::Primary)
        }
        crate::Operation::Publication(crate::PublicationAction::Stop) => {
            ("publish-stop", Variant::Danger)
        }
        crate::Operation::Publication(crate::PublicationAction::UpdateConnector) => {
            ("publish-program-update", Variant::Primary)
        }
        crate::Operation::Server(crate::ServerAction::Stop) => ("desk-stop", Variant::Danger),
        crate::Operation::BackupNow { .. } => ("desk-create", Variant::Primary),
        crate::Operation::Server(crate::ServerAction::Start) => ("desk-start", Variant::Primary),
        crate::Operation::Server(crate::ServerAction::Restart)
        | crate::Operation::Restart { .. } => ("desk-restart", Variant::Primary),
        crate::Operation::Reboot => ("desk-restart", Variant::Danger),
        crate::Operation::RemoveExpiredCopies => ("previous-remove", Variant::Danger),
        crate::Operation::Settings { .. }
        | crate::Operation::Network { .. }
        | crate::Operation::NetworkCertificate { .. }
        | crate::Operation::Policy { .. }
        | crate::Operation::Cloud(crate::CloudOperation::Plan { .. }) => {
            ("op-save", Variant::Primary)
        }
        crate::Operation::CheckUpdates => ("version-search", Variant::Primary),
        crate::Operation::Update { .. } => ("version-install", Variant::Primary),
        crate::Operation::RecoverUpdate => ("version-recover", Variant::Primary),
        crate::Operation::InstallRclone => ("version-rclone", Variant::Primary),
        _ => ("desk-confirm", Variant::Primary),
    };
    Button::new(messages.get(key), Action::Submit, variant).draw(frame, confirm, scene);
    Button::new(
        messages.get("desk-cancel"),
        Action::Key(KeyCode::Esc),
        Variant::Secondary,
    )
    .draw(frame, cancel, scene);
}

fn webdav_upload_header(
    header: &mut Vec<Line<'static>>,
    messages: &Messages,
    id: &str,
    format: crate::BackupFormat,
    destination: &str,
) {
    header.push(Line::from(text(&format.filename(id))));
    if format == crate::BackupFormat::Zstandard {
        header.push(Line::styled(
            messages.get("storage-privacy"),
            Style::new().fg(theme::WARNING),
        ));
    }
    header.push(Line::from(text(destination)));
    header.push(Line::from(messages.get("storage-review")));
    header.push(Line::from(messages.get("storage-parts")));
}

const RECOVERY_SPACE: &str = if cfg!(windows) {
    "storage-space-windows"
} else {
    "storage-space"
};

fn destination_header(
    panel: &Panel,
    form: &crate::Form,
    messages: &Messages,
    header: &mut Vec<Line<'static>>,
) {
    let destination = match &form.operation {
        crate::Operation::Cloud(crate::CloudOperation::RecoverObject {
            id, destination, ..
        }) => {
            header.push(Line::from(text(id)));
            header.push(Line::from(messages.get(RECOVERY_SPACE)));
            header.push(Line::from(
                messages.get(form.notice.unwrap_or("storage-recovery-help")),
            ));
            header.push(Line::from(text(destination)));
            None
        }
        crate::Operation::Cloud(action) if action.setup_help().is_some() => {
            let help = form.notice.or(action.setup_help()).unwrap_or_default();
            header.push(Line::from(messages.get(help)));
            None
        }
        crate::Operation::Cloud(crate::CloudOperation::DailyWebdav {
            destination,
            enabled,
            ..
        }) => {
            header.push(Line::from(messages.get(if *enabled {
                "dav-enable-help"
            } else {
                "dav-pause-help"
            })));
            header.push(Line::from(text(destination)));
            if *enabled {
                header.push(Line::from(messages.get("storage-parts")));
            } else if crate::backup_center::sample(panel)
                .and_then(|s| s.operations.daily_webdav.as_ref())
                .is_some_and(|(_, limit)| *limit < crate::WEBDAV_LIMIT)
            {
                header.push(Line::from(messages.get("dav-raise-limit")));
            }
            None
        }
        crate::Operation::Cloud(crate::CloudOperation::StoreObject {
            id,
            format,
            destination,
            ..
        }) => {
            webdav_upload_header(header, messages, id, *format, destination);
            None
        }
        crate::Operation::Cloud(crate::CloudOperation::SendGroup(targets, _)) => {
            header.push(row(
                messages,
                "cloud-target-page",
                Some(format!("{} / {}", form.target_page + 1, targets.len())),
            ));
            targets
                .get(form.target_page)
                .map(|t| (&t.connection, Some(&t.folder)))
        }
        crate::Operation::Cloud(crate::CloudOperation::Remote(target, cmd)) => {
            if let crate::RemoteCommand::Download(id) = cmd {
                header.push(Line::from(text(id)));
            }
            Some((&target.connection, Some(&target.folder)))
        }
        crate::Operation::Cloud(crate::CloudOperation::Plan {
            id,
            connection,
            folder,
            ..
        }) if !connection.is_empty() => Some((connection, (!id.is_empty()).then_some(folder))),
        _ => None,
    };
    if let Some((connection, folder)) = destination {
        header.push(row(
            messages,
            "cc-destination-connection",
            Some(
                panel
                    .cloud_view()
                    .map_or_else(|| text(connection), |v| connection_name(v, connection)),
            ),
        ));
        if let Some(folder) = folder {
            let folder = messages.values("cloud-folder", &[("value", text(folder))]);
            for line in folder.chars().collect::<Vec<_>>().chunks(60) {
                header.push(Line::from(line.iter().collect::<String>()));
            }
        }
    }
    if let crate::Operation::Cloud(crate::CloudOperation::Plan { id, .. }) = &form.operation
        && !id.is_empty()
        && form
            .labels
            .iter()
            .zip(&form.values)
            .any(|(label, value)| *label == "op-time" && value.is_empty())
    {
        header.push(Line::from(messages.get("schedule-after-pause")));
    }
}

fn institution_header(
    panel: &Panel,
    form: &crate::Form,
    messages: &Messages,
    header: &mut Vec<Line<'static>>,
) {
    let crate::Mode::Live(state) = &panel.mode else {
        return;
    };
    let name = state
        .institution
        .name
        .as_deref()
        .map_or_else(|| messages.get("panel-no-name"), text);
    if matches!(
        form.operation,
        crate::Operation::Restore { .. } | crate::Operation::ApplyRestore(_)
    ) && let Some(inspection) = &panel.inspection
    {
        header.push(row(
            messages,
            if inspection.lost_database() {
                "inspect-restore-back"
            } else {
                "inspect-restore-into"
            },
            Some(text(&inspection.location)),
        ));
    } else if matches!(
        form.operation,
        crate::Operation::Restore { .. } | crate::Operation::ApplyRestore(_)
    ) {
        let snapshot = crate::backup_center::sample(panel);
        let value = |v: Option<String>| v.unwrap_or_else(|| messages.get("panel-unknown"));
        header.push(row(messages, "restore-target", Some(name)));
        header.push(Line::from(
            messages.values(
                "restore-conditions",
                &[
                    (
                        "service",
                        messages.get(crate::restore_view::service_state(snapshot)),
                    ),
                    (
                        "sessions",
                        value(
                            snapshot
                                .and_then(|s| s.operations.sessions)
                                .map(|n| n.to_string()),
                        ),
                    ),
                    (
                        "space",
                        value(
                            snapshot
                                .and_then(|s| s.storage.available_bytes)
                                .map(crate::backup_center::bytes),
                        ),
                    ),
                ],
            ),
        ));
    } else {
        header.push(Line::from(name));
        if form.operation.interrupts() {
            header.push(row(
                messages,
                "op-sessions",
                crate::backup_center::sample(panel)
                    .and_then(|s| s.operations.sessions)
                    .map(|n| n.to_string()),
            ));
        }
    }
}

fn restore_hint(panel: &Panel) -> &'static str {
    if matches!(
        crate::backup_center::sample(panel).map(|s| &s.status),
        Some(crate::ServerStatus::Running(_) | crate::ServerStatus::Degraded(_))
    ) {
        "restore-personal"
    } else {
        "restore-stale"
    }
}

fn source_header(form: &crate::Form, messages: &Messages, header: &mut Vec<Line<'static>>) {
    let chosen = form.values.first().is_some_and(|path| !path.is_empty());
    header.push(Line::from(messages.get(if !chosen {
        "restore-select-source"
    } else if form.field_count() == 1 {
        "restore-check-first"
    } else if form.restores_protected() {
        "restore-password-help"
    } else {
        "restore-keys"
    })));
    let paths = if form.restores_protected() {
        1
    } else {
        form.field_count()
    };
    for (i, check) in form.checks.iter().take(paths).enumerate() {
        if let (Some(value), Some(label)) = (form.values.get(i), form.labels.get(i)) {
            header.push(row(
                messages,
                label,
                Some(messages.get(check.status(value))),
            ));
        }
    }
    if let Some(notice) = form.notice {
        header.push(Line::from(messages.get(notice)));
    }
}

fn form_header(
    panel: &Panel,
    form: &crate::Form,
    messages: &Messages,
    width: u16,
) -> Vec<Line<'static>> {
    let action = messages.get(form.operation.key());
    // The title names the action; what it causes opens the text.
    let mut header: Vec<_> = action
        .split_once(" — ")
        .map(|(_, effect)| Line::from(effect.to_owned()).style(Style::new().fg(theme::WARNING)))
        .into_iter()
        .collect();
    if panel.service_changed(form) {
        header.push(
            Line::from(messages.get("service-changed")).style(Style::new().fg(theme::WARNING)),
        );
        return header;
    }
    institution_header(panel, form, messages, &mut header);
    destination_header(panel, form, messages, &mut header);
    if let crate::Operation::Update { version } = &form.operation {
        let version = if version == "latest" {
            messages.get("version-newest")
        } else {
            text(version.trim_start_matches('v'))
        };
        header.push(row(messages, "op-version", Some(version)));
    }
    if let crate::Operation::Publication(action) = &form.operation {
        crate::publication::form_header(panel, form, action, messages, &mut header);
    }
    if let Some((warning, danger)) = crate::network_view::warning(form) {
        let color = if danger { theme::WARNING } else { theme::TEXT };
        header.push(Line::styled(messages.get(warning), Style::new().fg(color)));
    }
    if matches!(form.operation, crate::Operation::Restore { .. }) {
        source_header(form, messages, &mut header);
    }
    if let crate::Operation::ExportCopy { .. } = &form.operation {
        header.push(Line::from(messages.get("copy-password-help")));
        header.push(Line::from(messages.get("copy-password-lost")));
        if let Some(notice) = form.notice {
            header.push(Line::styled(
                messages.get(notice),
                Style::new().fg(theme::WARNING),
            ));
        }
    }
    if let crate::Operation::ApplyRestore(review) = &form.operation {
        header.extend(review_lines(panel, form, review, messages, width));
    }
    if matches!(form.operation, crate::Operation::BackupNow { .. })
        && let crate::Mode::Live(state) = &panel.mode
        && let Some(sample) = state.snapshot.as_ref()
    {
        if let Some(bytes) = sample.storage.database_bytes {
            let estimate = bytes
                .saturating_add(sample.storage.wal_bytes.unwrap_or_default())
                .saturating_mul(3);
            header.push(row(
                messages,
                "backup-estimate",
                Some(format!("{} MiB", estimate.div_ceil(1 << 20))),
            ));
        }
        if form.values.last().is_some_and(String::is_empty)
            && let Some(folder) = &sample.operations.backup_folder
        {
            header.push(Line::from(crate::restore_paths::label(
                &folder.to_string_lossy(),
                width,
            )));
        }
    }
    if matches!(
        &form.operation,
        crate::Operation::Cloud(crate::CloudOperation::Answer { .. })
    ) && let crate::Mode::Live(state) = &panel.mode
        && let Some(question) = state
            .snapshot
            .as_ref()
            .and_then(|sample| sample.operations.cloud.as_ref())
            .and_then(|cloud| cloud.question.as_ref())
    {
        header.push(row(messages, "cloud-question", Some(text(&question.name))));
    }
    header
}

/// What the chosen backup holds and what restoring it does.
fn review_lines(
    panel: &Panel,
    form: &crate::Form,
    review: &crate::RestoreReview,
    messages: &Messages,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if let Some(library) = &review.library {
        lines.push(row(messages, "restore-library", Some(text(library))));
    }
    lines.push(row(
        messages,
        "restore-made",
        Some(messages.time(&review.created)),
    ));
    lines.push(Line::styled(
        crate::restore_paths::label(&review.file, width),
        Style::new().fg(theme::MUTED),
    ));
    let new_library = panel.inspection.is_some();
    let lost = panel
        .inspection
        .as_ref()
        .is_some_and(crate::Inspection::lost_database);
    if !new_library {
        lines.push(Line::from(messages.get(if review.managed {
            "restore-managed"
        } else {
            "restore-unknown"
        })));
    }
    lines.push(Line::from(messages.get(match review.scope {
        crate::BackupScope::Database if lost => "inspect-restore-data-back",
        crate::BackupScope::Full if lost => "inspect-restore-full-back",
        crate::BackupScope::Database if new_library => "inspect-restore-data",
        crate::BackupScope::Full if new_library => "inspect-restore-full",
        crate::BackupScope::Database => "restore-db-impact",
        crate::BackupScope::Full if review.format == crate::BackupFormat::Zstandard => {
            "restore-full-keyless-impact"
        }
        crate::BackupScope::Full => "restore-full-impact",
    })));
    if new_library && review.scope == crate::BackupScope::Full {
        lines.push(Line::from(messages.get("inspect-restore-reconnect")));
    } else if review.cloud && review.scope == crate::BackupScope::Full {
        lines.push(Line::from(messages.get(
            if review.format == crate::BackupFormat::Zstandard {
                "restore-reauthorize-cloud"
            } else {
                "restore-paused-cloud"
            },
        )));
    }
    if panel.managed() {
        lines.push(Line::from(messages.get("restore-outage")));
    } else if !panel.restore_read_only(&form.operation) {
        lines.push(Line::from(messages.get(if new_library {
            "inspect-restore-later"
        } else {
            "restore-offline"
        })));
    } else {
        lines.push(Line::from(messages.get(restore_hint(panel))));
    }
    lines
}

/// Scroll the field list just enough to keep the focused label and input together.
pub(crate) fn fields(
    frame: &mut Frame,
    form: &crate::Form,
    area: Rect,
    messages: &Messages,
    scene: &mut crate::ui::Scene,
) {
    let mut y = area.y;
    let visible = usize::from(area.height / 2);
    let focus = form.field.min(form.field_count().saturating_sub(1));
    let first = (focus + 1).saturating_sub(visible);
    for (index, (key, value)) in form
        .labels
        .iter()
        .zip(&form.values)
        .take(form.field_count())
        .enumerate()
        .skip(first)
    {
        if y + 1 >= area.bottom() {
            break;
        }
        let focused = form.field == index;
        frame.render_widget(
            Paragraph::new(field_label(messages, key)).style(if focused {
                Style::new().fg(theme::ACCENT).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::TEXT)
            }),
            Rect::new(area.x, y, area.width, 1),
        );
        let rows = answer_rows(key).min(area.bottom() - y - 1);
        let mut input = Rect::new(area.x, y + 1, area.width, rows);
        if matches!(
            form.operation,
            crate::Operation::Cloud(crate::CloudOperation::RecoverObject { .. })
        ) {
            let width = 20.min(input.width);
            input.width -= width;
            Button::new(
                messages.get("storage-browse"),
                Action::Key(KeyCode::F(2)),
                Variant::Secondary,
            )
            .draw(frame, Rect::new(input.right(), y + 1, width, 1), scene);
        } else if matches!(form.operation, crate::Operation::Restore { .. })
            && (index == 0 || !form.restores_protected())
        {
            let width = 19.min(input.width);
            input.width -= width;
            Button::new(
                messages.get(if index == 0 {
                    "restore-browse-archive"
                } else {
                    "restore-browse-key"
                }),
                Action::Key(KeyCode::F(if index == 0 { 3 } else { 4 })),
                Variant::Secondary,
            )
            .draw(frame, Rect::new(input.right(), y + 1, width, 1), scene);
        }
        if let Some(choices) = crate::operations::choices(key) {
            choice_buttons(frame, input, (index, key, value, choices), messages, scene);
        } else {
            let hover = scene.add(Rect::new(area.x, y, input.width, 2), Action::Field(index));
            let padding = if focused { 2 } else { 1 };
            let shown = field_value(key, value, input.width.saturating_sub(padding));
            let cursor = if focused { "▏" } else { "" };
            frame.render_widget(
                Paragraph::new(format!(" {shown}{cursor}"))
                    .scroll((
                        0,
                        if focused {
                            u16::try_from(Line::from(shown.as_str()).width() + usize::from(padding))
                                .unwrap_or(u16::MAX)
                                .saturating_sub(input.width)
                        } else {
                            0
                        },
                    ))
                    .style(if focused || hover {
                        Style::new().fg(theme::TEXT).bg(theme::BORDER)
                    } else {
                        Style::new().fg(theme::TEXT).bg(theme::BACKGROUND)
                    }),
                input,
            );
        }
        y += 1 + rows;
    }
}

/// The field's name alone: the label keys also carry the value for the
/// summary lines, which the input shows here instead.
fn field_label(messages: &Messages, key: &str) -> String {
    messages
        .values(key, &[("value", String::new())])
        .trim_end()
        .trim_end_matches(':')
        .to_owned()
}

fn choice_buttons(
    frame: &mut Frame,
    area: Rect,
    (index, label, value, choices): (usize, &str, &str, &'static [(&'static str, &'static str)]),
    messages: &Messages,
    scene: &mut crate::ui::Scene,
) {
    let parts = choices.iter().map(|_| ratatui::layout::Constraint::Fill(1));
    let slots = if area.height > 1 {
        ratatui::layout::Layout::vertical(parts).split(area)
    } else {
        ratatui::layout::Layout::horizontal(parts)
            .spacing(1)
            .split(area)
    };
    for ((choice, key), slot) in choices.iter().zip(slots.iter().copied()) {
        let several = label == crate::operations::DAYS;
        let selected = if several {
            value.contains(choice)
        } else {
            *choice == value
        };
        let mark = match (several, selected) {
            (true, true) => "[x]",
            (true, false) => "[ ]",
            (false, true) => "(*)",
            (false, false) => "( )",
        };
        Button::new(
            format!("{mark} {}", messages.get(key)),
            Action::Choose(index, choice),
            if selected {
                Variant::Secondary
            } else {
                Variant::Quiet
            },
        )
        .draw(frame, slot, scene);
    }
}

fn field_value(key: &str, value: &str, width: u16) -> String {
    if matches!(
        key,
        "op-input" | "op-key" | "op-output" | "backup-folder" | "storage-output-folder"
    ) {
        return crate::restore_paths::label(value, width);
    }
    if matches!(
        key,
        "broker-password"
            | "cloud-secret-answer"
            | "dav-password"
            | "s3-secret"
            | crate::operations::COPY_PASSWORD
            | crate::operations::COPY_PASSWORD_AGAIN
            | crate::operations::RESTORE_PASSWORD
            | crate::cloud::GOOGLE_SECRET
            | crate::publication::CODE
    ) {
        "*".repeat(value.chars().count().min(64))
    } else {
        text(value)
    }
}
