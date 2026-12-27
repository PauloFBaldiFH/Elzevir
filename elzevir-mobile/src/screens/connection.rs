// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the server is and whether it answers.

use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use serde_json::json;
use wasm_bindgen_futures::spawn_local;

use super::{Field, Shared};
use crate::bridge::{Connection, ServerConfig, call};
use crate::text::{t, t_with};

fn found(connection: &Connection) -> String {
    let missing: Vec<String> = [
        (connection.lookup, "feature-lookup"),
        (connection.cover, "feature-cover"),
        (connection.inventory, "feature-inventory"),
    ]
    .into_iter()
    .filter(|(offered, _)| !offered)
    .map(|(_, feature)| t(feature))
    .collect();
    let ms = connection.latency_ms.into();
    if missing.is_empty() {
        t_with("connection-done", [("ms", ms)])
    } else {
        let missing = missing.join(", ").into();
        t_with("connection-partial", [("ms", ms), ("missing", missing)])
    }
}

#[component]
pub(crate) fn ConnectionScreen(shared: Shared) -> impl IntoView {
    let saved = shared.config.get_untracked();
    let address = RwSignal::new(saved.base_url);
    let key = RwSignal::new(saved.api_token.unwrap_or_default());
    let branch = RwSignal::new(saved.unit_id.unwrap_or_default());

    let save = move |event: SubmitEvent| {
        event.prevent_default();
        let config = ServerConfig {
            base_url: address.get_untracked(),
            api_token: Some(key.get_untracked()),
            unit_id: Some(branch.get_untracked()),
        };
        shared.status.set(t("connection-testing"));
        spawn_local(async move {
            if let Err(error) = call::<()>("save_config", json!({ "config": config })).await {
                shared.status.set(error);
                return;
            }
            shared.config.set(config);
            let answer = call::<Connection>("test_connection", json!({})).await;
            shared
                .status
                .set(answer.map_or_else(|error| error, |connection| found(&connection)));
        });
    };

    view! {
        <form class="card" on:submit=save>
            <h2>{t("connection-title")}</h2>
            <Field label=t("connection-address") value=address keyboard="url" />
            <p class="muted" hidden=move || !address.get().trim().starts_with("http://")>
                {t("connection-plain")}
            </p>
            <Field label=t("connection-key") value=key kind="password" />
            <p class="muted">{t("connection-key-note")}</p>
            <Field label=t("connection-branch") value=branch keyboard="numeric" />
            <button>{t("connection-save")}</button>
        </form>
    }
}
