// SPDX-License-Identifier: GPL-3.0-or-later
//! Service: whether the library is on the air and what can be done about it now.

use crate::sections::{Card, Command, Content, Side, fact, note};
use crate::{
    LiveState, Messages, Panel, ServerAction, ServerStatus,
    backup_center::{bytes, sample},
    dashboard::text,
    ui::{Variant, page, page::ready},
};
use ratatui::text::Line;

pub(crate) fn content(panel: &Panel, live: &LiveState, m: &Messages) -> Content {
    let observed = sample(panel);
    let status = observed.map(|s| &s.status);
    let managed = panel.managed();
    let (key, color) = page::service(panel);
    let details = status.and_then(|status| match status {
        ServerStatus::Running(details) | ServerStatus::Degraded(details) => Some(details),
        _ => None,
    });
    let mut rows = vec![fact(
        m,
        "service-kind",
        Some(m.get(if managed {
            "home-managed"
        } else {
            "home-personal"
        })),
    )];
    if let Some(details) = details {
        rows.push(fact(
            m,
            "service-uptime",
            Some(uptime(details.uptime_seconds)),
        ));
        rows.push(fact(
            m,
            "service-sessions",
            observed
                .and_then(|s| s.operations.sessions)
                .map(|n| n.to_string()),
        ));
        rows.push(fact(
            m,
            "service-memory",
            observed.and_then(|s| s.host.resident).map(bytes),
        ));
        rows.push(fact(
            m,
            "desk-local-catalog",
            observed
                .and_then(|s| s.addresses.catalog.as_deref())
                .map(text),
        ));
    }
    rows.push(Line::default());
    rows.push(match status {
        Some(ServerStatus::Stopped) if managed => Line::from(m.get("service-managed-stopped")),
        Some(ServerStatus::Stopped) => Line::from(m.get("service-stopped-hint")),
        _ => note(m, "service-running-hint"),
    });
    let mut heading = m.get(key);
    if matches!(status, Some(ServerStatus::Running(_)))
        && let Some(name) = live.institution.name.as_deref()
    {
        heading = format!("{} · {heading}", text(name));
    }
    Content {
        heading: (heading, color),
        cards: vec![
            Card::new("home-server", Side::Left, rows),
            Card::new(
                "service-computer",
                Side::Right,
                vec![Line::from(m.get("service-computer-help"))],
            ),
        ],
        commands: commands(status, managed, panel.diagnostics.pending),
    }
}

fn commands(status: Option<&ServerStatus>, managed: bool, pending: bool) -> Vec<Command> {
    let state = |action: ServerAction| ready(action.applies_to(status), pending);
    let mut commands = if managed {
        vec![Command::new(
            "ui-restart-service",
            't',
            Variant::Primary,
            ready(true, pending),
        )]
    } else {
        let stopped = ServerAction::Start.applies_to(status);
        vec![
            Command::new(
                "ui-start",
                'i',
                if stopped {
                    Variant::Primary
                } else {
                    Variant::Secondary
                },
                state(ServerAction::Start),
            ),
            Command::new("ui-stop", 'p', Variant::Danger, state(ServerAction::Stop)),
            Command::new(
                "ui-restart",
                't',
                Variant::Secondary,
                state(ServerAction::Restart),
            ),
        ]
    };
    commands.push(Command::new(
        "ui-reboot",
        'm',
        Variant::Secondary,
        ready(true, pending),
    ));
    commands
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
