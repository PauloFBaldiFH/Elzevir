// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds an item by barcode and sends the picture of its cover.

use leptos::ev::{Event, SubmitEvent};
use leptos::prelude::*;
use serde_json::json;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::Closure;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use super::{Field, Shared};
use crate::bridge::{ItemLookup, call};
use crate::text::{t, t_with};
use crate::{camera, sound};

/// Reads a file as a `data:` address, which serves the preview and the send.
async fn data_url(file: web_sys::File) -> Option<String> {
    let reader = web_sys::FileReader::new().ok()?;
    let done = js_sys::Promise::new(&mut |resolve, _| {
        let finish = Closure::once_into_js(move || {
            // Resolving a promise cannot fail.
            let _ = resolve.call0(&wasm_bindgen::JsValue::NULL);
        });
        reader.set_onloadend(Some(finish.unchecked_ref()));
    });
    reader.read_as_data_url(&file).ok()?;
    JsFuture::from(done).await.ok()?;
    reader.result().ok()?.as_string()
}

/// Opens the camera until one barcode is read or the person stops it.
async fn read_one(shared: Shared) -> Option<String> {
    if let Err(error) = camera::allow().await {
        shared.status.set(error);
        return None;
    }
    shared.status.set(t("camera-aim"));
    shared.reading.set(true);
    let mut barcode = None;
    while barcode.is_none() && shared.reading.get_untracked() {
        match camera::read().await {
            Ok(reading) => barcode = reading,
            Err(error) => {
                // Stopping the camera ends the reading with an error too.
                let stopped = !shared.reading.get_untracked();
                shared.status.set(if stopped { t("ready") } else { error });
                break;
            }
        }
    }
    shared.reading.set(false);
    if barcode.is_some() {
        sound::beep(true);
        camera::vibrate().await;
    }
    barcode
}

#[component]
pub(crate) fn CoverScreen(shared: Shared) -> impl IntoView {
    let code = RwSignal::new(String::new());
    let item = RwSignal::new(None::<ItemLookup>);
    let photo = RwSignal::new(None::<String>);
    let sending = RwSignal::new(false);

    let find = move || async move {
        item.set(None);
        photo.set(None);
        shared.status.set(t("cover-finding"));
        let barcode = code.get_untracked();
        match call::<ItemLookup>("lookup_barcode", json!({ "barcode": barcode })).await {
            Ok(found) => {
                let title = found.title.clone().into();
                shared.status.set(t_with("cover-found", [("title", title)]));
                item.set(Some(found));
            }
            Err(error) => shared.status.set(error),
        }
    };

    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        spawn_local(find());
    };

    let read = move |_| {
        spawn_local(async move {
            if let Some(barcode) = read_one(shared).await {
                code.set(barcode);
                find().await;
            }
        });
    };

    let taken = move |event: Event| {
        let input: web_sys::HtmlInputElement = event_target(&event);
        let file = input.files().and_then(|files| files.get(0));
        // The same photograph may be chosen again after a failure.
        input.set_value("");
        let Some(file) = file else { return };
        spawn_local(async move {
            photo.set(data_url(file).await);
            if photo.with_untracked(Option::is_none) {
                shared.status.set(t("cover-photo-failed"));
            }
        });
    };

    let send = move |_| {
        let (Some(found), Some(picture)) = (item.get_untracked(), photo.get_untracked()) else {
            return;
        };
        let Some((_, picture)) = picture.split_once(";base64,") else {
            shared.status.set(t("cover-photo-failed"));
            return;
        };
        let arguments = json!({ "recordId": found.record_id, "photo": picture });
        sending.set(true);
        shared.status.set(t("cover-sending"));
        spawn_local(async move {
            match call::<()>("upload_book_cover", arguments).await {
                Ok(()) => {
                    photo.set(None);
                    shared.status.set(t("cover-sent"));
                }
                Err(error) => shared.status.set(error),
            }
            sending.set(false);
        });
    };

    view! {
        <form class="card" on:submit=submit>
            <h2>{t("cover-title")}</h2>
            <button type="button" hidden=move || !shared.has_camera.get() on:click=read>
                {t("camera-read")}
            </button>
            <Field label=t("cover-code") value=code />
            <button class="secondary" disabled=move || sending.get()>{t("cover-find")}</button>
        </form>
        {move || item.get().map(|found| view! {
            <section class="card">
                <h2>{found.title}</h2>
                {found.author.map(|author| view! { <p>{author}</p> })}
                {found.call_number.map(|number| view! { <p class="muted">{number}</p> })}
                <p class="muted">
                    {t_with("cover-item", [
                        ("barcode", found.barcode.into()),
                        ("status", found.status.into()),
                    ])}
                </p>
                <label class="button">
                    {t("cover-photo")}
                    <input
                        type="file"
                        accept="image/*"
                        capture="environment"
                        disabled=move || sending.get()
                        on:change=taken
                    />
                </label>
                {move || photo.get().map(|picture| view! {
                    <img class="preview" src=picture alt=t("cover-preview") />
                    <button type="button" disabled=move || sending.get() on:click=send>
                        {t("cover-send")}
                    </button>
                })}
            </section>
        })}
    }
}
