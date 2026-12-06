// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands of the bar webview, the only webview granted them
//! (`capabilities/bar.json`). Errors reach the bar already in the window's
//! language.
#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments such as `State` and `Window` over by value"
)]

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Window};

use crate::layout::View;
use crate::messages::Labels;
use crate::panel::{PanelError, Size};
use crate::{Shell, switch};

/// What the bar needs when it loads.
#[derive(Serialize)]
pub(crate) struct BarState {
    view: View,
    labels: Labels,
}

/// The view the window shows now and the bar's labels. `changes` receives
/// the views the window switches to by itself, such as the catalog once a
/// first server comes up.
#[tauri::command]
pub(crate) fn bar_open(shell: State<'_, Shell>, changes: Channel<View>) -> BarState {
    shell.follow(changes);
    BarState {
        view: shell.view(),
        labels: shell.messages.labels(),
    }
}

/// Gear pressed in the web view: the panel fills the window.
#[tauri::command]
pub(crate) fn show_panel(window: Window, shell: State<'_, Shell>) -> Result<(), String> {
    switch(&window, &shell, View::Panel).map_err(|error| shell.messages.window_error(&error))
}

/// Gear pressed in the panel, or the panel closed: back to the web interface.
#[tauri::command]
pub(crate) fn show_web(window: Window, shell: State<'_, Shell>) -> Result<(), String> {
    switch(&window, &shell, View::Web).map_err(|error| shell.messages.window_error(&error))
}

/// Starts the panel. `output` carries what it draws; `closed` fires once when
/// it exits.
#[tauri::command]
pub(crate) fn panel_start(
    shell: State<'_, Shell>,
    output: Channel<InvokeResponseBody>,
    closed: Channel<()>,
    columns: u16,
    rows: u16,
) -> Result<(), String> {
    let started = (|| {
        let program = shell.program.as_deref().ok_or(PanelError::MissingProgram)?;
        shell.panel.open(
            program,
            Size::new(columns, rows)?,
            move |bytes| {
                // Fails only when the webview is gone, and then nobody reads it.
                drop(output.send(InvokeResponseBody::Raw(bytes.to_vec())));
            },
            move || {
                // Same as above: the window may already be closing.
                drop(closed.send(()));
            },
        )
    })();
    started.map_err(|error| shell.messages.panel_error(&error))
}

/// Keys, mouse reports and pasted text from xterm.js.
#[tauri::command]
pub(crate) fn panel_write(shell: State<'_, Shell>, data: &str) -> Result<(), String> {
    shell
        .panel
        .write(data)
        .map_err(|error| shell.messages.panel_error(&error))
}

/// The terminal area changed size.
#[tauri::command]
pub(crate) fn panel_resize(shell: State<'_, Shell>, columns: u16, rows: u16) -> Result<(), String> {
    Size::new(columns, rows)
        .and_then(|size| shell.panel.resize(size))
        .map_err(|error| shell.messages.panel_error(&error))
}
