#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ol_core::api::{
    modrinth, BatchUpdateResult, CatalogProjectDetails, CatalogSearchResponse, CatalogVersionFile,
    InstallResult, ModUpdateItem, ResolvedDependency,
};
use ol_core::config::{
    default_data_root, load_config, save_config, JvmSettings, LauncherConfig, OfflineAccount,
    DEFAULT_DISCORD_APP_ID, DEFAULT_DISCORD_RPC_IMAGE_URL,
};
use ol_core::discord_rpc::{DiscordRpcHandle, RpcActivity, RpcSnapshot};
use ol_core::downloader::{build_http_client, HttpClient};
use ol_core::instances::{
    create_instance, delete_content_file, delete_instance, install_local_content_file,
    instance_dir, list_installed_content, list_installed_projects, list_instances, load_instance,
    record_installed_project, remove_installed_project_by_file, save_instance,
    toggle_content_enabled, InstalledContentItem, InstalledProjectRecord, InstanceConfig,
    LoaderKind,
};
use ol_core::java::{
    build_scan_report, discover_java_runtimes, download_temurin_jre, scan_folder_recursive,
    JavaRuntime, JavaScanReport,
};
use ol_core::launch::{prepare_and_launch, LaunchOutcome};
use ol_core::meta::{
    fetch_fabric_loader_versions, fetch_forge_versions, fetch_neoforge_versions,
    fetch_version_manifest,
};
use ol_core::modpack::{
    classify_zip_file, export_instance_mrpack, import_instance_pack, ExportSummary,
};
use ol_core::openoptimize_bundle::{
    import_openoptimize_settings, list_openoptimize_sources, snapshot_shared_profile,
    OpenOptimizeProfileSource,
};
use ol_core::skins::{fetch_player_skin, SkinLookupResult};
use ol_core::visuals::{
    ensure_visual_installed, fetch_catalog as fetch_visuals_catalog, remove_visual_file,
    VisualCatalog, VisualEntry,
};
use ol_core::{ProgressEvent, ProgressSink, MAX_OFFLINE_ACCOUNTS};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex as AsyncMutex;

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/icon.png");

struct RunningGame {
    instance_id: String,
    pid: u32,
    child: Arc<Mutex<Option<Child>>>,
    logs: Arc<Mutex<VecDeque<String>>>,
}

struct AppState {
    config: AsyncMutex<LauncherConfig>,
    setup_completed: Mutex<bool>,
    client: HttpClient,
    running: Mutex<Option<RunningGame>>,
    cached_releases: AsyncMutex<Vec<String>>,
    cached_visuals: AsyncMutex<Option<VisualCatalog>>,
    drop_target_instance: Mutex<Option<String>>,
    rpc: DiscordRpcHandle,
    app_start_ts: i64,
}

#[derive(Debug, Clone, Serialize)]
struct DropResultPayload {
    imported_instances: Vec<String>,
    installed_mods: Vec<String>,
    installed_packs: Vec<String>,
    errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct BootstrapState {
    config: LauncherConfig,
    setup_completed: bool,
    instances: Vec<InstanceConfig>,
    default_data_root: String,
    max_accounts: usize,
    game_status: GameStatus,
}

#[derive(Debug, Clone, Serialize)]
struct GameStatus {
    running: bool,
    instance_id: Option<String>,
    pid: Option<u32>,
    recent_logs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SaveSettingsReq {
    data_root: String,
    jvm: JvmSettings,
    ambient_paused: bool,
    close_to_tray: bool,
    #[serde(default = "default_true_flag")]
    show_mascot: bool,
    #[serde(default = "default_lang_flag")]
    lang: String,
    #[serde(default = "default_true_flag")]
    auto_apply_openoptimize: bool,
    #[serde(default = "default_true_flag")]
    discord_rpc_enabled: bool,
    #[serde(default)]
    discord_app_id: String,
    #[serde(default)]
    discord_rpc_image_url: String,
}

fn menu_rpc_activity(lang: &str, start_ts: i64) -> RpcActivity {
    if lang == "en" {
        RpcActivity {
            details: "In OpenLauncher menu".to_string(),
            state: "Choosing an instance".to_string(),
            start_ts,
        }
    } else {
        RpcActivity {
            details: "В меню OpenLauncher".to_string(),
            state: "Выбор сборки".to_string(),
            start_ts,
        }
    }
}

fn default_true_flag() -> bool {
    true
}

fn default_lang_flag() -> String {
    "ru".to_string()
}

#[derive(Debug, Clone, Deserialize)]
struct CreateInstanceReq {
    name: String,
    mc_version: String,
    loader: String,
    loader_version: Option<String>,
    #[serde(default)]
    visual_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct UpdateInstanceReq {
    id: String,
    name: String,
    java_override: Option<String>,
    max_ram_mb_override: Option<u32>,
    #[serde(default)]
    visual_id: Option<String>,
    #[serde(default)]
    update_visual: bool,
}

#[derive(Debug, Clone, Serialize)]
struct BatchDepResult {
    installed: Vec<String>,
    blocked: Vec<(String, String)>, // (name, web_url)
    failed: Vec<(String, String)>,  // (name, error)
}

fn progress_sink(app: AppHandle) -> ProgressSink {
    Arc::new(move |ev: ProgressEvent| {
        let _ = app.emit("ol-progress", &ev);
    })
}

fn current_game_status(state: &AppState) -> GameStatus {
    let guard = state.running.lock().unwrap();
    match guard.as_ref() {
        Some(g) => {
            let logs = g.logs.lock().unwrap().iter().cloned().collect();
            GameStatus {
                running: true,
                instance_id: Some(g.instance_id.clone()),
                pid: Some(g.pid),
                recent_logs: logs,
            }
        }
        None => GameStatus {
            running: false,
            instance_id: None,
            pid: None,
            recent_logs: Vec::new(),
        },
    }
}

fn err_str(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[tauri::command]
async fn pick_folder(title: Option<String>, app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file();
    if let Some(t) = title {
        dialog = dialog.set_title(&t);
    }
    dialog.pick_folder(move |res| {
        let _ = tx.send(res.map(|p| p.to_string()));
    });
    rx.await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_java_file(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Выберите java.exe / javaw.exe")
        .add_filter("Java Executable", &["exe"])
        .pick_file(move |res| {
            let _ = tx.send(res.map(|p| p.to_string()));
        });
    rx.await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_save_mrpack(
    default_name: String,
    app: AppHandle,
) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let fname = if default_name.ends_with(".mrpack") {
        default_name
    } else {
        format!("{default_name}.mrpack")
    };
    app.dialog()
        .file()
        .set_title("Сохранить сборку (.mrpack)")
        .set_file_name(&fname)
        .add_filter("Modrinth Modpack", &["mrpack"])
        .save_file(move |res| {
            let _ = tx.send(res.map(|p| p.to_string()));
        });
    rx.await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_import_pack(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Выберите файл сборки (.mrpack или .zip)")
        .add_filter("Сборка Minecraft", &["mrpack", "zip"])
        .pick_file(move |res| {
            let _ = tx.send(res.map(|p| p.to_string()));
        });
    rx.await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_instance(
    instance_id: String,
    dest_path: String,
    include_configs: bool,
    include_saves: bool,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<ExportSummary, String> {
    let instances_root = state.config.lock().await.instances_dir();
    export_instance_mrpack(
        &state.client,
        &instances_root,
        &instance_id,
        &PathBuf::from(dest_path.trim()),
        include_configs,
        include_saves,
        progress_sink(app),
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn import_pack(
    file_path: String,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<InstanceConfig, String> {
    let instances_root = state.config.lock().await.instances_dir();
    import_instance_pack(
        &state.client,
        &instances_root,
        &PathBuf::from(file_path.trim()),
        progress_sink(app),
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn get_bootstrap_state(state: tauri::State<'_, AppState>) -> Result<BootstrapState, String> {
    let cfg = state.config.lock().await.clone();
    let setup_completed = *state.setup_completed.lock().unwrap();
    let instances = list_instances(&cfg.instances_dir()).unwrap_or_default();
    let game_status = current_game_status(&state);
    Ok(BootstrapState {
        config: cfg,
        setup_completed,
        instances,
        default_data_root: default_data_root().to_string_lossy().to_string(),
        max_accounts: MAX_OFFLINE_ACCOUNTS,
        game_status,
    })
}

#[tauri::command]
async fn complete_first_run(
    data_root: String,
    state: tauri::State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let trimmed = data_root.trim();
    if trimmed.is_empty() {
        return Err("Укажите папку для данных лаунчера".to_string());
    }
    let mut cfg = state.config.lock().await;
    cfg.data_root = PathBuf::from(trimmed);
    save_config(&cfg).map_err(err_str)?;
    *state.setup_completed.lock().unwrap() = true;
    Ok(cfg.clone())
}

#[tauri::command]
async fn save_settings(
    req: SaveSettingsReq,
    state: tauri::State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    let trimmed_root = req.data_root.trim();
    if !trimmed_root.is_empty() {
        cfg.data_root = PathBuf::from(trimmed_root);
    }
    cfg.jvm = req.jvm;
    cfg.ambient_paused = req.ambient_paused;
    cfg.close_to_tray = req.close_to_tray;
    cfg.show_mascot = req.show_mascot;
    cfg.lang = if req.lang == "en" { "en" } else { "ru" }.to_string();
    cfg.auto_apply_openoptimize = req.auto_apply_openoptimize;
    cfg.discord_rpc_enabled = req.discord_rpc_enabled;
    cfg.discord_app_id = if req.discord_app_id.trim().is_empty() {
        DEFAULT_DISCORD_APP_ID.to_string()
    } else {
        req.discord_app_id.trim().to_string()
    };
    cfg.discord_rpc_image_url = if req.discord_rpc_image_url.trim().is_empty() {
        DEFAULT_DISCORD_RPC_IMAGE_URL.to_string()
    } else {
        req.discord_rpc_image_url.trim().to_string()
    };
    save_config(&cfg).map_err(err_str)?;
    state.rpc.configure(
        cfg.discord_rpc_enabled,
        cfg.discord_app_id.clone(),
        cfg.discord_rpc_image_url.clone(),
    );
    *state.setup_completed.lock().unwrap() = true;
    Ok(cfg.clone())
}

#[tauri::command]
async fn get_discord_rpc_status(state: tauri::State<'_, AppState>) -> Result<RpcSnapshot, String> {
    Ok(state.rpc.snapshot())
}

#[tauri::command]
async fn set_lang(
    lang: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let norm = if lang == "en" { "en" } else { "ru" }.to_string();
    let mut cfg = state.config.lock().await;
    cfg.lang = norm.clone();
    save_config(&cfg).map_err(err_str)?;
    if state.running.lock().unwrap().is_none() {
        let act = menu_rpc_activity(&norm, state.app_start_ts);
        state.rpc.set_activity(act.details, act.state, act.start_ts);
    }
    Ok(norm)
}

#[tauri::command]
async fn get_openoptimize_sources(
    exclude_instance_id: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<OpenOptimizeProfileSource>, String> {
    let cfg = state.config.lock().await;
    Ok(list_openoptimize_sources(
        &cfg.instances_dir(),
        &cfg.shared_dir(),
        exclude_instance_id.as_deref(),
    ))
}

#[tauri::command]
async fn apply_openoptimize_profile(
    source_id: String,
    target_instance_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let cfg = state.config.lock().await;
    import_openoptimize_settings(
        &cfg.instances_dir(),
        &cfg.shared_dir(),
        &source_id,
        &target_instance_id,
    )
    .map_err(err_str)
}

#[tauri::command]
async fn get_player_skin(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<SkinLookupResult, String> {
    let cache_dir = state.config.lock().await.cache_dir();
    Ok(fetch_player_skin(&state.client, &cache_dir, &name).await)
}

#[tauri::command]
async fn add_account(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<OfflineAccount>, String> {
    let mut cfg = state.config.lock().await;
    cfg.add_account(&name).map_err(err_str)?;
    save_config(&cfg).map_err(err_str)?;
    Ok(cfg.accounts.clone())
}

#[tauri::command]
async fn remove_account(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.remove_account(&name).map_err(err_str)?;
    save_config(&cfg).map_err(err_str)?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_active_account(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.set_active_account(&name).map_err(err_str)?;
    save_config(&cfg).map_err(err_str)?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn get_instances(state: tauri::State<'_, AppState>) -> Result<Vec<InstanceConfig>, String> {
    let cfg = state.config.lock().await;
    list_instances(&cfg.instances_dir()).map_err(err_str)
}

#[tauri::command]
async fn get_visuals_catalog(
    refresh: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<VisualEntry>, String> {
    let force = refresh.unwrap_or(false);
    if !force {
        if let Some(cat) = state.cached_visuals.lock().await.clone() {
            return Ok(cat.visuals);
        }
    }
    let cache_dir = state.config.lock().await.cache_dir();
    let cat = fetch_visuals_catalog(&state.client, &cache_dir).await;
    let items = cat.visuals.clone();
    *state.cached_visuals.lock().await = Some(cat);
    Ok(items)
}

#[tauri::command]
async fn install_instance_visual(
    instance_id: String,
    visual_id: String,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Option<String>, String> {
    let cfg = state.config.lock().await.clone();
    let inst = load_instance(&cfg.instances_dir(), &instance_id).map_err(err_str)?;
    ensure_visual_installed(
        &state.client,
        &cfg.instances_dir(),
        &cfg.cache_dir(),
        &inst.id,
        &visual_id,
        &inst.mc_version,
        inst.loader,
        progress_sink(app),
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn create_new_instance(
    req: CreateInstanceReq,
    state: tauri::State<'_, AppState>,
) -> Result<InstanceConfig, String> {
    let cfg = state.config.lock().await;
    let loader = match req.loader.to_ascii_lowercase().as_str() {
        "fabric" => LoaderKind::Fabric,
        "forge" => LoaderKind::Forge,
        "neoforge" => LoaderKind::NeoForge,
        _ => LoaderKind::Vanilla,
    };
    let mut inst = create_instance(
        &cfg.instances_dir(),
        &req.name,
        &req.mc_version,
        loader,
        req.loader_version,
    )
    .map_err(err_str)?;
    if loader != LoaderKind::Vanilla {
        let vid = req
            .visual_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if vid.is_some() {
            inst.visual_id = vid;
            save_instance(&cfg.instances_dir(), &inst).map_err(err_str)?;
        }
    }
    Ok(inst)
}

#[tauri::command]
async fn update_instance(
    req: UpdateInstanceReq,
    state: tauri::State<'_, AppState>,
) -> Result<InstanceConfig, String> {
    let cfg = state.config.lock().await.clone();
    let mut inst = load_instance(&cfg.instances_dir(), &req.id).map_err(err_str)?;
    let trimmed = req.name.trim();
    if !trimmed.is_empty() {
        inst.name = trimmed.to_string();
    }
    inst.java_override = req
        .java_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    inst.max_ram_mb_override = req.max_ram_mb_override.filter(|v| *v >= 512);
    if req.update_visual {
        let next_vid = req
            .visual_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if inst.visual_id != next_vid {
            if let Some(old_vid) = inst.visual_id.clone() {
                remove_visual_file(
                    &state.client,
                    &cfg.instances_dir(),
                    &cfg.cache_dir(),
                    &inst.id,
                    &old_vid,
                )
                .await;
            }
            inst.visual_id = if inst.loader == LoaderKind::Vanilla {
                None
            } else {
                next_vid
            };
        }
    }
    save_instance(&cfg.instances_dir(), &inst).map_err(err_str)?;
    Ok(inst)
}

#[tauri::command]
async fn remove_instance(id: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.lock().await;
    delete_instance(&cfg.instances_dir(), &id).map_err(err_str)
}

#[tauri::command]
async fn get_mc_versions(
    include_snapshots: bool,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let cache_dir = state.config.lock().await.cache_dir();
    let manifest = fetch_version_manifest(&state.client, &cache_dir)
        .await
        .map_err(err_str)?;
    let releases: Vec<String> = manifest
        .versions
        .iter()
        .filter(|v| v.kind == "release")
        .map(|v| v.id.clone())
        .collect();
    *state.cached_releases.lock().await = releases.clone();
    if include_snapshots {
        Ok(manifest.versions.into_iter().map(|v| v.id).collect())
    } else {
        Ok(releases)
    }
}

#[tauri::command]
async fn get_loader_versions(
    loader: String,
    mc_version: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    match loader.to_ascii_lowercase().as_str() {
        "fabric" => fetch_fabric_loader_versions(&state.client, &mc_version)
            .await
            .map_err(err_str),
        "forge" => fetch_forge_versions(&state.client, &mc_version)
            .await
            .map_err(err_str),
        "neoforge" => fetch_neoforge_versions(&state.client, &mc_version)
            .await
            .map_err(err_str),
        _ => Ok(Vec::new()),
    }
}

#[tauri::command]
async fn scan_java(state: tauri::State<'_, AppState>) -> Result<JavaScanReport, String> {
    let (runtimes_dir, custom, cache_dir) = {
        let cfg = state.config.lock().await;
        (cfg.runtimes_dir(), cfg.custom_java_paths.clone(), cfg.cache_dir())
    };
    let mut releases = state.cached_releases.lock().await.clone();
    if releases.is_empty() {
        if let Ok(manifest) = fetch_version_manifest(&state.client, &cache_dir).await {
            releases = manifest
                .versions
                .into_iter()
                .filter(|v| v.kind == "release")
                .map(|v| v.id)
                .collect();
            *state.cached_releases.lock().await = releases.clone();
        }
    }
    let found = tokio::task::spawn_blocking(move || discover_java_runtimes(&runtimes_dir, &custom))
        .await
        .map_err(|e| e.to_string())?;
    Ok(build_scan_report(found, &releases))
}

#[tauri::command]
async fn scan_java_folder(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<JavaScanReport, String> {
    let target = PathBuf::from(path.trim());
    if !target.exists() {
        return Err("Указанная папка не существует".to_string());
    }
    let (custom, runtimes_dir) = {
        let mut cfg = state.config.lock().await;
        if !cfg.custom_java_paths.iter().any(|p| p == &target) {
            cfg.custom_java_paths.push(target.clone());
            let _ = save_config(&cfg);
        }
        (cfg.custom_java_paths.clone(), cfg.runtimes_dir())
    };
    let releases = state.cached_releases.lock().await.clone();
    let found = tokio::task::spawn_blocking(move || {
        let mut extra = scan_folder_recursive(&target, 6);
        let base = discover_java_runtimes(&runtimes_dir, &custom);
        for b in base {
            if !extra.iter().any(|e| e.path == b.path) {
                extra.push(b);
            }
        }
        extra.sort_by(|a, b| b.major.cmp(&a.major));
        extra
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(build_scan_report(found, &releases))
}

#[tauri::command]
async fn add_custom_java(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<JavaScanReport, String> {
    let p = PathBuf::from(path.trim());
    if !p.exists() {
        return Err("Путь не существует".to_string());
    }
    {
        let mut cfg = state.config.lock().await;
        if !cfg.custom_java_paths.iter().any(|x| x == &p) {
            cfg.custom_java_paths.push(p);
            save_config(&cfg).map_err(err_str)?;
        }
    }
    scan_java(state).await
}

#[tauri::command]
async fn remove_custom_java(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<JavaScanReport, String> {
    let p = PathBuf::from(path.trim());
    {
        let mut cfg = state.config.lock().await;
        cfg.custom_java_paths.retain(|x| x != &p);
        save_config(&cfg).map_err(err_str)?;
    }
    scan_java(state).await
}

#[tauri::command]
async fn download_java(
    major: u32,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<JavaRuntime, String> {
    let runtimes_dir = state.config.lock().await.runtimes_dir();
    download_temurin_jre(&state.client, major, &runtimes_dir, progress_sink(app))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn get_instance_content(
    instance_id: String,
    kind: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<InstalledContentItem>, String> {
    let cfg = state.config.lock().await;
    list_installed_content(&cfg.instances_dir(), &instance_id, &kind).map_err(err_str)
}

#[tauri::command]
async fn get_installed_projects(
    instance_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<InstalledProjectRecord>, String> {
    let cfg = state.config.lock().await;
    Ok(list_installed_projects(&cfg.instances_dir(), &instance_id))
}

#[tauri::command]
async fn remove_instance_content(
    instance_id: String,
    kind: String,
    file_name: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let cfg = state.config.lock().await;
    delete_content_file(&cfg.instances_dir(), &instance_id, &kind, &file_name).map_err(err_str)?;
    remove_installed_project_by_file(&cfg.instances_dir(), &instance_id, &kind, &file_name);
    Ok(())
}

#[tauri::command]
async fn toggle_instance_content(
    instance_id: String,
    kind: String,
    file_name: String,
    state: tauri::State<'_, AppState>,
) -> Result<InstalledContentItem, String> {
    let cfg = state.config.lock().await;
    toggle_content_enabled(&cfg.instances_dir(), &instance_id, &kind, &file_name).map_err(err_str)
}

#[tauri::command]
async fn check_instance_mod_updates(
    instance_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ModUpdateItem>, String> {
    let instances_root = state.config.lock().await.instances_dir();
    let inst = load_instance(&instances_root, &instance_id).map_err(err_str)?;
    modrinth::check_mod_updates(
        &state.client,
        &instances_root,
        &instance_id,
        &inst.mc_version,
        inst.loader.as_str(),
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn apply_instance_mod_updates(
    instance_id: String,
    updates: Vec<ModUpdateItem>,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<BatchUpdateResult, String> {
    let instances_root = state.config.lock().await.instances_dir();
    modrinth::apply_mod_updates(
        &state.client,
        &instances_root,
        &instance_id,
        updates,
        progress_sink(app),
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn set_drop_target_instance(
    instance_id: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    *state.drop_target_instance.lock().unwrap() = instance_id.filter(|s| !s.trim().is_empty());
    Ok(())
}

#[tauri::command]
async fn catalog_search(
    query: String,
    project_type: String,
    mc_version: Option<String>,
    loader: Option<String>,
    sort: Option<String>,
    offset: u32,
    state: tauri::State<'_, AppState>,
) -> Result<CatalogSearchResponse, String> {
    modrinth::search(
        &state.client,
        &query,
        &project_type,
        mc_version.as_deref(),
        loader.as_deref(),
        sort.as_deref(),
        offset,
        20,
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn catalog_details(
    project_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<CatalogProjectDetails, String> {
    modrinth::get_project(&state.client, &project_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn catalog_versions(
    project_id: String,
    mc_version: Option<String>,
    loader: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<CatalogVersionFile>, String> {
    modrinth::get_versions(
        &state.client,
        &project_id,
        mc_version.as_deref(),
        loader.as_deref(),
    )
    .await
    .map_err(err_str)
}

#[tauri::command]
async fn catalog_install(
    instance_id: String,
    project_id: String,
    version_id: Option<String>,
    project_type: String,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<InstallResult, String> {
    let instances_root = state.config.lock().await.instances_dir();
    let (mc_ver, loader_str) = if project_type == "modpack" {
        (String::new(), String::new())
    } else {
        let inst = load_instance(&instances_root, &instance_id).map_err(err_str)?;
        (inst.mc_version, inst.loader.as_str().to_string())
    };

    let res = modrinth::install_content(
        &state.client,
        &instances_root,
        &instance_id,
        &project_id,
        version_id.as_deref(),
        &project_type,
        &mc_ver,
        &loader_str,
        progress_sink(app),
    )
    .await
    .map_err(err_str)?;

    if res.created_instance_id.is_none() && !res.file_name.is_empty() {
        let _ = record_installed_project(
            &instances_root,
            &instance_id,
            InstalledProjectRecord {
                project_id,
                version_id,
                file_name: res.file_name.clone(),
                kind: if project_type == "resourcepack" {
                    "resourcepack".to_string()
                } else {
                    "mod".to_string()
                },
            },
        );
    }

    Ok(res)
}

#[tauri::command]
async fn catalog_install_deps_all(
    instance_id: String,
    deps: Vec<ResolvedDependency>,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<BatchDepResult, String> {
    let instances_root = state.config.lock().await.instances_dir();
    let inst = load_instance(&instances_root, &instance_id).map_err(err_str)?;
    let mut result = BatchDepResult {
        installed: Vec::new(),
        blocked: Vec::new(),
        failed: Vec::new(),
    };
    for dep in deps {
        if dep.already_installed || dep.dep_type == "incompatible" {
            continue;
        }
        let res = modrinth::install_content(
            &state.client,
            &instances_root,
            &instance_id,
            &dep.project_id,
            dep.version_id.as_deref(),
            "mod",
            &inst.mc_version,
            inst.loader.as_str(),
            progress_sink(app.clone()),
        )
        .await;
        match res {
            Ok(ir) => {
                let _ = record_installed_project(
                    &instances_root,
                    &instance_id,
                    InstalledProjectRecord {
                        project_id: dep.project_id,
                        version_id: dep.version_id,
                        file_name: ir.file_name.clone(),
                        kind: "mod".to_string(),
                    },
                );
                result.installed.push(ir.file_name);
            }
            Err(e) => result.failed.push((dep.name, err_str(e))),
        }
    }
    Ok(result)
}

#[tauri::command]
async fn launch_instance(
    instance_id: String,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<LaunchOutcome, String> {
    if state.running.lock().unwrap().is_some() {
        return Err("Minecraft уже запущен".to_string());
    }
    let mut cfg = state.config.lock().await.clone();
    let mut inst = load_instance(&cfg.instances_dir(), &instance_id).map_err(err_str)?;

    let (mut child, outcome) = prepare_and_launch(
        &state.client,
        &mut cfg,
        &mut inst,
        progress_sink(app.clone()),
    )
    .await
    .map_err(err_str)?;

    // Save last_instance_id
    *state.config.lock().await = cfg.clone();
    let _ = save_config(&cfg);

    let logs = Arc::new(Mutex::new(VecDeque::<String>::with_capacity(400)));

    // Pipe stdout
    if let Some(stdout) = child.stdout.take() {
        let app_c = app.clone();
        let logs_c = logs.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                {
                    let mut q = logs_c.lock().unwrap();
                    if q.len() >= 400 {
                        q.pop_front();
                    }
                    q.push_back(line.clone());
                }
                let _ = app_c.emit("mc-log", &line);
            }
        });
    }
    // Pipe stderr
    if let Some(stderr) = child.stderr.take() {
        let app_c = app.clone();
        let logs_c = logs.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                let tagged = format!("[stderr] {line}");
                {
                    let mut q = logs_c.lock().unwrap();
                    if q.len() >= 400 {
                        q.pop_front();
                    }
                    q.push_back(tagged.clone());
                }
                let _ = app_c.emit("mc-log", &tagged);
            }
        });
    }

    let child_arc = Arc::new(Mutex::new(Some(child)));
    *state.running.lock().unwrap() = Some(RunningGame {
        instance_id: instance_id.clone(),
        pid: outcome.pid,
        child: child_arc.clone(),
        logs,
    });

    // Update Discord RPC to show the active Minecraft build + session timer
    let game_start_ts = unix_now_secs();
    let rpc_details = if cfg.lang == "en" {
        format!("Playing {}", inst.name)
    } else {
        format!("Играет в {}", inst.name)
    };
    let rpc_state = format!("MC {} · {}", inst.mc_version, inst.loader.display());
    state.rpc.set_activity(rpc_details, rpc_state, game_start_ts);

    // Watcher thread: snapshot tuned OpenOptimize config, clear running state & auto-restore window from tray
    let app_w = app.clone();
    let exited_inst_id = instance_id.clone();
    let instances_root_snap = cfg.instances_dir();
    let shared_dir_snap = cfg.shared_dir();
    let rpc_lang_exit = cfg.lang.clone();
    let rpc_handle_exit = state.rpc.clone();
    let app_start_exit = state.app_start_ts;
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(750));
        let exited = {
            let mut guard = child_arc.lock().unwrap();
            match guard.as_mut() {
                Some(ch) => match ch.try_wait() {
                    Ok(Some(status)) => Some(status.code().unwrap_or(-1)),
                    Ok(None) => None,
                    Err(_) => Some(-1),
                },
                None => Some(-1),
            }
        };
        if let Some(code) = exited {
            snapshot_shared_profile(&instances_root_snap, &shared_dir_snap, &exited_inst_id);
            let back = menu_rpc_activity(&rpc_lang_exit, app_start_exit);
            rpc_handle_exit.set_activity(back.details, back.state, back.start_ts);
            if let Some(st) = app_w.try_state::<AppState>() {
                *st.running.lock().unwrap() = None;
            }
            let _ = app_w.emit("mc-exited", code);
            if let Some(win) = app_w.get_webview_window("main") {
                if !win.is_visible().unwrap_or(true) {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                    let _ = win.eval("window.__olSetWindowVisible && window.__olSetWindowVisible(true)");
                }
            }
            break;
        }
    });

    Ok(outcome)
}

#[tauri::command]
async fn kill_game(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let child_arc = state.running.lock().unwrap().as_ref().map(|g| g.child.clone());
    if let Some(arc) = child_arc {
        if let Some(mut ch) = arc.lock().unwrap().take() {
            let _ = ch.kill();
        }
    }
    Ok(())
}

#[tauri::command]
async fn get_game_status(state: tauri::State<'_, AppState>) -> Result<GameStatus, String> {
    Ok(current_game_status(&state))
}

#[tauri::command]
async fn open_path(
    target: String,
    instance_id: Option<String>,
    sub: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let path = if let Some(id) = instance_id {
        let base = instance_dir(&state.config.lock().await.instances_dir(), &id);
        match sub.as_deref() {
            Some(s) if !s.is_empty() && !s.contains("..") => base.join(s),
            _ => base,
        }
    } else {
        PathBuf::from(target)
    };
    let _ = std::fs::create_dir_all(&path);
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Не удалось открыть папку: {e}"))?;
    Ok(())
}

/// Opens Modrinth inside a secondary WebView2 window owned by OpenLauncher (no external browser).
#[tauri::command]
async fn open_inapp_browser(url: String, title: Option<String>, app: AppHandle) -> Result<(), String> {
    let parsed = url::Url::parse(&url).map_err(|e| format!("Некорректный URL: {e}"))?;
    let host = parsed.host_str().unwrap_or("");
    let allowed = matches!(host, "modrinth.com" | "www.modrinth.com");
    if !allowed || parsed.scheme() != "https" {
        return Err(format!("Встроенное окно разрешено только для Modrinth: {host}"));
    }

    if let Some(existing) = app.get_webview_window("catalog-browser") {
        let _ = existing.navigate(parsed);
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "catalog-browser", WebviewUrl::External(parsed))
        .title(title.unwrap_or_else(|| "OpenLauncher — Каталог".to_string()))
        .inner_size(1160.0, 760.0)
        .center()
        .build()
        .map_err(|e| format!("Не удалось открыть встроенное окно: {e}"))?;
    Ok(())
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Открыть OpenLauncher", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &sep, &quit])?;
    let icon = tauri::image::Image::from_bytes(TRAY_ICON_PNG)?;

    TrayIconBuilder::with_id("ol-tray")
        .icon(icon)
        .tooltip("OpenLauncher")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                    let _ = win.eval("window.__olSetWindowVisible && window.__olSetWindowVisible(true)");
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                    let _ = win.eval("window.__olSetWindowVisible && window.__olSetWindowVisible(true)");
                }
            }
        })
        .build(app)?;
    Ok(())
}

fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn main() {
    let (cfg, setup_completed) = load_config();
    let client = build_http_client().expect("failed building http client");
    let app_start_ts = unix_now_secs();
    let rpc = DiscordRpcHandle::spawn(
        cfg.discord_rpc_enabled,
        cfg.discord_app_id.clone(),
        cfg.discord_rpc_image_url.clone(),
        menu_rpc_activity(&cfg.lang, app_start_ts),
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            config: AsyncMutex::new(cfg),
            setup_completed: Mutex::new(setup_completed),
            client,
            running: Mutex::new(None),
            cached_releases: AsyncMutex::new(Vec::new()),
            cached_visuals: AsyncMutex::new(None),
            drop_target_instance: Mutex::new(None),
            rpc,
            app_start_ts,
        })
        .setup(|app| {
            setup_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let state = window.app_handle().state::<AppState>();
                    let game_active = state.running.lock().unwrap().is_some();
                    let hide_to_tray = state
                        .config
                        .try_lock()
                        .map(|c| c.close_to_tray)
                        .unwrap_or(true);
                    if hide_to_tray || game_active {
                        api.prevent_close();
                        if let Some(wv) = window.app_handle().get_webview_window("main") {
                            let _ = wv.eval("window.__olSetWindowVisible && window.__olSetWindowVisible(false)");
                        }
                        let _ = window.hide();
                    }
                }
                WindowEvent::DragDrop(ev) => match ev {
                    DragDropEvent::Enter { .. } => {
                        let _ = window.app_handle().emit("ol-drag-state", true);
                    }
                    DragDropEvent::Leave => {
                        let _ = window.app_handle().emit("ol-drag-state", false);
                    }
                    DragDropEvent::Drop { paths, .. } => {
                        let app = window.app_handle().clone();
                        let _ = app.emit("ol-drag-state", false);
                        let paths_owned = paths.clone();
                        tauri::async_runtime::spawn(async move {
                            let state = app.state::<AppState>();
                            let (instances_root, fallback_id, preferred_id) = {
                                let cfg = state.config.lock().await;
                                let pref = state.drop_target_instance.lock().unwrap().clone();
                                (cfg.instances_dir(), cfg.last_instance_id.clone(), pref)
                            };
                            let target_id = preferred_id
                                .filter(|id| load_instance(&instances_root, id).is_ok())
                                .or_else(|| {
                                    fallback_id
                                        .filter(|id| load_instance(&instances_root, id).is_ok())
                                })
                                .or_else(|| {
                                    list_instances(&instances_root)
                                        .ok()
                                        .and_then(|v| v.into_iter().next().map(|i| i.id))
                                });

                            let mut payload = DropResultPayload {
                                imported_instances: Vec::new(),
                                installed_mods: Vec::new(),
                                installed_packs: Vec::new(),
                                errors: Vec::new(),
                            };

                            for path in paths_owned {
                                let fname = path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| path.to_string_lossy().to_string());
                                let lower = fname.to_ascii_lowercase();

                                if lower.ends_with(".mrpack") {
                                    match import_instance_pack(
                                        &state.client,
                                        &instances_root,
                                        &path,
                                        progress_sink(app.clone()),
                                    )
                                    .await
                                    {
                                        Ok(inst) => payload.imported_instances.push(inst.name),
                                        Err(e) => payload.errors.push(format!("{fname}: {e:#}")),
                                    }
                                } else if lower.ends_with(".zip") {
                                    match classify_zip_file(&path) {
                                        "pack" => {
                                            match import_instance_pack(
                                                &state.client,
                                                &instances_root,
                                                &path,
                                                progress_sink(app.clone()),
                                            )
                                            .await
                                            {
                                                Ok(inst) => {
                                                    payload.imported_instances.push(inst.name)
                                                }
                                                Err(e) => {
                                                    payload.errors.push(format!("{fname}: {e:#}"))
                                                }
                                            }
                                        }
                                        "resourcepack" => match target_id.as_deref() {
                                            Some(tid) => {
                                                match install_local_content_file(
                                                    &instances_root,
                                                    tid,
                                                    &path,
                                                    "resourcepack",
                                                ) {
                                                    Ok(item) => payload
                                                        .installed_packs
                                                        .push(item.file_name),
                                                    Err(e) => payload
                                                        .errors
                                                        .push(format!("{fname}: {e:#}")),
                                                }
                                            }
                                            None => payload.errors.push(format!(
                                                "{fname}: сначала создай сборку"
                                            )),
                                        },
                                        _ => payload.errors.push(format!(
                                            "{fname}: неподдерживаемый ZIP"
                                        )),
                                    }
                                } else if lower.ends_with(".jar") || lower.ends_with(".jar.disabled")
                                {
                                    match target_id.as_deref() {
                                        Some(tid) => {
                                            match install_local_content_file(
                                                &instances_root,
                                                tid,
                                                &path,
                                                "mod",
                                            ) {
                                                Ok(item) => {
                                                    payload.installed_mods.push(item.file_name)
                                                }
                                                Err(e) => {
                                                    payload.errors.push(format!("{fname}: {e:#}"))
                                                }
                                            }
                                        }
                                        None => payload
                                            .errors
                                            .push(format!("{fname}: сначала создай сборку")),
                                    }
                                } else {
                                    payload
                                        .errors
                                        .push(format!("{fname}: ожидается .jar / .mrpack / .zip"));
                                }
                            }

                            let _ = app.emit("ol-drop-result", &payload);
                        });
                    }
                    _ => {}
                },
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            pick_folder,
            pick_java_file,
            pick_save_mrpack,
            pick_import_pack,
            export_instance,
            import_pack,
            get_bootstrap_state,
            complete_first_run,
            save_settings,
            set_lang,
            get_discord_rpc_status,
            get_openoptimize_sources,
            apply_openoptimize_profile,
            get_player_skin,
            add_account,
            remove_account,
            set_active_account,
            get_instances,
            get_visuals_catalog,
            install_instance_visual,
            create_new_instance,
            update_instance,
            remove_instance,
            get_mc_versions,
            get_loader_versions,
            scan_java,
            scan_java_folder,
            add_custom_java,
            remove_custom_java,
            download_java,
            get_instance_content,
            get_installed_projects,
            remove_instance_content,
            toggle_instance_content,
            check_instance_mod_updates,
            apply_instance_mod_updates,
            set_drop_target_instance,
            catalog_search,
            catalog_details,
            catalog_versions,
            catalog_install,
            catalog_install_deps_all,
            launch_instance,
            kill_game,
            get_game_status,
            open_path,
            open_inapp_browser,
        ])
        .run(tauri::generate_context!())
        .expect("error running OpenLauncher");
}
