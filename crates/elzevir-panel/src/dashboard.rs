// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe text and plain facts shared by the sections.

use crate::Messages;
use ratatui::text::Line;

pub(crate) fn text(value: &str) -> String {
    safe_text(value, 512)
}

pub(crate) fn safe_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect()
}

pub(crate) fn row(messages: &Messages, key: &str, value: Option<String>) -> Line<'static> {
    Line::from(messages.values(
        key,
        &[(
            "value",
            value.unwrap_or_else(|| messages.get("panel-unknown")),
        )],
    ))
}
