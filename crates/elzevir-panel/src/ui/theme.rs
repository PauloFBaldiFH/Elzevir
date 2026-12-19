// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared panel colours.

use ratatui::buffer::{CellDiffOption, CellWidth};
use ratatui::style::{Color, Modifier, Style};

pub(crate) const BACKGROUND: Color = Color::Rgb(0x0b, 0x17, 0x25);
pub(crate) const SURFACE: Color = Color::Rgb(0x16, 0x29, 0x3b);
pub(crate) const BORDER: Color = Color::Rgb(0x36, 0x50, 0x67);
pub(crate) const ACCENT: Color = Color::Rgb(0x79, 0xc2, 0xfa);
pub(crate) const SUCCESS: Color = Color::Rgb(0x75, 0xda, 0xad);
pub(crate) const WARNING: Color = Color::Rgb(0xff, 0xb4, 0x57);
pub(crate) const TEXT: Color = Color::Rgb(0xe5, 0xef, 0xf8);
pub(crate) const MUTED: Color = Color::Rgb(0xa5, 0xb9, 0xcb);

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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Palette {
    #[default]
    Rgb,
    Indexed,
    Monochrome,
}

impl Palette {
    pub(super) fn detect() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let term = std::env::var("TERM").unwrap_or_default();
        Self::choose(
            no_color,
            &term,
            ratatui::crossterm::style::available_color_count(),
        )
    }

    fn choose(no_color: bool, term: &str, colors: u16) -> Self {
        if no_color || term == "dumb" {
            Self::Monochrome
        } else if colors == u16::MAX || term.ends_with("-direct") {
            Self::Rgb
        } else if colors >= 256 || term.contains("256color") {
            Self::Indexed
        } else {
            Self::Monochrome
        }
    }

    // Adapt the completed frame before ratatui computes its diff. A modal can
    // cover an earlier selection, so only the final styles should survive.
    pub(super) fn apply(self, buffer: &mut ratatui::buffer::Buffer) {
        match self {
            Self::Rgb => {}
            Self::Indexed => {
                for cell in &mut buffer.content {
                    cell.fg = indexed(cell.fg);
                    cell.bg = indexed(cell.bg);
                }
            }
            Self::Monochrome => {
                let mut covered = 0;
                for cell in &mut buffer.content {
                    // A wide glyph owns its trailing cells. Distinguish them
                    // from default blanks so the next diff clears them when
                    // a narrower replacement exposes them again.
                    if covered > 0 {
                        cell.set_diff_option(CellDiffOption::Skip);
                        covered -= 1;
                    } else {
                        covered = cell.cell_width().saturating_sub(1);
                    }
                    if matches!(cell.bg, ACCENT | WARNING | SUCCESS | BORDER) {
                        cell.modifier.insert(Modifier::REVERSED);
                    }
                    cell.fg = Color::Reset;
                    cell.bg = Color::Reset;
                }
            }
        }
    }
}

// Avoid the first 16 slots, which vary with the user's terminal theme.
fn indexed(color: Color) -> Color {
    Color::Indexed(match color {
        BACKGROUND => 233,
        SURFACE => 235,
        STEEL => 237,
        BORDER => 241,
        TEXT => 255,
        MUTED => 110,
        ACCENT => 117,
        WARNING => 215,
        SUCCESS => 115,
        DANGER => 88,
        _ => return Color::Reset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Section;
    use crate::ui::{Action, Scene};
    use ratatui::{Terminal, backend::TestBackend, layout::Position};

    #[test]
    fn explicit_color_opt_out_wins_over_terminal_capabilities() {
        assert_eq!(
            Palette::choose(true, "xterm-256color", u16::MAX),
            Palette::Monochrome
        );
        assert_eq!(
            Palette::choose(false, "dumb", u16::MAX),
            Palette::Monochrome
        );
        assert_eq!(Palette::choose(false, "linux", 8), Palette::Monochrome);
        assert_eq!(
            Palette::choose(false, "screen-256color", 8),
            Palette::Indexed
        );
        assert_eq!(
            Palette::choose(false, "xterm-256color", u16::MAX),
            Palette::Rgb
        );
        assert_eq!(Palette::choose(false, "xterm-direct", 8), Palette::Rgb);
    }

    #[expect(
        clippy::float_arithmetic,
        reason = "The sRGB relative luminance formula uses fractional powers in this contrast test"
    )]
    fn luminance(color: Color) -> f64 {
        let (red, green, blue) = match color {
            Color::Rgb(r, g, b) => (r, g, b),
            Color::Indexed(index @ 16..=231) => {
                let cube = index - 16;
                let channel = |n| if n == 0 { 0 } else { 55 + 40 * n };
                (channel(cube / 36), channel(cube / 6 % 6), channel(cube % 6))
            }
            Color::Indexed(index @ 232..=255) => {
                let gray = 8 + 10 * (index - 232);
                (gray, gray, gray)
            }
            _ => panic!("expected an explicit color"),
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
            for (text, fill) in [(text, fill), (indexed(text), indexed(fill))] {
                let a = luminance(text);
                let b = luminance(fill);
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{text:?} on {fill:?} has contrast {ratio}");
            }
        }
    }

    #[test]
    fn replacing_a_wide_symbol_clears_both_columns_without_color() {
        use ratatui::{buffer::Buffer, layout::Rect};
        let area = Rect::new(0, 0, 4, 1);
        for symbol in ["🔄", "文"] {
            let mut before = Buffer::empty(area);
            before.set_string(1, 0, symbol, surface());
            Palette::Monochrome.apply(&mut before);
            let mut after = Buffer::empty(area);
            after.set_string(1, 0, "A", surface());
            Palette::Monochrome.apply(&mut after);
            assert!(before.diff(&before).is_empty());
            let changes: Vec<_> = before
                .diff_iter(&after)
                .map(|(x, _, cell)| (x, cell.symbol()))
                .collect();
            assert_eq!(changes, [(1, "A"), (2, " ")]);
        }
    }

    #[test]
    fn overlays_remove_hidden_selection_and_keep_the_dialog_readable() {
        let mut terminal = Terminal::new(TestBackend::new(40, 2)).unwrap();
        for palette in [Palette::Rgb, Palette::Indexed, Palette::Monochrome] {
            let mut scene = Scene {
                palette,
                ..Scene::default()
            };
            scene
                .draw(&mut terminal, |frame, scene| {
                    let area = frame.area();
                    frame.buffer_mut().set_style(area, selected());
                    crate::ui::dim(frame);
                    frame.render_widget(
                        ratatui::widgets::Clear,
                        ratatui::layout::Rect::new(0, 1, 40, 1),
                    );
                    frame
                        .buffer_mut()
                        .set_string(0, 1, "File", scene.highlighted_row().fg(MUTED));
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let covered = &buffer[(0, 0)];
            assert!(covered.modifier.contains(Modifier::DIM));
            assert!(!covered.modifier.contains(Modifier::REVERSED));
            let visible = &buffer[(0, 1)];
            assert_eq!(visible.symbol(), "F");
            assert!(!visible.modifier.contains(Modifier::DIM));
            match palette {
                Palette::Rgb => assert_eq!((visible.fg, visible.bg), (MUTED, STEEL)),
                Palette::Indexed => {
                    assert_eq!((visible.fg, visible.bg), (indexed(MUTED), indexed(STEEL)));
                }
                Palette::Monochrome => assert!(visible.modifier.contains(Modifier::REVERSED)),
            }
        }
    }

    #[test]
    fn active_tab_and_pointer_or_keyboard_focus_are_distinct_without_color() {
        let mut terminal = Terminal::new(TestBackend::new(21, 1)).unwrap();
        let mut scene = Scene {
            palette: Palette::Monochrome,
            ..Scene::default()
        };
        let backup = Action::Section(Section::Backup);
        let health = Action::Section(Section::Diagnostics);
        for pointer in [true, false] {
            scene.pointer = pointer.then_some(Position::new(2, 0));
            if !pointer {
                assert_eq!(scene.focus_next(true), Some(health));
            }
            scene.clear();
            scene
                .draw(&mut terminal, |frame, scene| {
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
            assert!(
                buffer
                    .content
                    .iter()
                    .all(|c| (c.fg, c.bg) == (Color::Reset, Color::Reset))
            );
            let current = buffer[(14, 0)].modifier;
            let other = buffer[(4, 0)].modifier;
            assert!(current.contains(Modifier::REVERSED));
            assert!(!other.contains(Modifier::REVERSED));
            assert!(other.contains(Modifier::UNDERLINED));
        }
    }
}
