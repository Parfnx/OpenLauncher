use crate::ipc;
use crate::state::AppCtx;
use crate::types::{ExportSummary, InstanceConfig, OpenOptimizeProfileSource};

fn has_bundled_openoptimize(loader: &str, mc_version: &str) -> bool {
    (loader.eq_ignore_ascii_case("fabric")
        && matches!(
            mc_version,
            "1.21.1" | "1.21.4" | "1.21.8" | "1.21.10" | "1.21.11" | "26.1.2" | "26.2" | "26.3"
        ))
        || (loader.eq_ignore_ascii_case("neoforge") && mc_version == "1.21.1")
}
use crate::views::mods_view::ModsView;
use leptos::prelude::*;
use serde::Serialize;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn VersionsView() -> impl IntoView {
    let ctx = expect_context::<AppCtx>();
    let (show_create, set_show_create) = signal(false);
    let (edit_target, set_edit_target) = signal(Option::<InstanceConfig>::None);
    let (export_target, set_export_target) = signal(Option::<InstanceConfig>::None);
    let (exp_configs, set_exp_configs) = signal(true);
    let (exp_saves, set_exp_saves) = signal(false);
    let (exp_busy, set_exp_busy) = signal(false);
    let (exp_result, set_exp_result) = signal(Option::<ExportSummary>::None);
    let (importing, set_importing) = signal(false);

    let (new_name, set_new_name) = signal(String::new());
    let (new_mc, set_new_mc) = signal(String::new());
    let (new_loader, set_new_loader) = signal("vanilla".to_string());
    let (new_loader_ver, set_new_loader_ver) = signal(String::new());
    let (loader_vers, set_loader_vers) = signal(Vec::<String>::new());
    let (creating, set_creating) = signal(false);

    // Edit override modal fields
    let (edit_name, set_edit_name) = signal(String::new());
    let (edit_java, set_edit_java) = signal(String::new());
    let (edit_ram, set_edit_ram) = signal(String::new());
    let (opt_sources, set_opt_sources) = signal(Vec::<OpenOptimizeProfileSource>::new());
    let (opt_selected_src, set_opt_selected_src) = signal(String::new());
    let (opt_applying, set_opt_applying) = signal(false);

    let fetch_loaders = move |loader: String, mc: String| {
        if loader == "vanilla" || mc.is_empty() {
            set_loader_vers.set(Vec::new());
            set_new_loader_ver.set(String::new());
            return;
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            loader: String,
            mc_version: String,
        }
        spawn_local(async move {
            match ipc::invoke::<_, Vec<String>>("get_loader_versions", &Args { loader, mc_version: mc }).await {
                Ok(list) => {
                    if let Some(first) = list.first().cloned() {
                        set_new_loader_ver.set(first);
                    }
                    set_loader_vers.set(list);
                }
                Err(_) => set_loader_vers.set(Vec::new()),
            }
        });
    };

    let on_import_pack = move |_| {
        set_importing.set(true);
        spawn_local(async move {
            match ipc::invoke_empty::<Option<String>>("pick_import_pack").await {
                Ok(Some(file_path)) => {
                    ctx.show_ok("Импорт сборки...");
                    #[derive(Serialize)]
                    #[serde(rename_all = "camelCase")]
                    struct Args {
                        file_path: String,
                    }
                    match ipc::invoke::<_, InstanceConfig>("import_pack", &Args { file_path }).await {
                        Ok(inst) => {
                            ctx.refresh_instances();
                            ctx.show_ok(format!("Сборка «{}» импортирована", inst.name));
                        }
                        Err(e) => ctx.show_err(e),
                    }
                }
                Ok(None) => {}
                Err(e) => ctx.show_err(e),
            }
            set_importing.set(false);
        });
    };

    let open_create = move |_| {
        if new_mc.get().is_empty() {
            if let Some(first) = ctx.mc_versions.get().first().cloned() {
                set_new_mc.set(first);
            }
        }
        set_show_create.set(true);
    };

    let on_create = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let name = new_name.get().trim().to_string();
        let mc = new_mc.get();
        let loader = new_loader.get();
        let lver = new_loader_ver.get();
        if name.is_empty() || mc.is_empty() {
            ctx.show_err("Укажи название и версию Minecraft");
            return;
        }
        set_creating.set(true);
        #[derive(Serialize)]
        struct Req {
            name: String,
            mc_version: String,
            loader: String,
            loader_version: Option<String>,
        }
        #[derive(Serialize)]
        struct Wrap {
            req: Req,
        }
        spawn_local(async move {
            match ipc::invoke::<_, InstanceConfig>(
                "create_new_instance",
                &Wrap {
                    req: Req {
                        name,
                        mc_version: mc,
                        loader,
                        loader_version: (!lver.is_empty()).then_some(lver),
                    },
                },
            )
            .await
            {
                Ok(inst) => {
                    ctx.refresh_instances();
                    set_new_name.set(String::new());
                    set_show_create.set(false);
                    ctx.show_ok(format!("Сборка «{}» создана", inst.name));
                }
                Err(e) => ctx.show_err(e),
            }
            set_creating.set(false);
        });
    };

    let on_save_edit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let Some(orig) = edit_target.get() else { return };
        #[derive(Serialize)]
        struct Req {
            id: String,
            name: String,
            java_override: Option<String>,
            max_ram_mb_override: Option<u32>,
        }
        #[derive(Serialize)]
        struct Wrap {
            req: Req,
        }
        let j_ov = edit_java.get().trim().to_string();
        let r_ov = edit_ram.get().trim().parse::<u32>().ok();
        spawn_local(async move {
            match ipc::invoke::<_, InstanceConfig>(
                "update_instance",
                &Wrap {
                    req: Req {
                        id: orig.id,
                        name: edit_name.get(),
                        java_override: (!j_ov.is_empty()).then_some(j_ov),
                        max_ram_mb_override: r_ov,
                    },
                },
            )
            .await
            {
                Ok(_) => {
                    ctx.refresh_instances();
                    set_edit_target.set(None);
                    ctx.show_ok("Параметры сборки сохранены");
                }
                Err(e) => ctx.show_err(e),
            }
        });
    };

    view! {
        {move || {
            if let Some(inst_id) = ctx.active_mods_instance.get() {
                return view! { <ModsView instance_id=inst_id /> }.into_any();
            }

            view! {
                <div class="stack-lg">
                    <div class="section-head">
                        <div class="section-title">
                            <span class="glass num-badge">"02"</span>
                            <div>
                                <div class="label">"ИЗОЛИРОВАННЫЕ СБОРКИ"</div>
                                <h2>"Versions"</h2>
                            </div>
                        </div>
                        <div class="row">
                            <button
                                class="glass btn"
                                type="button"
                                disabled=move || importing.get()
                                on:click=on_import_pack
                            >
                                {move || if importing.get() { ctx.tr("Импорт…", "Importing…") } else { ctx.tr("Импорт .mrpack/.zip", "Import .mrpack/.zip") }}
                            </button>
                            <button class="glass btn primary" type="button" on:click=open_create>
                                {move || ctx.tr("+ Создать сборку", "+ New instance")}
                            </button>
                        </div>
                    </div>

                    <div class="list">
                        {move || {
                            let list = ctx.instances.get();
                            if list.is_empty() {
                                return view! {
                                    <div class="glass panel-lg stack" style="align-items:flex-start">
                                        <strong style="font-size:18px">"Пока нет ни одной сборки"</strong>
                                        <p class="muted">{move || ctx.tr(
                                            "Создай Vanilla, Fabric, Forge или NeoForge профиль — моды, логи и миры будут в отдельной папке, а ассеты и библиотеки общими.",
                                            "Create a Vanilla, Fabric, Forge, or NeoForge instance — mods, logs, and worlds stay isolated while assets and libraries are shared."
                                        )}</p>
                                        <button class="glass btn primary" type="button" on:click=open_create>
                                            "Создать сборку"
                                        </button>
                                    </div>
                                }.into_any();
                            }

                            list.into_iter().map(|inst| {
                                let id_mods = inst.id.clone();
                                let id_launch = inst.id.clone();
                                let id_dir = inst.id.clone();
                                let id_logs = inst.id.clone();
                                let id_del = inst.id.clone();
                                let inst_edit = inst.clone();
                                let inst_exp = inst.clone();
                                let loader_label = match inst.loader_version.as_deref() {
                                    Some(lv) if !lv.is_empty() => format!("{} {}", inst.loader.to_uppercase(), lv),
                                    _ => inst.loader.to_uppercase(),
                                };
                                view! {
                                    <div class="glass version-row interactive">
                                        <div class="version-meta">
                                            <div class="row" style="gap:8px">
                                                <span class="version-title">{inst.name.clone()}</span>
                                                <span class="chip">{inst.mc_version.clone()}</span>
                                                <span class="chip ok">{loader_label}</span>
                                                {has_bundled_openoptimize(&inst.loader, &inst.mc_version).then(|| view! {
                                                    <span class="chip ok">"OpenOptimize встроен"</span>
                                                })}
                                                {inst.java_override.as_ref().map(|_| view! {
                                                    <span class="chip warn">"Custom Java"</span>
                                                })}
                                            </div>
                                            <div class="muted" style="font-size:12px">
                                                {format!("instances/{}/", inst.id)}
                                            </div>
                                        </div>
                                        <div class="version-actions">
                                            <button
                                                class="glass btn"
                                                type="button"
                                                on:click=move |_| ctx.active_mods_instance.set(Some(id_mods.clone()))
                                            >
                                                "Mods"
                                            </button>
                                            <button
                                                class="glass btn primary"
                                                type="button"
                                                on:click=move |_| ctx.trigger_launch(id_launch.clone())
                                            >
                                                "Launch"
                                            </button>
                                            <button
                                                class="glass btn sm ghost"
                                                type="button"
                                                title=move || ctx.tr("Открыть папку сборки", "Open instance folder")
                                                on:click=move |_| ctx.open_instance_dir(id_dir.clone(), None)
                                            >
                                                {move || ctx.tr("Папка", "Folder")}
                                            </button>
                                            <button
                                                class="glass btn sm ghost"
                                                type="button"
                                                title=move || ctx.tr("Открыть логи", "Open logs")
                                                on:click=move |_| ctx.open_instance_dir(id_logs.clone(), Some("logs"))
                                            >
                                                {move || ctx.tr("Логи", "Logs")}
                                            </button>
                                            <button
                                                class="glass btn sm ghost"
                                                type="button"
                                                title=move || ctx.tr("Экспорт сборки в .mrpack", "Export instance as .mrpack")
                                                on:click=move |_| {
                                                    set_exp_result.set(None);
                                                    set_export_target.set(Some(inst_exp.clone()));
                                                }
                                            >
                                                {move || ctx.tr("Экспорт", "Export")}
                                            </button>
                                            <button
                                                class="glass btn sm ghost"
                                                type="button"
                                                title="Java и RAM для сборки"
                                                on:click=move |_| {
                                                    let cur_id = inst_edit.id.clone();
                                                    set_edit_name.set(inst_edit.name.clone());
                                                    set_edit_java.set(inst_edit.java_override.clone().unwrap_or_default());
                                                    set_edit_ram.set(inst_edit.max_ram_mb_override.map(|v| v.to_string()).unwrap_or_default());
                                                    set_opt_sources.set(Vec::new());
                                                    set_opt_selected_src.set(String::new());
                                                    set_edit_target.set(Some(inst_edit.clone()));
                                                    #[derive(Serialize)]
                                                    #[serde(rename_all = "camelCase")]
                                                    struct SrcArgs { exclude_instance_id: Option<String> }
                                                    spawn_local(async move {
                                                        if let Ok(list) = ipc::invoke::<_, Vec<OpenOptimizeProfileSource>>(
                                                            "get_openoptimize_sources",
                                                            &SrcArgs { exclude_instance_id: Some(cur_id) },
                                                        ).await {
                                                            if let Some(first) = list.first() {
                                                                set_opt_selected_src.set(first.id.clone());
                                                            }
                                                            set_opt_sources.set(list);
                                                        }
                                                    });
                                                }
                                            >
                                                "⚙"
                                            </button>
                                            <button
                                                class="glass btn sm ghost danger"
                                                type="button"
                                                title="Удалить сборку"
                                                on:click=move |_| {
                                                    #[derive(Serialize)]
                                                    struct Args { id: String }
                                                    let del = id_del.clone();
                                                    spawn_local(async move {
                                                        match ipc::invoke::<_, ()>("remove_instance", &Args { id: del }).await {
                                                            Ok(_) => {
                                                                ctx.refresh_instances();
                                                                ctx.show_ok("Сборка удалена");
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
                </div>
            }.into_any()
        }}

        // Create instance modal
        {move || show_create.get().then(|| view! {
            <div class="modal-backdrop" on:click=move |_| set_show_create.set(false)>
                <form
                    class="glass modal-card"
                    on:click=move |ev| ev.stop_propagation()
                    on:submit=on_create
                >
                    <div class="row-between">
                        <h3>"Новая сборка"</h3>
                        <button class="glass btn sm" type="button" on:click=move |_| set_show_create.set(false)>"Закрыть"</button>
                    </div>
                    <div class="field">
                        <label class="label">"Название"</label>
                        <input
                            class="input"
                            type="text"
                            placeholder="Например: Create 1.20.1"
                            prop:value=move || new_name.get()
                            on:input=move |ev| set_new_name.set(event_target_value(&ev))
                        />
                    </div>
                    <div class="grid-2">
                        <div class="field">
                            <label class="label">"Версия Minecraft"</label>
                            <select
                                class="select"
                                prop:value=move || new_mc.get()
                                on:change=move |ev| {
                                    let v = event_target_value(&ev);
                                    set_new_mc.set(v.clone());
                                    fetch_loaders(new_loader.get(), v);
                                }
                            >
                                {move || ctx.mc_versions.get().into_iter().map(|v| {
                                    let val = v.clone();
                                    view! { <option value=val>{v}</option> }
                                }).collect_view()}
                            </select>
                        </div>
                        <div class="field">
                            <label class="label">"Загрузчик"</label>
                            <select
                                class="select"
                                prop:value=move || new_loader.get()
                                on:change=move |ev| {
                                    let l = event_target_value(&ev);
                                    set_new_loader.set(l.clone());
                                    fetch_loaders(l, new_mc.get());
                                }
                            >
                                <option value="vanilla">"Vanilla"</option>
                                <option value="fabric">"Fabric"</option>
                                <option value="forge">"Forge"</option>
                                <option value="neoforge">"NeoForge"</option>
                            </select>
                        </div>
                    </div>
                    {move || (new_loader.get() != "vanilla").then(|| view! {
                        <div class="field">
                            <label class="label">"Версия загрузчика"</label>
                            <select
                                class="select"
                                prop:value=move || new_loader_ver.get()
                                on:change=move |ev| set_new_loader_ver.set(event_target_value(&ev))
                            >
                                {move || {
                                    let l = loader_vers.get();
                                    if l.is_empty() {
                                        vec![view! { <option value="">"Автовыбор последней"</option> }.into_any()]
                                    } else {
                                        l.into_iter().map(|v| {
                                            let val = v.clone();
                                            view! { <option value=val>{v}</option> }.into_any()
                                        }).collect()
                                    }
                                }}
                            </select>
                        </div>
                    })}
                    <div class="row-between">
                        <span class="muted">"Файлы будут в instances/<slug>/"</span>
                        <button class="glass btn primary" type="submit" disabled=move || creating.get()>
                            {move || if creating.get() { "Создание…" } else { "Создать" }}
                        </button>
                    </div>
                </form>
            </div>
        })}

        // Per-instance override modal
        {move || edit_target.get().map(|inst| view! {
            <div class="modal-backdrop" on:click=move |_| set_edit_target.set(None)>
                <form
                    class="glass modal-card"
                    on:click=move |ev| ev.stop_propagation()
                    on:submit=on_save_edit
                >
                    <div class="row-between">
                        <h3>{format!("Настройки сборки: {}", inst.name)}</h3>
                        <button class="glass btn sm" type="button" on:click=move |_| set_edit_target.set(None)>"Закрыть"</button>
                    </div>
                    <div class="field">
                        <label class="label">"Название"</label>
                        <input
                            class="input"
                            type="text"
                            prop:value=move || edit_name.get()
                            on:input=move |ev| set_edit_name.set(event_target_value(&ev))
                        />
                    </div>
                    <div class="field">
                        <label class="label">"Java Override (оставь пустым для автоподбора)"</label>
                        <select
                            class="select"
                            prop:value=move || edit_java.get()
                            on:change=move |ev| set_edit_java.set(event_target_value(&ev))
                        >
                            <option value="">"Автоподбор по версии Minecraft"</option>
                            {move || ctx.java_report.get().runtimes.into_iter().map(|r| {
                                let lbl = format!("Java {} ({}, {}) — {}", r.major, r.vendor, r.version_str, r.path);
                                view! { <option value=r.path>{lbl}</option> }
                            }).collect_view()}
                        </select>
                    </div>
                    <div class="field">
                        <label class="label">{move || ctx.tr("Макс. RAM (МБ, пусто = из Settings)", "Max RAM (MB, empty = global Settings)")}</label>
                        <input
                            class="input"
                            type="number"
                            min="512"
                            step="256"
                            placeholder="Например: 6144"
                            prop:value=move || edit_ram.get()
                            on:input=move |ev| set_edit_ram.set(event_target_value(&ev))
                        />
                    </div>
                    {has_bundled_openoptimize(&inst.loader, &inst.mc_version).then(|| {
                        let target_id_opt = inst.id.clone();
                        view! {
                            <div class="deps-panel">
                                <div class="label">{move || ctx.tr("НАСТРОЙКИ OPENOPTIMIZE (ZAKOOPT.JSON)", "OPENOPTIMIZE SETTINGS (ZAKOOPT.JSON)")}</div>
                                {move || {
                                    let sources = opt_sources.get();
                                    if sources.is_empty() {
                                        return view! {
                                            <div class="muted" style="font-size:12px">
                                                {move || ctx.tr(
                                                    "Пока нет сохранённых настроек. Пройди подбор в любой сборке внутри Minecraft — они сохранятся автоматически и появятся здесь.",
                                                    "No saved OpenOptimize profiles yet. Complete calibration inside any Fabric build and it will appear here automatically."
                                                )}
                                            </div>
                                        }.into_any();
                                    }
                                    let tid = target_id_opt.clone();
                                    view! {
                                        <div class="row">
                                            <select
                                                class="select grow"
                                                prop:value=move || opt_selected_src.get()
                                                on:change=move |ev| set_opt_selected_src.set(event_target_value(&ev))
                                            >
                                                {sources.into_iter().map(|s| {
                                                    let lbl = s.label.clone();
                                                    view! { <option value=s.id>{lbl}</option> }
                                                }).collect_view()}
                                            </select>
                                            <button
                                                class="glass btn"
                                                type="button"
                                                disabled=move || opt_applying.get()
                                                on:click=move |_| {
                                                    let sid = opt_selected_src.get();
                                                    if sid.is_empty() { return; }
                                                    let t = tid.clone();
                                                    set_opt_applying.set(true);
                                                    #[derive(Serialize)]
                                                    #[serde(rename_all = "camelCase")]
                                                    struct ImpArgs {
                                                        source_id: String,
                                                        target_instance_id: String,
                                                    }
                                                    spawn_local(async move {
                                                        match ipc::invoke::<_, ()>(
                                                            "apply_openoptimize_profile",
                                                            &ImpArgs { source_id: sid, target_instance_id: t },
                                                        ).await {
                                                            Ok(_) => ctx.show_ok(ctx.tr("Настройки OpenOptimize импортированы", "OpenOptimize settings imported")),
                                                            Err(e) => ctx.show_err(e),
                                                        }
                                                        set_opt_applying.set(false);
                                                    });
                                                }
                                            >
                                                {move || if opt_applying.get() { ctx.tr("Применение…", "Applying…") } else { ctx.tr("Импортировать", "Import") }}
                                            </button>
                                        </div>
                                    }.into_any()
                                }}
                            </div>
                        }
                    })}
                    <div class="row-between">
                        <span class="muted">{format!("MC {} · {}", inst.mc_version, inst.loader.to_uppercase())}</span>
                        <button class="glass btn primary" type="submit">{move || ctx.tr("Сохранить", "Save")}</button>
                    </div>
                </form>
            </div>
        })}

        // Export instance modal (.mrpack)
        {move || export_target.get().map(|inst| {
            let inst_id_exp = inst.id.clone();
            let inst_slug = inst.id.clone();
            view! {
                <div class="modal-backdrop" on:click=move |_| set_export_target.set(None)>
                    <div class="glass modal-card" on:click=move |ev| ev.stop_propagation()>
                        <div class="row-between">
                            <div>
                                <div class="label">"ЭКСПОРТ СБОРКИ (.MRPACK)"</div>
                                <h3>{format!("Экспорт — {}", inst.name)}</h3>
                            </div>
                            <button class="glass btn sm" type="button" on:click=move |_| set_export_target.set(None)>"Закрыть"</button>
                        </div>
                        <p class="prose">
                            "Создаёт стандартный архив Modrinth .mrpack (подходит для OpenLauncher, Modrinth App и Prism). Моды с Modrinth идут ссылками + SHA1/SHA512, локальные JAR — внутри overrides/."
                        </p>
                        <div class="stack" style="gap:10px">
                            <label class="dep-row" style="cursor:pointer">
                                <div>
                                    <strong>"Включить config/ и options.txt"</strong>
                                    <div class="muted" style="font-size:12px">"Сохранит конфиги модов и настройки графики/управления"</div>
                                </div>
                                <input
                                    type="checkbox"
                                    prop:checked=move || exp_configs.get()
                                    on:change=move |ev| set_exp_configs.set(event_target_checked(&ev))
                                />
                            </label>
                            <label class="dep-row" style="cursor:pointer">
                                <div>
                                    <strong>"Включить миры (saves/)"</strong>
                                    <div class="muted" style="font-size:12px">"Может сильно увеличить размер архива"</div>
                                </div>
                                <input
                                    type="checkbox"
                                    prop:checked=move || exp_saves.get()
                                    on:change=move |ev| set_exp_saves.set(event_target_checked(&ev))
                                />
                            </label>
                        </div>

                        {move || exp_result.get().map(|res| view! {
                            <div class="glass panel stack" style="gap:6px;padding:12px 14px">
                                <div class="label">"ГОТОВО"</div>
                                <div class="mono" style="word-break:break-all">{res.path}</div>
                                <div class="muted" style="font-size:12.5px">
                                    {format!(
                                        "Ссылок Modrinth: {} · Встроено файлов: {} · Размер: {:.2} МБ",
                                        res.modrinth_refs,
                                        res.embedded_files,
                                        res.total_bytes as f64 / (1024.0 * 1024.0)
                                    )}
                                </div>
                            </div>
                        })}

                        <div class="row-between">
                            <span class="muted">{format!("MC {} · {}", inst.mc_version, inst.loader.to_uppercase())}</span>
                            <button
                                class="glass btn primary"
                                type="button"
                                disabled=move || exp_busy.get()
                                on:click=move |_| {
                                    let default_name = inst_slug.clone();
                                    let iid = inst_id_exp.clone();
                                    let inc_cfg = exp_configs.get();
                                    let inc_saves = exp_saves.get();
                                    set_exp_busy.set(true);
                                    spawn_local(async move {
                                        #[derive(Serialize)]
                                        #[serde(rename_all = "camelCase")]
                                        struct PickArgs { default_name: String }
                                        match ipc::invoke::<_, Option<String>>("pick_save_mrpack", &PickArgs { default_name }).await {
                                            Ok(Some(dest_path)) => {
                                                #[derive(Serialize)]
                                                #[serde(rename_all = "camelCase")]
                                                struct ExpArgs {
                                                    instance_id: String,
                                                    dest_path: String,
                                                    include_configs: bool,
                                                    include_saves: bool,
                                                }
                                                match ipc::invoke::<_, ExportSummary>(
                                                    "export_instance",
                                                    &ExpArgs {
                                                        instance_id: iid,
                                                        dest_path,
                                                        include_configs: inc_cfg,
                                                        include_saves: inc_saves,
                                                    },
                                                )
                                                .await
                                                {
                                                    Ok(sum) => {
                                                        set_exp_result.set(Some(sum));
                                                        ctx.show_ok("Сборка экспортирована в .mrpack");
                                                    }
                                                    Err(e) => ctx.show_err(e),
                                                }
                                            }
                                            Ok(None) => {}
                                            Err(e) => ctx.show_err(e),
                                        }
                                        set_exp_busy.set(false);
                                    });
                                }
                            >
                                {move || if exp_busy.get() { "Экспорт…" } else { "Выбрать файл и экспортировать" }}
                            </button>
                        </div>
                    </div>
                </div>
            }
        })}
    }
}
