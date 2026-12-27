use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], catch)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ServerConfig {
    base_url: String,
    api_token: Option<String>,
    unit_id: Option<String>,
    staff_mode: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct HealthStatus {
    ok: bool,
    latency_ms: u128,
    server_url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ItemLookup {
    record_id: String,
    barcode: String,
    title: String,
    author: Option<String>,
    call_number: Option<String>,
    status: String,
}

#[derive(Debug, Clone, Deserialize)]
struct InventoryScan {
    idempotency_key: String,
    barcode: String,
    scanned_at: String,
    shelf_location: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SyncResult {
    accepted: usize,
    duplicates: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Config,
    Web,
    Cover,
    Inventory,
}

async fn tauri_invoke<T: for<'de> Deserialize<'de>>(cmd: &str, args: impl Serialize) -> Result<T, String> {
    let js_args = serde_wasm_bindgen::to_value(&args).map_err(|e| e.to_string())?;
    let res = invoke(cmd, js_args)
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))?;
    serde_wasm_bindgen::from_value(res).map_err(|e| e.to_string())
}

#[component]
fn App() -> impl IntoView {
    let (tab, set_tab) = signal(Tab::Config);
    let (status_msg, set_status_msg) = signal(String::from("Pronto."));

    let (base_url, set_base_url) = signal(String::from("http://192.168.0.10:7398"));
    let (api_token, set_api_token) = signal(String::new());
    let (unit_id, set_unit_id) = signal(String::new());
    let (staff_mode, set_staff_mode) = signal(true);

    let (barcode_input, set_barcode_input) = signal(String::new());
    let (found_item, set_found_item) = signal(Option::<ItemLookup>::None);

    let (inv_barcode, set_inv_barcode) = signal(String::new());
    let (inv_shelf, set_inv_shelf) = signal(String::new());
    let (queue, set_queue) = signal(Vec::<InventoryScan>::new());

    Effect::new(move |_| {
        spawn_local(async move {
            if let Ok(cfg) = tauri_invoke::<ServerConfig>("get_config", serde_json::json!({})).await {
                set_base_url.set(cfg.base_url);
                set_api_token.set(cfg.api_token.unwrap_or_default());
                set_unit_id.set(cfg.unit_id.unwrap_or_default());
                set_staff_mode.set(cfg.staff_mode);
            }
            if let Ok(items) = tauri_invoke::<Vec<InventoryScan>>("list_inventory_queue", serde_json::json!({})).await {
                set_queue.set(items);
            }
        });
    });

    let on_save_and_test = move |_| {
        let cfg = ServerConfig {
            base_url: base_url.get(),
            api_token: (!api_token.get().trim().is_empty()).then(|| api_token.get()),
            unit_id: (!unit_id.get().trim().is_empty()).then(|| unit_id.get()),
            staff_mode: staff_mode.get(),
        };
        spawn_local(async move {
            set_status_msg.set("Salvando e testando conexão...".into());
            if let Err(e) = tauri_invoke::<()>("save_config", serde_json::json!({ "config": cfg })).await {
                set_status_msg.set(format!("Erro ao salvar: {e}"));
                return;
            }
            match tauri_invoke::<HealthStatus>("test_connection", serde_json::json!({})).await {
                Ok(h) if h.ok => set_status_msg.set(format!("Conectado em {} ({} ms)", h.server_url, h.latency_ms)),
                Ok(h) => set_status_msg.set(format!("Servidor respondeu erro ({} ms)", h.latency_ms)),
                Err(e) => set_status_msg.set(format!("Falha: {e}")),
            }
        });
    };

    let on_lookup = move |_| {
        let code = barcode_input.get();
        spawn_local(async move {
            set_status_msg.set("Buscando exemplar...".into());
            match tauri_invoke::<ItemLookup>("lookup_barcode", serde_json::json!({ "barcode": code })).await {
                Ok(item) => {
                    set_status_msg.set(format!("Encontrado: {}", item.title));
                    set_found_item.set(Some(item));
                }
                Err(e) => {
                    set_found_item.set(None);
                    set_status_msg.set(format!("Erro na busca: {e}"));
                }
            }
        });
    };

    let on_cover_selected = move |ev: leptos::ev::Event| {
        let Some(item) = found_item.get() else {
            set_status_msg.set("Busque um exemplar antes de enviar a capa.".into());
            return;
        };
        let input: web_sys::HtmlInputElement = event_target(&ev);
        let Some(files) = input.files() else { return };
        let Some(file) = files.get(0) else { return };

        spawn_local(async move {
            set_status_msg.set("Comprimindo e enviando capa...".into());
            let Ok(buf) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await else {
                set_status_msg.set("Falha ao ler foto da câmera.".into());
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
            match tauri_invoke::<()>(
                "upload_book_cover",
                serde_json::json!({ "recordId": item.record_id, "rawImageBytes": bytes }),
            )
            .await
            {
                Ok(_) => set_status_msg.set("Capa enviada com sucesso!".into()),
                Err(e) => set_status_msg.set(format!("Erro no upload: {e}")),
            }
        });
    };

    let on_add_scan = move |_| {
        let code = inv_barcode.get();
        let shelf = (!inv_shelf.get().trim().is_empty()).then(|| inv_shelf.get());
        if code.trim().is_empty() {
            return;
        }
        spawn_local(async move {
            match tauri_invoke::<Vec<InventoryScan>>(
                "queue_inventory_scan",
                serde_json::json!({ "barcode": code, "shelfLocation": shelf }),
            )
            .await
            {
                Ok(items) => {
                    set_inv_barcode.set(String::new());
                    set_status_msg.set(format!("Fila local: {} item(ns).", items.len()));
                    set_queue.set(items);
                }
                Err(e) => set_status_msg.set(format!("Erro na fila: {e}")),
            }
        });
    };

    let on_sync_inventory = move |_| {
        spawn_local(async move {
            set_status_msg.set("Sincronizando lote com o Elzevir...".into());
            match tauri_invoke::<SyncResult>("sync_inventory", serde_json::json!({})).await {
                Ok(res) => {
                    set_queue.set(vec![]);
                    set_status_msg.set(format!(
                        "Sincronizado: {} aceito(s), {} duplicado(s).",
                        res.accepted, res.duplicates
                    ));
                }
                Err(e) => set_status_msg.set(format!("Falha no sync (fila preservada): {e}")),
            }
        });
    };

    view! {
        <header>"Elzevir Mobile"</header>

        <main>
            <div class="muted">{move || status_msg.get()}</div>

            {move || match tab.get() {
                Tab::Config => view! {
                    <div class="card">
                        <strong>"Conexão com o Servidor"</strong>
                        <input
                            placeholder="URL do Elzevir (ex.: http://192.168.0.10:7398)"
                            prop:value=move || base_url.get()
                            on:input=move |ev| set_base_url.set(event_target_value(&ev))
                        />
                        <input
                            type="password"
                            placeholder="Token da API (opcional no modo Leitor)"
                            prop:value=move || api_token.get()
                            on:input=move |ev| set_api_token.set(event_target_value(&ev))
                        />
                        <input
                            placeholder="ID da Unidade / Consórcio (opcional)"
                            prop:value=move || unit_id.get()
                            on:input=move |ev| set_unit_id.set(event_target_value(&ev))
                        />
                        <button on:click=on_save_and_test>"Salvar e Testar Conexão"</button>
                    </div>
                }.into_any(),

                Tab::Web => {
                    let target = base_url.get();
                    view! {
                        <div class="card">
                            <strong>"Acesso ao Elzevir (OPAC / Staff)"</strong>
                            <p class="muted">{target.clone()}</p>
                            <button on:click=move |_| {
                                if let Some(win) = web_sys::window() {
                                    let _ = win.location().set_href(&target);
                                }
                            }>"Abrir Interface Web Agora"</button>
                        </div>
                    }.into_any()
                }

                Tab::Cover => view! {
                    <div class="card">
                        <strong>"Código de Barras & Capa"</strong>
                        <input
                            placeholder="Digite ou bipe o ISBN / Código de Barras"
                            prop:value=move || barcode_input.get()
                            on:input=move |ev| set_barcode_input.set(event_target_value(&ev))
                        />
                        <button on:click=on_lookup>"Buscar Exemplar"</button>

                        {move || found_item.get().map(|item| view! {
                            <div class="card" style="background:#0f172a">
                                <strong>{item.title}</strong>
                                <span class="muted">{format!("Tombo/Barcode: {} • Status: {}", item.barcode, item.status)}</span>
                                <label class="muted">"Tirar foto da capa:"</label>
                                <input type="file" accept="image/*" capture="environment" on:change=on_cover_selected />
                            </div>
                        })}
                    </div>
                }.into_any(),

                Tab::Inventory => view! {
                    <div class="card">
                        <strong>"Inventário em Lote (Offline-First)"</strong>
                        <input
                            placeholder="Estante / Localização (ex.: CDD 800 - Estante 3)"
                            prop:value=move || inv_shelf.get()
                            on:input=move |ev| set_inv_shelf.set(event_target_value(&ev))
                        />
                        <input
                            placeholder="Código de barras do exemplar"
                            prop:value=move || inv_barcode.get()
                            on:input=move |ev| set_inv_barcode.set(event_target_value(&ev))
                        />
                        <button on:click=on_add_scan>"Adicionar à Fila Local"</button>
                        <button class="secondary" on:click=on_sync_inventory>
                            {move || format!("Sincronizar Lote ({})", queue.get().len())}
                        </button>

                        <div>
                            {move || queue.get().into_iter().rev().map(|s| view! {
                                <div class="row">
                                    <span>{s.barcode}</span>
                                    <span class="muted">{s.shelf_location.unwrap_or_else(|| "-".into())}</span>
                                </div>
                            }).collect_view()}
                        </div>
                    </div>
                }.into_any(),
            }}
        </main>

        <nav class="nav">
            <button class:active=move || tab.get() == Tab::Config on:click=move |_| set_tab.set(Tab::Config)>"Conexão"</button>
            <button class:active=move || tab.get() == Tab::Web on:click=move |_| set_tab.set(Tab::Web)>"OPAC"</button>
            <button class:active=move || tab.get() == Tab::Cover on:click=move |_| set_tab.set(Tab::Cover)>"Capa"</button>
            <button class:active=move || tab.get() == Tab::Inventory on:click=move |_| set_tab.set(Tab::Inventory)>"Inventário"</button>
        </nav>
    }
}

fn main() {
    mount_to_body(App);
}
