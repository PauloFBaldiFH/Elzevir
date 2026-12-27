// SPDX-License-Identifier: GPL-3.0-or-later
//! The app in a window on a computer, to try the screens without a phone.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> tauri::Result<()> {
    elzevir_mobile_lib::start()
}
