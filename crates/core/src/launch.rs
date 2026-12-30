use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::config::LauncherConfig;
use crate::downloader::{download_batch, download_file_verified, extract_zip_safe, DownloadTask};
use crate::instances::{ensure_instance_dirs, instance_dir, save_instance, InstanceConfig, LoaderKind};
use crate::java::{discover_java_runtimes, find_best_runtime, probe_java_runtime, required_java_major_for_mc};
use crate::meta::{
    fetch_fabric_loader_versions, fetch_fabric_profile_json, fetch_forge_versions,
    fetch_neoforge_versions, fetch_vanilla_version_json, fetch_version_manifest,
    merge_version_json,
};
use crate::{ProgressEvent, ProgressSink};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchOutcome {
    pub pid: u32,
    pub java_path: String,
    pub java_version: String,
    pub version_id: String,
}

pub async fn prepare_and_launch(
    client: &Client,
    cfg: &mut LauncherConfig,
    instance: &mut InstanceConfig,
    progress: ProgressSink,
) -> Result<(Child, LaunchOutcome)> {
    let account = cfg
        .current_account()
        .cloned()
        .context("Добавьте offline-аккаунт на вкладке Home перед запуском")?;

    cfg.ensure_layout()?;
    let inst_dir = instance_dir(&cfg.instances_dir(), &instance.id);
    ensure_instance_dirs(&inst_dir)?;

    progress(ProgressEvent {
        task: "launch".to_string(),
        message: "Загрузка манифеста Mojang...".to_string(),
        done: 0,
        total: 5,
    });
    let manifest = fetch_version_manifest(client, &cfg.cache_dir()).await?;
    let vanilla_json =
        fetch_vanilla_version_json(client, &manifest, &instance.mc_version, &cfg.versions_dir())
            .await?;

    let required_java = vanilla_json
        .pointer("/javaVersion/majorVersion")
        .and_then(Value::as_u64)
        .map(|n| n as u32)
        .unwrap_or_else(|| required_java_major_for_mc(&instance.mc_version));

    // Resolve Java runtime
    let java_rt = if let Some(override_path) = &instance.java_override {
        probe_java_runtime(override_path, "Override")
            .with_context(|| format!("Указанная Java не найдена: {}", override_path.display()))?
    } else {
        let runtimes = discover_java_runtimes(&cfg.runtimes_dir(), &cfg.custom_java_paths);
        find_best_runtime(&runtimes, required_java, &instance.mc_version).with_context(|| {
            format!(
                "Для Minecraft {} нужна Java {}. Откройте Settings → Java и выберите папку или скачайте Java {}.",
                instance.mc_version, required_java, required_java
            )
        })?
    };

    // Resolve version JSON (Vanilla / Fabric / Forge)
    progress(ProgressEvent {
        task: "launch".to_string(),
        message: format!("Подготовка профиля {}...", instance.loader.display()),
        done: 1,
        total: 5,
    });

    let (version_id, effective_json) = match instance.loader {
        LoaderKind::Vanilla => (instance.mc_version.clone(), vanilla_json.clone()),
        LoaderKind::Fabric => {
            let loader_ver = match &instance.loader_version {
                Some(v) if !v.is_empty() => v.clone(),
                _ => {
                    let list = fetch_fabric_loader_versions(client, &instance.mc_version).await?;
                    let first = list
                        .into_iter()
                        .next()
                        .with_context(|| format!("Нет Fabric для {}", instance.mc_version))?;
                    instance.loader_version = Some(first.clone());
                    save_instance(&cfg.instances_dir(), instance)?;
                    first
                }
            };
            let (id, child) = fetch_fabric_profile_json(
                client,
                &instance.mc_version,
                &loader_ver,
                &cfg.versions_dir(),
            )
            .await?;
            (id, merge_version_json(&vanilla_json, &child))
        }
        LoaderKind::Forge => {
            let forge_ver = match &instance.loader_version {
                Some(v) if !v.is_empty() => v.clone(),
                _ => {
                    let list = fetch_forge_versions(client, &instance.mc_version).await?;
                    let first = list
                        .into_iter()
                        .next()
                        .with_context(|| format!("Нет Forge для {}", instance.mc_version))?;
                    instance.loader_version = Some(first.clone());
                    save_instance(&cfg.instances_dir(), instance)?;
                    first
                }
            };
            let (id, child) = install_forge_profile(
                client,
                &cfg.shared_dir(),
                &cfg.versions_dir(),
                &java_rt.console_exe,
                &instance.mc_version,
                &forge_ver,
                progress.clone(),
            )
            .await?;
            (id, merge_version_json(&vanilla_json, &child))
        }
        LoaderKind::NeoForge => {
            let nf_ver = match &instance.loader_version {
                Some(v) if !v.is_empty() => v.clone(),
                _ => {
                    let list = fetch_neoforge_versions(client, &instance.mc_version).await?;
                    let first = list
                        .into_iter()
                        .next()
                        .with_context(|| format!("Нет NeoForge для {}", instance.mc_version))?;
                    instance.loader_version = Some(first.clone());
                    save_instance(&cfg.instances_dir(), instance)?;
                    first
                }
            };
            let (id, child) = install_neoforge_profile(
                client,
                &cfg.shared_dir(),
                &cfg.versions_dir(),
                &java_rt.console_exe,
                &instance.mc_version,
                &nf_ver,
                progress.clone(),
            )
            .await?;
            (id, merge_version_json(&vanilla_json, &child))
        }
    };

    // Ensure vanilla client jar (shared/versions/<mc>/<mc>.jar)
    let client_jar_path = cfg
        .versions_dir()
        .join(&instance.mc_version)
        .join(format!("{}.jar", instance.mc_version));
    if let Some(dl) = vanilla_json.pointer("/downloads/client") {
        let url = dl.get("url").and_then(Value::as_str).unwrap_or_default();
        let sha1 = dl.get("sha1").and_then(Value::as_str);
        if !url.is_empty() {
            progress(ProgressEvent {
                task: "launch".to_string(),
                message: format!("Проверка клиента {}.jar...", instance.mc_version),
                done: 2,
                total: 5,
            });
            download_file_verified(client, url, &client_jar_path, sha1, None).await?;
        }
    }

    // Download libraries & collect classpath + native JARs
    progress(ProgressEvent {
        task: "launch".to_string(),
        message: "Проверка библиотек...".to_string(),
        done: 3,
        total: 5,
    });
    let (classpath_entries, native_jars) = download_libraries(
        client,
        &effective_json,
        &cfg.libraries_dir(),
        progress.clone(),
    )
    .await?;

    // Extract native DLLs to isolated instance/natives/
    let natives_dir = inst_dir.join("natives");
    let _ = std::fs::remove_dir_all(&natives_dir);
    std::fs::create_dir_all(&natives_dir)?;
    for jar in &native_jars {
        if jar.is_file() {
            let _ = extract_natives_from_jar(jar, &natives_dir);
        }
    }

    // Download asset index & assets into shared/assets/
    progress(ProgressEvent {
        task: "launch".to_string(),
        message: "Проверка ассетов...".to_string(),
        done: 4,
        total: 5,
    });
    let asset_index_id = download_assets(
        client,
        &vanilla_json,
        &cfg.assets_dir(),
        progress.clone(),
    )
    .await?;

    // Build classpath
    let mut cp = classpath_entries;
    cp.push(client_jar_path.clone());
    // Deduplicate while preserving order
    let mut seen_cp = HashSet::new();
    let cp_joined = cp
        .into_iter()
        .filter(|p| seen_cp.insert(p.to_string_lossy().to_lowercase()))
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(";");

    let main_class = effective_json
        .get("mainClass")
        .and_then(Value::as_str)
        .unwrap_or("net.minecraft.client.main.Main");

    let max_ram = instance.max_ram_mb_override.unwrap_or(cfg.jvm.max_ram_mb);
    let min_ram = cfg.jvm.min_ram_mb.min(max_ram);

    let mut jvm_args = vec![
        format!("-Xms{min_ram}M"),
        format!("-Xmx{max_ram}M"),
        format!("-Djava.library.path={}", natives_dir.display()),
        "-Dorg.lwjgl.librarypath=".to_string() + &natives_dir.to_string_lossy(),
    ];
    let extra_args_src = instance
        .extra_jvm_args_override
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cfg.jvm.extra_args);
    for token in split_args(extra_args_src) {
        jvm_args.push(token);
    }

    let substitute = |s: &str| -> String {
        s.replace("${auth_player_name}", &account.name)
            .replace("${version_name}", &version_id)
            .replace("${game_directory}", &inst_dir.to_string_lossy())
            .replace("${assets_root}", &cfg.assets_dir().to_string_lossy())
            .replace("${assets_index_name}", &asset_index_id)
            .replace("${auth_uuid}", &account.uuid)
            .replace("${auth_access_token}", "0")
            .replace("${clientid}", "0")
            .replace("${auth_xuid}", "0")
            .replace("${user_type}", "legacy")
            .replace("${version_type}", "release")
            .replace("${natives_directory}", &natives_dir.to_string_lossy())
            .replace("${launcher_name}", "OpenLauncher")
            .replace("${launcher_version}", crate::APP_VERSION)
            .replace("${classpath}", &cp_joined)
            .replace("${library_directory}", &cfg.libraries_dir().to_string_lossy())
            .replace("${classpath_separator}", ";")
            .replace("${user_properties}", "{}")
            .replace("${resolution_width}", &cfg.jvm.window_width.to_string())
            .replace("${resolution_height}", &cfg.jvm.window_height.to_string())
    };

    // Append JSON JVM args if present
    let mut has_cp_arg = false;
    if let Some(arr) = effective_json.pointer("/arguments/jvm").and_then(Value::as_array) {
        for item in arr {
            for raw in eval_arg_entry(item, cfg.jvm.fullscreen) {
                let s = substitute(&raw);
                if s == "-cp" {
                    has_cp_arg = true;
                }
                jvm_args.push(s);
            }
        }
    }
    if !has_cp_arg {
        jvm_args.push("-cp".to_string());
        jvm_args.push(cp_joined.clone());
    }

    let mut game_args = Vec::new();
    if let Some(arr) = effective_json.pointer("/arguments/game").and_then(Value::as_array) {
        for item in arr {
            for raw in eval_arg_entry(item, cfg.jvm.fullscreen) {
                game_args.push(substitute(&raw));
            }
        }
    } else if let Some(legacy) = effective_json.get("minecraftArguments").and_then(Value::as_str) {
        for part in legacy.split_whitespace() {
            game_args.push(substitute(part));
        }
    }

    if cfg.jvm.fullscreen && !game_args.iter().any(|a| a == "--fullscreen") {
        game_args.push("--fullscreen".to_string());
    } else if !cfg.jvm.fullscreen && !game_args.iter().any(|a| a == "--width") {
        game_args.push("--width".to_string());
        game_args.push(cfg.jvm.window_width.to_string());
        game_args.push("--height".to_string());
        game_args.push(cfg.jvm.window_height.to_string());
    }

    // Always bundle OpenOptimize + required Fabric deps into supported Fabric builds (no user toggle required).
    if crate::openoptimize_bundle::is_supported(instance.loader, &instance.mc_version) {
        let _ = crate::openoptimize_bundle::ensure_bundled_openoptimize(
            client,
            &cfg.instances_dir(),
            &instance.id,
            &instance.mc_version,
            instance.loader,
            progress.clone(),
        )
        .await?;

        // Auto-apply saved OpenOptimize profile if this instance has no config yet.
        if cfg.auto_apply_openoptimize {
            let target_cfg =
                crate::openoptimize_bundle::instance_config_path(&cfg.instances_dir(), &instance.id);
            let shared_cfg = crate::openoptimize_bundle::shared_profile_path(&cfg.shared_dir());
            if !target_cfg.is_file() && shared_cfg.is_file() {
                let _ = crate::openoptimize_bundle::import_openoptimize_settings(
                    &cfg.instances_dir(),
                    &cfg.shared_dir(),
                    "__shared__",
                    &instance.id,
                );
            }
        }
    }

    // Ensure selected Visuals pack is downloaded from Modrinth into instances/<id>/mods/.
    if let Some(vid) = instance
        .visual_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if instance.loader != LoaderKind::Vanilla {
            let _ = crate::visuals::ensure_visual_installed(
                client,
                &cfg.instances_dir(),
                &cfg.cache_dir(),
                &instance.id,
                vid,
                &instance.mc_version,
                instance.loader,
                progress.clone(),
            )
            .await?;
        }
    }

    // Use java.exe with CREATE_NO_WINDOW so logs pipe cleanly without popping a black console.
    let mut cmd = Command::new(&java_rt.console_exe);
    cmd.current_dir(&inst_dir)
        .args(&jvm_args)
        .arg(main_class)
        .args(&game_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let child = cmd
        .spawn()
        .with_context(|| format!("Не удалось запустить {}", java_rt.console_exe.display()))?;
    let pid = child.id();

    instance.last_played = Some(chrono::Utc::now().to_rfc3339());
    let _ = save_instance(&cfg.instances_dir(), instance);
    cfg.last_instance_id = Some(instance.id.clone());

    progress(ProgressEvent {
        task: "launch".to_string(),
        message: format!("Запущен {version_id} (PID {pid})"),
        done: 5,
        total: 5,
    });

    Ok((
        child,
        LaunchOutcome {
            pid,
            java_path: java_rt.path.to_string_lossy().to_string(),
            java_version: java_rt.version_str,
            version_id,
        },
    ))
}

async fn install_forge_profile(
    client: &Client,
    shared_dir: &Path,
    versions_dir: &Path,
    java_exe: &Path,
    mc_version: &str,
    forge_version: &str,
    progress: ProgressSink,
) -> Result<(String, Value)> {
    let expected_id = format!("{mc_version}-forge-{forge_version}");
    let expected_json = versions_dir
        .join(&expected_id)
        .join(format!("{expected_id}.json"));
    if expected_json.is_file() {
        let raw = std::fs::read_to_string(&expected_json)?;
        return Ok((expected_id, serde_json::from_str(&raw)?));
    }

    // Create minimal launcher_profiles.json expected by Forge installer.
    let lp_path = shared_dir.join("launcher_profiles.json");
    if !lp_path.exists() {
        std::fs::write(&lp_path, r#"{"profiles":{},"selectedProfile":""}"#)?;
    }

    let installer_url = format!(
        "https://maven.minecraftforge.net/net/minecraftforge/forge/{mc_version}-{forge_version}/forge-{mc_version}-{forge_version}-installer.jar"
    );
    let installer_jar = shared_dir
        .join("cache")
        .join(format!("forge-{mc_version}-{forge_version}-installer.jar"));

    progress(ProgressEvent {
        task: "forge".to_string(),
        message: format!("Скачивание установщика Forge {forge_version}..."),
        done: 1,
        total: 3,
    });
    download_file_verified(client, &installer_url, &installer_jar, None, None)
        .await
        .with_context(|| format!("Не удалось скачать Forge installer ({installer_url})"))?;

    progress(ProgressEvent {
        task: "forge".to_string(),
        message: "Установка Forge (может занять минуту)...".to_string(),
        done: 2,
        total: 3,
    });

    let java_clone = java_exe.to_path_buf();
    let jar_clone = installer_jar.clone();
    let shared_clone = shared_dir.to_path_buf();
    let output = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(&java_clone);
        cmd.current_dir(&shared_clone)
            .arg("-jar")
            .arg(&jar_clone)
            .arg("--installClient")
            .arg(&shared_clone);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.output()
    })
    .await??;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        bail!("Ошибка установки Forge:\n{out}\n{err}");
    }

    // Locate installed forge JSON (older versions use slightly different naming).
    let json_path = if expected_json.is_file() {
        expected_json
    } else {
        std::fs::read_dir(versions_dir)?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains(mc_version) && name.to_lowercase().contains("forge"))
            .find_map(|name| {
                let p = versions_dir.join(&name).join(format!("{name}.json"));
                p.is_file().then_some(p)
            })
            .with_context(|| format!("После установки Forge не найден profile JSON для {mc_version}-{forge_version}"))?
    };

    let id = json_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(expected_id);
    let raw = std::fs::read_to_string(&json_path)?;
    progress(ProgressEvent {
        task: "forge".to_string(),
        message: format!("Forge {id} готов"),
        done: 3,
        total: 3,
    });
    Ok((id, serde_json::from_str(&raw)?))
}

async fn install_neoforge_profile(
    client: &Client,
    shared_dir: &Path,
    versions_dir: &Path,
    java_exe: &Path,
    mc_version: &str,
    neoforge_version: &str,
    progress: ProgressSink,
) -> Result<(String, Value)> {
    let expected_id = format!("neoforge-{neoforge_version}");
    let expected_json = versions_dir
        .join(&expected_id)
        .join(format!("{expected_id}.json"));
    if expected_json.is_file() {
        let raw = std::fs::read_to_string(&expected_json)?;
        return Ok((expected_id, serde_json::from_str(&raw)?));
    }

    let lp_path = shared_dir.join("launcher_profiles.json");
    if !lp_path.exists() {
        std::fs::write(&lp_path, r#"{"profiles":{},"selectedProfile":""}"#)?;
    }

    let installer_url = format!(
        "https://maven.neoforged.net/releases/net/neoforged/neoforge/{neoforge_version}/neoforge-{neoforge_version}-installer.jar"
    );
    let installer_jar = shared_dir
        .join("cache")
        .join(format!("neoforge-{neoforge_version}-installer.jar"));

    progress(ProgressEvent {
        task: "neoforge".to_string(),
        message: format!("Скачивание установщика NeoForge {neoforge_version}..."),
        done: 1,
        total: 3,
    });
    download_file_verified(client, &installer_url, &installer_jar, None, None)
        .await
        .with_context(|| format!("Не удалось скачать NeoForge installer ({installer_url})"))?;

    progress(ProgressEvent {
        task: "neoforge".to_string(),
        message: "Установка NeoForge (может занять минуту)...".to_string(),
        done: 2,
        total: 3,
    });

    let java_clone = java_exe.to_path_buf();
    let jar_clone = installer_jar.clone();
    let shared_clone = shared_dir.to_path_buf();
    let output = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(&java_clone);
        cmd.current_dir(&shared_clone)
            .arg("-jar")
            .arg(&jar_clone)
            .arg("--installClient")
            .arg(&shared_clone);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.output()
    })
    .await??;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        bail!("Ошибка установки NeoForge:\n{out}\n{err}");
    }

    let json_path = if expected_json.is_file() {
        expected_json
    } else {
        std::fs::read_dir(versions_dir)?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.to_lowercase().contains("neoforge") && name.contains(neoforge_version))
            .find_map(|name| {
                let p = versions_dir.join(&name).join(format!("{name}.json"));
                p.is_file().then_some(p)
            })
            .with_context(|| {
                format!(
                    "После установки NeoForge не найден profile JSON для {mc_version} / {neoforge_version}"
                )
            })?
    };

    let id = json_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(expected_id);
    let raw = std::fs::read_to_string(&json_path)?;
    progress(ProgressEvent {
        task: "neoforge".to_string(),
        message: format!("NeoForge {id} готов"),
        done: 3,
        total: 3,
    });
    Ok((id, serde_json::from_str(&raw)?))
}

async fn download_libraries(
    client: &Client,
    version_json: &Value,
    libraries_dir: &Path,
    progress: ProgressSink,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut classpath = Vec::new();
    let mut native_jars = Vec::new();
    let mut tasks = Vec::new();

    let Some(libs) = version_json.get("libraries").and_then(Value::as_array) else {
        return Ok((classpath, native_jars));
    };

    for lib in libs {
        if !rules_allow(lib.get("rules"), false) {
            continue;
        }
        let name = lib.get("name").and_then(Value::as_str).unwrap_or("");

        // 1. Standard artifact
        if let Some(artifact) = lib.pointer("/downloads/artifact") {
            let rel = artifact.get("path").and_then(Value::as_str).unwrap_or("");
            let url = artifact.get("url").and_then(Value::as_str).unwrap_or("");
            let sha1 = artifact.get("sha1").and_then(Value::as_str).map(String::from);
            if !rel.is_empty() {
                let dest = libraries_dir.join(rel.replace('/', "\\"));
                if !url.is_empty() {
                    tasks.push(DownloadTask {
                        url: url.to_string(),
                        dest: dest.clone(),
                        sha1,
                        sha512: None,
                        label: rel.rsplit('/').next().unwrap_or(rel).to_string(),
                    });
                }
                if name.contains(":natives-windows") || rel.contains("natives-windows") {
                    native_jars.push(dest.clone());
                }
                classpath.push(dest);
            }
        } else if !name.is_empty() {
            // Maven coordinate fallback (used by Fabric / older Forge)
            if let Some(rel) = maven_coord_to_path(name) {
                let dest = libraries_dir.join(rel.replace('/', "\\"));
                let base_url = lib
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("https://libraries.minecraft.net/");
                let sep = if base_url.ends_with('/') { "" } else { "/" };
                if !dest.is_file() {
                    tasks.push(DownloadTask {
                        url: format!("{base_url}{sep}{rel}"),
                        dest: dest.clone(),
                        sha1: None,
                        sha512: None,
                        label: name.to_string(),
                    });
                }
                classpath.push(dest);
            }
        }

        // 2. Legacy natives.windows classifier
        if let Some(classifier_key) = lib.pointer("/natives/windows").and_then(Value::as_str) {
            let key = classifier_key.replace("${arch}", "64");
            if let Some(native_art) = lib
                .pointer(&format!("/downloads/classifiers/{key}"))
                .or_else(|| lib.pointer("/downloads/classifiers/natives-windows"))
            {
                let rel = native_art.get("path").and_then(Value::as_str).unwrap_or("");
                let url = native_art.get("url").and_then(Value::as_str).unwrap_or("");
                let sha1 = native_art.get("sha1").and_then(Value::as_str).map(String::from);
                if !rel.is_empty() && !url.is_empty() {
                    let dest = libraries_dir.join(rel.replace('/', "\\"));
                    tasks.push(DownloadTask {
                        url: url.to_string(),
                        dest: dest.clone(),
                        sha1,
                        sha512: None,
                        label: rel.rsplit('/').next().unwrap_or(rel).to_string(),
                    });
                    native_jars.push(dest);
                }
            }
        }
    }

    download_batch(client, tasks, 12, "libraries", progress).await?;
    Ok((classpath, native_jars))
}

async fn download_assets(
    client: &Client,
    version_json: &Value,
    assets_dir: &Path,
    progress: ProgressSink,
) -> Result<String> {
    let Some(asset_index) = version_json.get("assetIndex") else {
        return Ok("legacy".to_string());
    };
    let id = asset_index
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("legacy")
        .to_string();
    let url = asset_index
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let sha1 = asset_index.get("sha1").and_then(Value::as_str);

    let index_path = assets_dir.join("indexes").join(format!("{id}.json"));
    if !url.is_empty() {
        download_file_verified(client, url, &index_path, sha1, None).await?;
    }
    if !index_path.is_file() {
        return Ok(id);
    }
    let raw = std::fs::read_to_string(&index_path)?;
    let parsed: Value = serde_json::from_str(&raw)?;
    let mut tasks = Vec::new();
    if let Some(objects) = parsed.get("objects").and_then(Value::as_object) {
        let mut seen_hashes = HashSet::new();
        for (_name, obj) in objects {
            let Some(hash) = obj.get("hash").and_then(Value::as_str) else {
                continue;
            };
            if hash.len() < 2 || !seen_hashes.insert(hash.to_string()) {
                continue;
            }
            let prefix = &hash[..2];
            let dest = assets_dir.join("objects").join(prefix).join(hash);
            if dest.is_file() {
                continue;
            }
            tasks.push(DownloadTask {
                url: format!("https://resources.download.minecraft.net/{prefix}/{hash}"),
                dest,
                sha1: Some(hash.to_string()),
                sha512: None,
                label: hash[..8].to_string(),
            });
        }
    }
    download_batch(client, tasks, 16, "assets", progress).await?;
    Ok(id)
}

fn extract_natives_from_jar(jar: &Path, dest: &Path) -> Result<()> {
    let extracted = extract_zip_safe(jar, dest, None)?;
    // Remove META-INF metadata left inside natives dir
    let _ = std::fs::remove_dir_all(dest.join("META-INF"));
    let _ = extracted;
    Ok(())
}

fn maven_coord_to_path(coord: &str) -> Option<String> {
    // group:artifact:version[:classifier][@ext]
    let (main, ext) = match coord.split_once('@') {
        Some((m, e)) => (m, e),
        None => (coord, "jar"),
    };
    let parts: Vec<&str> = main.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!(
        "{group_path}/{artifact}/{version}/{artifact}-{version}{classifier}.{ext}"
    ))
}

fn rules_allow(rules: Option<&Value>, fullscreen_feature: bool) -> bool {
    let Some(arr) = rules.and_then(Value::as_array) else {
        return true;
    };
    let mut allowed = false;
    for rule in arr {
        let action = rule.get("action").and_then(Value::as_str).unwrap_or("allow");
        let mut matches = true;

        if let Some(os) = rule.get("os").and_then(Value::as_object) {
            if let Some(name) = os.get("name").and_then(Value::as_str) {
                if name != "windows" {
                    matches = false;
                }
            }
            if let Some(arch) = os.get("arch").and_then(Value::as_str) {
                if arch != "x86_64" && arch != "amd64" && arch != "x64" {
                    matches = false;
                }
            }
        }
        if let Some(features) = rule.get("features").and_then(Value::as_object) {
            if let Some(demo) = features.get("is_demo_user").and_then(Value::as_bool) {
                if demo {
                    matches = false;
                }
            }
            if let Some(res) = features.get("has_custom_resolution").and_then(Value::as_bool) {
                if res && fullscreen_feature {
                    matches = false;
                }
            }
            if let Some(quick) = features.get("has_quick_plays_support").and_then(Value::as_bool) {
                if quick {
                    matches = false;
                }
            }
            if features.contains_key("is_quick_play_singleplayer")
                || features.contains_key("is_quick_play_multiplayer")
                || features.contains_key("is_quick_play_realms")
            {
                matches = false;
            }
        }

        if matches {
            allowed = action == "allow";
        }
    }
    allowed
}

fn eval_arg_entry(entry: &Value, fullscreen: bool) -> Vec<String> {
    if let Some(s) = entry.as_str() {
        return vec![s.to_string()];
    }
    if let Some(obj) = entry.as_object() {
        if !rules_allow(obj.get("rules"), fullscreen) {
            return Vec::new();
        }
        match obj.get("value") {
            Some(Value::String(s)) => return vec![s.clone()],
            Some(Value::Array(a)) => {
                return a
                    .iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect();
            }
            _ => {}
        }
    }
    Vec::new()
}

fn split_args(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in input.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
