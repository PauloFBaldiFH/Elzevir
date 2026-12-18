// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared panel colours.

use ratatui::style::{Color, Modifier, Style};

pub(crate) const BACKGROUND: Color = Color::Rgb(0x0b, 0x17, 0x25);
pub(crate) const SURFACE: Color = Color::Rgb(0x16, 0x29, 0x3b);
pub(crate) const BORDER: Color = Color::Rgb(0x36, 0x50, 0x67);
pub(crate) const ACCENT: Color = Color::Rgb(0x79, 0xc2, 0xfa);
pub(crate) const SUCCESS: Color = Color::Rgb(0x75, 0xda, 0xad);
pub(crate) const WARNING: Color = Color::Rgb(0xff, 0xb4, 0x57);
pub(crate) const TEXT: Color = Color::Rgb(0xe5, 0xef, 0xf8);
pub(crate) const MUTED: Color = Color::Rgb(0xa0, 0xb4, 0xc6);

pub(crate) const fn surface() -> Style {
    Style::new().fg(TEXT).bg(SURFACE)
}

pub(crate) const fn selected() -> Style {
    Style::new()
        .fg(BACKGROUND)
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD)
}

pub(crate) const fn muted() -> Style {
    Style::new().fg(MUTED).bg(BACKGROUND)
}

pub(crate) const STEEL: Color = Color::Rgb(43, 74, 98);
pub(crate) const DANGER: Color = Color::Rgb(142, 61, 71);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Section;
    use crate::ui::{Action, Scene};
    use ratatui::{Terminal, backend::TestBackend, layout::Position};

    fn luminance(color: Color) -> f64 {
        let Color::Rgb(red, green, blue) = color else {
            panic!("expected an RGB color");
        };
        let linear = |byte| {
            let value = f64::from(byte) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    }

    #[test]
    fn text_contrast_includes_file_details_and_action_labels() {
        for (text, fill) in [
            (TEXT, SURFACE),
            (MUTED, BACKGROUND),
            (MUTED, SURFACE),
            (MUTED, STEEL),
            (ACCENT, STEEL),
            (TEXT, STEEL),
            (TEXT, DANGER),
            (TEXT, BORDER),
            (BACKGROUND, TEXT),
            (BACKGROUND, ACCENT),
            (BACKGROUND, WARNING),
            (BACKGROUND, SUCCESS),
            (ACCENT, SURFACE),
            (WARNING, SURFACE),
            (SUCCESS, SURFACE),
        ] {
            let a = luminance(text);
            let b = luminance(fill);
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.5, "{text:?} on {fill:?} has contrast {ratio}");
        }
    }

    #[test]
    fn active_tab_and_pointer_or_keyboard_focus_are_distinct_without_color() {
        let mut terminal = Terminal::new(TestBackend::new(21, 1)).unwrap();
        let mut scene = Scene::default();
        let backup = Action::Section(Section::Backup);
        let health = Action::Section(Section::Diagnostics);
        for pointer in [true, false] {
            scene.pointer = pointer.then_some(Position::new(2, 0));
            if !pointer {
                assert_eq!(scene.focus_next(true), Some(health));
            }
            scene.clear();
            terminal
                .draw(|frame| {
                    scene.buttons(
                        frame,
                        frame.area(),
                        [
                            ("Health".into(), health, false),
                            ("Backup".into(), backup, true),
                        ],
                    );
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let current = buffer[(14, 0)].modifier;
            let other = buffer[(4, 0)].modifier;
            assert!(current.contains(Modifier::REVERSED));
            assert!(!other.contains(Modifier::REVERSED));
            assert!(other.contains(Modifier::UNDERLINED));
        }
    }
}
