use crate::ipc;
use crate::state::AppCtx;
use crate::types::*;
use leptos::prelude::*;
use serde::Serialize;
use wasm_bindgen_futures::spawn_local;

fn fmt_downloads(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn norm_match(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_item_installed(
    project_id: &str,
    slug: &str,
    title: &str,
    project_type: &str,
    records: &[InstalledProjectRecord],
    mods: &[InstalledContentItem],
    packs: &[InstalledContentItem],
) -> bool {
    if project_type == "modpack" {
        return false;
    }
    let kind = if project_type == "resourcepack" {
        "resourcepack"
    } else {
        "mod"
    };
    if records
        .iter()
        .any(|r| r.kind == kind && r.project_id == project_id)
    {
        return true;
    }
    // Fallback for jars/zips copied manually into mods/ or resourcepacks/
    let files = if kind == "resourcepack" { packs } else { mods };
    let slug_n = norm_match(slug);
    let title_n = norm_match(title);
    files.iter().any(|f| {
        let fn_n = norm_match(&f.file_name);
        (slug_n.len() >= 4 && fn_n.contains(&slug_n))
            || (title_n.len() >= 4 && fn_n.contains(&title_n))
    })
}

#[component]
pub fn ModsView(instance_id: String) -> impl IntoView {
    let ctx = expect_context::<AppCtx>();
    let inst_id_stored = StoredValue::new(instance_id.clone());

    let (subtab, set_subtab) = signal("modrinth".to_string()); // "installed" | "modrinth"
    let (content_type, set_content_type) = signal("mod".to_string()); // "mod" | "resourcepack" | "modpack"
    let (query, set_query) = signal(String::new());
    let (sort, set_sort) = signal("downloads".to_string());
    let (results, set_results) = signal(Vec::<CatalogItem>::new());
    let (total_hits, set_total_hits) = signal(0u64);
    let (loading, set_loading) = signal(false);

    let (installed_mods, set_installed_mods) = signal(Vec::<InstalledContentItem>::new());
    let (installed_packs, set_installed_packs) = signal(Vec::<InstalledContentItem>::new());
    let (installed_records, set_installed_records) = signal(Vec::<InstalledProjectRecord>::new());

    // Dependencies panel right after installing a mod
    let (last_installed_name, set_last_installed_name) = signal(Option::<String>::None);
    let (pending_deps, set_pending_deps) = signal(Vec::<ResolvedDependency>::new());
    let (deps_busy, set_deps_busy) = signal(false);

    // Mod updates via Modrinth batch hash API
    let (mod_updates, set_mod_updates) = signal(Vec::<ModUpdateItem>::new());
    let (checking_updates, set_checking_updates) = signal(false);
    let (updating_mods, set_updating_mods) = signal(false);

    // Project details modal
    let (detail_open, set_detail_open) = signal(Option::<CatalogProjectDetails>::None);
    let (detail_versions, set_detail_versions) = signal(Vec::<CatalogVersionFile>::new());
    let (selected_version_id, set_selected_version_id) = signal(String::new());

    let current_instance = move || {
        let id = inst_id_stored.get_value();
        ctx.instances.get().into_iter().find(|i| i.id == id)
    };

    let load_installed = move || {
        let id = inst_id_stored.get_value();
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            instance_id: String,
            kind: String,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct IdArgs {
            instance_id: String,
        }
        let id2 = id.clone();
        let id3 = id.clone();
        spawn_local(async move {
            if let Ok(list) = ipc::invoke::<_, Vec<InstalledContentItem>>(
                "get_instance_content",
                &Args {
                    instance_id: id,
                    kind: "mod".to_string(),
                },
            )
            .await
            {
                set_installed_mods.set(list);
            }
            if let Ok(list) = ipc::invoke::<_, Vec<InstalledContentItem>>(
                "get_instance_content",
                &Args {
                    instance_id: id2,
                    kind: "resourcepack".to_string(),
                },
            )
            .await
            {
                set_installed_packs.set(list);
            }
            if let Ok(recs) = ipc::invoke::<_, Vec<InstalledProjectRecord>>(
                "get_installed_projects",
                &IdArgs { instance_id: id3 },
            )
            .await
            {
                set_installed_records.set(recs);
            }
        });
    };

    let run_search = move || {
        if subtab.get() == "installed" {
            load_installed();
            return;
        }
        let inst = current_instance();
        let pt = content_type.get();
        let mc_ver = if pt == "modpack" || pt == "resourcepack" {
            None
        } else {
            inst.as_ref().map(|i| i.mc_version.clone())
        };
        let loader = if pt == "mod" {
            inst.as_ref().map(|i| i.loader.clone())
        } else {
            None
        };
        let q = query.get();
        let s = sort.get();

        set_loading.set(true);
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            query: String,
            project_type: String,
            mc_version: Option<String>,
            loader: Option<String>,
            sort: Option<String>,
            offset: u32,
        }
        spawn_local(async move {
            match ipc::invoke::<_, CatalogSearchResponse>(
                "catalog_search",
                &Args {
                    query: q,
                    project_type: pt,
                    mc_version: mc_ver,
                    loader,
                    sort: Some(s),
                    offset: 0,
                },
            )
            .await
            {
                Ok(resp) => {
                    set_total_hits.set(resp.total_hits);
                    set_results.set(resp.items);
                }
                Err(e) => ctx.show_err(e),
            }
            set_loading.set(false);
        });
    };

    let install_one = move |project_id: String,
                            version_id: Option<String>,
                            project_type: String,
                            title: String| {
        let id = inst_id_stored.get_value();
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            instance_id: String,
            project_id: String,
            version_id: Option<String>,
            project_type: String,
        }
        ctx.show_ok(format!("Установка {title}..."));
        spawn_local(async move {
            match ipc::invoke::<_, InstallResult>(
                "catalog_install",
                &Args {
                    instance_id: id,
                    project_id,
                    version_id,
                    project_type,
                },
            )
            .await
            {
                Ok(res) => {
                    if let Some(new_id) = res.created_instance_id {
                        ctx.refresh_instances();
                        ctx.show_ok(format!("Сборка создана (instances/{new_id}/)"));
                        return;
                    }
                    set_last_installed_name.set(Some(res.file_name.clone()));
                    set_pending_deps.set(res.dependencies.clone());
                    load_installed();
                    ctx.show_ok(format!("Установлен {}", res.file_name));
                }
                Err(e) => ctx.show_err(e),
            }
        });
    };

    let install_single_dep = move |dep: ResolvedDependency| {
        let id = inst_id_stored.get_value();
        let dep_pid = dep.project_id.clone();
        let dep_name = dep.name.clone();
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            instance_id: String,
            project_id: String,
            version_id: Option<String>,
            project_type: String,
        }
        set_deps_busy.set(true);
        spawn_local(async move {
            match ipc::invoke::<_, InstallResult>(
                "catalog_install",
                &Args {
                    instance_id: id,
                    project_id: dep.project_id,
                    version_id: dep.version_id,
                    project_type: "mod".to_string(),
                },
            )
            .await
            {
                Ok(_) => {
                    set_pending_deps.update(|list| {
                        if let Some(item) = list.iter_mut().find(|d| d.project_id == dep_pid) {
                            item.already_installed = true;
                        }
                    });
                    load_installed();
                    ctx.show_ok(format!("Зависимость «{}» установлена", dep_name));
                }
                Err(e) => ctx.show_err(e),
            }
            set_deps_busy.set(false);
        });
    };

    let install_all_deps = move |_| {
        let id = inst_id_stored.get_value();
        let deps = pending_deps.get();
        if deps.is_empty() {
            return;
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            instance_id: String,
            deps: Vec<ResolvedDependency>,
        }
        set_deps_busy.set(true);
        spawn_local(async move {
            match ipc::invoke::<_, BatchDepResult>(
                "catalog_install_deps_all",
                &Args {
                    instance_id: id,
                    deps,
                },
            )
            .await
            {
                Ok(res) => {
                    set_pending_deps.update(|list| {
                        for d in list.iter_mut() {
                            if d.dep_type != "incompatible"
                                && !res.failed.iter().any(|(n, _)| n == &d.name)
                            {
                                d.already_installed = true;
                            }
                        }
                    });
                    load_installed();
                    ctx.show_ok(format!(
                        "Установлено зависимостей: {} (ошибок: {})",
                        res.installed.len(),
                        res.failed.len()
                    ));
                }
                Err(e) => ctx.show_err(e),
            }
            set_deps_busy.set(false);
        });
    };

    let open_details = move |item: CatalogItem| {
        let inst = current_instance();
        let mc_ver = if item.project_type == "mod" {
            inst.as_ref().map(|i| i.mc_version.clone())
        } else {
            None
        };
        let loader = if item.project_type == "mod" {
            inst.as_ref().map(|i| i.loader.clone())
        } else {
            None
        };
        let pid = item.id.clone();
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DetArgs {
            project_id: String,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct VerArgs {
            project_id: String,
            mc_version: Option<String>,
            loader: Option<String>,
        }
        let pid2 = pid.clone();
        spawn_local(async move {
            match ipc::invoke::<_, CatalogProjectDetails>(
                "catalog_details",
                &DetArgs { project_id: pid },
            )
            .await
            {
                Ok(det) => set_detail_open.set(Some(det)),
                Err(e) => ctx.show_err(e),
            }
            if let Ok(vers) = ipc::invoke::<_, Vec<CatalogVersionFile>>(
                "catalog_versions",
                &VerArgs {
                    project_id: pid2,
                    mc_version: mc_ver,
                    loader,
                },
            )
            .await
            {
                if let Some(first) = vers.first() {
                    set_selected_version_id.set(first.version_id.clone());
                } else {
                    set_selected_version_id.set(String::new());
                }
                set_detail_versions.set(vers);
            }
        });
    };

    // Initial load
    Effect::new(move |_| {
        load_installed();
        run_search();
    });

    // Reload installed files when drag-and-drop drops jars/packs into this instance
    Effect::new(move |_| {
        let tick = ctx.mods_refresh_tick.get();
        if tick > 0 {
            load_installed();
        }
    });

    let check_updates = move |_| {
        let id = inst_id_stored.get_value();
        set_checking_updates.set(true);
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct IdArgs {
            instance_id: String,
        }
        spawn_local(async move {
            match ipc::invoke::<_, Vec<ModUpdateItem>>(
                "check_instance_mod_updates",
                &IdArgs { instance_id: id },
            )
            .await
            {
                Ok(list) => {
                    let count = list.len();
                    set_mod_updates.set(list);
                    if count == 0 {
                        ctx.show_ok(ctx.tr("Все моды актуальны", "All mods are up to date"));
                    } else {
                        ctx.show_ok(if ctx.is_en() {
                            format!("Updates found: {count}")
                        } else {
                            format!("Найдено обновлений: {count}")
                        });
                    }
                }
                Err(e) => ctx.show_err(e),
            }
            set_checking_updates.set(false);
        });
    };

    let apply_updates = move |items: Vec<ModUpdateItem>| {
        if items.is_empty() {
            return;
        }
        let id = inst_id_stored.get_value();
        let old_names: Vec<String> = items.iter().map(|i| i.file_name.clone()).collect();
        set_updating_mods.set(true);
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct UpdArgs {
            instance_id: String,
            updates: Vec<ModUpdateItem>,
        }
        spawn_local(async move {
            match ipc::invoke::<_, BatchUpdateResult>(
                "apply_instance_mod_updates",
                &UpdArgs {
                    instance_id: id,
                    updates: items,
                },
            )
            .await
            {
                Ok(res) => {
                    set_mod_updates.update(|list| {
                        list.retain(|u| {
                            !old_names.contains(&u.file_name)
                                || res.failed.iter().any(|(f, _)| f == &u.file_name)
                        });
                    });
                    load_installed();
                    if res.failed.is_empty() {
                        ctx.show_ok(if ctx.is_en() {
                            format!("Updated mods: {}", res.updated.len())
                        } else {
                            format!("Обновлено модов: {}", res.updated.len())
                        });
                    } else {
                        ctx.show_err(if ctx.is_en() {
                            format!(
                                "Updated: {}, failed: {}",
                                res.updated.len(),
                                res.failed.len()
                            )
                        } else {
                            format!(
                                "Обновлено: {}, ошибок: {}",
                                res.updated.len(),
                                res.failed.len()
                            )
                        });
                    }
                }
                Err(e) => ctx.show_err(e),
            }
            set_updating_mods.set(false);
        });
    };

    view! {
        <div class="stack-lg">
            <div class="section-head">
                <div class="row" style="gap:14px">
                    <button
                        class="glass btn sm"
                        type="button"
                        on:click=move |_| ctx.active_mods_instance.set(None)
                    >
                        {move || ctx.tr("← К сборкам", "← Back")}
                    </button>
                    <div>
                        <div class="label">
                            {move || current_instance().map(|i| format!("{} · {}", i.mc_version, i.loader.to_uppercase())).unwrap_or_default()}
                        </div>
                        <h2 style="font-size:26px;letter-spacing:-0.04em">
                            {move || current_instance().map(|i| format!("Mods — {}", i.name)).unwrap_or_else(|| "Mods".to_string())}
                        </h2>
                    </div>
                </div>
                <div class="subtabs">
                    <button
                        class=move || if subtab.get() == "installed" { "subtab active" } else { "subtab" }
                        type="button"
                        on:click=move |_| { set_subtab.set("installed".to_string()); load_installed(); }
                    >
                        {move || ctx.tr("Установленные", "Installed")}
                    </button>
                    <button
                        class=move || if subtab.get() == "modrinth" { "subtab active" } else { "subtab" }
                        type="button"
                        on:click=move |_| { set_subtab.set("modrinth".to_string()); run_search(); }
                    >
                        "Modrinth"
                    </button>
                </div>
            </div>

            // Dependencies panel shown right after installing a mod
            {move || {
                let deps = pending_deps.get();
                if deps.is_empty() {
                    return view! { <></> }.into_any();
                }
                let mod_name = last_installed_name.get().unwrap_or_default();
                let missing_count = deps
                    .iter()
                    .filter(|d| !d.already_installed && d.dep_type != "incompatible")
                    .count();
                view! {
                    <section class="glass panel stack">
                        <div class="row-between">
                            <div>
                                <div class="label">"НЕОБХОДИМЫЕ ЗАВИСИМОСТИ"</div>
                                <strong style="font-size:16px">{format!("После установки {mod_name}")}</strong>
                            </div>
                            <button
                                class="glass btn sm ghost"
                                type="button"
                                on:click=move |_| set_pending_deps.set(Vec::new())
                            >
                                "Скрыть"
                            </button>
                        </div>
                        <div class="stack">
                            {deps.into_iter().map(|dep| {
                                let d_install = dep.clone();
                                let badge_cls = if dep.already_installed {
                                    "chip ok"
                                } else if dep.dep_type == "required" {
                                    "chip warn"
                                } else if dep.dep_type == "incompatible" {
                                    "chip bad"
                                } else {
                                    "chip"
                                };
                                let badge_txt = if dep.already_installed {
                                    "Установлено"
                                } else if dep.dep_type == "required" {
                                    "Обязательная"
                                } else if dep.dep_type == "incompatible" {
                                    "Несовместима"
                                } else {
                                    "Опциональная"
                                };
                                view! {
                                    <div class="dep-row">
                                        <div class="row" style="gap:10px">
                                            <strong>{dep.name.clone()}</strong>
                                            <span class=badge_cls>{badge_txt}</span>
                                        </div>
                                        {if dep.already_installed {
                                            view! {
                                                <button class="glass btn sm installed" type="button" disabled=true>
                                                    "Установлено"
                                                </button>
                                            }.into_any()
                                        } else if dep.dep_type != "incompatible" {
                                            view! {
                                                <button
                                                    class="glass btn sm primary"
                                                    type="button"
                                                    disabled=move || deps_busy.get()
                                                    on:click=move |_| install_single_dep(d_install.clone())
                                                >
                                                    "Скачать"
                                                </button>
                                            }.into_any()
                                        } else {
                                            view! { <></> }.into_any()
                                        }}
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                        {(missing_count > 0).then(|| view! {
                            <div class="row-between" style="padding-top:6px">
                                <span class="muted">{format!("Не хватает зависимостей: {missing_count}")}</span>
                                <button
                                    class="glass btn primary"
                                    type="button"
                                    disabled=move || deps_busy.get()
                                    on:click=install_all_deps
                                >
                                    {move || if deps_busy.get() { "Скачивание…" } else { "Скачать все" }}
                                </button>
                            </div>
                        })}
                    </section>
                }.into_any()
            }}

            {move || {
                if subtab.get() == "installed" {
                    let mods = installed_mods.get();
                    let packs = installed_packs.get();
                    let updates = mod_updates.get();
                    let upd_count = updates.len();
                    let updates_for_all = updates.clone();
                    return view! {
                        <div class="stack-lg">
                            <section class="glass panel stack">
                                <div class="row-between" style="flex-wrap:wrap;gap:10px">
                                    <h3>{format!("{} ({})", ctx.tr("Моды", "Mods"), mods.len())}</h3>
                                    <div class="row" style="gap:8px;flex-wrap:wrap">
                                        <button
                                            class="glass btn sm"
                                            type="button"
                                            disabled=move || checking_updates.get() || updating_mods.get()
                                            on:click=check_updates
                                        >
                                            {move || if checking_updates.get() {
                                                ctx.tr("Проверка…", "Checking…")
                                            } else {
                                                ctx.tr("Проверить обновления", "Check updates")
                                            }}
                                        </button>
                                        {(upd_count > 0).then(|| {
                                            let all = updates_for_all.clone();
                                            view! {
                                                <button
                                                    class="glass btn sm primary"
                                                    type="button"
                                                    disabled=move || updating_mods.get()
                                                    on:click=move |_| apply_updates(all.clone())
                                                >
                                                    {move || if updating_mods.get() {
                                                        ctx.tr("Обновление…", "Updating…").to_string()
                                                    } else if ctx.is_en() {
                                                        format!("Update all ({upd_count})")
                                                    } else {
                                                        format!("Обновить все ({upd_count})")
                                                    }}
                                                </button>
                                            }
                                        })}
                                        <button class="glass btn sm" type="button" on:click=move |_| ctx.open_instance_dir(inst_id_stored.get_value(), Some("mods"))>
                                            {move || ctx.tr("Открыть папку mods", "Open mods folder")}
                                        </button>
                                    </div>
                                </div>
                                <div class="muted" style="font-size:12px">
                                    {move || ctx.tr(
                                        "Совет: можно перетащить .jar или ресурс-пак .zip прямо в окно лаунчера.",
                                        "Tip: drag and drop .jar mods or resource pack .zip files straight onto the window."
                                    )}
                                </div>
                                {if mods.is_empty() {
                                    view! { <div class="muted">{move || ctx.tr("В сборке пока нет модов.", "No mods installed yet.")}</div> }.into_any()
                                } else {
                                    mods.into_iter().map(|m| {
                                        let fn_del = m.file_name.clone();
                                        let fn_tog = m.file_name.clone();
                                        let id_del = inst_id_stored.get_value();
                                        let id_tog = inst_id_stored.get_value();
                                        let enabled = m.enabled;
                                        let upd_match = updates.iter().find(|u| u.file_name.eq_ignore_ascii_case(&m.file_name)).cloned();
                                        let row_cls = if enabled { "dep-row" } else { "dep-row disabled-row" };
                                        view! {
                                            <div class=row_cls>
                                                <div style="min-width:0;flex:1">
                                                    <div class="row" style="gap:8px;flex-wrap:wrap">
                                                        <span class="mono" style="word-break:break-all">{m.file_name}</span>
                                                        {(!enabled).then(|| view! {
                                                            <span class="chip">{move || ctx.tr("Выкл", "Off")}</span>
                                                        })}
                                                        {upd_match.as_ref().map(|u| {
                                                            let lbl = if !u.new_version_number.is_empty() {
                                                                format!("→ {}", u.new_version_number)
                                                            } else {
                                                                "→ update".to_string()
                                                            };
                                                            view! { <span class="chip ok">{lbl}</span> }
                                                        })}
                                                    </div>
                                                    <div class="muted" style="font-size:11.5px">{format!("{:.1} КБ", m.size_bytes as f64 / 1024.0)}</div>
                                                </div>
                                                <div class="row" style="gap:6px;flex-shrink:0">
                                                    {upd_match.map(|u| view! {
                                                        <button
                                                            class="glass btn sm primary"
                                                            type="button"
                                                            disabled=move || updating_mods.get()
                                                            on:click=move |_| apply_updates(vec![u.clone()])
                                                        >
                                                            {move || ctx.tr("Обновить", "Update")}
                                                        </button>
                                                    })}
                                                    <button
                                                        class="glass btn sm"
                                                        type="button"
                                                        on:click=move |_| {
                                                            #[derive(Serialize)]
                                                            #[serde(rename_all = "camelCase")]
                                                            struct Args { instance_id: String, kind: String, file_name: String }
                                                            let id2 = id_tog.clone();
                                                            let fn2 = fn_tog.clone();
                                                            spawn_local(async move {
                                                                match ipc::invoke::<_, InstalledContentItem>(
                                                                    "toggle_instance_content",
                                                                    &Args { instance_id: id2, kind: "mod".to_string(), file_name: fn2.clone() },
                                                                ).await {
                                                                    Ok(new_item) => {
                                                                        set_mod_updates.update(|list| {
                                                                            if let Some(u) = list.iter_mut().find(|x| x.file_name.eq_ignore_ascii_case(&fn2)) {
                                                                                u.file_name = new_item.file_name.clone();
                                                                                u.enabled = new_item.enabled;
                                                                            }
                                                                        });
                                                                        load_installed();
                                                                    }
                                                                    Err(e) => ctx.show_err(e),
                                                                }
                                                            });
                                                        }
                                                    >
                                                        {move || if enabled { ctx.tr("Выкл", "Disable") } else { ctx.tr("Вкл", "Enable") }}
                                                    </button>
                                                    <button
                                                        class="glass btn sm danger"
                                                        type="button"
                                                        on:click=move |_| {
                                                            #[derive(Serialize)]
                                                            #[serde(rename_all = "camelCase")]
                                                            struct Args { instance_id: String, kind: String, file_name: String }
                                                            let id2 = id_del.clone();
                                                            let fn2 = fn_del.clone();
                                                            spawn_local(async move {
                                                                let _ = ipc::invoke::<_, ()>("remove_instance_content", &Args { instance_id: id2, kind: "mod".to_string(), file_name: fn2.clone() }).await;
                                                                set_mod_updates.update(|list| list.retain(|x| !x.file_name.eq_ignore_ascii_case(&fn2)));
                                                                load_installed();
                                                            });
                                                        }
                                                    >
                                                        {move || ctx.tr("Удалить", "Delete")}
                                                    </button>
                                                </div>
                                            </div>
                                        }
                                    }).collect_view().into_any()
                                }}
                            </section>

                            <section class="glass panel stack">
                                <div class="row-between">
                                    <h3>{format!("{} ({})", ctx.tr("Текстурпаки", "Resource Packs"), packs.len())}</h3>
                                    <button class="glass btn sm" type="button" on:click=move |_| ctx.open_instance_dir(inst_id_stored.get_value(), Some("resourcepacks"))>
                                        {move || ctx.tr("Открыть resourcepacks", "Open resourcepacks")}
                                    </button>
                                </div>
                                {if packs.is_empty() {
                                    view! { <div class="muted">{move || ctx.tr("Текстурпаки не установлены.", "No resource packs installed.")}</div> }.into_any()
                                } else {
                                    packs.into_iter().map(|p| {
                                        let fn_del = p.file_name.clone();
                                        let fn_tog = p.file_name.clone();
                                        let id_del = inst_id_stored.get_value();
                                        let id_tog = inst_id_stored.get_value();
                                        let enabled = p.enabled;
                                        let row_cls = if enabled { "dep-row" } else { "dep-row disabled-row" };
                                        view! {
                                            <div class=row_cls>
                                                <div class="row" style="gap:8px;min-width:0;flex:1">
                                                    <span class="mono" style="word-break:break-all">{p.file_name}</span>
                                                    {(!enabled).then(|| view! {
                                                        <span class="chip">{move || ctx.tr("Выкл", "Off")}</span>
                                                    })}
                                                </div>
                                                <div class="row" style="gap:6px;flex-shrink:0">
                                                    <button
                                                        class="glass btn sm"
                                                        type="button"
                                                        on:click=move |_| {
                                                            #[derive(Serialize)]
                                                            #[serde(rename_all = "camelCase")]
                                                            struct Args { instance_id: String, kind: String, file_name: String }
                                                            let id2 = id_tog.clone();
                                                            let fn2 = fn_tog.clone();
                                                            spawn_local(async move {
                                                                match ipc::invoke::<_, InstalledContentItem>(
                                                                    "toggle_instance_content",
                                                                    &Args { instance_id: id2, kind: "resourcepack".to_string(), file_name: fn2 },
                                                                ).await {
                                                                    Ok(_) => load_installed(),
                                                                    Err(e) => ctx.show_err(e),
                                                                }
                                                            });
                                                        }
                                                    >
                                                        {move || if enabled { ctx.tr("Выкл", "Disable") } else { ctx.tr("Вкл", "Enable") }}
                                                    </button>
                                                    <button
                                                        class="glass btn sm danger"
                                                        type="button"
                                                        on:click=move |_| {
                                                            #[derive(Serialize)]
                                                            #[serde(rename_all = "camelCase")]
                                                            struct Args { instance_id: String, kind: String, file_name: String }
                                                            let id2 = id_del.clone();
                                                            let fn2 = fn_del.clone();
                                                            spawn_local(async move {
                                                                let _ = ipc::invoke::<_, ()>("remove_instance_content", &Args { instance_id: id2, kind: "resourcepack".to_string(), file_name: fn2 }).await;
                                                                load_installed();
                                                            });
                                                        }
                                                    >
                                                        {move || ctx.tr("Удалить", "Delete")}
                                                    </button>
                                                </div>
                                            </div>
                                        }
                                    }).collect_view().into_any()
                                }}
                            </section>
                        </div>
                    }.into_any();
                }

                // Modrinth catalog view
                view! {
                    <div class="stack-lg">
                        <form
                            class="glass panel row"
                            on:submit=move |ev: web_sys::SubmitEvent| {
                                ev.prevent_default();
                                run_search();
                            }
                        >
                            <select
                                class="select"
                                style="width:155px"
                                prop:value=move || content_type.get()
                                on:change=move |ev| {
                                    set_content_type.set(event_target_value(&ev));
                                    run_search();
                                }
                            >
                                <option value="mod">{move || ctx.tr("Моды", "Mods")}</option>
                                <option value="resourcepack">{move || ctx.tr("Текстурпаки", "Resource Packs")}</option>
                                <option value="modpack">{move || ctx.tr("Сборки", "Modpacks")}</option>
                            </select>
                            <input
                                class="input grow"
                                type="text"
                                placeholder="Поиск по названию или автору..."
                                prop:value=move || query.get()
                                on:input=move |ev| set_query.set(event_target_value(&ev))
                            />
                            <select
                                class="select"
                                style="width:155px"
                                prop:value=move || sort.get()
                                on:change=move |ev| {
                                    set_sort.set(event_target_value(&ev));
                                    run_search();
                                }
                            >
                                <option value="downloads">"Популярные"</option>
                                <option value="relevance">"Релевантные"</option>
                                <option value="updated">"Обновлённые"</option>
                                <option value="newest">"Новые"</option>
                            </select>
                            <button class="glass btn primary" type="submit" disabled=move || loading.get()>
                                {move || ctx.tr("Найти", "Search")}
                            </button>
                            <button
                                class="glass btn ghost"
                                type="button"
                                on:click=move |_| {
                                    ctx.open_inapp("https://modrinth.com/mods".to_string(), "OpenLauncher — Modrinth".to_string());
                                }
                            >
                                "Открыть внутри"
                            </button>
                        </form>

                        {move || {
                            if loading.get() {
                                return view! { <div class="muted">"Загрузка каталога..."</div> }.into_any();
                            }
                            let list = results.get();
                            if list.is_empty() {
                                return view! { <div class="muted">"Ничего не найдено."</div> }.into_any();
                            }
                            view! {
                                <div class="stack">
                                    <div class="muted">{format!("Найдено: {}", total_hits.get())}</div>
                                    <div class="mod-grid">
                                        {list.into_iter().map(|item| {
                                            let it_det = item.clone();
                                            let it_inst = item.clone();
                                            let it_web = item.clone();
                                            let check_id = item.id.clone();
                                            let check_slug = item.slug.clone();
                                            let check_title = item.title.clone();
                                            let check_type = item.project_type.clone();
                                            view! {
                                                <article class="glass mod-card interactive">
                                                    <div class="mod-card-head">
                                                        {item.icon_url.clone().map(|url| view! {
                                                            <img class="mod-icon" src=url alt="" loading="lazy" />
                                                        })}
                                                        <div style="min-width:0;flex:1">
                                                            <button
                                                                type="button"
                                                                style="background:none;border:0;padding:0;text-align:left;cursor:pointer"
                                                                on:click=move |_| open_details(it_det.clone())
                                                            >
                                                                <div class="mod-title">{item.title.clone()}</div>
                                                            </button>
                                                            <div class="muted" style="font-size:12px">
                                                                {format!("{} · {} загрузок", item.author, fmt_downloads(item.downloads))}
                                                            </div>
                                                        </div>
                                                    </div>
                                                    <p class="mod-desc">{item.description.clone()}</p>
                                                    <div class="row-between">
                                                        <span class="chip">{item.project_type.clone()}</span>
                                                        <div class="row" style="gap:6px">
                                                            <button
                                                                class="glass btn sm ghost"
                                                                type="button"
                                                                on:click=move |_| ctx.open_inapp(it_web.web_url.clone(), it_web.title.clone())
                                                            >
                                                                "Страница"
                                                            </button>
                                                            {move || {
                                                                let installed = is_item_installed(
                                                                    &check_id,
                                                                    &check_slug,
                                                                    &check_title,
                                                                    &check_type,
                                                                    &installed_records.get(),
                                                                    &installed_mods.get(),
                                                                    &installed_packs.get(),
                                                                );
                                                                let ii = it_inst.clone();
                                                                if installed {
                                                                    view! {
                                                                        <button class="glass btn sm installed" type="button" disabled=true>
                                                                            "Установлено"
                                                                        </button>
                                                                    }.into_any()
                                                                } else {
                                                                    view! {
                                                                        <button
                                                                            class="glass btn sm primary"
                                                                            type="button"
                                                                            on:click=move |_| {
                                                                                install_one(
                                                                                    ii.id.clone(),
                                                                                    None,
                                                                                    ii.project_type.clone(),
                                                                                    ii.title.clone(),
                                                                                );
                                                                            }
                                                                        >
                                                                            "Установить"
                                                                        </button>
                                                                    }.into_any()
                                                                }
                                                            }}
                                                        </div>
                                                    </div>
                                                </article>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>
                            }.into_any()
                        }}
                    </div>
                }.into_any()
            }}
        </div>

        // Details & version picker modal
        {move || detail_open.get().map(|det| {
            let det_inst = det.clone();
            let det_web = det.clone();
            let det_check_id = det.id.clone();
            let det_check_title = det.title.clone();
            let det_check_type = det.project_type.clone();
            view! {
                <div class="modal-backdrop" on:click=move |_| set_detail_open.set(None)>
                    <div class="glass modal-card" on:click=move |ev| ev.stop_propagation()>
                        <div class="row-between">
                            <div class="row" style="gap:12px">
                                {det.icon_url.clone().map(|u| view! { <img class="mod-icon" src=u alt="" /> })}
                                <div>
                                    <h3>{det.title.clone()}</h3>
                                    <div class="muted">{format!("{} · {} загрузок", det.author, fmt_downloads(det.downloads))}</div>
                                </div>
                            </div>
                            <button class="glass btn sm" type="button" on:click=move |_| set_detail_open.set(None)>"Закрыть"</button>
                        </div>
                        <p class="prose">{det.summary.clone()}</p>
                        <div class="field">
                            <label class="label">"Выбор версии / файла"</label>
                            <select
                                class="select"
                                prop:value=move || selected_version_id.get()
                                on:change=move |ev| set_selected_version_id.set(event_target_value(&ev))
                            >
                                {move || {
                                    let vs = detail_versions.get();
                                    if vs.is_empty() {
                                        vec![view! { <option value="">"Автоподбор совместимой"</option> }.into_any()]
                                    } else {
                                        vs.into_iter().map(|v| {
                                            let lbl = format!("{} ({})", v.name, v.file_name);
                                            view! { <option value=v.version_id>{lbl}</option> }.into_any()
                                        }).collect()
                                    }
                                }}
                            </select>
                        </div>
                        <div class="row-between">
                            <button
                                class="glass btn ghost"
                                type="button"
                                on:click=move |_| ctx.open_inapp(det_web.web_url.clone(), det_web.title.clone())
                            >
                                "Открыть страницу внутри"
                            </button>
                            {move || {
                                let installed = is_item_installed(
                                    &det_check_id,
                                    "",
                                    &det_check_title,
                                    &det_check_type,
                                    &installed_records.get(),
                                    &installed_mods.get(),
                                    &installed_packs.get(),
                                );
                                let di = det_inst.clone();
                                if installed {
                                    view! {
                                        <button class="glass btn installed" type="button" disabled=true>
                                            "Установлено"
                                        </button>
                                    }.into_any()
                                } else {
                                    view! {
                                        <button
                                            class="glass btn primary"
                                            type="button"
                                            on:click=move |_| {
                                                let vid = selected_version_id.get();
                                                install_one(
                                                    di.id.clone(),
                                                    (!vid.is_empty()).then_some(vid),
                                                    di.project_type.clone(),
                                                    di.title.clone(),
                                                );
                                                set_detail_open.set(None);
                                            }
                                        >
                                            "Установить"
                                        </button>
                                    }.into_any()
                                }
                            }}
                        </div>
                    </div>
                </div>
            }
        })}
    }
}
