// SPDX-License-Identifier: GPL-3.0-or-later
//! The four screens and what they share.

mod connection;
mod cover;
mod inventory;
mod web;

pub(crate) use connection::ConnectionScreen;
pub(crate) use cover::CoverScreen;
pub(crate) use inventory::InventoryScreen;
pub(crate) use web::WebScreen;

use leptos::prelude::*;

use crate::bridge::{InventoryScan, ServerConfig};

/// What stays when the person changes screens.
#[derive(Clone, Copy)]
pub(crate) struct Shared {
    /// The line at the top that says what happened.
    pub(crate) status: RwSignal<String>,
    pub(crate) config: RwSignal<ServerConfig>,
    pub(crate) queue: RwSignal<Vec<InventoryScan>>,
    pub(crate) shelf: RwSignal<String>,
    /// The phone has the barcode reader.
    pub(crate) has_camera: RwSignal<bool>,
    /// The camera is open behind the page.
    pub(crate) reading: RwSignal<bool>,
}

/// A field with its name above it.
#[component]
fn Field(
    label: String,
    value: RwSignal<String>,
    #[prop(default = "text")] kind: &'static str,
    #[prop(default = "text")] keyboard: &'static str,
) -> impl IntoView {
    view! {
        <label>
            {label}
            <input
                type=kind
                inputmode=keyboard
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                prop:value=move || value.get()
                on:input=move |event| value.set(event_target_value(&event))
            />
        </label>
    }
}
