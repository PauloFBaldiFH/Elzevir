// SPDX-License-Identifier: GPL-3.0-or-later
//! Cloud starts with what is built in, and Home says what still leaves the library unprotected.
#![expect(
    clippy::unwrap_used,
    clippy::unreachable,
    reason = "test helpers fail on errors"
)]

use elzevir_panel::{
    BackupArtifact, BackupPage, CloudView, Component, Details, Institution, Job, Messages, Mode,
    Operations, Panel, Section, ServerStatus, Snapshot, WebdavAttempt, draw,
};
use jiff::tz::TimeZone;
use ratatui::{Terminal, backend::TestBackend};

const SIZES: [(u16, u16); 5] = [(80, 18), (80, 24), (100, 30), (120, 40), (160, 50)];

fn library() -> Panel {
    let mut panel = Panel::live(Institution {
        name: Some("Biblioteca Horizonte".into()),
        configured_listen: Some("127.0.0.1:7390".parse().unwrap()),
        ..Institution::default()
    });
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.snapshot = Some(Snapshot {
        status: ServerStatus::Running(Details {
            version: "0.1.0".into(),
            pid: 42,
            uptime_seconds: 60,
            database: Component::Ok,
            indexer: Component::Ok,
            listen: Some("127.0.0.1:7390".parse().unwrap()),
        }),
        operations: Operations {
            keep: Some(7),
            cloud: Some(CloudView::default()),
            ..Operations::default()
        },
        ..Snapshot::default()
    });
    panel
}

fn operations(panel: &mut Panel) -> &mut Operations {
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    &mut live.snapshot.as_mut().unwrap().operations
}

fn connect(panel: &mut Panel) {
    let ops = operations(panel);
    ops.object_destination = Some(("Google Drive · Elzevir".into(), "first".into()));
    ops.daily = Some("18:00 America/Bahia".into());
    ops.daily_webdav = Some(("Google Drive · Elzevir".into(), 8 << 30));
    ops.artifacts = vec![BackupArtifact {
        id: "b".repeat(32),
        bytes: Some(1 << 20),
        ..BackupArtifact::default()
    }];
    ops.jobs = vec![Job {
        id: "a".repeat(32),
        at: "2026-12-22 01:20 UTC".into(),
        action: "dav-upload",
        state: "op-completed",
        phase: None,
    }];
    ops.webdav_attempts = vec![WebdavAttempt {
        job: "a".repeat(32),
        archive: "b".repeat(32),
        state: "dav-confirmed",
        damaged: None,
    }];
}

fn screen(panel: &Panel, lang: &str, (width, height): (u16, u16)) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let m = Messages::new(lang).unwrap();
    terminal.draw(|f| draw(f, panel, &m, false)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

fn cloud(panel: &mut Panel) {
    panel.section = Section::Backup;
    panel.backups.page = BackupPage::Cloud;
}

#[test]
fn the_built_in_services_come_first_and_rclone_is_one_optional_button() {
    let mut panel = library();
    cloud(&mut panel);
    for (lang, services, optional) in [
        (
            "en",
            ["Google Drive", "Nextcloud or WebDAV", "S3 service"],
            "Use rclone",
        ),
        (
            "pt-BR",
            ["Google Drive", "Nextcloud ou WebDAV", "Serviço S3"],
            "Usar o rclone",
        ),
    ] {
        for size in SIZES {
            let shown = screen(&panel, lang, size);
            let last = services
                .map(|name| shown.find(name).expect(name))
                .into_iter();
            let optional = shown.find(optional).expect(optional);
            assert!(last.max().unwrap() < optional, "{lang} {size:?}\n{shown}");
            // What each one asks for is read whole, also in the smallest window.
            for help in ["folder-google-help", "folder-webdav-help", "folder-s3-help"] {
                let help = Messages::new(lang).unwrap().get(help);
                assert!(shown.contains(&help), "{help} {size:?}\n{shown}");
            }
        }
    }
}

#[test]
fn a_stopped_server_says_what_to_do_before_connecting() {
    let mut panel = library();
    cloud(&mut panel);
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.snapshot.as_mut().unwrap().status = ServerStatus::Stopped;
    for size in SIZES {
        assert!(screen(&panel, "pt-BR", size).contains("Inicie o servidor para conectar"));
    }
}

#[test]
fn a_connected_folder_says_what_goes_there_and_when_it_last_did() {
    let mut panel = library();
    connect(&mut panel);
    cloud(&mut panel);
    for size in SIZES {
        let shown = screen(&panel, "pt-BR", size);
        for text in [
            "Google Drive · Elzevir",
            "Todo backup automático",
            "Verificado",
            "Enviar backup",
            "Parar de enviar",
            "Procurar backups",
            "Trocar pasta",
        ] {
            assert!(shown.contains(text), "{text} {size:?}\n{shown}");
        }
        assert!(!shown.contains("Definir a agenda"));
    }
}

#[test]
fn sending_that_waits_for_a_schedule_offers_the_schedule() {
    let mut panel = library();
    connect(&mut panel);
    operations(&mut panel).daily = None;
    cloud(&mut panel);
    for size in SIZES {
        let shown = screen(&panel, "pt-BR", size);
        assert!(shown.contains("Ligado, mas falta a agenda"), "{shown}");
        assert!(shown.contains("Definir a agenda do backup"), "{shown}");
        assert!(!shown.contains("Todo backup automático"));
    }
}

#[test]
fn home_names_one_step_at_a_time_until_the_library_is_protected() {
    let mut panel = library();
    let (schedule, elsewhere) = ("ligar o backup automático", "guardar uma cópia na nuvem");
    for size in SIZES {
        let shown = screen(&panel, "pt-BR", size);
        assert!(
            shown.contains(schedule) && !shown.contains(elsewhere),
            "{shown}"
        );
    }
    operations(&mut panel).daily = Some("18:00 UTC".into());
    let shown = screen(&panel, "pt-BR", (80, 24));
    assert!(shown.contains(elsewhere) && !shown.contains(schedule));
    connect(&mut panel);
    assert!(!screen(&panel, "pt-BR", (80, 24)).contains("Próximo passo"));
    operations(&mut panel).daily = None;
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.snapshot.as_mut().unwrap().status = ServerStatus::Stopped;
    assert!(!screen(&panel, "pt-BR", (80, 24)).contains("Próximo passo"));
}

#[test]
fn the_key_command_exists_only_where_there_is_a_key() {
    let mut panel = library();
    panel.section = Section::Backup;
    assert!(!screen(&panel, "pt-BR", (80, 24)).contains("Exportar chave"));
    operations(&mut panel).has_legacy_key = true;
    assert!(screen(&panel, "pt-BR", (80, 24)).contains("Exportar chave"));
}

#[test]
fn a_rented_server_is_asked_for_the_library_s_time_before_a_schedule() {
    let mut panel = library();
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.institution.time_zone = Some(TimeZone::UTC);
    for size in SIZES {
        let shown = screen(&panel, "pt-BR", size);
        assert!(shown.contains("acertar a hora da biblioteca"), "{shown}");
        assert!(!shown.contains("ligar o backup automático"), "{shown}");
    }
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.institution.zone_chosen = true;
    assert!(screen(&panel, "pt-BR", (80, 24)).contains("ligar o backup automático"));
}
