use leptos::prelude::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], js_name = invoke, catch)]
    async fn tauri_invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

async fn invoke<A: Serialize, R: DeserializeOwned>(cmd: &str, args: &A) -> Result<R, String> {
    let val = serde_wasm_bindgen::to_value(args).map_err(|e| e.to_string())?;
    let res = tauri_invoke(cmd, val)
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| "IPC error".to_string()))?;
    serde_wasm_bindgen::from_value(res).map_err(|e| e.to_string())
}

async fn invoke_empty<R: DeserializeOwned>(cmd: &str) -> Result<R, String> {
    let res = tauri_invoke(cmd, js_sys::Object::new().into())
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| "IPC error".to_string()))?;
    serde_wasm_bindgen::from_value(res).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct InstallerDefaults {
    install_dir: String,
    data_root: String,
    has_embedded_payload: bool,
    payload_size_mb: f64,
}

#[derive(Debug, Clone, Serialize)]
struct InstallReq {
    install_dir: String,
    data_root: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    launch_after: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct InstallResp {
    exe_path: String,
    data_root: String,
}

#[derive(Debug, Clone, Serialize)]
struct PickFolderArgs {
    title: String,
}

#[component]
fn InstallerApp() -> impl IntoView {
    let (install_dir, set_install_dir) = signal(String::new());
    let (data_root, set_data_root) = signal(String::new());
    let (has_payload, set_has_payload) = signal(true);
    let (payload_mb, set_payload_mb) = signal(0.0f64);
    let (desktop_lnk, set_desktop_lnk) = signal(true);
    let (start_lnk, set_start_lnk) = signal(true);
    let (launch_after, set_launch_after) = signal(true);
    let (busy, set_busy) = signal(false);
    let (error_msg, set_error_msg) = signal(Option::<String>::None);
    let (done_resp, set_done_resp) = signal(Option::<InstallResp>::None);
    let (countdown, set_countdown) = signal(3u32);

    Effect::new(move |_| {
        spawn_local(async move {
            if let Ok(d) = invoke_empty::<InstallerDefaults>("get_defaults").await {
                set_install_dir.set(d.install_dir);
                set_data_root.set(d.data_root);
                set_has_payload.set(d.has_embedded_payload);
                set_payload_mb.set(d.payload_size_mb);
            }
        });
    });

    let pick_install = move |_| {
        spawn_local(async move {
            let args = PickFolderArgs {
                title: "Папка установки OpenLauncher".to_string(),
            };
            if let Ok(Some(path)) = invoke::<_, Option<String>>("pick_folder", &args).await {
                set_install_dir.set(path.clone());
                set_data_root.set(format!("{}\\data", path.trim_end_matches(['\\', '/'])));
            }
        });
    };

    let pick_data = move |_| {
        spawn_local(async move {
            let args = PickFolderArgs {
                title: "Папка для сборок, модов и файлов Minecraft".to_string(),
            };
            if let Ok(Some(path)) = invoke::<_, Option<String>>("pick_folder", &args).await {
                set_data_root.set(path);
            }
        });
    };

    let on_install = move |_| {
        set_error_msg.set(None);
        set_busy.set(true);
        let req = InstallReq {
            install_dir: install_dir.get(),
            data_root: data_root.get(),
            desktop_shortcut: desktop_lnk.get(),
            start_menu_shortcut: start_lnk.get(),
            launch_after: launch_after.get(),
        };
        #[derive(Serialize)]
        struct Wrap {
            req: InstallReq,
        }
        spawn_local(async move {
            match invoke::<_, InstallResp>("run_install", &Wrap { req }).await {
                Ok(resp) => {
                    set_countdown.set(3);
                    set_done_resp.set(Some(resp));
                    spawn_local(async move {
                        for left in [2u32, 1, 0] {
                            let promise = js_sys::Promise::new(&mut |resolve, _| {
                                if let Some(w) = web_sys::window() {
                                    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 1000);
                                }
                            });
                            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                            set_countdown.set(left);
                        }
                    });
                }
                Err(e) => set_error_msg.set(Some(e)),
            }
            set_busy.set(false);
        });
    };

    view! {
        <div class="installer-frame">
            <div class="glass installer-card">
                <div class="row-between">
                    <div class="brand">
                        <img src="./logo.png" alt="OpenLauncher" />
                        <div>
                            <div class="brand-name">"OPENLAUNCHER"</div>
                            <div class="label">"УСТАНОВЩИК WINDOWS 10 / 11"</div>
                        </div>
                    </div>
                    <span class="chip">"v0.1.0"</span>
                </div>

                {move || if let Some(done) = done_resp.get() {
                    view! {
                        <div class="stack-lg">
                            <h1 class="hero-title" style="font-size:44px">"ГОТОВО"</h1>
                            <p class="prose">"OpenLauncher установлен и настроен."</p>
                            <div class="glass panel stack">
                                <div class="label">"Исполняемый файл"</div>
                                <div class="mono">{done.exe_path}</div>
                                <div class="label" style="margin-top:8px">"Данные и сборки"</div>
                                <div class="mono">{done.data_root}</div>
                            </div>
                            <div class="muted">
                                {move || format!("Установщик закроется автоматически через {} сек…", countdown.get())}
                            </div>
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div class="stack-lg">
                            <div>
                                <h1 class="hero-title" style="font-size:46px">"УСТАНОВКА"</h1>
                                <p class="muted" style="margin-top:6px">
                                    "Выбери, куда сохранить программу и где хранить сборки, моды, логи и общий кеш Minecraft."
                                </p>
                            </div>

                            <div class="field">
                                <label class="label">"Папка программы"</label>
                                <div class="row">
                                    <input
                                        class="input grow"
                                        type="text"
                                        prop:value=move || install_dir.get()
                                        on:input=move |ev| set_install_dir.set(event_target_value(&ev))
                                    />
                                    <button class="glass btn" type="button" on:click=pick_install>
                                        "Обзор…"
                                    </button>
                                </div>
                            </div>

                            <div class="field">
                                <label class="label">"Папка сборок и данных Minecraft"</label>
                                <div class="row">
                                    <input
                                        class="input grow"
                                        type="text"
                                        prop:value=move || data_root.get()
                                        on:input=move |ev| set_data_root.set(event_target_value(&ev))
                                    />
                                    <button class="glass btn" type="button" on:click=pick_data>
                                        "Обзор…"
                                    </button>
                                </div>
                            </div>

                            <div class="row" style="gap:18px">
                                <label class="row" style="cursor:pointer;font-size:13.5px">
                                    <input
                                        type="checkbox"
                                        prop:checked=move || desktop_lnk.get()
                                        on:change=move |ev| set_desktop_lnk.set(event_target_checked(&ev))
                                    />
                                    "Ярлык на рабочем столе"
                                </label>
                                <label class="row" style="cursor:pointer;font-size:13.5px">
                                    <input
                                        type="checkbox"
                                        prop:checked=move || start_lnk.get()
                                        on:change=move |ev| set_start_lnk.set(event_target_checked(&ev))
                                    />
                                    "Меню «Пуск»"
                                </label>
                                <label class="row" style="cursor:pointer;font-size:13.5px">
                                    <input
                                        type="checkbox"
                                        prop:checked=move || launch_after.get()
                                        on:change=move |ev| set_launch_after.set(event_target_checked(&ev))
                                    />
                                    "Запустить после установки"
                                </label>
                            </div>

                            {move || error_msg.get().map(|err| view! {
                                <div class="chip bad" style="white-space:normal;padding:10px 14px;border-radius:12px">{err}</div>
                            })}

                            <div class="row-between" style="padding-top:8px;border-top:1px solid var(--ol-line)">
                                <span class="muted">
                                    {move || if has_payload.get() {
                                        format!("Встроенный пакет: {:.1} МБ", payload_mb.get())
                                    } else {
                                        "Режим внешнего OpenLauncher.exe рядом с установщиком".to_string()
                                    }}
                                </span>
                                <button
                                    class="glass btn primary lg"
                                    type="button"
                                    disabled=move || busy.get()
                                    on:click=on_install
                                >
                                    {move || if busy.get() { "Установка…" } else { "Установить" }}
                                </button>
                            </div>
                        </div>
                    }.into_any()
                }}
            </div>
        </div>
    }
}

fn main() {
    mount_to_body(InstallerApp);
}
