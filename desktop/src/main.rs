// SPDX-License-Identifier: GPL-3.0-or-later
//! Elzevir desktop window (risk test for ADR 0010).
//!
//! The window drives the `elzevir` program as a sidecar and never opens the
//! database itself. A local bar webview holds the gear and, when the panel is
//! shown, xterm.js connected to `elzevir panel --demo` in a pseudo-terminal. A
//! second webview shows the web interface of a running server and has no IPC
//! permission.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![expect(
    clippy::print_stderr,
    reason = "a window that cannot start reports why on the terminal that started it"
)]

mod commands;
mod layout;
mod panel;
mod sidecar;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Mutex, PoisonError};

use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, RunEvent, Url, WebviewUrl, Window,
    WindowEvent,
};

use layout::{Bounds, View};
use panel::Panel;

const MAIN: &str = "main";
const BAR: &str = "bar";
const WEB: &str = "web";

/// State shared by the commands of the bar webview.
pub(crate) struct Shell {
    view: Mutex<View>,
    pub(crate) program: Option<PathBuf>,
    pub(crate) panel: Panel,
}

impl Shell {
    pub(crate) fn view(&self) -> View {
        *self.view.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_view(&self, view: View) {
        *self.view.lock().unwrap_or_else(PoisonError::into_inner) = view;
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
fn run() -> tauri::Result<()> {
    let program = sidecar::locate();
    let catalog = program.as_deref().and_then(sidecar::catalog);
    // Without a running server the panel comes first: there the operator
    // creates the institution or starts the server.
    let view = if catalog.is_some() {
        View::Web
    } else {
        View::Panel
    };
    let app = tauri::Builder::default()
        .manage(Shell {
            view: Mutex::new(view),
            program,
            panel: Panel::default(),
        })
        .invoke_handler(tauri::generate_handler![
            commands::view_state,
            commands::show_panel,
            commands::show_web,
            commands::panel_start,
            commands::panel_write,
            commands::panel_resize
        ])
        .setup(move |app| {
            open_window(app.handle(), catalog)?;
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

fn open_window(app: &AppHandle, catalog: Option<Url>) -> tauri::Result<()> {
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
    let allowed = catalog.as_ref().map(Url::origin);
    let address = catalog.map_or_else(|| WebviewUrl::App("idle.html".into()), WebviewUrl::External);
    let web = WebviewBuilder::new(WEB, address).on_navigation(move |url| {
        // Only the server's own pages and the local idle page; anything else
        // would run outside the server's security headers.
        local(url)
            || allowed
                .as_ref()
                .is_some_and(|origin| *origin == url.origin())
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
