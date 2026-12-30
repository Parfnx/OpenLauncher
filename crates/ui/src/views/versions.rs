use crate::ipc;
use crate::state::AppCtx;
use crate::types::{ExportSummary, InstanceConfig, OpenOptimizeProfileSource, VisualEntry};

fn has_bundled_openoptimize(loader: &str, mc_version: &str) -> bool {
    (loader.eq_ignore_ascii_case("fabric")
        && matches!(
            mc_version,
            "1.21.1" | "1.21.4" | "1.21.8" | "1.21.10" | "1.21.11" | "26.1.2" | "26.2" | "26.3"
        ))
        || (loader.eq_ignore_ascii_case("neoforge") && mc_version == "1.21.1")
}

fn visual_supports(entry: &VisualEntry, loader: &str, mc_version: &str) -> bool {
    let ldr = loader.trim().to_ascii_lowercase();
    if ldr == "vanilla" || mc_version.trim().is_empty() {
        return false;
    }
    entry
        .support
        .get(&ldr)
        .is_some_and(|list| list.iter().any(|v| v == mc_version.trim()))
}

fn filter_visuals(catalog: &[VisualEntry], loader: &str, mc_version: &str) -> Vec<VisualEntry> {
    let mut out: Vec<VisualEntry> = catalog
        .iter()
        .filter(|e| visual_supports(e, loader, mc_version))
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        let cat_ord = |c: &str| if c == "suite" { 0u8 } else { 1u8 };
        cat_ord(&a.category)
            .cmp(&cat_ord(&b.category))
            .then_with(|| b.downloads.cmp(&a.downloads))
    });
    out
}

fn format_downloads(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.0}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn visual_display_name(catalog: &[VisualEntry], id: &str) -> String {
    catalog
        .iter()
        .find(|e| e.id == id)
        .map(|e| e.name.clone())
        .unwrap_or_else(|| id.to_string())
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
    let (new_visual_id, set_new_visual_id) = signal(String::new());
    let (visual_filter, set_visual_filter) = signal("all".to_string());
    let (visuals_catalog, set_visuals_catalog) = signal(Vec::<VisualEntry>::new());
    let (creating, set_creating) = signal(false);

    // Edit override modal fields
    let (edit_name, set_edit_name) = signal(String::new());
    let (edit_java, set_edit_java) = signal(String::new());
    let (edit_ram, set_edit_ram) = signal(String::new());
    let (edit_visual_id, set_edit_visual_id) = signal(String::new());
    let (opt_sources, set_opt_sources) = signal(Vec::<OpenOptimizeProfileSource>::new());
    let (opt_selected_src, set_opt_selected_src) = signal(String::new());
    let (opt_applying, set_opt_applying) = signal(false);

    Effect::new(move |_| {
        spawn_local(async move {
            #[derive(Serialize)]
            struct Args {
                refresh: Option<bool>,
            }
            if let Ok(list) =
                ipc::invoke::<_, Vec<VisualEntry>>("get_visuals_catalog", &Args { refresh: None })
                    .await
            {
                set_visuals_catalog.set(list);
            }
        });
    });

    let load_visuals_if_empty = move || {
        if !visuals_catalog.get_untracked().is_empty() {
            return;
        }
        spawn_local(async move {
            #[derive(Serialize)]
            struct Args {
                refresh: Option<bool>,
            }
            if let Ok(list) =
                ipc::invoke::<_, Vec<VisualEntry>>("get_visuals_catalog", &Args { refresh: Some(false) })
                    .await
            {
                set_visuals_catalog.set(list);
            }
        });
    };

    let sync_visual_selection = move |loader: &str, mc: &str| {
        let cur = new_visual_id.get_untracked();
        if cur.is_empty() {
            return;
        }
        let cat = visuals_catalog.get_untracked();
        let still_ok = cat
            .iter()
            .find(|e| e.id == cur)
            .is_some_and(|e| visual_supports(e, loader, mc));
        if !still_ok {
            set_new_visual_id.set(String::new());
        }
    };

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
        set_visual_filter.set("all".to_string());
        load_visuals_if_empty();
        set_show_create.set(true);
    };

    let on_create = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let name = new_name.get().trim().to_string();
        let mc = new_mc.get();
        let loader = new_loader.get();
        let lver = new_loader_ver.get();
        let selected_visual = new_visual_id.get();
        if name.is_empty() || mc.is_empty() {
            ctx.show_err("Укажи название и версию Minecraft");
            return;
        }
        let visual_opt =
            (loader != "vanilla" && !selected_visual.trim().is_empty()).then_some(selected_visual);
        set_creating.set(true);
        #[derive(Serialize)]
        struct Req {
            name: String,
            mc_version: String,
            loader: String,
            loader_version: Option<String>,
            visual_id: Option<String>,
        }
        #[derive(Serialize)]
        struct Wrap {
            req: Req,
        }
        let vis_for_install = visual_opt.clone();
        spawn_local(async move {
            match ipc::invoke::<_, InstanceConfig>(
                "create_new_instance",
                &Wrap {
                    req: Req {
                        name,
                        mc_version: mc,
                        loader,
                        loader_version: (!lver.is_empty()).then_some(lver),
                        visual_id: visual_opt,
                    },
                },
            )
            .await
            {
                Ok(inst) => {
                    ctx.refresh_instances();
                    set_new_name.set(String::new());
                    set_new_visual_id.set(String::new());
                    set_show_create.set(false);
                    if let Some(vid) = vis_for_install {
                        let vname = visual_display_name(&visuals_catalog.get_untracked(), &vid);
                        ctx.show_ok(format!(
                            "Сборка «{}» создана — скачивание визуала {vname}…",
                            inst.name
                        ));
                        #[derive(Serialize)]
                        #[serde(rename_all = "camelCase")]
                        struct VisArgs {
                            instance_id: String,
                            visual_id: String,
                        }
                        match ipc::invoke::<_, Option<String>>(
                            "install_instance_visual",
                            &VisArgs {
                                instance_id: inst.id,
                                visual_id: vid,
                            },
                        )
                        .await
                        {
                            Ok(_) => ctx.show_ok(format!("Визуал {vname} установлен")),
                            Err(e) => ctx.show_err(format!(
                                "Сборка создана, но визуал не скачался (повторим при запуске): {e}"
                            )),
                        }
                    } else {
                        ctx.show_ok(format!("Сборка «{}» создана", inst.name));
                    }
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
            visual_id: Option<String>,
            update_visual: bool,
        }
        #[derive(Serialize)]
        struct Wrap {
            req: Req,
        }
        let j_ov = edit_java.get().trim().to_string();
        let r_ov = edit_ram.get().trim().parse::<u32>().ok();
        let prev_vid = orig.visual_id.clone().unwrap_or_default();
        let next_vid = edit_visual_id.get().trim().to_string();
        let is_vanilla = orig.loader.eq_ignore_ascii_case("vanilla");
        let visual_changed = !is_vanilla && prev_vid != next_vid;
        let inst_id_after = orig.id.clone();
        let next_vid_install = (visual_changed && !next_vid.is_empty()).then_some(next_vid.clone());
        spawn_local(async move {
            match ipc::invoke::<_, InstanceConfig>(
                "update_instance",
                &Wrap {
                    req: Req {
                        id: orig.id,
                        name: edit_name.get(),
                        java_override: (!j_ov.is_empty()).then_some(j_ov),
                        max_ram_mb_override: r_ov,
                        visual_id: (!next_vid.is_empty()).then_some(next_vid),
                        update_visual: visual_changed,
                    },
                },
            )
            .await
            {
                Ok(_) => {
                    ctx.refresh_instances();
                    set_edit_target.set(None);
                    if let Some(vid) = next_vid_install {
                        let vname = visual_display_name(&visuals_catalog.get_untracked(), &vid);
                        ctx.show_ok(format!("Сохранено — скачивание визуала {vname}…"));
                        #[derive(Serialize)]
                        #[serde(rename_all = "camelCase")]
                        struct VisArgs {
                            instance_id: String,
                            visual_id: String,
                        }
                        match ipc::invoke::<_, Option<String>>(
                            "install_instance_visual",
                            &VisArgs {
                                instance_id: inst_id_after,
                                visual_id: vid,
                            },
                        )
                        .await
                        {
                            Ok(_) => ctx.show_ok(format!("Визуал {vname} установлен")),
                            Err(e) => ctx.show_err(format!(
                                "Параметры сохранены, но визуал не скачался: {e}"
                            )),
                        }
                    } else {
                        ctx.show_ok("Параметры сборки сохранены");
                    }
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
                                                {inst.visual_id.clone().filter(|s| !s.trim().is_empty()).map(|vid| {
                                                    let vlbl = visual_display_name(&visuals_catalog.get(), &vid);
                                                    view! { <span class="chip ok">{format!("Visual: {vlbl}")}</span> }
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
                                                    set_edit_visual_id.set(inst_edit.visual_id.clone().unwrap_or_default());
                                                    load_visuals_if_empty();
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
                    class="glass modal-card wide"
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
                                    let l = new_loader.get();
                                    fetch_loaders(l.clone(), v.clone());
                                    sync_visual_selection(&l, &v);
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
                                    let v = new_mc.get();
                                    fetch_loaders(l.clone(), v.clone());
                                    sync_visual_selection(&l, &v);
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
                    <div class="visuals-section">
                        <div class="row-between">
                            <div class="row" style="gap:8px">
                                <span class="label">"VISUALS"</span>
                                {move || {
                                    let ldr = new_loader.get();
                                    let mc = new_mc.get();
                                    if ldr == "vanilla" {
                                        view! { <span class="chip mini">{ctx.tr("Только Fabric / Forge / NeoForge", "Fabric / Forge / NeoForge only")}</span> }.into_any()
                                    } else {
                                        let count = filter_visuals(&visuals_catalog.get(), &ldr, &mc).len();
                                        view! { <span class="chip mini ok">{format!("{count} доступно для {} {mc}", ldr.to_uppercase())}</span> }.into_any()
                                    }
                                }}
                            </div>
                            {move || (new_loader.get() != "vanilla").then(|| view! {
                                <div class="filter-pills">
                                    <button
                                        class=move || if visual_filter.get() == "all" { "glass btn sm primary" } else { "glass btn sm ghost" }
                                        type="button"
                                        on:click=move |_| set_visual_filter.set("all".to_string())
                                    >
                                        {move || ctx.tr("Все", "All")}
                                    </button>
                                    <button
                                        class=move || if visual_filter.get() == "suite" { "glass btn sm primary" } else { "glass btn sm ghost" }
                                        type="button"
                                        on:click=move |_| set_visual_filter.set("suite".to_string())
                                    >
                                        "PvP"
                                    </button>
                                    <button
                                        class=move || if visual_filter.get() == "fx" { "glass btn sm primary" } else { "glass btn sm ghost" }
                                        type="button"
                                        on:click=move |_| set_visual_filter.set("fx".to_string())
                                    >
                                        "FX / HUD"
                                    </button>
                                </div>
                            })}
                        </div>
                        {move || {
                            let ldr = new_loader.get();
                            let mc = new_mc.get();
                            if ldr == "vanilla" {
                                return view! {
                                    <div class="muted" style="font-size:12px">
                                        {move || ctx.tr(
                                            "Переключи загрузчик на Fabric, Forge или NeoForge — подберём бесплатные визуалы под выбранную версию. Файлы скачиваются с Modrinth и не занимают место в лаунчере.",
                                            "Switch loader to Fabric, Forge, or NeoForge to browse compatible visuals. Mods are downloaded on demand from Modrinth with zero launcher bloat."
                                        )}
                                    </div>
                                }.into_any();
                            }
                            let flt = visual_filter.get();
                            let items: Vec<VisualEntry> = filter_visuals(&visuals_catalog.get(), &ldr, &mc)
                                .into_iter()
                                .filter(|e| flt == "all" || e.category == flt)
                                .collect();
                            let cur_sel = new_visual_id.get();
                            view! {
                                <div class="visuals-grid">
                                    <button
                                        type="button"
                                        class=if cur_sel.is_empty() { "visual-card selected" } else { "visual-card" }
                                        on:click=move |_| set_new_visual_id.set(String::new())
                                    >
                                        <div class="visual-icon-fallback">"—"</div>
                                        <div class="visual-meta">
                                            <div class="visual-title">{move || ctx.tr("Без визуала", "No visual")}</div>
                                            <div class="visual-desc">{move || ctx.tr("Чистая сборка (только встроенный OpenOptimize при поддержке).", "Clean instance (bundled OpenOptimize only if supported).")}</div>
                                        </div>
                                    </button>
                                    {items.into_iter().map(|entry| {
                                        let eid = entry.id.clone();
                                        let is_sel = cur_sel == eid;
                                        let name_c = entry.name.clone();
                                        let initials: String = entry.name.chars().take(2).collect();
                                        let desc = if ctx.is_en() { entry.description_en.clone() } else { entry.description_ru.clone() };
                                        let cat_label = if entry.category == "suite" { "PvP" } else { "FX" };
                                        let dl_label = format_downloads(entry.downloads);
                                        let oss = entry.open_source;
                                        let icon = entry.icon_url.clone();
                                        view! {
                                            <button
                                                type="button"
                                                class=if is_sel { "visual-card selected" } else { "visual-card" }
                                                on:click=move |_| set_new_visual_id.set(eid.clone())
                                            >
                                                {match icon {
                                                    Some(url) => view! { <img class="visual-icon" src=url alt=name_c.clone() loading="lazy" /> }.into_any(),
                                                    None => view! { <div class="visual-icon-fallback">{initials}</div> }.into_any(),
                                                }}
                                                <div class="visual-meta">
                                                    <div class="row" style="gap:5px;flex-wrap:wrap">
                                                        <span class="visual-title">{entry.name.clone()}</span>
                                                        <span class="chip mini">{cat_label}</span>
                                                        {oss.then(|| view! { <span class="chip mini ok">"OSS"</span> })}
                                                        <span class="chip mini">{dl_label}</span>
                                                    </div>
                                                    <div class="visual-desc">{desc}</div>
                                                </div>
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                            }.into_any()
                        }}
                        <div class="muted" style="font-size:11.5px">
                            {move || ctx.tr(
                                "Визуалы не вшиваются в лаунчер — скачиваются напрямую с Modrinth (SHA-512 проверка + автоподбор зависимостей).",
                                "Visuals are not bundled in the installer — downloaded on demand from Modrinth (SHA-512 verified + auto dependencies)."
                            )}
                        </div>
                    </div>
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
                    {(!inst.loader.eq_ignore_ascii_case("vanilla")).then(|| {
                        let inst_ldr = inst.loader.clone();
                        let inst_mc = inst.mc_version.clone();
                        view! {
                            <div class="field">
                                <label class="label">"VISUALS"</label>
                                <select
                                    class="select"
                                    prop:value=move || edit_visual_id.get()
                                    on:change=move |ev| set_edit_visual_id.set(event_target_value(&ev))
                                >
                                    <option value="">{move || ctx.tr("Без визуала", "No visual")}</option>
                                    {move || filter_visuals(&visuals_catalog.get(), &inst_ldr, &inst_mc).into_iter().map(|v| {
                                        let lbl = format!("{} ({})", v.name, format_downloads(v.downloads));
                                        let vid_opt = v.id.clone();
                                        let vid_sel = v.id.clone();
                                        view! { <option value=vid_opt prop:selected=move || edit_visual_id.get() == vid_sel>{lbl}</option> }
                                    }).collect_view()}
                                </select>
                            </div>
                        }
                    })}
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
