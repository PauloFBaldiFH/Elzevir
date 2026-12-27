// SPDX-License-Identifier: GPL-3.0-or-later
//! Opens the library's own pages inside the app.

use leptos::prelude::*;
use serde_json::json;
use wasm_bindgen_futures::spawn_local;

use super::Shared;
use crate::bridge::{Connection, call};
use crate::text::t;

/// Goes to a page of the server, once the server answers: the web view's own
/// error page would have no button to come back.
fn open(shared: Shared, path: &'static str) {
    shared.status.set(t("web-opening"));
    spawn_local(async move {
        if let Err(error) = call::<Connection>("test_connection", json!({})).await {
            shared.status.set(error);
            return;
        }
        let address = shared.config.get_untracked().base_url;
        let address = format!("{}{path}", address.trim().trim_end_matches('/'));
        if let Some(window) = web_sys::window()
            && window.location().set_href(&address).is_err()
        {
            shared.status.set(t("error-invalid-address"));
        }
    });
}

#[component]
pub(crate) fn WebScreen(shared: Shared) -> impl IntoView {
    view! {
        <section class="card">
            <h2>{t("web-title")}</h2>
            <p class="muted">{move || shared.config.get().base_url}</p>
            <button type="button" on:click=move |_| open(shared, "/equipe")>
                {t("web-staff")}
            </button>
            <button type="button" class="secondary" on:click=move |_| open(shared, "/")>
                {t("web-catalog")}
            </button>
            <p class="muted">{t("web-note")}</p>
        </section>
    }
}
