use crate::ipc;
use crate::state::AppCtx;
use crate::types::{JavaRuntime, JavaScanReport, JvmSettings, LauncherConfig, RpcSnapshot};
use leptos::prelude::*;
use serde::Serialize;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn SettingsView() -> impl IntoView {
    let ctx = expect_context::<AppCtx>();
    let cfg_now = ctx.config.get_untracked();

    let (data_root, set_data_root) = signal(cfg_now.data_root);
    let (min_ram, set_min_ram) = signal(cfg_now.jvm.min_ram_mb.to_string());
    let (max_ram, set_max_ram) = signal(cfg_now.jvm.max_ram_mb.to_string());
    let (extra_args, set_extra_args) = signal(cfg_now.jvm.extra_args);
    let (win_w, set_win_w) = signal(cfg_now.jvm.window_width.to_string());
    let (win_h, set_win_h) = signal(cfg_now.jvm.window_height.to_string());
    let (fullscreen, set_fullscreen) = signal(cfg_now.jvm.fullscreen);
    let (ambient_paused, set_ambient_paused) = signal(cfg_now.ambient_paused);
    let (close_to_tray, set_close_to_tray) = signal(cfg_now.close_to_tray);
    let (show_mascot, set_show_mascot) = signal(cfg_now.show_mascot);
    let (auto_opt, set_auto_opt) = signal(cfg_now.auto_apply_openoptimize);
    let (rpc_enabled, set_rpc_enabled) = signal(cfg_now.discord_rpc_enabled);
    let (rpc_app_id, set_rpc_app_id) = signal(cfg_now.discord_app_id);
    let (rpc_img_url, set_rpc_img_url) = signal(cfg_now.discord_rpc_image_url);
    let (rpc_status, set_rpc_status) = signal(RpcSnapshot::default());
    let (saved_flash, set_saved_flash) = signal(false);
    let (dl_busy_major, set_dl_busy_major) = signal(Option::<u32>::None);

    let refresh_rpc_status = move || {
        spawn_local(async move {
            if let Ok(s) = ipc::invoke_empty::<RpcSnapshot>("get_discord_rpc_status").await {
                set_rpc_status.set(s);
            }
        });
    };

    Effect::new(move |_| {
        refresh_rpc_status();
    });

    let on_save = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        #[derive(Serialize)]
        struct Req {
            data_root: String,
            jvm: JvmSettings,
            ambient_paused: bool,
            close_to_tray: bool,
            show_mascot: bool,
            lang: String,
            auto_apply_openoptimize: bool,
            discord_rpc_enabled: bool,
            discord_app_id: String,
            discord_rpc_image_url: String,
        }
        #[derive(Serialize)]
        struct Wrap {
            req: Req,
        }
        let req = Req {
            data_root: data_root.get(),
            jvm: JvmSettings {
                min_ram_mb: min_ram.get().parse().unwrap_or(1024),
                max_ram_mb: max_ram.get().parse().unwrap_or(4096),
                extra_args: extra_args.get(),
                window_width: win_w.get().parse().unwrap_or(1280),
                window_height: win_h.get().parse().unwrap_or(720),
                fullscreen: fullscreen.get(),
            },
            ambient_paused: ambient_paused.get(),
            close_to_tray: close_to_tray.get(),
            show_mascot: show_mascot.get(),
            lang: ctx.lang.get(),
            auto_apply_openoptimize: auto_opt.get(),
            discord_rpc_enabled: rpc_enabled.get(),
            discord_app_id: rpc_app_id.get(),
            discord_rpc_image_url: rpc_img_url.get(),
        };
        ipc::set_ambient_paused(ambient_paused.get());
        ipc::mascot_set_enabled(show_mascot.get());
        spawn_local(async move {
            match ipc::invoke::<_, LauncherConfig>("save_settings", &Wrap { req }).await {
                Ok(c) => {
                    ctx.config.set(c);
                    set_saved_flash.set(true);
                    ctx.show_ok("Настройки сохранены");
                    let promise = js_sys::Promise::new(&mut |resolve, _| {
                        if let Some(w) = web_sys::window() {
                            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 500);
                        }
                    });
                    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                    refresh_rpc_status();
                }
                Err(e) => ctx.show_err(e),
            }
        });
    };

    let pick_data_dir = move |_| {
        #[derive(Serialize)]
        struct Args {
            title: String,
        }
        spawn_local(async move {
            if let Ok(Some(path)) = ipc::invoke::<_, Option<String>>(
                "pick_folder",
                &Args {
                    title: "Папка хранения данных и сборок OpenLauncher".to_string(),
                },
            )
            .await
            {
                set_data_root.set(path);
            }
        });
    };

    let pick_java_exe = move |_| {
        spawn_local(async move {
            if let Ok(Some(path)) = ipc::invoke_empty::<Option<String>>("pick_java_file").await {
                #[derive(Serialize)]
                struct Args {
                    path: String,
                }
                match ipc::invoke::<_, JavaScanReport>("add_custom_java", &Args { path }).await {
                    Ok(rep) => {
                        ctx.java_report.set(rep);
                        ctx.show_ok("Java добавлена и проверена");
                    }
                    Err(e) => ctx.show_err(e),
                }
            }
        });
    };

    let pick_java_folder_deep = move |_| {
        #[derive(Serialize)]
        struct Args {
            title: String,
        }
        spawn_local(async move {
            if let Ok(Some(path)) = ipc::invoke::<_, Option<String>>(
                "pick_folder",
                &Args {
                    title: "Выбери папку для поиска установленных Java".to_string(),
                },
            )
            .await
            {
                #[derive(Serialize)]
                struct ScanArgs {
                    path: String,
                }
                ctx.show_ok("Сканирование папки...");
                match ipc::invoke::<_, JavaScanReport>("scan_java_folder", &ScanArgs { path }).await {
                    Ok(rep) => {
                        let cnt = rep.runtimes.len();
                        ctx.java_report.set(rep);
                        ctx.show_ok(format!("Скан завершён. Всего найдено Java: {cnt}"));
                    }
                    Err(e) => ctx.show_err(e),
                }
            }
        });
    };

    let download_java = move |major: u32| {
        #[derive(Serialize)]
        struct Args {
            major: u32,
        }
        set_dl_busy_major.set(Some(major));
        ctx.show_ok(format!("Загрузка Eclipse Temurin Java {major}..."));
        spawn_local(async move {
            match ipc::invoke::<_, JavaRuntime>("download_java", &Args { major }).await {
                Ok(rt) => {
                    ctx.show_ok(format!("Java {} установлена", rt.version_str));
                    ctx.run_java_scan();
                }
                Err(e) => ctx.show_err(e),
            }
            set_dl_busy_major.set(None);
        });
    };

    view! {
        <form class="stack-lg" on:submit=on_save>
            <div class="section-head">
                <div class="section-title">
                    <span class="glass num-badge">"03"</span>
                    <div>
                        <div class="label">{move || ctx.tr("СИСТЕМА И JAVA", "SYSTEM & JAVA")}</div>
                        <h2>"Settings"</h2>
                    </div>
                </div>
                <button
                    class=move || if saved_flash.get() { "glass btn primary success" } else { "glass btn primary" }
                    type="submit"
                >
                    {move || if saved_flash.get() { ctx.tr("Сохранено", "Saved") } else { ctx.tr("Сохранить настройки", "Save settings") }}
                </button>
            </div>

            // Java scanner & MC compatibility matrix
            <section class="glass panel-lg stack-lg">
                <div class="row-between">
                    <div>
                        <div class="label">{move || ctx.tr("АВТОПОИСК JAVA И СОВМЕСТИМОСТЬ", "JAVA DISCOVERY & COMPATIBILITY")}</div>
                        <h3 style="font-size:21px;margin-top:4px">{move || ctx.tr("Твои версии Java", "Installed Java runtimes")}</h3>
                    </div>
                    <div class="row">
                        <button class="glass btn sm primary" type="button" on:click=move |_| ctx.run_java_scan()>
                            {move || ctx.tr("Автоскан", "Auto-scan")}
                        </button>
                        <button class="glass btn sm" type="button" on:click=pick_java_folder_deep>
                            {move || ctx.tr("Выбрать папку…", "Select folder…")}
                        </button>
                        <button class="glass btn sm" type="button" on:click=pick_java_exe>
                            {move || ctx.tr("Выбрать javaw.exe…", "Select javaw.exe…")}
                        </button>
                    </div>
                </div>

                <div>
                    <div class="label" style="margin-bottom:8px">"Какие версии Minecraft ты можешь запустить"</div>
                    <div class="matrix-grid">
                        {move || ctx.java_report.get().buckets.into_iter().map(|b| {
                            let m = b.java_major;
                            view! {
                                <div class=if b.installed { "matrix-cell ready" } else { "matrix-cell" }>
                                    <div class="row-between">
                                        <span class="matrix-ver">{format!("JAVA {m}")}</span>
                                        <span class=if b.installed { "chip ok" } else { "chip bad" }>
                                            {if b.installed { "Доступно" } else { "Не найдена" }}
                                        </span>
                                    </div>
                                    <div style="font-size:13px;font-weight:600">{b.mc_range_label}</div>
                                    <div class="muted" style="font-size:12px">
                                        {if let Some(rt) = b.matched_runtime {
                                            format!("{rt} · релизов: {}", b.total_versions)
                                        } else {
                                            format!("Нужна Java {m} · релизов: {}", b.total_versions)
                                        }}
                                    </div>
                                    {(!b.installed).then(|| view! {
                                        <button
                                            class="glass btn sm primary"
                                            type="button"
                                            disabled=move || dl_busy_major.get().is_some()
                                            on:click=move |_| download_java(m)
                                        >
                                            {move || if dl_busy_major.get() == Some(m) {
                                                "Загрузка…".to_string()
                                            } else {
                                                format!("Скачать Java {m}")
                                            }}
                                        </button>
                                    })}
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>

                <div class="stack">
                    <div class="label">
                        {move || format!("Обнаруженные установки ({})", ctx.java_report.get().runtimes.len())}
                    </div>
                    {move || {
                        let list = ctx.java_report.get().runtimes;
                        if list.is_empty() {
                            return view! {
                                <div class="muted">"Пока ничего не найдено — нажми «Автоскан» или укажи папку с Java."</div>
                            }.into_any();
                        }
                        list.into_iter().map(|rt| {
                            view! {
                                <div class="dep-row">
                                    <div style="min-width:0">
                                        <div class="row" style="gap:8px">
                                            <strong>{format!("Java {} ({})", rt.major, rt.version_str)}</strong>
                                            <span class="chip">{rt.vendor}</span>
                                            <span class="chip">{if rt.is_64bit { "64-bit" } else { "32-bit" }}</span>
                                            <span class="chip">{if rt.is_jdk { "JDK" } else { "JRE" }}</span>
                                            <span class="chip">{rt.source}</span>
                                        </div>
                                        <div class="mono" style="font-size:11px;color:var(--ol-muted);margin-top:3px">{rt.path}</div>
                                    </div>
                                </div>
                            }
                        }).collect_view().into_any()
                    }}
                </div>
            </section>

            // Storage & Tray behavior
            <section class="glass panel-lg stack">
                <div class="label">{move || ctx.tr("ХРАНИЛИЩЕ И ОКНО", "STORAGE & WINDOW")}</div>
                <div class="field">
                    <label class="label">{move || ctx.tr("Корневая папка данных (shared/ и instances/)", "Data root folder (shared/ & instances/)")}</label>
                    <div class="row">
                        <input
                            class="input grow"
                            type="text"
                            prop:value=move || data_root.get()
                            on:input=move |ev| set_data_root.set(event_target_value(&ev))
                        />
                        <button class="glass btn" type="button" on:click=pick_data_dir>{move || ctx.tr("Обзор…", "Browse…")}</button>
                    </div>
                </div>
                <div class="row" style="gap:20px">
                    <label class="row" style="cursor:pointer;font-size:13.5px">
                        <input
                            type="checkbox"
                            prop:checked=move || close_to_tray.get()
                            on:change=move |ev| set_close_to_tray.set(event_target_checked(&ev))
                        />
                        {move || ctx.tr("Сворачивать в трей по нажатию на крестик", "Hide to tray on close")}
                    </label>
                    <label class="row" style="cursor:pointer;font-size:13.5px">
                        <input
                            type="checkbox"
                            prop:checked=move || ambient_paused.get()
                            on:change=move |ev| {
                                let v = event_target_checked(&ev);
                                set_ambient_paused.set(v);
                                ipc::set_ambient_paused(v);
                            }
                        />
                        {move || ctx.tr("Пауза анимации фона", "Pause background motion")}
                    </label>
                    <label class="row" style="cursor:pointer;font-size:13.5px">
                        <input
                            type="checkbox"
                            prop:checked=move || show_mascot.get()
                            on:change=move |ev| {
                                let v = event_target_checked(&ev);
                                set_show_mascot.set(v);
                                ipc::mascot_set_enabled(v);
                            }
                        />
                        {move || ctx.tr("Персонаж со скином в меню", "Show skin character in menu")}
                    </label>
                    <label class="row" style="cursor:pointer;font-size:13.5px">
                        <input
                            type="checkbox"
                            prop:checked=move || auto_opt.get()
                            on:change=move |ev| set_auto_opt.set(event_target_checked(&ev))
                        />
                        {move || ctx.tr("Автоперенос настроек OpenOptimize на новые сборки", "Auto-apply saved OpenOptimize profile to new builds")}
                    </label>
                </div>
            </section>

            // Discord Rich Presence
            <section class="glass panel-lg stack">
                <div class="row-between">
                    <div>
                        <div class="label">"DISCORD RICH PRESENCE"</div>
                        <div class="muted" style="font-size:12.5px;margin-top:3px">
                            {move || ctx.tr(
                                "Показывает статус и анимированную GIF в профиле Discord.",
                                "Shows your launcher/game status with an animated GIF in Discord."
                            )}
                        </div>
                    </div>
                    <div class="row" style="gap:8px">
                        {move || {
                            let s = rpc_status.get();
                            let (cls, txt) = match s.status.as_str() {
                                "connected" => ("chip ok", ctx.tr("Подключено", "Connected")),
                                "missing_app_id" => ("chip warn", ctx.tr("Нет App ID", "No App ID")),
                                "disabled" => ("chip", ctx.tr("Выкл", "Off")),
                                _ => ("chip bad", ctx.tr("Discord не найден", "Discord not found")),
                            };
                            view! { <span class=cls title=s.detail>{txt}</span> }
                        }}
                        <button
                            class="glass btn sm"
                            type="button"
                            on:click=move |_| refresh_rpc_status()
                        >
                            {move || ctx.tr("Статус", "Refresh")}
                        </button>
                    </div>
                </div>
                <label class="row" style="cursor:pointer;font-size:13.5px">
                    <input
                        type="checkbox"
                        prop:checked=move || rpc_enabled.get()
                        on:change=move |ev| set_rpc_enabled.set(event_target_checked(&ev))
                    />
                    {move || ctx.tr("Включить Discord Rich Presence", "Enable Discord Rich Presence")}
                </label>
                <div class="grid-2">
                    <div class="field">
                        <label class="label">{move || ctx.tr("Application ID (из Discord Developer Portal)", "Application ID (Discord Developer Portal)")}</label>
                        <input
                            class="input mono"
                            type="text"
                            placeholder="1234567890123456789"
                            prop:value=move || rpc_app_id.get()
                            on:input=move |ev| set_rpc_app_id.set(event_target_value(&ev))
                        />
                    </div>
                    <div class="field">
                        <label class="label">{move || ctx.tr("URL анимированной GIF (large_image)", "Animated GIF URL (large_image)")}</label>
                        <input
                            class="input mono"
                            type="text"
                            placeholder="https://raw.githubusercontent.com/.../openlauncher-spin.gif"
                            prop:value=move || rpc_img_url.get()
                            on:input=move |ev| set_rpc_img_url.set(event_target_value(&ev))
                        />
                    </div>
                </div>
                <div class="muted" style="font-size:12px">
                    {move || ctx.tr(
                        "Как подключить: discord.com/developers/applications → New Application («OpenLauncher») → скопируй Application ID → вставь выше и нажми «Сохранить настройки». По умолчанию уже подставлена крутящаяся GIF из репозитория.",
                        "Setup: discord.com/developers/applications → New Application (\"OpenLauncher\") → copy Application ID → paste above & click Save. The spinning repo GIF URL is pre-filled."
                    )}
                </div>
            </section>

            // JVM Defaults
            <section class="glass panel-lg stack">
                <div class="label">{move || ctx.tr("JVM ПО УМОЛЧАНИЮ", "DEFAULT JVM")}</div>
                <div class="grid-3">
                    <div class="field">
                        <label class="label">{move || ctx.tr("Мин. RAM (МБ)", "Min RAM (MB)")}</label>
                        <input
                            class="input"
                            type="number"
                            min="256"
                            step="256"
                            prop:value=move || min_ram.get()
                            on:input=move |ev| set_min_ram.set(event_target_value(&ev))
                        />
                    </div>
                    <div class="field">
                        <label class="label">{move || ctx.tr("Макс. RAM (МБ)", "Max RAM (MB)")}</label>
                        <input
                            class="input"
                            type="number"
                            min="512"
                            step="256"
                            prop:value=move || max_ram.get()
                            on:input=move |ev| set_max_ram.set(event_target_value(&ev))
                        />
                    </div>
                    <div class="field">
                        <label class="label">{move || ctx.tr("Окно (Ш × В)", "Window (W × H)")}</label>
                        <div class="row" style="flex-wrap:nowrap">
                            <input
                                class="input"
                                type="number"
                                prop:value=move || win_w.get()
                                on:input=move |ev| set_win_w.set(event_target_value(&ev))
                            />
                            <input
                                class="input"
                                type="number"
                                prop:value=move || win_h.get()
                                on:input=move |ev| set_win_h.set(event_target_value(&ev))
                            />
                        </div>
                    </div>
                </div>
                <div class="field">
                    <label class="label">{move || ctx.tr("Дополнительные аргументы JVM", "Extra JVM arguments")}</label>
                    <input
                        class="input mono"
                        type="text"
                        placeholder="-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions"
                        prop:value=move || extra_args.get()
                        on:input=move |ev| set_extra_args.set(event_target_value(&ev))
                    />
                </div>
                <label class="row" style="cursor:pointer;font-size:13.5px">
                    <input
                        type="checkbox"
                        prop:checked=move || fullscreen.get()
                        on:change=move |ev| set_fullscreen.set(event_target_checked(&ev))
                    />
                    {move || ctx.tr("Запускать в полноэкранном режиме", "Launch fullscreen")}
                </label>
            </section>

            // Reserved minimal slot for future dev support button (no cosmetics/IAP)
            <div class="row-between" style="padding:8px 4px;border-top:1px solid var(--ol-line)">
                <span class="muted">{move || ctx.tr("OpenLauncher v0.1.0 · без косметики и внутриигровых покупок", "OpenLauncher v0.1.0 · no cosmetics or in-app purchases")}</span>
                <span class="chip">{move || ctx.tr("Поддержка разработчика — скоро", "Support developer — soon")}</span>
            </div>
        </form>
    }
}
