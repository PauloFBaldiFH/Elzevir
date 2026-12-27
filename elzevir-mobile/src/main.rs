// SPDX-License-Identifier: GPL-3.0-or-later
//! The screens of the Elzevir phone app.

mod barcode;
mod bridge;
mod camera;
mod screens;
mod sound;
mod text;

use leptos::prelude::*;
use serde_json::json;
use wasm_bindgen_futures::spawn_local;

use bridge::{ServerConfig, call};
use screens::{ConnectionScreen, CoverScreen, InventoryScreen, Shared, WebScreen};
use text::t;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Connection,
    Web,
    Cover,
    Inventory,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Connection, "tab-connection"),
    (Tab::Web, "tab-web"),
    (Tab::Cover, "tab-cover"),
    (Tab::Inventory, "tab-inventory"),
];

/// Reads what the phone kept. The screens open after it, so the address typed
/// before is already in the field.
async fn open(shared: Shared, ready: RwSignal<bool>) {
    let mut problem = None;
    match call::<ServerConfig>("start", json!({})).await {
        Ok(config) => shared.config.set(config),
        Err(error) => problem = Some(error),
    }
    match call("list_inventory_queue", json!({})).await {
        Ok(items) => shared.queue.set(items),
        Err(error) => problem = Some(error),
    }
    shared.status.set(problem.unwrap_or_else(|| t("ready")));
    ready.set(true);
}

#[component]
fn App() -> impl IntoView {
    let tab = RwSignal::new(Tab::Connection);
    let ready = RwSignal::new(false);
    let shared = Shared {
        status: RwSignal::new(String::new()),
        config: RwSignal::new(ServerConfig::default()),
        queue: RwSignal::new(Vec::new()),
        shelf: RwSignal::new(String::new()),
        has_camera: camera::exists(),
        viewer: NodeRef::new(),
        reading: RwSignal::new(false),
    };
    spawn_local(open(shared, ready));

    // While the camera is open its picture takes the place of the screens.
    Effect::new(move |_| {
        let reading = shared.reading.get();
        if let Some(body) = document().body() {
            // Only a malformed class name fails here.
            let _ = body.class_list().toggle_with_force("camera", reading);
        }
    });

    view! {
        <header><h1>{t("app-title")}</h1></header>
        <p class="status" role="status">{move || shared.status.get()}</p>
        <video
            node_ref=shared.viewer
            muted
            playsinline
            aria-hidden="true"
            hidden=move || !shared.reading.get()
        ></video>
        <button type="button" class="stop" hidden=move || !shared.reading.get() on:click=move |_| shared.reading.set(false)>
            {t("camera-stop")}
        </button>
        <main>
            {move || ready.get().then(|| match tab.get() {
                Tab::Connection => view! { <ConnectionScreen shared /> }.into_any(),
                Tab::Web => view! { <WebScreen shared /> }.into_any(),
                Tab::Cover => view! { <CoverScreen shared /> }.into_any(),
                Tab::Inventory => view! { <InventoryScreen shared /> }.into_any(),
            })}
        </main>
        <nav>
            {TABS.map(|(this, name)| view! {
                <button
                    type="button"
                    aria-current=move || (tab.get() == this).then_some("page")
                    on:click=move |_| tab.set(this)
                >
                    {t(name)}
                </button>
            }).collect_view()}
        </nav>
    }
}

fn main() {
    if let Some(root) = document().document_element() {
        // Only a malformed attribute name fails here.
        let _ = root.set_attribute("lang", text::language());
    }
    mount_to_body(App);
}
