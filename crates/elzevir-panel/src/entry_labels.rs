// SPDX-License-Identifier: GPL-3.0-or-later
//! Names of files in a list. Two names that shorten to the same text are shown whole.
use crate::dashboard::text;

pub(crate) struct EntryLabel {
    pub(crate) shown: String,
    pub(crate) height: u16,
}

impl EntryLabel {
    fn expanded(name: &str, width: u16) -> Self {
        use ratatui::{style::Style, text::Span};
        let width = usize::from(width);
        let mut shown = String::new();
        let mut height = 1;
        let mut used = 0;
        let span = Span::raw(text(name));
        let symbols: Vec<_> = span
            .styled_graphemes(Style::default())
            .map(|g| (g.symbol, Span::raw(g.symbol).width()))
            .collect();
        for word in symbols.split_inclusive(|&(symbol, _)| symbol == " ") {
            // Limit unused space so even a long unbroken name fits a compact list.
            let word_width: usize = word.iter().map(|(_, cells)| cells).sum();
            let wrap_word = used >= width - width / 5 && used + word_width > width;
            for (i, &(symbol, cells)) in word.iter().enumerate() {
                if used > 0 && ((i == 0 && wrap_word) || used + cells > width) {
                    shown.push_str("\n    ");
                    height += 1;
                    used = 0;
                }
                shown.push_str(symbol);
                used += cells;
            }
        }
        Self { shown, height }
    }
}

/// Compare the entire listing, including entries that have scrolled out of view.
/// Marker space is fixed so moving the selection cannot change the line breaks.
pub(crate) fn entry_labels(entries: &[String], width: u16) -> Vec<EntryLabel> {
    let mut counts = std::collections::BTreeMap::new();
    let labels: Vec<_> = entries
        .iter()
        .map(|name| crate::restore_paths::label(name, width))
        .collect();
    for label in &labels {
        *counts.entry(label).or_insert(0) += 1;
    }
    entries
        .iter()
        .zip(&labels)
        .map(|(name, label)| {
            if counts.get(label).is_some_and(|&count| count > 1) {
                EntryLabel::expanded(name, width)
            } else {
                EntryLabel {
                    shown: label.clone(),
                    height: 1,
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_names_prefer_a_nearby_space_and_keep_repeated_spaces() {
        let label = EntryLabel::expanded("Acervo  regional", 10);
        assert_eq!(label.shown, "Acervo  \n    regional");
        assert_eq!(label.height, 2);
    }

    #[test]
    fn expanded_names_keep_unicode_graphemes_and_suppress_terminal_controls() {
        let name = "abc東京e\u{301}\u{202e}\n.zst";
        let label = EntryLabel::expanded(name, 6);
        assert_eq!(label.shown.lines().count(), usize::from(label.height));
        assert!(label.shown.contains("e\u{301}"));
        assert_eq!(
            label.shown.split_whitespace().collect::<String>(),
            "abc東京e\u{301}.zst"
        );
        for line in label.shown.lines() {
            assert!(ratatui::text::Line::from(line).width() <= 10);
        }
    }
}
