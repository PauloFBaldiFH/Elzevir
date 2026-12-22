// SPDX-License-Identifier: GPL-3.0-or-later
//! The operator's overview of observed health, retained backups and listeners.
use crate::{
    Inspection, LiveState, LocalBackup, Messages, Mode, Operations, Panel, Section, ServerStatus,
    Snapshot,
    backup_center::bytes,
    dashboard::{row, text},
    ui::{
        self, Action, Availability, Button, Intent, Scene, Variant,
        page::{self, Page, columns, enabled, inset, ready, slice, strong},
        theme,
    },
};
use ratatui::{
    Frame,
    layout::{Constraint, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Paragraph, Wrap},
};

fn emphasis(s: String, color: Color) -> Line<'static> {
    Line::from(s).style(Style::new().fg(color).add_modifier(Modifier::BOLD))
}

fn protection(ops: Option<&Operations>, m: &Messages) -> Vec<Line<'static>> {
    let (key, color) = match ops.map(|o| o.local_backup).unwrap_or_default() {
        LocalBackup::Verified => ("home-verified", theme::SUCCESS),
        LocalBackup::Empty => ("home-no-backup", theme::WARNING),
        LocalBackup::Unknown => ("home-unknown-backup", theme::MUTED),
    };
    let mut rows = vec![emphasis(m.get(key), color)];
    if let Some(ops) = ops {
        if let Some(job) = ops
            .jobs
            .iter()
            .find(|job| matches!(job.action, "op-backup-now" | "cloud-backup"))
        {
            rows.push(row(
                m,
                "home-attempt",
                Some(format!("{} · {}", m.get(job.state), m.time(&job.at))),
            ));
        }
        if ops.latest_export_failed == Some(true) {
            rows.push(emphasis(m.get("home-export-failed"), theme::WARNING));
        }
        let remote = ops.cloud.as_ref().map(|cloud| {
            cloud
                .transfers
                .first()
                .map_or_else(|| m.get("home-no-transfer"), |(_, _, status)| m.get(status))
        });
        if ops.object_destination.is_some()
            && let Some(archive) = ops.artifacts.first()
        {
            let state = crate::webdav_view::status(ops, &archive.id);
            rows.push(emphasis(
                m.values("dav-status", &[("value", m.get(state))]),
                crate::webdav_view::tint(state),
            ));
            if ops.cloud.as_ref().is_some_and(|c| !c.transfers.is_empty()) {
                rows.push(row(m, "home-cloud", remote));
            }
        } else {
            rows.push(row(m, "home-cloud", remote));
        }
        if let Some(cloud) = &ops.cloud {
            let pending = cloud
                .transfers
                .iter()
                .skip(1)
                .filter(|(_, _, s)| matches!(s.as_str(), "op-queued" | "cloud-unconfirmed"))
                .count();
            if pending > 0 {
                rows.push(row(m, "home-older-pending", Some(pending.to_string())));
            }
        }
        if let Some(daily) = &ops.daily {
            rows.push(row(m, "home-daily", Some(text(daily))));
        }
    }
    rows
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Endpoint {
    Catalog,
    Staff,
}

impl Endpoint {
    const ALL: [Self; 2] = [Self::Catalog, Self::Staff];
    fn key(self) -> &'static str {
        match self {
            Self::Catalog => "desk-local-catalog",
            Self::Staff => "desk-local-staff",
        }
    }
    pub(crate) fn url(self, sample: &Snapshot) -> Option<&str> {
        match self {
            Self::Catalog => sample.addresses.catalog.as_deref(),
            Self::Staff => sample.addresses.staff.as_deref(),
        }
    }
}

pub(crate) fn draw(frame: &mut Frame, panel: &Panel, m: &Messages, ascii: bool, scene: &mut Scene) {
    let Mode::Live(state) = &panel.mode else {
        return;
    };
    let sample = state.snapshot.as_ref().filter(|_| state.age_seconds <= 5);
    let area = frame.area();
    let wide = area.width >= page::WIDE;
    let roomy = u16::from(wide && area.height >= 40);
    let outer = page::margins(area);
    page::masthead(frame, panel, m, ascii);
    let heading = slice(outer, 2 + roomy, 1);
    frame.render_widget(
        Paragraph::new(m.get("desk-title"))
            .style(Style::new().fg(theme::TEXT).add_modifier(Modifier::BOLD)),
        heading,
    );
    let bar_h = page::bar_height(area);
    let quick = Rect::new(outer.x, area.bottom() - bar_h - 2, outer.width, bar_h);
    let view = Rect::new(
        outer.x,
        heading.bottom() + 1,
        outer.width,
        quick.y.saturating_sub(heading.bottom() + 2),
    );
    let tile_h = 3 + 2 * roomy;
    let status_h = if wide { tile_h } else { 2 * tile_h + 1 };
    let mid_h = 9 + 3 * roomy;
    let mid_y = status_h + 1;
    let access_y = mid_y + if wide { mid_h + 1 } else { 2 * (mid_h + 1) };
    let access_h = if wide { 10 + roomy } else { 12 };
    let inspection = panel.inspection.as_ref();
    let total = if inspection.is_some() {
        13
    } else {
        access_y + access_h
    };
    let limit = total.saturating_sub(view.height);
    scene.scroll_limit = limit;
    let offset = panel.scroll.min(limit);
    let scroll_w = if limit > 0 { 2 } else { 0 };
    let content = Rect::new(view.x, 0, view.width - scroll_w, total);
    let mut page = Page {
        frame,
        scene,
        m,
        viewport: view,
        offset,
        ascii,
    };
    if let Some(issue) = inspection {
        welcome(&mut page, content, issue);
    } else {
        let slots = if wide {
            columns(slice(content, 0, tile_h), 4)
        } else {
            [0, tile_h + 1]
                .into_iter()
                .flat_map(|y| columns(slice(content, y, tile_h), 2))
                .collect()
        };
        tiles(&mut page, &slots, panel, state, sample);
        let middle = if wide {
            columns(slice(content, mid_y, mid_h), 2)
        } else {
            vec![
                slice(content, mid_y, mid_h),
                slice(content, mid_y + mid_h + 1, mid_h),
            ]
        };
        if let [resources, ops] = middle.as_slice() {
            meters(&mut page, *resources, sample);
            operations(&mut page, *ops, panel, state, sample);
        }
        addresses(&mut page, slice(content, access_y, access_h), sample, panel);
    }
    page::scrollbar(frame, view, total, offset);
    footer(frame, scene, panel, m, quick, sample, offset);
}

fn footer(
    frame: &mut Frame,
    scene: &mut Scene,
    panel: &Panel,
    m: &Messages,
    quick: Rect,
    sample: Option<&Snapshot>,
    offset: u16,
) {
    let links = if let Some(inspection) = &panel.inspection {
        let mut links = vec![
            ("tab-settings", Action::Section(Section::Settings)),
            ("tab-health", Action::Section(Section::Diagnostics)),
        ];
        if inspection.can_prepare_restore() {
            links.insert(
                0,
                ("inspect-restore-link", Action::Section(Section::Backup)),
            );
        }
        links
    } else {
        vec![
            (
                "desk-backups",
                crate::backup_center::go(crate::BackupPage::Overview),
            ),
            ("desk-restore", Action::Launch(Intent::Restore)),
            ("desk-addresses", Action::Section(Section::Addresses)),
            ("tab-settings", Action::Section(Section::Settings)),
        ]
    };
    let slots = columns(quick, u16::try_from(links.len()).unwrap_or_default());
    for ((key, action), r) in links.into_iter().zip(slots) {
        let state = if matches!(action, Action::Launch(..)) {
            ready(sample.is_some(), panel.diagnostics.pending)
        } else {
            Availability::Enabled
        };
        Button::new(m.get(key), action, Variant::Secondary)
            .available(state)
            .draw(frame, r, scene);
    }
    page::message_line(frame, scene, panel, m, offset);
}

fn tiles(
    page: &mut Page<'_, '_>,
    slots: &[Rect],
    panel: &Panel,
    state: &LiveState,
    sample: Option<&Snapshot>,
) {
    let ops = sample.map(|s| &s.operations);
    let backup = match ops.map(|o| o.local_backup).unwrap_or_default() {
        LocalBackup::Verified => ("desk-verified", theme::SUCCESS),
        LocalBackup::Empty => ("desk-empty", theme::WARNING),
        LocalBackup::Unknown => ("panel-unknown", theme::MUTED),
    };
    let http = match sample.map(|s| s.addresses.catalog_test) {
        Some(crate::CheckResult::Ok) => ("desk-tested", theme::SUCCESS),
        Some(crate::CheckResult::Failed) => ("desk-test-failed", theme::WARNING),
        Some(crate::CheckResult::NotRun) => ("desk-http-untested", theme::MUTED),
        _ => ("panel-unknown", theme::MUTED),
    };
    let release = if ops.is_some_and(|o| o.update_available) {
        ("ui-update-available", theme::WARNING)
    } else if ops.and_then(|o| o.latest.as_ref()).is_some() {
        ("desk-current", theme::SUCCESS)
    } else {
        ("desk-unchecked", theme::MUTED)
    };
    let cards = [
        (
            "home-server",
            page::service(panel),
            if state.institution.managed {
                "home-managed"
            } else {
                "home-personal"
            },
            Section::Restart,
        ),
        (
            "home-protection",
            backup,
            "desk-local-copy",
            Section::Backup,
        ),
        (
            "desk-local-catalog",
            http,
            "desk-local-http",
            Section::Addresses,
        ),
        (
            "desk-release",
            release,
            "desk-release-hint",
            Section::Updates,
        ),
    ];
    for ((key, (status, color), hint, section), r) in cards.into_iter().zip(slots.iter().copied()) {
        page.linked_block(r, key, Action::Section(section));
        let marker = if page.ascii { "*" } else { "●" };
        page.line(
            slice(inset(r, 1), if r.height >= 5 { 2 } else { 1 }, 1),
            Line::from(format!("{marker} {}", page.m.get(status))).style(strong(color)),
        );
        if r.height >= 5 {
            page.label(
                slice(inset(r, 1), 3, 1),
                hint,
                theme::surface().fg(theme::MUTED),
            );
        }
    }
}

#[expect(
    clippy::float_arithmetic,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "CPU usage is a sampled float; clamp it to the bounded terminal cell count before conversion"
)]
fn cpu_cells(percent: f32, width: u16) -> u16 {
    (percent.clamp(0.0, 100.0) * f32::from(width) / 100.0).round() as u16
}

fn meters(page: &mut Page<'_, '_>, r: Rect, sample: Option<&Snapshot>) {
    page.block(r, "desk-machine");
    let inner = inset(r, 1);
    let host = sample.map(|s| &s.host);
    let cpu = host.and_then(|h| h.cpu_percent).filter(|v| v.is_finite());
    let ram = host.and_then(|h| h.memory_bytes);
    let disk = sample.and_then(|s| s.storage.available_bytes.zip(s.storage.capacity_bytes));
    let ratio = |(used, total): (u64, u64)| {
        (u128::from(used.min(total)) * u128::from(inner.width))
            .checked_div(u128::from(total))
            .and_then(|n| u16::try_from(n).ok())
    };
    let unknown = || page.m.get("panel-unknown");
    let rows = [
        (
            "CPU",
            cpu.map_or_else(unknown, |v| format!("{v:.1}%")),
            cpu.map(|v| cpu_cells(v, inner.width)),
        ),
        (
            "RAM",
            ram.map_or_else(unknown, |(u, t)| format!("{} / {}", bytes(u), bytes(t))),
            ram.and_then(ratio),
        ),
        (
            "desk-disk",
            disk.map_or_else(unknown, |(free, total)| {
                format!("{} / {}", bytes(total.saturating_sub(free)), bytes(total))
            }),
            disk.and_then(|(free, total)| ratio((total.saturating_sub(free), total))),
        ),
    ];
    let start = if r.height >= 12 { 2 } else { 1 };
    for ((label, value, ratio), i) in rows.into_iter().zip(0u16..) {
        let y = start + 2 * i;
        let name = if label == "desk-disk" {
            page.m.get(label)
        } else {
            label.to_owned()
        };
        let line = slice(inner, y, 1);
        page.line(line, Line::from(name).style(strong(theme::TEXT)));
        let v = page.visible(line);
        if !v.is_empty() {
            page.frame.render_widget(
                Paragraph::new(value)
                    .right_aligned()
                    .style(theme::surface().fg(theme::MUTED)),
                v,
            );
        }
        let bar = slice(inner, y + 1, 1);
        page.paint(bar, Style::new().bg(theme::BACKGROUND));
        if let Some(fill) = ratio {
            page.paint(
                Rect { width: fill, ..bar },
                Style::new().bg(if i == 2 {
                    theme::SUCCESS
                } else {
                    theme::ACCENT
                }),
            );
        }
    }
    let rss = host.and_then(|h| h.resident).map(bytes);
    let proc_cpu = host.and_then(|h| h.process_cpu).map(|n| format!("{n:.1}%"));
    page.line(
        slice(inner, r.height - 2, 1),
        Line::from(page.m.values(
            "desk-process",
            &[
                ("rss", rss.unwrap_or_else(|| page.m.get("panel-unknown"))),
                (
                    "cpu",
                    proc_cpu.unwrap_or_else(|| page.m.get("panel-unknown")),
                ),
            ],
        )),
    );
    page.line(
        slice(inner, r.height - 1, 1),
        row(
            page.m,
            "home-db",
            sample.and_then(|s| s.storage.database_bytes).map(bytes),
        ),
    );
}

fn operations(
    page: &mut Page<'_, '_>,
    r: Rect,
    panel: &Panel,
    state: &LiveState,
    sample: Option<&Snapshot>,
) {
    page.block(r, "desk-operations");
    let inner = inset(r, 1);
    let ops = sample.map(|s| &s.operations);
    let button_h = if r.height > 9 { 3 } else { 2 };
    let mut rows = protection(ops, page.m);
    if let Some(ops) = ops
        && ops.daily.is_none()
        && ops.keep.is_some()
    {
        rows.push(Line::from(page.m.get("home-unscheduled")));
    }
    for (line, i) in rows.into_iter().zip(1..r.height - button_h - 1) {
        page.line(slice(inner, i, 1), line);
    }
    let status = sample.map(|s| &s.status);
    let online = crate::ServerAction::Stop.applies_to(status);
    let stopped = crate::ServerAction::Start.applies_to(status);
    let mut actions = vec![("desk-create", Intent::Create, Variant::Primary, online)];
    if state.institution.managed || !stopped {
        actions.push((
            "desk-restart",
            Intent::Restart,
            Variant::Secondary,
            state.institution.managed || crate::ServerAction::Restart.applies_to(status),
        ));
    }
    if !state.institution.managed {
        actions.push(if stopped {
            ("desk-start", Intent::Start, Variant::Secondary, true)
        } else {
            ("desk-stop", Intent::Stop, Variant::Danger, online)
        });
    }
    let slots = columns(
        slice(inner, r.height - button_h - 1, button_h),
        u16::try_from(actions.len()).unwrap_or(3),
    );
    for ((key, intent, variant, allowed), rect) in actions.into_iter().zip(slots) {
        page.button(
            rect,
            key,
            Action::Launch(intent),
            variant,
            ready(
                allowed,
                panel.diagnostics.pending
                    || (intent == Intent::Create
                        && ops.is_some_and(|o| {
                            o.jobs.iter().any(|j| {
                                matches!(j.action, "op-backup-now" | "cloud-backup")
                                    && matches!(j.state, "op-queued" | "op-running")
                            })
                        })),
            ),
        );
    }
}

fn addresses(page: &mut Page<'_, '_>, r: Rect, sample: Option<&Snapshot>, panel: &Panel) {
    page.block(r, "desk-addresses");
    let m = page.m;
    let inner = inset(r, 1);
    let local = sample
        .filter(|s| s.addresses.tested_at.is_some())
        .map_or_else(
            || m.get("desk-http-untested"),
            |s| {
                m.values(
                    "desk-http-status",
                    &[
                        (
                            "catalog",
                            crate::address_view::check(m, s.addresses.catalog_test),
                        ),
                        (
                            "staff",
                            crate::address_view::check(m, s.addresses.staff_test),
                        ),
                    ],
                )
            },
        );
    let compact = r.width < 95;
    let detail = theme::surface().fg(theme::MUTED);
    page.line(slice(inner, 1, 1), Line::from(local).style(detail));
    let bound = sample.and_then(|s| match &s.status {
        ServerStatus::Running(d) | ServerStatus::Degraded(d) => d.listen,
        _ => None,
    });
    if let Mode::Live(state) = &panel.mode {
        let configured = row(
            m,
            "home-bind",
            state.institution.configured_listen.map(|s| s.to_string()),
        );
        let observed = row(m, "home-observed", bound.map(|s| s.to_string()));
        if compact {
            page.line(slice(inner, 3, 1), configured.style(detail));
            page.line(slice(inner, 4, 1), observed.style(detail));
        } else {
            page.line(
                slice(inner, 2, 1),
                Line::from(format!("{configured}   |   {observed}")).style(detail),
            );
        }
    }
    address_rows(page, inner, sample, if compact { 5 } else { 3 });
    address_tests(page, inner, sample, panel.diagnostics.pending);
}

fn address_tests(page: &mut Page<'_, '_>, inner: Rect, sample: Option<&Snapshot>, pending: bool) {
    let m = page.m;
    let y = inner.height - 1;
    let local = slice(Rect { width: 21, ..inner }, y, 1);
    page.button(
        local,
        "desk-test-local",
        Action::Launch(Intent::TestLocal),
        Variant::Secondary,
        ready(sample.is_some(), pending),
    );
    page.line(
        Rect::new(
            local.right() + 1,
            local.y,
            inner.right().saturating_sub(local.right() + 1),
            1,
        ),
        Line::from(m.get(if page.scene.desktop {
            "desk-local-scope"
        } else {
            "desk-no-desktop"
        }))
        .style(theme::surface().fg(theme::MUTED)),
    );
}

pub(crate) fn address_rows(
    page: &mut Page<'_, '_>,
    inner: Rect,
    sample: Option<&Snapshot>,
    start: u16,
) {
    let m = page.m;
    for (i, endpoint) in (0u16..).zip(Endpoint::ALL) {
        let y = start + i;
        let line = slice(inner, y, 1);
        let label_w = if inner.width >= 100 { 22 } else { 21 };
        let action_w = if inner.width >= 100 { 12 } else { 8 };
        let url = sample.and_then(|s| endpoint.url(s));
        let address_area = Rect::new(
            line.x + label_w,
            line.y,
            line.width - label_w - 2 * action_w - 2,
            1,
        );
        page.label(
            Rect {
                width: label_w,
                ..line
            },
            endpoint.key(),
            theme::surface().fg(theme::TEXT),
        );
        page.line(
            address_area,
            Line::from(url.map_or_else(|| m.get("panel-unknown"), text)).style(
                theme::surface().fg(if url.is_some() {
                    theme::ACCENT
                } else {
                    theme::MUTED
                }),
            ),
        );
        for (j, open, key) in [(0, false, "desk-copy"), (1, true, "desk-open")] {
            page.button(
                Rect::new(
                    address_area.right() + 1 + j * (action_w + 1),
                    line.y,
                    action_w,
                    1,
                ),
                key,
                Action::Address(endpoint, open),
                Variant::Secondary,
                enabled(url.is_some() && (!open || page.scene.desktop)),
            );
        }
    }
}

fn welcome(page: &mut Page<'_, '_>, r: Rect, issue: &Inspection) {
    use crate::InstallationIssue::{
        InvalidConfig, Legacy, MissingAdministrator, MissingDatabase, New, Unavailable,
    };
    let r = Rect { height: 12, ..r };
    let inner = inset(r, 2);
    page.block(r, "inspect-installation");
    page.label(
        slice(inner, 2, 1),
        if issue.issue == New {
            "inspect-empty"
        } else {
            "inspect-review"
        },
        strong(theme::WARNING),
    );
    let reason = match issue.issue {
        New => "inspect-new",
        MissingAdministrator => "inspect-no-admin",
        Legacy => "inspect-legacy",
        InvalidConfig => "inspect-config",
        MissingDatabase => "inspect-no-db",
        Unavailable => "inspect-unknown",
    };
    let message = slice(inner, 3, 2);
    let visible = page.visible(message);
    if !visible.is_empty() {
        page.frame.render_widget(
            Paragraph::new(page.m.get(reason))
                .style(theme::surface())
                .wrap(Wrap { trim: true })
                .scroll((page.offset.saturating_sub(message.y), 0)),
            visible,
        );
    }
    let location = text(&issue.location);
    if !location.is_empty() {
        let label = match issue.issue {
            New | Legacy => "desk-data",
            InvalidConfig => "inspect-config-path",
            MissingDatabase | MissingAdministrator => "inspect-db-path",
            Unavailable => "inspect-path",
        };
        page.label(slice(inner, 5, 1), label, strong(theme::MUTED));
        page.line(slice(inner, 6, 1), Line::from(location));
    }
    let (key, action) = if issue.issue == New {
        ("inspect-create", Action::Launch(Intent::Setup))
    } else if issue.running {
        ("inspect-connect", Action::Launch(Intent::Setup))
    } else {
        ("tab-settings", Action::Section(Section::Settings))
    };
    let actions = columns(slice(inner, 8, 3), 2);
    for (slot, (label, intent, style)) in actions.into_iter().zip([
        (key, action, Variant::Primary),
        (
            "inspect-diagnosis",
            Action::Section(Section::Diagnostics),
            Variant::Secondary,
        ),
    ]) {
        page.button(slot, label, intent, style, Availability::Enabled);
    }
}

pub(crate) fn gallery(frame: &mut Frame, m: &Messages, scene: &mut Scene) {
    let rect = frame
        .area()
        .centered(Constraint::Max(96), Constraint::Length(17));
    ui::fill(frame, rect, theme::surface());
    let inner = inset(rect, 2);
    frame.render_widget(
        Paragraph::new(m.get("desk-gallery")).style(strong(theme::WARNING)),
        slice(inner, 1, 1),
    );
    frame.render_widget(
        Paragraph::new(m.get("desk-gallery-help")).style(theme::surface()),
        slice(inner, 3, 1),
    );
    let mut slots = columns(slice(inner, 5, 3), 3);
    slots.extend(columns(slice(inner, 9, 3), 3));
    let examples = [
        (
            "desk-primary",
            true,
            Variant::Primary,
            Availability::Enabled,
        ),
        (
            "desk-secondary",
            true,
            Variant::Secondary,
            Availability::Enabled,
        ),
        ("desk-danger", false, Variant::Danger, Availability::Enabled),
        (
            "desk-disabled",
            true,
            Variant::Secondary,
            Availability::Disabled,
        ),
        ("desk-busy", true, Variant::Secondary, Availability::Busy),
        (
            "desk-success",
            true,
            Variant::Success,
            Availability::Enabled,
        ),
    ];
    for ((key, value, variant, available), r) in examples.into_iter().zip(slots) {
        Button::new(m.get(key), Action::Sample(value), variant)
            .available(available)
            .draw(frame, r, scene);
    }
    if let Some(ok) = scene.sample {
        frame.render_widget(
            Paragraph::new(m.get(if ok {
                "desk-example-ok"
            } else {
                "desk-example-error"
            }))
            .style(strong(if ok { theme::SUCCESS } else { theme::WARNING })),
            slice(inner, 13, 1),
        );
    }
    Button::new(m.get("desk-close"), Action::Gallery, Variant::Quiet).draw(
        frame,
        slice(inner, 15, 1),
        scene,
    );
}
