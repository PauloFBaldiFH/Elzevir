// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings: the library's name, language and address, and its administrators.

use crate::sections::{Card, Command, Content, Side, fact, note};
use crate::{
    LiveState, Messages, Panel, ServerAction,
    dashboard::text,
    ui::{Action, Intent, Variant, page::ready, theme},
};
use ratatui::text::Line;

pub(crate) fn content(panel: &Panel, live: &LiveState, m: &Messages) -> Content {
    let library = &live.institution;
    let language = library.language.as_deref().map(|code| {
        let key = format!("language-{code}");
        let name = m.get(&key);
        if name == key { text(code) } else { name }
    });
    let editable = panel.settings().is_some();
    let pending = panel.diagnostics.pending;
    let waiting = waits_for_restart(live);
    Content {
        heading: if waiting {
            (m.get("access-restart-to-apply"), theme::WARNING)
        } else {
            (m.get("settings-heading"), theme::TEXT)
        },
        cards: vec![
            Card::new(
                "settings-library",
                Side::Left,
                vec![
                    fact(m, "settings-name-short", library.name.as_deref().map(text)),
                    fact(m, "settings-language-short", language),
                    fact(
                        m,
                        "access-configured",
                        library.configured_listen.map(|a| a.to_string()),
                    ),
                    fact(m, "settings-zone", crate::zone_view::clock(panel, m)),
                    Line::default(),
                    note(
                        m,
                        if editable {
                            "settings-edit-help"
                        } else {
                            "settings-no-file"
                        },
                    ),
                ],
            ),
            Card::new(
                "settings-people",
                Side::Right,
                vec![Line::from(m.get("settings-people-help"))],
            ),
        ],
        commands: vec![
            Command::new(
                "settings-edit",
                'c',
                if waiting {
                    Variant::Secondary
                } else {
                    Variant::Primary
                },
                ready(editable, pending),
            ),
            Command::new(
                "settings-zone",
                'z',
                if crate::zone_view::unset(panel) {
                    Variant::Primary
                } else {
                    Variant::Secondary
                },
                ready(crate::zone_view::operation(panel).is_some(), pending),
            ),
            if waiting {
                // The step that is missing takes this place until it is done.
                Command {
                    label: "access-restart-now",
                    action: Action::Launch(Intent::Restart),
                    shortcut: None,
                    variant: Variant::Primary,
                    state: ready(true, pending),
                }
            } else {
                Command::new(
                    "account-title",
                    'n',
                    Variant::Secondary,
                    ready(panel.can_create_administrator(), pending),
                )
            },
        ],
    }
}

/// Whether what was saved here still waits for the running server to start again.
fn waits_for_restart(live: &LiveState) -> bool {
    live.snapshot.as_ref().is_some_and(|sample| {
        matches!(
            sample.operations.result,
            Some("settings-saved" | "zone-saved" | "zone-saved-schedule")
        ) && ServerAction::Restart.applies_to(Some(&sample.status))
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        Component, Details, Institution, Messages, Mode, Panel, Section, ServerStatus, Snapshot,
    };
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(result: Option<&'static str>, running: bool, lang: &str, size: (u16, u16)) -> String {
        let mut panel = Panel::live(Institution::default());
        panel.section = Section::Settings;
        if let Mode::Live(live) = &mut panel.mode {
            let mut sample = Snapshot::default();
            sample.operations.result = result;
            sample.status = if running {
                ServerStatus::Running(Details {
                    version: "0.1.0".into(),
                    pid: 42,
                    uptime_seconds: 60,
                    database: Component::Ok,
                    indexer: Component::Ok,
                    listen: None,
                })
            } else {
                ServerStatus::Stopped
            };
            live.snapshot = Some(sample);
        }
        let messages = Messages::new(lang).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
        terminal
            .draw(|frame| crate::draw(frame, &panel, &messages, true))
            .unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn a_saved_setting_offers_the_restart_it_waits_for() {
        for size in [(80, 18), (80, 24), (160, 45)] {
            for (lang, restart, create) in [
                ("en", "Restart now", "Create administrator"),
                ("pt-BR", "Reiniciar agora", "Criar administrador"),
            ] {
                for saved in ["settings-saved", "zone-saved", "zone-saved-schedule"] {
                    let shown = screen(Some(saved), true, lang, size);
                    assert!(shown.contains(restart), "{shown}");
                }
                // Nothing was saved, or the server is off and starts with the new settings.
                for (result, running) in [
                    (None, true),
                    (Some("op-server-done"), true),
                    (Some("settings-saved"), false),
                ] {
                    let shown = screen(result, running, lang, size);
                    assert!(!shown.contains(restart), "{shown}");
                    assert!(shown.contains(create), "{shown}");
                }
            }
        }
    }
}
