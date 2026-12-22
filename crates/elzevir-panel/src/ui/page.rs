// SPDX-License-Identifier: GPL-3.0-or-later
//! The frame every section shares: header, scrolling cards, command bar and message line.

use super::{Action, Availability, Button, Scene, Variant, fill, theme};
use crate::{Messages, Mode, Panel, ServerStatus, dashboard::text};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Paragraph, Wrap},
};

/// Width from which two columns of cards fit.
pub(crate) const WIDE: u16 = 112;

pub(crate) fn slice(area: Rect, y: u16, height: u16) -> Rect {
    Rect::new(area.x, area.y + y, area.width, height)
}
pub(crate) fn inset(area: Rect, x: u16) -> Rect {
    Rect::new(
        area.x + x,
        area.y,
        area.width.saturating_sub(2 * x),
        area.height,
    )
}
pub(crate) fn columns(area: Rect, count: u16) -> Vec<Rect> {
    Layout::horizontal((0..count).map(|_| Constraint::Fill(1)))
        .spacing(1)
        .split(area)
        .to_vec()
}
pub(crate) fn strong(color: Color) -> Style {
    theme::surface().fg(color).add_modifier(Modifier::BOLD)
}
pub(crate) fn enabled(value: bool) -> Availability {
    if value {
        Availability::Enabled
    } else {
        Availability::Disabled
    }
}
pub(crate) fn ready(value: bool, pending: bool) -> Availability {
    if pending && value {
        Availability::Busy
    } else {
        enabled(value)
    }
}

/// The frame's content area without its side margins.
pub(crate) fn margins(area: Rect) -> Rect {
    inset(area, if area.width >= WIDE { 2 } else { 1 })
}

/// Rows of the command bar: tall buttons only where the cards keep their room.
pub(crate) fn bar_height(area: Rect) -> u16 {
    if area.height >= 28 { 3 } else { 2 }
}

/// All child geometry is in content coordinates. The same viewport clips drawing and pointer targets.
pub(crate) struct Page<'a, 'f> {
    pub(crate) frame: &'a mut Frame<'f>,
    pub(crate) scene: &'a mut Scene,
    pub(crate) m: &'a Messages,
    pub(crate) viewport: Rect,
    pub(crate) offset: u16,
    pub(crate) ascii: bool,
}

impl Page<'_, '_> {
    pub(crate) fn visible(&self, area: Rect) -> Rect {
        let clipped = area.intersection(Rect::new(
            self.viewport.x,
            self.offset,
            self.viewport.width,
            self.viewport.height,
        ));
        if clipped.is_empty() {
            return Rect::default();
        }
        Rect::new(
            clipped.x,
            self.viewport.y + clipped.y - self.offset,
            clipped.width,
            clipped.height,
        )
    }
    pub(crate) fn paint(&mut self, r: Rect, style: Style) {
        let v = self.visible(r);
        fill(self.frame, v, style);
    }
    pub(crate) fn line(&mut self, r: Rect, line: impl Into<Line<'static>>) {
        let v = self.visible(slice(r, 0, 1));
        if !v.is_empty() {
            self.frame.render_widget(Paragraph::new(line.into()), v);
        }
    }
    pub(crate) fn label(&mut self, r: Rect, key: &str, style: Style) {
        self.line(r, Line::from(self.m.get(key)).style(style));
    }
    /// Wrapped text, scrolled with the page when its first rows are above the viewport.
    pub(crate) fn paragraph(&mut self, r: Rect, lines: Vec<Line<'static>>) {
        let v = self.visible(r);
        if !v.is_empty() {
            self.frame.render_widget(
                Paragraph::new(lines)
                    .style(theme::surface())
                    .wrap(Wrap { trim: false })
                    .scroll((self.offset.saturating_sub(r.y), 0)),
                v,
            );
        }
    }
    pub(crate) fn block(&mut self, r: Rect, key: &str) {
        self.titled(r, key, theme::STEEL);
    }
    fn titled(&mut self, r: Rect, key: &str, band: Color) {
        self.paint(r, theme::surface());
        let band = theme::surface().bg(band).add_modifier(Modifier::BOLD);
        self.paint(slice(r, 0, 1), band);
        self.label(inset(r, 1), key, band);
    }
    /// A card that opens something: the whole card is one target, and pointer or
    /// keyboard focus marks its title.
    pub(crate) fn linked_block(&mut self, r: Rect, key: &str, action: Action) {
        let v = self.visible(r);
        let active =
            !v.is_empty() && (self.scene.add(v, action) || self.scene.focused == Some((v, action)));
        self.titled(r, key, theme::STEEL);
        if active {
            let style = Style::new()
                .fg(theme::BACKGROUND)
                .bg(theme::ACCENT)
                .add_modifier(Modifier::BOLD);
            self.paint(slice(r, 0, 1), style);
            self.label(inset(r, 1), key, style);
        }
    }
    pub(crate) fn button(
        &mut self,
        r: Rect,
        key: &str,
        action: Action,
        variant: Variant,
        state: Availability,
    ) {
        let v = self.visible(r);
        Button::new(self.m.get(key), action, variant)
            .available(state)
            .draw(self.frame, v, self.scene);
    }
}

/// The observed server state in the operator's words.
pub(crate) fn service(panel: &Panel) -> (&'static str, Color) {
    let Mode::Live(state) = &panel.mode else {
        return ("panel-simulated", theme::WARNING);
    };
    if panel.inspection.is_some() {
        return ("inspect-mode", theme::ACCENT);
    }
    if state.age_seconds > 5 {
        return ("panel-state-stale", theme::MUTED);
    }
    match state.snapshot.as_ref().map(|s| &s.status) {
        Some(ServerStatus::Running(_)) => ("panel-state-running", theme::SUCCESS),
        Some(ServerStatus::Degraded(_)) => ("panel-state-degraded", theme::WARNING),
        Some(ServerStatus::Stopped) => ("panel-state-stopped", theme::WARNING),
        Some(ServerStatus::Unavailable) => ("panel-state-unavailable", theme::MUTED),
        None => ("panel-state-loading", theme::MUTED),
    }
}

/// First row of every section: the program, the library and the server's state.
pub(crate) fn masthead(frame: &mut Frame, panel: &Panel, m: &Messages, ascii: bool) {
    let outer = margins(frame.area());
    let header = slice(outer, 0, 1);
    let brand = if ascii { "ELZEVIR" } else { "▣ ELZEVIR" };
    frame.render_widget(
        Paragraph::new(brand).style(Style::new().fg(theme::WARNING).add_modifier(Modifier::BOLD)),
        header,
    );
    let name = match &panel.mode {
        Mode::Demo => m.get("panel-institution"),
        Mode::Live(state) => state
            .institution
            .name
            .as_deref()
            .map_or_else(|| m.get("inspect-installation"), text),
    };
    let (key, tint) = service(panel);
    let badge = format!("{} {}", if ascii { "*" } else { "●" }, m.get(key));
    let width = u16::try_from(Line::from(badge.as_str()).width())
        .unwrap_or(header.width)
        .min(header.width / 2);
    let title = Rect::new(
        header.x + 11,
        header.y,
        header.width.saturating_sub(13 + width),
        1,
    );
    frame.render_widget(
        Paragraph::new(name).style(Style::new().fg(theme::TEXT)),
        title,
    );
    frame.render_widget(
        Paragraph::new(badge).style(Style::new().fg(tint).add_modifier(Modifier::BOLD)),
        Rect::new(header.right() - width, header.y, width, 1),
    );
}

/// The action's name without the consequence that follows it in the confirmation.
pub(crate) fn short(action: &str) -> &str {
    action.split(" — ").next().unwrap_or(action)
}

/// What the message line says: the last answer, never a request that has already finished.
pub(crate) fn feedback(panel: &Panel, m: &Messages) -> Option<String> {
    if let Some(key) = panel.access_notice {
        return Some(m.get(key));
    }
    if panel.diagnostics.pending {
        return Some(m.get("op-pending"));
    }
    let operations = &crate::backup_center::sample(panel)?.operations;
    let result = operations.result?;
    // These pages show the progress of their own requests beside what was asked.
    let shown_on_page = panel.section == crate::Section::Backup
        && match panel.backups.page {
            crate::BackupPage::Schedules
            | crate::BackupPage::Connections
            | crate::BackupPage::Providers
            | crate::BackupPage::PlanConnection => true,
            crate::BackupPage::Restore => operations.recovery_result.is_some(),
            _ => false,
        };
    if result == "op-submitted" && shown_on_page {
        return None;
    }
    if result == "op-submitted"
        && let Some(job) = operations.jobs.first()
    {
        return Some(m.values(
            "op-latest-job",
            &[
                ("action", short(&m.get(job.action)).to_owned()),
                ("state", m.get(job.state)),
            ],
        ));
    }
    Some(m.get(result))
}

/// The message or the standing help at the bottom, leaving columns for controls on its right.
/// A long message takes the free row above it.
pub(crate) fn message(frame: &mut Frame, panel: &Panel, m: &Messages, reserved: u16) -> Rect {
    let outer = margins(frame.area());
    let foot = Rect::new(outer.x, outer.bottom() - 1, outer.width, 1);
    let available = foot.width.saturating_sub(reserved);
    let message = Line::from(feedback(panel, m).unwrap_or_else(|| {
        m.get(if matches!(panel.mode, Mode::Demo) {
            "panel-no-actions"
        } else {
            "desk-help"
        })
    }));
    let height = if message.width() > usize::from(available) {
        2
    } else {
        1
    };
    frame.render_widget(
        Paragraph::new(message)
            .style(theme::muted())
            .wrap(Wrap { trim: true }),
        Rect::new(foot.x, outer.bottom() - height, available, height),
    );
    foot
}

/// Last row of every section: the message or the standing help, and scrolling when there is any.
pub(crate) fn message_line(
    frame: &mut Frame,
    scene: &mut Scene,
    panel: &Panel,
    m: &Messages,
    offset: u16,
) {
    let limit = scene.scroll_limit;
    let foot = message(frame, panel, m, if limit > 0 { 25 } else { 0 });
    if limit > 0 {
        for ((key, down, allowed), r) in [
            ("desk-up", false, offset > 0),
            ("desk-down", true, offset < limit),
        ]
        .into_iter()
        .zip(columns(Rect::new(foot.right() - 24, foot.y, 24, 1), 2))
        {
            Button::new(m.get(key), Action::Scroll(down), Variant::Secondary)
                .available(enabled(allowed))
                .draw(frame, r, scene);
        }
    }
}

/// The thumb of a page taller than its viewport.
pub(crate) fn scrollbar(frame: &mut Frame, view: Rect, total: u16, offset: u16) {
    let limit = total.saturating_sub(view.height);
    if limit == 0 || view.is_empty() {
        return;
    }
    let track = Rect::new(view.right() - 1, view.y, 1, view.height);
    fill(frame, track, theme::surface());
    let rows = u32::from(view.height);
    let length = u16::try_from(rows * rows / u32::from(total))
        .unwrap_or(1)
        .max(1);
    let position =
        u32::from(offset) * u32::from(view.height.saturating_sub(length)) / u32::from(limit);
    fill(
        frame,
        Rect::new(
            track.x,
            track.y + u16::try_from(position).unwrap_or(0),
            1,
            length,
        ),
        Style::new().bg(theme::STEEL),
    );
}
