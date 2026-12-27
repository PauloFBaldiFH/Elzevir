// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads many items in a row and sends them together.

use std::time::Duration;

use gloo_timers::future::sleep;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use serde_json::json;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

use super::{Field, Shared};
use crate::bridge::{InventoryScan, Queued, SyncResult, call};
use crate::text::{language, t, t_with};
use crate::{camera, sound};

/// The pause between readings: time to move the phone to the next book.
const PAUSE: Duration = Duration::from_millis(900);

/// The hour of a reading, as the phone's clock shows it.
fn hour(instant: &str) -> String {
    js_sys::Date::new(&JsValue::from_str(instant))
        .to_locale_time_string(language())
        .into()
}

/// Puts a reading on the list and says what came of it. `false` when it failed.
async fn add(shared: Shared, barcode: String) -> bool {
    let shelf = shared.shelf.get_untracked();
    let arguments = json!({ "barcode": barcode, "shelfLocation": shelf });
    match call::<Queued>("queue_inventory_scan", arguments).await {
        Ok(queued) => {
            sound::beep(queued.added);
            let count = queued.items.len().into();
            let barcode = barcode.trim().to_owned().into();
            shared.status.set(if queued.added {
                t_with("inventory-added", [("barcode", barcode), ("count", count)])
            } else {
                t_with("inventory-repeated", [("barcode", barcode)])
            });
            shared.queue.set(queued.items);
            if queued.added && shared.has_camera.get_untracked() {
                camera::vibrate().await;
            }
            true
        }
        Err(error) => {
            shared.status.set(error);
            false
        }
    }
}

async fn read_in_a_row(shared: Shared) {
    if let Err(error) = camera::allow().await {
        shared.status.set(error);
        return;
    }
    shared.status.set(t("camera-aim"));
    shared.reading.set(true);
    while shared.reading.get_untracked() {
        match camera::read().await {
            Ok(Some(barcode)) => {
                if !add(shared, barcode).await {
                    // The reading was not kept: stop, so the person sees it.
                    break;
                }
                sleep(PAUSE).await;
            }
            Ok(None) => sleep(PAUSE).await,
            Err(error) => {
                // Stopping the camera ends the reading with an error too.
                if shared.reading.get_untracked() {
                    shared.status.set(error);
                }
                break;
            }
        }
    }
    shared.reading.set(false);
}

async fn send(shared: Shared) {
    let answer = call::<SyncResult>("sync_inventory", json!({})).await;
    // What was read while the list was being sent is still on it.
    if let Ok(items) = call("list_inventory_queue", json!({})).await {
        shared.queue.set(items);
    }
    shared.status.set(match answer {
        Ok(result) => t_with(
            "inventory-sent",
            [
                ("accepted", result.accepted.into()),
                ("duplicates", result.duplicates.into()),
            ],
        ),
        // A damaged list was replaced by an empty one, so nothing was kept.
        Err(error) if shared.queue.with_untracked(Vec::is_empty) => error,
        Err(error) => t_with("error-kept", [("reason", error.into())]),
    });
}

#[component]
pub(crate) fn InventoryScreen(shared: Shared) -> impl IntoView {
    let code = RwSignal::new(String::new());
    let sending = RwSignal::new(false);

    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let barcode = code.get_untracked();
        // Emptied at once, so a barcode reader can go on to the next item.
        code.set(String::new());
        spawn_local(async move {
            if !add(shared, barcode.clone()).await && code.with_untracked(String::is_empty) {
                code.set(barcode);
            }
        });
    };

    let send = move |_| {
        sending.set(true);
        shared.status.set(t("inventory-sending"));
        spawn_local(async move {
            send(shared).await;
            sending.set(false);
        });
    };

    view! {
        <form class="card" on:submit=submit>
            <h2>{t("inventory-title")}</h2>
            <Field label=t("inventory-shelf") value=shared.shelf />
            <button
                type="button"
                hidden=move || !shared.has_camera.get()
                on:click=move |_| spawn_local(read_in_a_row(shared))
            >
                {t("camera-read")}
            </button>
            <Field label=t("inventory-code") value=code />
            <button class="secondary">{t("inventory-add")}</button>
        </form>
        <section class="card">
            <button
                type="button"
                disabled=move || sending.get() || shared.queue.with(Vec::is_empty)
                on:click=send
            >
                {move || t_with("inventory-send", [("count", shared.queue.with(Vec::len).into())])}
            </button>
            <p class="muted" hidden=move || !shared.queue.with(Vec::is_empty)>
                {t("inventory-empty")}
            </p>
            <ul>
                <For
                    each=move || shared.queue.get().into_iter().rev()
                    key=|scan| scan.idempotency_key.clone()
                    children=move |scan| view! { <Row shared scan /> }
                />
            </ul>
        </section>
    }
}

#[component]
fn Row(shared: Shared, scan: InventoryScan) -> impl IntoView {
    let about = match &scan.shelf_location {
        Some(shelf) => format!("{} · {shelf}", hour(&scan.scanned_at)),
        None => hour(&scan.scanned_at),
    };
    let label = t_with(
        "inventory-remove-one",
        [("barcode", scan.barcode.clone().into())],
    );
    let barcode = scan.barcode.clone();
    let remove = move |_| {
        let (key, barcode) = (scan.idempotency_key.clone(), scan.barcode.clone());
        spawn_local(async move {
            let arguments = json!({ "idempotencyKey": key });
            match call("remove_inventory_scan", arguments).await {
                Ok(items) => {
                    shared.queue.set(items);
                    let barcode = barcode.into();
                    shared
                        .status
                        .set(t_with("inventory-removed", [("barcode", barcode)]));
                }
                Err(error) => shared.status.set(error),
            }
        });
    };
    view! {
        <li>
            <span>{barcode} <small class="muted">{about}</small></span>
            <button type="button" class="secondary" aria-label=label on:click=remove>
                {t("inventory-remove")}
            </button>
        </li>
    }
}
