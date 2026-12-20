mod ipc;
mod state;
mod types;
mod views;

use leptos::prelude::*;
use serde::Serialize;
use state::{AppCtx, MainTab};
use types::*;
use views::home::HomeView;
use views::logs::LogsView;
use views::settings::SettingsView;
use views::versions::VersionsView;
use wasm_bindgen_futures::spawn_local;

#[component]
fn FirstRunOverlay() -> impl IntoView {
    let ctx = expect_context::<AppCtx>();
    let (chosen, set_chosen) = signal(ctx.config.get_untracked().data_root);
    let (saving, set_saving) = signal(false);

    let pick = move |_| {
        #[derive(Serialize)]
        struct Args {
            title: String,
        }
        spawn_local(async move {
            if let Ok(Some(path)) = ipc::invoke::<_, Option<String>>(
                "pick_folder",
                &Args {
                    title: "Выбери папку для данных и сборок OpenLauncher".to_string(),
                },
            )
            .await
            {
                set_chosen.set(path);
            }
        });
    };

    let finish = move |_| {
        let dir = chosen.get();
        set_saving.set(true);
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            data_root: String,
        }
        spawn_local(async move {
            match ipc::invoke::<_, LauncherConfig>("complete_first_run", &Args { data_root: dir }).await {
                Ok(cfg) => {
                    ctx.config.set(cfg);
                    ctx.setup_completed.set(true);
                    ctx.show_ok("Папка данных настроена");
                }
                Err(e) => ctx.show_err(e),
            }
            set_saving.set(false);
        });
    };

    view! {
        <div class="installer-frame">
            <div class="glass installer-card">
                <div class="brand">
                    <img src="./logo.png" alt="OpenLauncher" />
                    <div>
                        <div class="brand-name">"OPENLAUNCHER"</div>
                        <div class="label">"ПЕРВЫЙ ЗАПУСК"</div>
                    </div>
                </div>
                <h1 class="hero-title" style="font-size:42px">"ГДЕ ХРАНИТЬ ФАЙЛЫ"</h1>
                <p class="prose">
                    "Выбери папку для общих ресурсов Minecraft (assets, libraries, versions) и изолированных сборок (instances)."
                </p>
                <div class="field">
                    <label class="label">"Папка данных"</label>
                    <div class="row">
                        <input
                            class="input grow"
                            type="text"
                            prop:value=move || chosen.get()
                            on:input=move |ev| set_chosen.set(event_target_value(&ev))
                        />
                        <button class="glass btn" type="button" on:click=pick>"Обзор…"</button>
                    </div>
                </div>
                <div class="row-between">
                    <span class="muted">"Можно изменить позже в Settings"</span>
                    <button
                        class="glass btn primary lg"
                        type="button"
                        disabled=move || saving.get()
                        on:click=finish
                    >
                        "Продолжить"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[component]
fn App() -> impl IntoView {
    let ctx = AppCtx {
        tab: RwSignal::new(MainTab::Home),
        loaded: RwSignal::new(false),
        setup_completed: RwSignal::new(true),
        config: RwSignal::new(LauncherConfig::default()),
        instances: RwSignal::new(Vec::new()),
        mc_versions: RwSignal::new(Vec::new()),
        java_report: RwSignal::new(JavaScanReport::default()),
        game_status: RwSignal::new(GameStatus::default()),
        launching: RwSignal::new(false),
        logs_visible: RwSignal::new(false),
        logs_closing: RwSignal::new(false),
        logs: RwSignal::new(Vec::new()),
        progress: RwSignal::new(None),
        toast: RwSignal::new(None),
        toast_seq: RwSignal::new(0),
        max_accounts: RwSignal::new(5),
        active_mods_instance: RwSignal::new(None),
        lang: RwSignal::new("ru".to_string()),
        drag_over: RwSignal::new(false),
        mods_refresh_tick: RwSignal::new(0),
    };
    provide_context(ctx);

    Effect::new(move |_| {
        // Subscribe to backend events
        ipc::listen_event("ol-progress", move |val| {
            if let Ok(ev) = serde_wasm_bindgen::from_value::<ProgressEvent>(val) {
                if ev.total > 0 && ev.done >= ev.total {
                    ctx.progress.set(None);
                } else {
                    ctx.progress.set(Some(ev));
                }
            }
        });
        ipc::listen_event("mc-log", move |val| {
            if let Some(line) = val.as_string() {
                ctx.logs.update(|v| {
                    if v.len() >= 400 {
                        v.remove(0);
                    }
                    v.push(line);
                });
            }
        });
        ipc::listen_event("mc-exited", move |val| {
            let code = val.as_f64().map(|n| n as i32).unwrap_or(-1);
            ctx.launching.set(false);
            ctx.game_status.update(|g| {
                g.running = false;
                g.pid = None;
            });
            ctx.show_ok(format!("Сессия Minecraft завершена (код {code})"));
            ctx.hide_logs_tab();
        });
        ipc::listen_event("ol-drag-state", move |val| {
            if let Some(over) = val.as_bool() {
                ctx.drag_over.set(over);
            }
        });
        ipc::listen_event("ol-drop-result", move |val| {
            if let Ok(res) = serde_wasm_bindgen::from_value::<DropResultPayload>(val) {
                let mut parts = Vec::new();
                if !res.imported_instances.is_empty() {
                    ctx.refresh_instances();
                    parts.push(format!("Сборки: {}", res.imported_instances.join(", ")));
                }
                if !res.installed_mods.is_empty() {
                    ctx.mods_refresh_tick.update(|n| *n = n.wrapping_add(1));
                    parts.push(format!("Моды (+{}): {}", res.installed_mods.len(), res.installed_mods.join(", ")));
                }
                if !res.installed_packs.is_empty() {
                    ctx.mods_refresh_tick.update(|n| *n = n.wrapping_add(1));
                    parts.push(format!("Паки (+{}): {}", res.installed_packs.len(), res.installed_packs.join(", ")));
                }
                if !res.errors.is_empty() {
                    ctx.show_err(res.errors.join(" · "));
                } else if !parts.is_empty() {
                    ctx.show_ok(parts.join(" · "));
                }
            }
        });

        // Load initial state + manifest + auto Java scan
        spawn_local(async move {
            if let Ok(bs) = ipc::invoke_empty::<BootstrapState>("get_bootstrap_state").await {
                ipc::set_ambient_paused(bs.config.ambient_paused);
                ipc::mascot_set_enabled(bs.config.show_mascot);
                let accounts = bs.config.accounts.clone();
                let active_nick = bs.config.active_account.clone();
                let show_m = bs.config.show_mascot;
                ctx.lang.set(if bs.config.lang == "en" { "en".to_string() } else { "ru".to_string() });
                ctx.setup_completed.set(bs.setup_completed);
                ctx.config.set(bs.config);
                ctx.instances.set(bs.instances);
                ctx.max_accounts.set(bs.max_accounts);
                ctx.logs.set(bs.game_status.recent_logs.clone());
                if bs.game_status.running {
                    ctx.show_logs_tab();
                }
                ctx.game_status.set(bs.game_status);
                if let Some(ref nick) = active_nick {
                    ipc::mascot_set_active(nick);
                }
                if show_m {
                    for (idx, acct) in accounts.into_iter().enumerate() {
                        ctx.summon_mascot(acct.name, 900 + (idx as u32) * 550);
                    }
                }
            }
            ctx.loaded.set(true);

            #[derive(Serialize)]
            #[serde(rename_all = "camelCase")]
            struct McArgs {
                include_snapshots: bool,
            }
            if let Ok(vers) = ipc::invoke::<_, Vec<String>>("get_mc_versions", &McArgs { include_snapshots: false }).await {
                ctx.mc_versions.set(vers);
            }
            if let Ok(rep) = ipc::invoke_empty::<JavaScanReport>("scan_java").await {
                ctx.java_report.set(rep);
            }
        });
    });

    // Keep backend drop target synced with whichever instance's Mods view is open.
    Effect::new(move |_| {
        let target = ctx.active_mods_instance.get();
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DropArgs {
            instance_id: Option<String>,
        }
        spawn_local(async move {
            let _ = ipc::invoke::<_, ()>("set_drop_target_instance", &DropArgs { instance_id: target }).await;
        });
    });

    view! {
        {move || {
            if !ctx.loaded.get() {
                return view! {
                    <div class="installer-frame">
                        <div class="glass panel" style="margin:auto">"Загрузка OpenLauncher…"</div>
                    </div>
                }.into_any();
            }
            if !ctx.setup_completed.get() {
                return view! { <FirstRunOverlay /> }.into_any();
            }

            view! {
                <div class="app-frame">
                    <header class="glass topbar">
                        <div class="brand">
                            <img src="./logo.png" alt="OpenLauncher" />
                            <span class="brand-name">"OPENLAUNCHER"</span>
                        </div>

                        <nav class="nav-tabs" aria-label="Навигация">
                            <button
                                class=move || if ctx.tab.get() == MainTab::Home { "glass tab-btn active" } else { "glass tab-btn" }
                                type="button"
                                on:click=move |_| ctx.tab.set(MainTab::Home)
                            >
                                "Home"
                            </button>
                            <button
                                class=move || if ctx.tab.get() == MainTab::Versions { "glass tab-btn active" } else { "glass tab-btn" }
                                type="button"
                                on:click=move |_| {
                                    ctx.active_mods_instance.set(None);
                                    ctx.tab.set(MainTab::Versions);
                                }
                            >
                                "Versions"
                            </button>
                            <button
                                class=move || if ctx.tab.get() == MainTab::Settings { "glass tab-btn active" } else { "glass tab-btn" }
                                type="button"
                                on:click=move |_| ctx.tab.set(MainTab::Settings)
                            >
                                "Settings"
                            </button>
                            {move || ctx.logs_visible.get().then(|| view! {
                                <div class=move || if ctx.logs_closing.get() { "tab-logs-wrap closing" } else { "tab-logs-wrap" }>
                                    <button
                                        class=move || if ctx.tab.get() == MainTab::Logs { "glass tab-btn active" } else { "glass tab-btn" }
                                        type="button"
                                        on:click=move |_| ctx.tab.set(MainTab::Logs)
                                    >
                                        <span class="logs-pulse" aria-hidden="true"></span>
                                        "Logs"
                                    </button>
                                </div>
                            })}
                        </nav>

                        <div class="topbar-meta">
                            {move || ctx.game_status.get().running.then(|| view! {
                                <span class="chip ok">{move || ctx.tr("В игре", "Running")}</span>
                            })}
                            <span class="chip">
                                {move || ctx.config.get().active_account.unwrap_or_else(|| ctx.tr("Без аккаунта", "No account").to_string())}
                            </span>
                            <button
                                class="glass btn sm"
                                type="button"
                                title="Russian / English"
                                on:click=move |_| ctx.toggle_lang()
                            >
                                {move || if ctx.is_en() { "EN" } else { "RU" }}
                            </button>
                        </div>
                    </header>

                    <main class="workspace">
                        {move || ctx.progress.get().map(|p| {
                            let pct = if p.total > 0 {
                                ((p.done as f64 / p.total as f64) * 100.0).clamp(0.0, 100.0)
                            } else {
                                30.0
                            };
                            view! {
                                <div class="glass panel stack" style="gap:8px;padding:12px 16px">
                                    <div class="row-between">
                                        <span style="font-size:13px;font-weight:600">{p.message}</span>
                                        <span class="mono">{format!("{} / {}", p.done, p.total)}</span>
                                    </div>
                                    <div class="progress-track">
                                        <div class="progress-fill" style=format!("width:{pct:.1}%")></div>
                                    </div>
                                </div>
                            }
                        })}

                        {move || match ctx.tab.get() {
                            MainTab::Home => view! { <HomeView /> }.into_any(),
                            MainTab::Versions => view! { <VersionsView /> }.into_any(),
                            MainTab::Settings => view! { <SettingsView /> }.into_any(),
                            MainTab::Logs => view! { <LogsView /> }.into_any(),
                        }}
                    </main>
                </div>
            }.into_any()
        }}

        {move || ctx.toast.get().map(|(msg, is_err)| view! {
            <div
                class="glass toast-bar row-between"
                style=if is_err {
                    "border:1px solid rgb(255 110 110 / .45)"
                } else {
                    "border:1px solid rgb(140 229 231 / .35)"
                }
            >
                <span>{msg}</span>
                <button
                    class="glass btn sm ghost"
                    type="button"
                    on:click=move |_| {
                        ctx.toast_seq.update(|n| *n = n.wrapping_add(1));
                        ctx.toast.set(None);
                    }
                >
                    "×"
                </button>
            </div>
        })}

        {move || ctx.drag_over.get().then(|| view! {
            <div class="drop-overlay">
                <div class="glass drop-card stack" style="align-items:center;text-align:center">
                    <div class="label">{move || ctx.tr("ПЕРЕТАЩИ ФАЙЛЫ СЮДА", "DROP FILES HERE")}</div>
                    <strong style="font-size:22px">
                        {move || ctx.tr(".jar · .mrpack · .zip", ".jar · .mrpack · .zip")}
                    </strong>
                    <span class="muted" style="font-size:13px">
                        {move || {
                            if let Some(id) = ctx.active_mods_instance.get() {
                                format!(
                                    "{}: {id}",
                                    ctx.tr("Моды и ресурс-паки добавятся в сборку", "Mods & packs will be added to")
                                )
                            } else {
                                ctx.tr(
                                    ".mrpack/.zip импортируется как сборка · .jar пойдёт в последнюю активную сборку",
                                    ".mrpack/.zip imports as instance · .jar goes into the last active instance",
                                )
                                .to_string()
                            }
                        }}
                    </span>
                </div>
            </div>
        })}
    }
}

fn main() {
    mount_to_body(App);
}
