// SPDX-License-Identifier: GPL-3.0-or-later
//! Declares the shell's own commands, so only webviews granted them by a
//! capability may call them (the web view of the server gets none).

/// Commands of the bar webview; see `capabilities/bar.json`.
const COMMANDS: &[&str] = &[
    "bar_open",
    "download_open",
    "download_folder",
    "panel_copy",
    "clipboard_write",
    "clipboard_read",
    "close_keep",
    "close_stop",
    "show_panel",
    "show_web",
    "show_desk",
    "panel_start",
    "panel_write",
    "panel_resize",
    "update_install",
    "journal_open",
    "journal_record",
    "journal_undo",
    "journal_set_aside",
    "journal_save",
    "journal_erase",
    "journal_send",
];

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}
