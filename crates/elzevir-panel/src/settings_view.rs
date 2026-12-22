// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings: the library's name, language and address, and its administrators.

use crate::sections::{Card, Command, Content, Side, fact, note};
use crate::{
    LiveState, Messages, Panel,
    dashboard::text,
    ui::{Variant, page::ready, theme},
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
    Content {
        heading: (m.get("settings-heading"), theme::TEXT),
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
                Variant::Primary,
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
            Command::new(
                "account-title",
                'n',
                Variant::Secondary,
                ready(panel.can_create_administrator(), pending),
            ),
        ],
    }
}
