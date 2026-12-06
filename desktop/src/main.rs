// SPDX-License-Identifier: GPL-3.0-or-later
//! Elzevir desktop window (ADR 0010, `docs/specs/operations/desktop-app.md`).
//!
//! The window drives the `elzevir` program as a sidecar and never opens the
//! database itself. A local bar webview holds the gear and, when the panel is
//! shown, xterm.js connected to `elzevir --no-self-update start` in a
//! pseudo-terminal. A second webview shows the web interface of the running
//! server, follows it as it starts and stops, and has no IPC permission.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![expect(
    clippy::print_stderr,
    reason = "a window that cannot start reports why on the terminal that started it"
)]

mod commands;
mod layout;
mod messages;
mod panel;
mod sidecar;
mod watch;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

use tauri::ipc::Channel;
use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, RunEvent, Url, WebviewUrl, Window,
    WindowEvent,
};

use layout::{Bounds, View};
use messages::{Language, Messages};
use panel::Panel;
use watch::Step;

const MAIN: &str = "main";
const BAR: &str = "bar";
const WEB: &str = "web";

/// State shared by the commands of the bar webview and the status thread.
pub(crate) struct Shell {
    view: Mutex<View>,
    /// Where the bar learns of views the window switched to by itself.
    changes: Mutex<Option<Channel<View>>>,
    /// The catalog the web view may show; read by its navigation guard.
    catalog: Arc<Mutex<Option<Url>>>,
    pub(crate) program: Option<PathBuf>,
    pub(crate) panel: Panel,
    pub(crate) messages: Messages,
}

impl Shell {
    pub(crate) fn view(&self) -> View {
        *self.view.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_view(&self, view: View) {
        *self.view.lock().unwrap_or_else(PoisonError::into_inner) = view;
    }

    /// Replaces the channel of a bar that loaded again.
    pub(crate) fn follow(&self, changes: Channel<View>) {
        *self.changes.lock().unwrap_or_else(PoisonError::into_inner) = Some(changes);
    }

    fn tell(&self, view: View) {
        if let Some(changes) = &*self.changes.lock().unwrap_or_else(PoisonError::into_inner) {
            // Fails only while the bar reloads; it asks for the view again.
            drop(changes.send(view));
        }
    }

    fn set_catalog(&self, catalog: Option<Url>) {
        *self.catalog.lock().unwrap_or_else(PoisonError::into_inner) = catalog;
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("elzevir-desktop: {error}");
            ExitCode::FAILURE
        }
    }
}

#[expect(
    clippy::exit,
    reason = "`tauri::generate_context!` expands to code that exits when the embedded configuration is invalid"
)]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let messages = Messages::new(Language::current())?;
    let program = sidecar::locate();
    let catalog = program.as_deref().and_then(sidecar::catalog);
    // Without a running server the panel comes first: there the operator
    // creates the institution or starts the server.
    let view = if catalog.is_some() {
        View::Web
    } else {
        View::Panel
    };
    let watched = program.clone().map(|program| (program, catalog.clone()));
    let app = tauri::Builder::default()
        .manage(Shell {
            view: Mutex::new(view),
            changes: Mutex::new(None),
            catalog: Arc::new(Mutex::new(catalog)),
            program,
            panel: Panel::default(),
            messages,
        })
        .invoke_handler(tauri::generate_handler![
            commands::bar_open,
            commands::show_panel,
            commands::show_web,
            commands::panel_start,
            commands::panel_write,
            commands::panel_resize
        ])
        .setup(move |app| {
            open_window(app.handle())?;
            if let Some((program, catalog)) = watched {
                let handle = app.handle().clone();
                watch::spawn(program, catalog, move |step| {
                    if let Err(error) = apply(&handle, step) {
                        eprintln!("elzevir-desktop: {error}");
                    }
                })?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            handle.state::<Shell>().panel.close();
        }
    });
    Ok(())
}

fn open_window(app: &AppHandle) -> tauri::Result<()> {
    let window = WindowBuilder::new(app, MAIN)
        .title("Elzevir")
        .inner_size(1100.0, 720.0)
        .min_inner_size(640.0, 400.0)
        .build()?;
    let (width, height) = logical_size(&window)?;
    let start = layout::layout(View::Web, width, height);
    window.add_child(
        WebviewBuilder::new(BAR, WebviewUrl::App("index.html".into())),
        position(start.bar),
        size(start.bar),
    )?;
    let allowed = Arc::clone(&app.state::<Shell>().catalog);
    let catalog = allowed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let address = catalog.map_or_else(|| WebviewUrl::App("idle.html".into()), WebviewUrl::External);
    let web = WebviewBuilder::new(WEB, address).on_navigation(move |url| {
        // Only the current server's own pages and the local idle page;
        // anything else would run outside the server's security headers.
        local(url)
            || allowed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .is_some_and(|catalog| catalog.origin() == url.origin())
    });
    let bounds = start.web.unwrap_or(start.bar);
    window.add_child(web, position(bounds), size(bounds))?;
    arrange(&window)?;
    let resized = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Resized(_) = event {
            // A failed placement leaves the previous one until the next resize.
            drop(arrange(&resized));
        }
    });
    Ok(())
}

/// Follows the server: loads its catalog when it appears or moves, and the
/// idle page when it stops.
fn apply(app: &AppHandle, step: Step) -> tauri::Result<()> {
    let Some(window) = app.get_window(MAIN) else {
        return Ok(());
    };
    let Some(web) = window.get_webview(WEB) else {
        return Ok(());
    };
    let shell = app.state::<Shell>();
    match step {
        Step::Load { url, show } => {
            // The guard must accept the new origin before the web view goes there.
            shell.set_catalog(Some(url.clone()));
            web.navigate(url)?;
            if show {
                switch(&window, &shell, View::Web)?;
                shell.tell(View::Web);
            }
        }
        Step::Idle => {
            shell.set_catalog(None);
            // The shell's own pages have a different origin on each system;
            // the bar's address gives it.
            let idle = window
                .get_webview(BAR)
                .and_then(|bar| bar.url().ok())
                .and_then(|bar| bar.join("idle.html").ok());
            if let Some(idle) = idle {
                web.navigate(idle)?;
            }
        }
    }
    Ok(())
}

/// Content served by the shell itself, whose address differs by platform.
fn local(url: &Url) -> bool {
    url.scheme() == "tauri" || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"))
}

fn logical_size(window: &Window) -> tauri::Result<(u32, u32)> {
    let size = window
        .inner_size()?
        .to_logical::<u32>(window.scale_factor()?);
    Ok((size.width, size.height))
}

fn position(bounds: Bounds) -> LogicalPosition<u32> {
    LogicalPosition::new(bounds.x, bounds.y)
}

fn size(bounds: Bounds) -> LogicalSize<u32> {
    LogicalSize::new(bounds.width, bounds.height)
}

/// Places both webviews for the current view.
fn arrange(window: &Window) -> tauri::Result<()> {
    let view = window.state::<Shell>().view();
    let (width, height) = logical_size(window)?;
    let plan = layout::layout(view, width, height);
    if let Some(bar) = window.get_webview(BAR) {
        bar.set_position(position(plan.bar))?;
        bar.set_size(size(plan.bar))?;
    }
    if let Some(web) = window.get_webview(WEB) {
        match plan.web {
            Some(bounds) => {
                web.set_position(position(bounds))?;
                web.set_size(size(bounds))?;
                web.show()?;
            }
            None => web.hide()?,
        }
    }
    Ok(())
}

pub(crate) fn switch(window: &Window, shell: &Shell, view: View) -> tauri::Result<()> {
    shell.set_view(view);
    arrange(window)?;
    let focused = match view {
        View::Web => WEB,
        View::Panel => BAR,
    };
    if let Some(webview) = window.get_webview(focused) {
        webview.set_focus()?;
    }
    Ok(())
}
