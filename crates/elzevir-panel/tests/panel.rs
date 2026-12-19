// SPDX-License-Identifier: GPL-3.0-or-later
//! Demo navigation and deterministic terminal rendering.
#![expect(
    clippy::unwrap_used,
    reason = "rendering helpers fail the integration test on error"
)]

use elzevir_panel::{Messages, Panel, Section, draw};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn screen(panel: &Panel, lang: &str, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let messages = Messages::new(lang).unwrap();
    terminal
        .draw(|frame| draw(frame, panel, &messages, false))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| {
            row.iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn navigation_wraps_and_release_events_are_ignored() {
    let mut panel = Panel::default();
    panel.handle(&key(KeyCode::BackTab), 120, 24);
    assert_eq!(panel.section, Section::Settings);
    panel.handle(&key(KeyCode::Tab), 120, 24);
    assert_eq!(panel.section, Section::Dashboard);
    panel.handle(
        &Event::Key(KeyEvent {
            kind: KeyEventKind::Release,
            ..KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
        }),
        120,
        24,
    );
    assert_eq!(panel.section, Section::Dashboard);
    for section in Section::ALL {
        panel.handle(&key(KeyCode::Char(section.shortcut())), 120, 24);
        assert_eq!(panel.section, section);
    }
}

#[test]
fn palette_and_mouse_use_the_same_sections() {
    let mut panel = Panel::default();
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)),
        120,
        24,
    );
    assert!(panel.palette);
    panel.handle(&key(KeyCode::Esc), 120, 24);
    assert!(!panel.palette);
    panel.handle(
        &Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 3,
            row: 5,
            modifiers: KeyModifiers::NONE,
        }),
        120,
        24,
    );
    assert_eq!(panel.section, Section::Backup);
    panel.handle(
        &Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 100,
            row: 15,
            modifiers: KeyModifiers::NONE,
        }),
        120,
        24,
    );
    assert_eq!(panel.section, Section::Backup);
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        120,
        24,
    );
    assert!(panel.quit);
}

#[test]
fn demo_screen_is_explicit_and_translated() {
    let panel = Panel::default();
    insta::assert_snapshot!(screen(&panel, "en", 120, 24));
    insta::assert_snapshot!(screen(&panel, "pt-BR", 120, 24));
    for section in Section::ALL {
        let panel = Panel {
            section,
            ..Panel::default()
        };
        for lang in ["en", "pt-BR"] {
            let rendered = screen(&panel, lang, 120, 24);
            assert!(
                !rendered.contains("panel-"),
                "missing Fluent message: {rendered}"
            );
        }
    }
    assert!(Messages::new("invalid").is_err());
}

#[test]
fn small_terminal_and_palette_render_without_panicking() {
    let panel = Panel {
        palette: true,
        ..Panel::default()
    };
    for (width, height) in [(1, 1), (79, 17), (80, 18), (120, 24)] {
        let rendered = screen(&panel, "en", width, height);
        if width == 79 {
            assert!(rendered.contains("80x18"));
        }
    }
}

#[test]
fn palette_click_selects_the_section_and_ascii_keeps_labels_readable() {
    let mut panel = Panel {
        palette: true,
        ..Panel::default()
    };
    panel.handle(
        &Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 38,
            row: 13,
            modifiers: KeyModifiers::NONE,
        }),
        120,
        24,
    );
    assert_eq!(panel.section, Section::Updates);
    assert!(!panel.palette);
    let mut terminal = Terminal::new(TestBackend::new(120, 24)).unwrap();
    let messages = Messages::new("en").unwrap();
    terminal
        .draw(|frame| draw(frame, &panel, &messages, true))
        .unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    assert!(text.is_ascii());
    assert!(text.contains("b Backups and schedules"));
    assert!(text.contains("Server status: not read"));
}

fn toggle_palette(panel: &mut Panel) {
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)),
        80,
        18,
    );
}

#[test]
fn cancelling_the_palette_preserves_the_section_page_and_scroll_position() {
    use elzevir_panel::{BackupPage, Institution};
    let mut panel = Panel::live(Institution::default());
    panel.section = Section::Backup;
    panel.backups.page = BackupPage::Schedules;
    panel.scroll = 7;
    for cancel in [KeyCode::Esc, KeyCode::Char('p')] {
        toggle_palette(&mut panel);
        for code in [
            KeyCode::Down,
            KeyCode::Tab,
            KeyCode::Left,
            KeyCode::Home,
            KeyCode::End,
        ] {
            panel.handle(&key(code), 80, 18);
            assert_eq!(panel.section, Section::Backup);
            assert_eq!(panel.scroll, 7);
            assert!(panel.palette);
        }
        if cancel == KeyCode::Esc {
            panel.handle(&key(cancel), 80, 18);
        } else {
            toggle_palette(&mut panel);
        }
        assert!(!panel.palette);
        assert_eq!(panel.section, Section::Backup);
        assert_eq!(panel.backups.page, BackupPage::Schedules);
        assert_eq!(panel.scroll, 7);
    }
}

#[test]
fn the_palette_owns_input_and_only_opens_the_requested_section() {
    let mut panel = Panel::live(elzevir_panel::Institution::default());
    panel.section = Section::Restart;
    panel.scroll = 5;
    toggle_palette(&mut panel);
    for code in [
        KeyCode::Char('f'),
        KeyCode::PageDown,
        KeyCode::Char('m'),
        KeyCode::Char('t'),
        KeyCode::Char('9'),
    ] {
        panel.handle(&key(code), 80, 18);
        assert!(panel.palette && !panel.refresh_requested && panel.form.is_none());
        assert_eq!(panel.scroll, 5);
    }
    panel.handle(&key(KeyCode::Enter), 80, 18);
    assert!(!panel.palette);
    assert_eq!(panel.section, Section::Restart);
    assert_eq!(panel.scroll, 5);
    for (i, section) in Section::ALL.into_iter().enumerate() {
        for shortcut in [
            section.shortcut(),
            char::from_digit(u32::try_from(i + 1).unwrap(), 10).unwrap(),
        ] {
            toggle_palette(&mut panel);
            panel.handle(&key(KeyCode::Char(shortcut)), 80, 18);
            assert!(!panel.palette);
            assert_eq!(panel.section, section);
            assert_eq!(panel.scroll, 0);
            assert!(panel.form.is_none());
        }
    }
}

#[test]
fn compact_palette_lists_every_shortcut_and_explains_how_to_cancel() {
    let mut panel = Panel::default();
    toggle_palette(&mut panel);
    for lang in ["pt-BR", "en"] {
        let messages = Messages::new(lang).unwrap();
        let help = messages.get("panel-palette-help");
        assert_ne!(help, "panel-palette-help");
        for (width, height) in [(80, 18), (80, 24), (120, 36)] {
            let rendered = screen(&panel, lang, width, height);
            assert!(rendered.contains(&help), "{rendered}");
            for (i, section) in Section::ALL.into_iter().enumerate() {
                let label = format!(
                    "{}  {}  {}",
                    i + 1,
                    section.shortcut(),
                    messages.get(section.key())
                );
                assert!(rendered.contains(&label), "{rendered}");
            }
        }
    }
}
