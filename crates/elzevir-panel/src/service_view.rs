// SPDX-License-Identifier: GPL-3.0-or-later
//! Service section: the server's state in large type and big clickable
//! buttons for what can be done with it now.

use crate::ui::{self, Action, Availability, Scene, Variant, label, theme};
use crate::{LiveState, Messages, Panel, ServerAction, ServerStatus};
use ratatui::{
    Frame,
    crossterm::event::KeyCode,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

/// One big button: its label, the key it presses and whether it applies now.
struct Button {
    label: &'static str,
    key: char,
    enabled: bool,
}

pub(crate) fn draw(
    frame: &mut Frame,
    panel: &Panel,
    state: &LiveState,
    messages: &Messages,
    work: Rect,
    (ascii, scene): (bool, &mut Scene),
) {
    let inner = work.inner(Margin::new(2, 1));
    let snapshot = crate::backup_center::sample(panel);
    let status = snapshot.map(|sample| &sample.status);
    let gap = u16::from(inner.height >= 13);
    let [summary, _, first, second, _, result] = Layout::vertical([
        Constraint::Length(if inner.height < 11 { 3 } else { 4 }),
        Constraint::Length(gap),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(gap),
        Constraint::Min(1),
    ])
    .areas(inner);
    let lines = status_lines(
        snapshot,
        messages,
        ascii,
        panel.managed(),
        state.age_seconds > 5,
    );
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), summary);
    let idle = !panel.diagnostics.pending;
    let server = if panel.managed() {
        vec![Button {
            label: "ui-restart-service",
            key: 't',
            enabled: idle,
        }]
    } else {
        vec![
            Button {
                label: "ui-start",
                key: 'i',
                enabled: idle && ServerAction::Start.applies_to(status),
            },
            Button {
                label: "ui-stop",
                key: 'p',
                enabled: idle && ServerAction::Stop.applies_to(status),
            },
            Button {
                label: "ui-restart",
                key: 't',
                enabled: idle && ServerAction::Restart.applies_to(status),
            },
        ]
    };
    buttons(frame, first, &server, messages, (ascii, &mut *scene));
    let machine = [
        Button {
            label: "ui-settings",
            key: 'c',
            enabled: idle && state.institution.configured_listen.is_some(),
        },
        Button {
            label: "ui-reboot",
            key: 'm',
            enabled: idle,
        },
    ];
    buttons(frame, second, &machine, messages, (ascii, scene));
    let outcome = if panel.diagnostics.pending {
        Some(("op-pending", theme::ACCENT))
    } else {
        snapshot
            .and_then(|sample| sample.operations.result)
            .map(|key| {
                let colour = if matches!(key, "op-server-done" | "settings-saved") {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                };
                (key, colour)
            })
    };
    if let Some((key, colour)) = outcome {
        frame.render_widget(
            Paragraph::new(messages.get(key))
                .style(Style::new().fg(colour).add_modifier(Modifier::BOLD))
                .wrap(Wrap { trim: true }),
            result,
        );
    }
}

fn status_lines(
    snapshot: Option<&crate::Snapshot>,
    messages: &Messages,
    ascii: bool,
    managed: bool,
    stale: bool,
) -> Vec<Line<'static>> {
    let (key, colour, details) = match snapshot.map(|sample| &sample.status) {
        Some(ServerStatus::Running(details)) => {
            ("panel-state-running", theme::SUCCESS, Some(details))
        }
        Some(ServerStatus::Degraded(details)) => {
            ("panel-state-degraded", theme::WARNING, Some(details))
        }
        Some(ServerStatus::Stopped) => ("panel-state-stopped", theme::MUTED, None),
        Some(ServerStatus::Unavailable) => ("panel-state-unavailable", theme::WARNING, None),
        None if stale => ("panel-state-stale", theme::WARNING, None),
        None => ("panel-state-loading", theme::MUTED, None),
    };
    let dot = if ascii { "*" } else { "●" };
    let mut lines = vec![Line::from(vec![
        Span::styled(format!("{dot} "), Style::new().fg(colour)),
        Span::styled(
            messages.get(key),
            Style::new().fg(colour).add_modifier(Modifier::BOLD),
        ),
    ])];
    if let Some(details) = details {
        let mut facts = vec![messages.values(
            "service-uptime",
            &[("value", uptime(details.uptime_seconds))],
        )];
        if let Some(address) = snapshot
            .and_then(|sample| sample.addresses.catalog.clone())
            .or_else(|| details.listen.map(|listen| format!("http://{listen}/")))
        {
            facts.push(crate::dashboard::text(&address));
        }
        lines.push(Line::from(facts.join(if ascii {
            "  |  "
        } else {
            "  ·  "
        })));
        if let Some(sessions) = snapshot.and_then(|sample| sample.operations.sessions) {
            lines.push(Line::from(
                messages.values("service-sessions", &[("value", sessions.to_string())]),
            ));
        }
    } else if key == "panel-state-stopped" {
        lines.push(
            Line::from(messages.get(if managed {
                "service-managed-stopped"
            } else {
                "service-stopped-hint"
            }))
            .style(Style::new().fg(theme::MUTED)),
        );
    }
    lines
}

fn buttons(
    frame: &mut Frame,
    area: Rect,
    buttons: &[Button],
    messages: &Messages,
    (ascii, scene): (bool, &mut Scene),
) {
    // The computer action needs more room when the two sidebars first appear.
    let layout = if buttons.len() == 2 && area.width < 66 {
        Layout::horizontal([Constraint::Fill(3), Constraint::Fill(4)])
    } else {
        Layout::horizontal(vec![Constraint::Fill(1); buttons.len()])
    };
    let areas = layout.spacing(2).split(area);
    for (button, rect) in buttons.iter().zip(areas.iter().copied()) {
        let mut text = label(messages.get(button.label), ascii || rect.width < 20);
        let availability = if button.enabled {
            text = format!("{text} [{}]", button.key);
            Availability::Enabled
        } else {
            Availability::Disabled
        };
        ui::Button::new(
            text,
            Action::Key(KeyCode::Char(button.key)),
            Variant::Secondary,
        )
        .available(availability)
        .draw(frame, rect, scene);
        // Inherit the button colors, including its focused and pressed states.
        frame.render_widget(
            crate::view::block(String::new(), ascii)
                .style(Style::default())
                .border_style(Style::default()),
            rect,
        );
    }
}

/// Uptime in the largest two units, e.g. `2 h 5 min`.
fn uptime(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3_600 % 24, seconds / 60 % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} d {hours} h"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn uptime_uses_the_two_largest_units() {
        assert_eq!(super::uptime(59), "0 min");
        assert_eq!(super::uptime(7_500), "2 h 5 min");
        assert_eq!(super::uptime(3 * 86_400 + 4 * 3_600 + 60), "3 d 4 h");
    }
}
