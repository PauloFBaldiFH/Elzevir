// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands of the bar webview, the only webview granted them
//! (`capabilities/bar.json`).
#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments such as `State` and `Window` over by value"
)]

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Window};

use crate::layout::View;
use crate::panel::{PanelError, Size};
use crate::{Shell, switch};

/// The view the window opened with.
#[tauri::command]
pub(crate) fn view_state(shell: State<'_, Shell>) -> View {
    shell.view()
}

/// Gear pressed in the web view: the panel fills the window.
#[tauri::command]
pub(crate) fn show_panel(window: Window, shell: State<'_, Shell>) -> tauri::Result<()> {
    switch(&window, &shell, View::Panel)
}

/// Gear pressed in the panel, or the panel closed: back to the web interface.
#[tauri::command]
pub(crate) fn show_web(window: Window, shell: State<'_, Shell>) -> tauri::Result<()> {
    switch(&window, &shell, View::Web)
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
) -> Result<(), PanelError> {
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
}

/// Keys, mouse reports and pasted text from xterm.js.
#[tauri::command]
pub(crate) fn panel_write(shell: State<'_, Shell>, data: &str) -> Result<(), PanelError> {
    shell.panel.write(data)
}

/// The terminal area changed size.
#[tauri::command]
pub(crate) fn panel_resize(
    shell: State<'_, Shell>,
    columns: u16,
    rows: u16,
) -> Result<(), PanelError> {
    shell.panel.resize(Size::new(columns, rows)?)
}
