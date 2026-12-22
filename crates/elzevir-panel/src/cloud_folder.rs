// SPDX-License-Identifier: GPL-3.0-or-later
//! Backup, Cloud: the copy outside this computer, starting with what needs no other program.
use crate::{
    BackupPage, CloudOperation, Form, Operation, Operations, Panel,
    backup_center::{Command, Controls, block, go, inner, key, line, row, sample},
    dashboard::text,
    ui::{Action, Button, Variant, page::enabled, theme},
};
use ratatui::{
    layout::Rect,
    style::Color,
    widgets::{Paragraph, Wrap},
};

/// The built-in services, in the order offered: form kind, name and what it asks for.
const SERVICES: [(&str, &str, &str); 3] = [
    ("google", "storage-google", "folder-google-help"),
    ("webdav", "folder-webdav", "folder-webdav-help"),
    ("s3", "folder-s3", "folder-s3-help"),
];

/// Width of a service's button, so that what it asks for lines up beside it.
const NAME: u16 = 24;

/// Column where the values of a connected folder start.
const VALUE: u16 = 20;

/// Opens the form of a service already chosen on the page.
pub(super) fn connect(panel: &mut Panel, kind: &'static str) {
    if !crate::cloud_view::worker_available(panel) {
        panel.access_notice = Some("folder-offline");
        return;
    }
    if sample(panel).is_some_and(|s| s.operations.object_destination.is_some()) {
        panel.access_notice = Some("dav-changed");
        return;
    }
    let mut form = Form::new(Operation::Cloud(CloudOperation::configure(kind, None)));
    // The service is chosen; what comes next is its first question.
    form.field = usize::from(form.values.len() > 1);
    panel.form = Some(form);
    panel.access_notice = None;
}

/// The latest backup, when the folder can receive it now.
fn sendable(panel: &Panel) -> Option<u128> {
    let archive = sample(panel)?.operations.artifacts.first()?;
    crate::webdav_view::review(panel, &archive.id)?;
    u128::from_str_radix(&archive.id, 16).ok()
}

pub(super) fn draw(ui: &mut Controls<'_, '_>, area: Rect, panel: &Panel, ops: Option<&Operations>) {
    let connected = ops.and_then(|o| Some((o, o.object_destination.as_ref()?)));
    let used = if let Some((ops, (folder, _))) = connected {
        folder_state(ui, area, ops, folder)
    } else {
        services(ui, area, panel)
    };
    let rest = row(area, used, area.height.saturating_sub(used));
    other_services(ui, rest, ops);
}

/// Offers the built-in services and returns the height taken.
fn services(ui: &mut Controls<'_, '_>, area: Rect, panel: &Panel) -> u16 {
    let ready = crate::cloud_view::worker_available(panel);
    let gap = u16::from(area.height >= 18);
    let count = u16::try_from(SERVICES.len()).unwrap_or(3);
    let height = 4 + count * (1 + gap);
    let card = row(area, 0, height);
    block(ui.f, card, ui.m.get("folder-heading"));
    let r = inner(card);
    paragraph(
        ui,
        row(r, 1, 2),
        if ready {
            "folder-why"
        } else {
            "folder-offline"
        },
        if ready { theme::TEXT } else { theme::WARNING },
    );
    for (i, (kind, name, help)) in (0..).zip(SERVICES) {
        let line_area = row(r, 3 + i * (1 + gap), 1);
        let button = Rect {
            width: NAME.min(line_area.width),
            ..line_area
        };
        Button::new(
            ui.m.get(name),
            Action::Backup(Command::Connect(kind)),
            if i == 0 {
                Variant::Primary
            } else {
                Variant::Secondary
            },
        )
        .available(enabled(ready))
        .draw(ui.f, button, ui.scene);
        let beside = button.width + 2;
        line(
            ui.f,
            Rect::new(
                line_area.x + beside.min(line_area.width),
                line_area.y,
                line_area.width.saturating_sub(beside),
                line_area.height,
            ),
            ui.m.get(help),
            theme::MUTED,
            false,
        );
    }
    height
}

/// Whether automatic sending is on in a library that makes no automatic backup.
fn waits_for_schedule(ops: &Operations) -> bool {
    ops.daily_webdav.is_some() && ops.daily.is_none() && ops.keep.is_some()
}

/// Shows the connected folder and returns the height taken.
fn folder_state(ui: &mut Controls<'_, '_>, area: Rect, ops: &Operations, folder: &str) -> u16 {
    let waiting = waits_for_schedule(ops);
    let height = if waiting { 8 } else { 7 };
    let card = row(area, 0, height);
    block(ui.f, card, ui.m.get("folder-heading"));
    let r = inner(card);
    let m = ui.m;
    fact(
        ui,
        row(r, 1, 1),
        "folder-place",
        (text(folder), theme::TEXT),
    );
    let daily = match (&ops.daily_webdav, waiting) {
        _ if ops.keep.is_none() => ("panel-unknown", theme::MUTED),
        (Some(_), false) => ("folder-daily-on", theme::SUCCESS),
        (Some(_), true) => ("folder-daily-waiting", theme::WARNING),
        (None, _) => ("folder-daily-off", theme::TEXT),
    };
    fact(ui, row(r, 2, 1), "folder-daily", (m.get(daily.0), daily.1));
    fact(ui, row(r, 3, 1), "folder-last", last_send(ui, ops));
    let copies = ops.recovery_copies.len().to_string();
    fact(ui, row(r, 4, 1), "folder-copies", (copies, theme::TEXT));
    line(
        ui.f,
        row(r, 5, 1),
        m.get("storage-privacy"),
        theme::MUTED,
        false,
    );
    if waiting {
        let at = row(r, 6, 1);
        Button::new(m.get("folder-schedule"), key('s'), Variant::Primary).draw(
            ui.f,
            Rect {
                width: 34.min(at.width),
                ..at
            },
            ui.scene,
        );
    }
    height
}

/// When the last send happened and how it ended.
fn last_send(ui: &Controls<'_, '_>, ops: &Operations) -> (String, Color) {
    let m = ui.m;
    if let Some(attempt) = ops.webdav_attempts.first() {
        let state = m.get(attempt.state);
        let shown = match ops.jobs.iter().find(|job| job.id == attempt.job) {
            Some(job) => format!("{}  ·  {state}", m.time(&job.at)),
            None => state,
        };
        return (shown, crate::webdav_view::tint(attempt.state));
    }
    (m.get("folder-none"), theme::MUTED)
}

fn other_services(ui: &mut Controls<'_, '_>, area: Rect, ops: Option<&Operations>) {
    let plans = ops
        .and_then(|o| o.cloud.as_ref())
        .map_or(0, |view| view.plans.len());
    let open = |ui: &mut Controls<'_, '_>, at: Rect| {
        Button::new(
            ui.m.get("folder-rclone-open"),
            go(BackupPage::Connections),
            Variant::Secondary,
        )
        .draw(
            ui.f,
            Rect {
                width: NAME.min(at.width),
                ..at
            },
            ui.scene,
        );
    };
    if area.height < 5 {
        // The smallest window keeps the way there and leaves the explanation out.
        open(ui, inner(row(area, area.height.saturating_sub(1), 1)));
        return;
    }
    let card = row(area, 1, 5);
    block(ui.f, card, ui.m.get("folder-rclone-title"));
    let r = inner(card);
    if plans > 0 {
        let count =
            ui.m.values("folder-rclone-plans", &[("value", plans.to_string())]);
        line(ui.f, row(r, 1, 1), count, theme::TEXT, false);
    } else {
        paragraph(ui, row(r, 1, 2), "folder-rclone-help", theme::TEXT);
    }
    open(ui, row(r, if card.height < 5 { 3 } else { 4 }, 1));
}

/// The commands of the connected folder. Without one, the page itself holds the choices.
pub(super) fn footer(
    ui: &mut Controls<'_, '_>,
    area: Rect,
    panel: &Panel,
    ops: Option<&Operations>,
) {
    let Some(ops) = ops.filter(|o| o.object_destination.is_some()) else {
        ui.buttons(
            area,
            &[
                (
                    "bc-schedule",
                    go(BackupPage::Schedules),
                    Variant::Secondary,
                    true,
                ),
                (
                    "bc-return",
                    go(BackupPage::Overview),
                    Variant::Secondary,
                    true,
                ),
            ],
        );
        return;
    };
    let latest = sendable(panel);
    let ready = crate::cloud_view::worker_available(panel) && ops.keep.is_some();
    ui.buttons(
        area,
        &[
            (
                "folder-send",
                Action::Backup(Command::StoreObject(latest.unwrap_or(0))),
                // The schedule that is missing comes first.
                if waits_for_schedule(ops) {
                    Variant::Secondary
                } else {
                    Variant::Primary
                },
                latest.is_some(),
            ),
            (
                if ops.daily_webdav.is_some() {
                    "folder-auto-off"
                } else {
                    "folder-auto-on"
                },
                Action::Backup(Command::DailyWebdav),
                Variant::Secondary,
                ready,
            ),
            (
                "folder-find",
                Action::Backup(Command::FindCopies),
                Variant::Secondary,
                crate::webdav_view::worker_blocked(panel).is_none(),
            ),
            (
                "folder-change",
                Action::Backup(Command::ReplaceFolder),
                Variant::Secondary,
                ready,
            ),
        ],
    );
}

fn fact(ui: &mut Controls<'_, '_>, area: Rect, name: &str, (value, color): (String, Color)) {
    line(ui.f, area, ui.m.get(name), theme::MUTED, false);
    let x = VALUE.min(area.width);
    line(
        ui.f,
        Rect::new(area.x + x, area.y, area.width - x, area.height),
        value,
        color,
        true,
    );
}

fn paragraph(ui: &mut Controls<'_, '_>, area: Rect, key: &str, color: Color) {
    ui.f.render_widget(
        Paragraph::new(ui.m.get(key))
            .style(theme::surface().fg(color))
            .wrap(Wrap { trim: true }),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CloudView, Component, Details, Institution, Messages, Mode, Section, ServerStatus,
        Snapshot, access_actions::Actions, ui::Scene,
    };
    use ratatui::{Terminal, backend::TestBackend};

    fn page() -> Panel {
        let mut panel = Panel::live(Institution::default());
        if let Mode::Live(live) = &mut panel.mode {
            live.snapshot = Some(Snapshot {
                status: ServerStatus::Running(Details {
                    version: "0.1.0".into(),
                    pid: 42,
                    uptime_seconds: 60,
                    database: Component::Ok,
                    indexer: Component::Ok,
                    listen: None,
                }),
                operations: Operations {
                    cloud: Some(CloudView::default()),
                    ..Operations::default()
                },
                ..Snapshot::default()
            });
        }
        panel.section = Section::Backup;
        panel.backups.page = BackupPage::Cloud;
        panel
    }

    #[test]
    fn a_service_is_chosen_with_the_mouse_or_with_the_keyboard() {
        let m = Messages::new("en").unwrap();
        for (width, height) in [(80, 18), (80, 24), (160, 50)] {
            for (kind, name, _) in SERVICES {
                let mut panel = page();
                let mut scene = Scene::default();
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal
                    .draw(|f| crate::view::interactive(f, &panel, &m, false, &mut scene))
                    .unwrap();
                scene.reconcile();
                let shown = terminal.backend().buffer();
                let at = (0..height)
                    .flat_map(|y| (0..width).map(move |x| (x, y)))
                    .find(|&(x, y)| {
                        m.get(name)
                            .chars()
                            .zip(x..width)
                            .all(|(c, x)| shown[(x, y)].symbol() == c.to_string())
                    })
                    .unwrap();
                let chosen = Action::Backup(Command::Connect(kind));
                scene.press(at.into());
                assert_eq!(scene.release(at.into()), Some(chosen), "{kind} {width}");
                assert!(
                    (0..30).any(|_| scene.focus_next(true) == Some(chosen)),
                    "{kind} {width}"
                );
                let command = Command::Connect(kind);
                crate::backup_center::apply(command, &mut panel, &mut Actions::default(), 0);
                let form = panel.form.as_ref().unwrap();
                assert_eq!(form.values.first().map(String::as_str), Some(kind));
            }
        }
    }
}
