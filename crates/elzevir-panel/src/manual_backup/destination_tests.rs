// SPDX-License-Identifier: GPL-3.0-or-later
//! Destination browser interaction without worker or filesystem side effects.
use super::*;
use crate::{BackupArtifact, BackupFormat, Form, Institution, Snapshot};
use ratatui::{Terminal, backend::TestBackend, layout::Position, text::Line};

fn fixture() -> (Panel, Manual) {
    let mut panel = Panel::live(Institution::default());
    panel.section = Section::Backup;
    panel.form = Some(Form::new(crate::backup_operation('n')));
    if let Mode::Live(state) = &mut panel.mode {
        let mut sample = Snapshot::default();
        sample.storage.database_bytes = Some(1024);
        state.snapshot = Some(sample);
    }
    let picker = Manual {
        managed: "managed".into(),
        places: vec![],
        history: vec![],
        listing: Some(Listing {
            folder: "Acervo".into(),
            free: Some(8192),
            limited: false,
            entries: ["Ficção", "Pesquisa", "Revistas"]
                .into_iter()
                .map(|name| Entry {
                    name: name.into(),
                    directory: true,
                    size: 0,
                    date: None,
                })
                .collect(),
        }),
        request: None,
        back_after_read: false,
        path: "Acervo".into(),
        name: String::new(),
        edit: None,
        replace: false,
        selected: None,
        offset: 0,
        notice: None,
        read_error: None,
        compact: CompactView::Files,
        remote: true,
    };
    (panel, picker)
}

fn render(panel: &Panel, picker: &Manual, m: &Messages, w: u16, h: u16) -> (String, Scene) {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut scene = Scene::default();
    terminal
        .draw(|f| picker.draw(f, panel, m, &mut scene))
        .unwrap();
    let text = terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(w))
        .map(|row| {
            row.iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    (text, scene)
}

fn click(scene: &mut Scene, screen: &str, label: &str) -> Option<Action> {
    let (y, prefix) = screen
        .lines()
        .enumerate()
        .find_map(|(y, line)| line.split_once(label).map(|(prefix, _)| (y, prefix)))
        .unwrap();
    let point = Position::new(
        u16::try_from(Line::from(prefix).width()).unwrap(),
        u16::try_from(y).unwrap(),
    );
    scene.press(point);
    scene.release(point)
}

#[test]
fn scroll_controls_never_cover_or_activate_a_directory() {
    let (panel, picker) = fixture();
    for language in ["pt-BR", "en"] {
        let m = Messages::new(language).unwrap();
        for (w, h) in [(80, 18), (80, 19), (80, 24), (112, 18), (160, 45)] {
            let (screen, mut scene) = render(&panel, &picker, &m, w, h);
            assert_eq!(
                click(&mut scene, &screen, &m.get("desk-up")),
                None,
                "{screen}"
            );
            assert_eq!(
                click(&mut scene, &screen, "Ficção"),
                Some(file(Control::Entry(0)))
            );
            assert_eq!(
                click(&mut scene, &screen, &m.get("mb-refresh")),
                Some(file(Control::Refresh))
            );
            assert!(
                !screen
                    .lines()
                    .any(|s| s.contains("Ficção") && s.contains(&m.get("desk-up")))
            );
        }
    }
}

#[test]
fn new_backup_shows_keyless_guidance_and_both_space_values() {
    let (panel, mut picker) = fixture();
    picker.compact = CompactView::Info;
    for language in ["pt-BR", "en"] {
        let m = Messages::new(language).unwrap();
        for (w, h) in [(80, 18), (80, 24), (112, 18), (160, 45)] {
            let (screen, _) = render(&panel, &picker, &m, w, h);
            for expected in [
                "Acervo",
                "Zstandard",
                "8 KiB",
                "3 KiB",
                &m.get("bc-keyless"),
            ] {
                assert!(screen.contains(expected), "{expected}\n{screen}");
            }
            assert!(!screen.contains(&m.get("bc-key-note")));
        }
    }
}

#[test]
fn export_reviews_the_selected_file_even_after_the_catalog_changes() {
    let (mut panel, mut picker) = fixture();
    let id = format!("{:032x}", 1);
    panel.form = Some(Form::new(Operation::ExportArtifact {
        id: id.clone(),
        folder: String::new(),
    }));
    picker.compact = CompactView::Info;
    for format in [BackupFormat::Age, BackupFormat::Zstandard] {
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot.as_mut().unwrap().operations.artifacts = vec![
                BackupArtifact {
                    id: format!("{:032x}", 2),
                    bytes: Some(4096),
                    ..BackupArtifact::default()
                },
                BackupArtifact {
                    id: id.clone(),
                    format,
                    bytes: Some(2048),
                    ..BackupArtifact::default()
                },
            ];
        }
        for language in ["pt-BR", "en"] {
            let m = Messages::new(language).unwrap();
            let (screen, _) = render(&panel, &picker, &m, 80, 18);
            assert!(screen.contains(&format.filename(&id)), "{screen}");
            assert!(
                screen.contains("2 KiB") && !screen.contains("3 KiB") && !screen.contains("4 KiB")
            );
            let legacy = format == BackupFormat::Age;
            assert_eq!(screen.contains("Zstandard"), !legacy);
            assert_eq!(screen.contains(&m.get("bc-keyless")), !legacy);
            assert_eq!(screen.contains(&m.get("bc-key-note")), legacy);
            assert!(picker.ready(&panel));
        }
    }
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.artifacts.pop();
    }
    picker.activate(Control::Submit, &mut panel, &mut Actions::default());
    assert!(panel.diagnostics.requested.is_none() && panel.form.is_some());
    let m = Messages::new("en").unwrap();
    let (screen, _) = render(&panel, &picker, &m, 80, 18);
    assert!(screen.contains(&m.get("bc-missing")));
    assert!(!screen.contains("Zstandard"));
}

#[test]
fn switching_compact_views_cannot_hide_an_active_folder_editor() {
    let (mut panel, mut picker) = fixture();
    let m = Messages::new("en").unwrap();
    picker.compact = CompactView::Places;
    picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
    picker.edit_text("New archive");
    let (screen, mut scene) = render(&panel, &picker, &m, 80, 18);
    assert!(screen.contains("New archive"), "{screen}");
    for button in ["mb-places", "mb-format"] {
        assert_eq!(click(&mut scene, &screen, &m.get(button)), None);
    }
    assert!(!picker.ready(&panel));
}
