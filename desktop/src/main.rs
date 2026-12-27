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

mod clipboard;
mod closing;
mod commands;
mod downloads;
mod journal;
mod layout;
mod messages;
mod navigation;
mod offline;
mod panel;
mod sending;
mod sidecar;
mod updates;
mod watch;
mod web;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, RunEvent, WebviewUrl, Window, WindowEvent,
};

use clipboard::Clipboard;
use downloads::Downloads;
use layout::{Bounds, View};
use messages::{Language, Messages};
use offline::Desk;
use panel::Panel;
use sidecar::Server;
use updates::Updates;

const MAIN: &str = "main";
const BAR: &str = "bar";
const WEB: &str = "web";

/// What the window tells the bar on its own initiative.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Event {
    /// The window switched views by itself.
    View {
        /// The view now shown.
        view: View,
    },
    /// The server started or stopped.
    Server {
        /// Whether a server answers.
        running: bool,
    },
    /// A download finished in the download folder.
    Saved {
        /// The number to open it by.
        id: u64,
        /// The notice naming the file, in the window's language.
        text: String,
    },
    /// A download failed.
    Failed {
        /// The notice, in the window's language.
        text: String,
    },
    /// The server has what was sent, and it left this computer.
    Received {
        /// The notice, in the window's language.
        text: String,
        /// What is left.
        view: offline::JournalView,
    },
    /// The operator closed the window while a server answers: keep it or
    /// stop it?
    Closing,
    /// The server is stopping before the window closes.
    Stopping,
    /// The server did not stop; the window stays open.
    StopFailed {
        /// Why, in the window's language.
        text: String,
    },
    /// A newer version can be installed.
    Update {
        /// The notice, in the window's language.
        text: String,
    },
    /// The update is downloading and installing.
    Updating {
        /// The notice, in the window's language.
        text: String,
    },
    /// The update did not install; the window goes on in this version.
    UpdateFailed {
        /// Why, in the window's language.
        text: String,
    },
}

/// State shared by the commands of the bar webview, the web views' rules and
/// the status thread.
pub(crate) struct Shell {
    view: Mutex<View>,
    /// Where the bar learns what the window did by itself.
    changes: Mutex<Option<Channel<Event>>>,
    /// The server the web views may show; read by their navigation rules.
    server: Mutex<Option<Server>>,
    downloads: Mutex<Downloads>,
    /// Set while `elzevir stop` runs before closing.
    pub(crate) stopping: AtomicBool,
    pub(crate) clipboard: Clipboard,
    pub(crate) program: Option<PathBuf>,
    pub(crate) panel: Panel,
    pub(crate) messages: Messages,
    pub(crate) updates: Updates,
    /// What the desk does while no server answers.
    pub(crate) desk: Desk,
}

/// Every lock here guards plain data that a panicked holder leaves usable.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shell {
    pub(crate) fn view(&self) -> View {
        *lock(&self.view)
    }

    fn set_view(&self, view: View) {
        *lock(&self.view) = view;
    }

    /// Replaces the channel of a bar that loaded again.
    pub(crate) fn follow(&self, changes: Channel<Event>) {
        *lock(&self.changes) = Some(changes);
    }

    pub(crate) fn tell(&self, event: Event) {
        if let Some(changes) = &*lock(&self.changes) {
            // Fails only while the bar reloads; it asks for the state again.
            drop(changes.send(event));
        }
    }

    pub(crate) fn server(&self) -> Option<Server> {
        lock(&self.server).clone()
    }

    pub(crate) fn set_server(&self, server: Option<Server>) {
        *lock(&self.server) = server;
    }

    pub(crate) fn downloads(&self) -> MutexGuard<'_, Downloads> {
        lock(&self.downloads)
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
    let server = program.as_deref().and_then(sidecar::server);
    // Without a running server the panel comes first: there the operator
    // creates the institution or starts the server.
    let view = if server.is_some() {
        View::Web
    } else {
        View::Panel
    };
    let watched = program.clone().map(|program| (program, server.clone()));
    let checked = program.clone();
    let app = tauri::Builder::default()
        .manage(Shell {
            view: Mutex::new(view),
            changes: Mutex::new(None),
            server: Mutex::new(server),
            downloads: Mutex::new(Downloads::default()),
            stopping: AtomicBool::new(false),
            clipboard: Clipboard::default(),
            program,
            panel: Panel::default(),
            messages,
            updates: Updates::default(),
            desk: Desk::default(),
        })
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::bar_open,
            commands::download_open,
            commands::download_folder,
            commands::panel_copy,
            commands::clipboard_write,
            commands::clipboard_read,
            commands::close_keep,
            commands::close_stop,
            commands::show_panel,
            commands::show_web,
            commands::show_desk,
            commands::panel_start,
            commands::panel_write,
            commands::panel_resize,
            commands::update_install,
            offline::journal_open,
            offline::journal_record,
            offline::journal_undo,
            offline::journal_set_aside,
            offline::journal_save,
            offline::journal_erase,
            offline::command::journal_send
        ])
        .setup(move |app| {
            open_window(app.handle())?;
            if let Some((program, server)) = watched {
                let handle = app.handle().clone();
                watch::spawn(program, server, move |step| {
                    if let Err(error) = web::apply(&handle, step) {
                        eprintln!("elzevir-desktop: {error}");
                    }
                })?;
            }
            if let Some(program) = checked {
                updates::spawn(app.handle().clone(), program)?;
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
    let catalog = app.state::<Shell>().server().map(|server| server.catalog);
    let address = catalog.map_or_else(|| WebviewUrl::App("idle.html".into()), WebviewUrl::External);
    let web = WebviewBuilder::new(WEB, address)
        .on_navigation(web::guard(app.clone()))
        .on_new_window(web::new_window(app.clone()))
        .on_download(web::download(app.clone()))
        .on_page_load(|webview, page| {
            if matches!(page.event(), PageLoadEvent::Finished) {
                offline::loaded(webview.app_handle(), page.url());
            }
        });
    let bounds = start.web.unwrap_or(start.bar);
    window.add_child(web, position(bounds), size(bounds))?;
    arrange(&window)?;
    let resized = window.clone();
    let app = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Resized(_) => {
            // A failed placement leaves the previous one until the next resize.
            drop(arrange(&resized));
        }
        WindowEvent::CloseRequested { api, .. } => {
            // The whole application closes with the main window, separate
            // windows included, once the server question is answered.
            api.prevent_close();
            closing::requested(&app);
        }
        _ => {}
    });
    Ok(())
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
        View::Panel | View::Desk => BAR,
    };
    if let Some(webview) = window.get_webview(focused) {
        webview.set_focus()?;
    }
    Ok(())
}
