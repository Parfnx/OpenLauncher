use crate::ipc;
use crate::state::{AppCtx, MainTab};
use crate::types::{LauncherConfig, OfflineAccount};
use leptos::prelude::*;
use serde::Serialize;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn HomeView() -> impl IntoView {
    let ctx = expect_context::<AppCtx>();
    let (new_nick, set_new_nick) = signal(String::new());
    let (adding, set_adding) = signal(false);

    let on_add_account = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let name = new_nick.get().trim().to_string();
        if name.is_empty() {
            return;
        }
        set_adding.set(true);
        #[derive(Serialize)]
        struct Args {
            name: String,
        }
        spawn_local(async move {
            match ipc::invoke::<_, Vec<OfflineAccount>>("add_account", &Args { name: name.clone() }).await {
                Ok(list) => {
                    ctx.config.update(|c| {
                        c.accounts = list;
                        c.active_account = Some(name.clone());
                    });
                    set_new_nick.set(String::new());
                    ipc::mascot_set_active(&name);
                    ctx.show_ok("Offline-аккаунт добавлен — проверяем скин…");
                    ctx.summon_mascot(name, 2000);
                }
                Err(e) => ctx.show_err(e),
            }
            set_adding.set(false);
        });
    };

    let on_kill = move |_| {
        spawn_local(async move {
            if let Err(e) = ipc::invoke_empty::<()>("kill_game").await {
                ctx.show_err(e);
            }
        });
    };

    view! {
        <div class="stack-lg">
            <div class="hero-grid">
                <section class="glass panel-lg hero-card interactive">
                    <img class="hero-watermark" src="./logo.png" alt="" aria-hidden="true" />
                    <div class="stack" style="position:relative;z-index:1">
                        <span class="label">"MINECRAFT LAUNCHER · WINDOWS"</span>
                        <h1 class="hero-title">"OPENLAUNCHER"</h1>
                        <p class="prose" style="max-width:52ch">
                            {move || ctx.tr(
                                "Open-Source лаунчер: Что хочешь - то и добавляй!",
                                "Open-Source launcher: Add whatever you want!"
                            )}
                        </p>
                    </div>
                    <div class="row" style="position:relative;z-index:1">
                        {move || {
                            let instances = ctx.instances.get();
                            let last_id = ctx.config.get().last_instance_id;
                            let target = last_id
                                .and_then(|id| instances.iter().find(|i| i.id == id).cloned())
                                .or_else(|| instances.first().cloned());
                            let is_running = ctx.game_status.get().running;
                            if is_running {
                                view! {
                                    <button class="glass btn danger lg" type="button" on:click=on_kill>
                                        "Остановить игру"
                                    </button>
                                }.into_any()
                            } else if let Some(inst) = target {
                                let id = inst.id.clone();
                                let label = format!("{} {}", ctx.tr("Запустить", "Launch"), inst.name);
                                view! {
                                    <button
                                        class="glass btn primary lg"
                                        type="button"
                                        on:click=move |_| ctx.trigger_launch(id.clone())
                                    >
                                        {label}
                                    </button>
                                }.into_any()
                            } else {
                                view! {
                                    <button
                                        class="glass btn primary lg"
                                        type="button"
                                        on:click=move |_| ctx.tab.set(MainTab::Versions)
                                    >
                                        "Создать первую сборку"
                                    </button>
                                }.into_any()
                            }
                        }}
                                    <button
                                        class="glass btn lg"
                                        type="button"
                                        on:click=move |_| ctx.tab.set(MainTab::Versions)
                                    >
                                        {move || ctx.tr("К сборкам", "Versions")}
                                    </button>
                    </div>
                </section>

                <section class="glass panel-lg stack interactive">
                    <div class="row-between">
                        <div>
                            <div class="label">{move || ctx.tr("ПРОФИЛИ", "PROFILES")}</div>
                            <h3 style="font-size:21px;margin-top:3px">{move || ctx.tr("Offline-аккаунты", "Offline accounts")}</h3>
                        </div>
                        <span class="chip">
                            {move || format!("{} / {}", ctx.config.get().accounts.len(), ctx.max_accounts.get())}
                        </span>
                    </div>

                    <div class="stack" style="max-height:195px;overflow-y:auto">
                        {move || {
                            let cfg = ctx.config.get();
                            if cfg.accounts.is_empty() {
                                return view! {
                                    <div class="muted">"Добавь никнейм (от 3 до 16 символов, латиница/цифры/_)."</div>
                                }.into_any();
                            }
                            let active = cfg.active_account.clone().unwrap_or_default();
                            cfg.accounts.into_iter().map(|acct| {
                                let is_active = acct.name.eq_ignore_ascii_case(&active);
                                let name_sel = acct.name.clone();
                                let name_del = acct.name.clone();
                                view! {
                                    <div class=move || if is_active { "acct-row active" } else { "acct-row" }>
                                        <div style="min-width:0">
                                            <div class="row" style="gap:8px">
                                                <strong>{acct.name.clone()}</strong>
                                                {is_active.then(|| view! { <span class="chip ok">"Активен"</span> })}
                                            </div>
                                            <div class="mono" style="font-size:11px;color:var(--ol-muted)">{acct.uuid}</div>
                                        </div>
                                        <div class="row" style="gap:6px;flex-wrap:nowrap">
                                            {(!is_active).then(|| view! {
                                                <button
                                                    class="glass btn sm"
                                                    type="button"
                                                    on:click=move |_| {
                                                        #[derive(Serialize)]
                                                        struct Args { name: String }
                                                        let n = name_sel.clone();
                                                        spawn_local(async move {
                                                            match ipc::invoke::<_, LauncherConfig>("set_active_account", &Args { name: n.clone() }).await {
                                                                Ok(c) => {
                                                                    ctx.config.set(c);
                                                                    ipc::mascot_set_active(&n);
                                                                }
                                                                Err(e) => ctx.show_err(e),
                                                            }
                                                        });
                                                    }
                                                >
                                                    "Выбрать"
                                                </button>
                                            })}
                                            <button
                                                class="glass btn sm danger"
                                                type="button"
                                                on:click=move |_| {
                                                    #[derive(Serialize)]
                                                    struct Args { name: String }
                                                    let n = name_del.clone();
                                                    spawn_local(async move {
                                                        match ipc::invoke::<_, LauncherConfig>("remove_account", &Args { name: n.clone() }).await {
                                                            Ok(c) => {
                                                                ipc::mascot_remove(&n);
                                                                if let Some(ref act) = c.active_account {
                                                                    ipc::mascot_set_active(act);
                                                                }
                                                                ctx.config.set(c);
                                                            }
                                                            Err(e) => ctx.show_err(e),
                                                        }
                                                    });
                                                }
                                            >
                                                "×"
                                            </button>
                                        </div>
                                    </div>
                                }
                            }).collect_view().into_any()
                        }}
                    </div>

                    <form class="row" on:submit=on_add_account style="margin-top:auto">
                        <input
                            class="input grow"
                            type="text"
                            maxlength="16"
                            placeholder=move || ctx.tr("Никнейм (до 5 аккаунтов)", "Nickname (up to 5)")
                            prop:value=move || new_nick.get()
                            on:input=move |ev| set_new_nick.set(event_target_value(&ev))
                        />
                        <button
                            class="glass btn primary"
                            type="submit"
                            disabled=move || adding.get() || (ctx.config.get().accounts.len() >= ctx.max_accounts.get())
                        >
                            {move || ctx.tr("Добавить", "Add")}
                        </button>
                    </form>
                </section>
            </div>

            <div class="grid-3">
                <div class="glass panel interactive">
                    <div class="label">{move || ctx.tr("СБОРКИ", "INSTANCES")}</div>
                    <div class="matrix-ver" style="margin-top:6px">{move || ctx.instances.get().len()}</div>
                    <div class="muted" style="margin-top:4px">{move || ctx.tr("Изолированные папки mods, logs, saves", "Isolated mods, logs, saves folders")}</div>
                </div>
                <div class="glass panel interactive">
                    <div class="label">"JAVA"</div>
                    <div class="matrix-ver" style="margin-top:6px">{move || ctx.java_report.get().runtimes.len()}</div>
                    <div class="muted" style="margin-top:4px">
                        {move || {
                            let rep = ctx.java_report.get();
                            if rep.installed_majors.is_empty() {
                                ctx.tr("Нажми Settings для автопоиска", "Open Settings to auto-scan").to_string()
                            } else {
                                format!("{}: {}", ctx.tr("Версии", "Versions"), rep.installed_majors.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(", "))
                            }
                        }}
                    </div>
                </div>
                <div class="glass panel interactive">
                    <div class="label">{move || ctx.tr("ДОСТУПНО MC", "SUPPORTED MC")}</div>
                    <div class="matrix-ver" style="margin-top:6px">{move || ctx.java_report.get().launchable_releases.len()}</div>
                    <div class="muted" style="margin-top:4px">{move || ctx.tr("Релизов под твой набор Java", "Releases covered by your Java set")}</div>
                </div>
            </div>
        </div>
    }
}
