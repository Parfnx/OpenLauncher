use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::api::modrinth;
use crate::instances::{
    instance_dir, list_installed_projects, list_instances, record_installed_project,
    InstalledProjectRecord, LoaderKind,
};
use crate::{ProgressEvent, ProgressSink};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenOptimizeProfileSource {
    pub id: String,          // instance id or "__shared__"
    pub label: String,       // human label
    pub path: String,        // path to json file
    pub has_welcomed: bool,
    pub modified_ts: u64,
}

pub fn shared_profile_path(shared_dir: &Path) -> PathBuf {
    shared_dir.join("openoptimize_profile.json")
}

pub fn instance_config_path(instances_root: &Path, instance_id: &str) -> PathBuf {
    instance_dir(instances_root, instance_id)
        .join("config")
        .join("zakoopt.json")
}

/// Lists all available tuned OpenOptimize (`zakoopt.json`) profiles across instances + shared default.
pub fn list_openoptimize_sources(
    instances_root: &Path,
    shared_dir: &Path,
    exclude_instance_id: Option<&str>,
) -> Vec<OpenOptimizeProfileSource> {
    let mut out = Vec::new();
    let shared_file = shared_profile_path(shared_dir);
    if shared_file.is_file() {
        let modified_ts = std::fs::metadata(&shared_file)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(OpenOptimizeProfileSource {
            id: "__shared__".to_string(),
            label: "Shared OpenOptimize profile".to_string(),
            path: shared_file.to_string_lossy().to_string(),
            has_welcomed: true,
            modified_ts,
        });
    }
    if let Ok(instances) = list_instances(instances_root) {
        for inst in instances {
            if exclude_instance_id.is_some_and(|ex| ex == inst.id) {
                continue;
            }
            let p = instance_config_path(instances_root, &inst.id);
            if !p.is_file() {
                continue;
            }
            let raw = std::fs::read_to_string(&p).unwrap_or_default();
            let has_welcomed = raw.contains("\"welcomed\": true") || raw.contains("\"welcomed\":true");
            let modified_ts = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            out.push(OpenOptimizeProfileSource {
                id: inst.id,
                label: format!("{} ({})", inst.name, inst.mc_version),
                path: p.to_string_lossy().to_string(),
                has_welcomed,
                modified_ts,
            });
        }
    }
    out.sort_by(|a, b| b.modified_ts.cmp(&a.modified_ts));
    out
}

/// Copies an instance's tuned `config/zakoopt.json` into the shared default profile if valid.
pub fn snapshot_shared_profile(instances_root: &Path, shared_dir: &Path, instance_id: &str) {
    let src = instance_config_path(instances_root, instance_id);
    if !src.is_file() {
        return;
    }
    let Ok(raw) = std::fs::read_to_string(&src) else {
        return;
    };
    if serde_json::from_str::<serde_json::Value>(&raw).is_err() {
        return;
    }
    let dst = shared_profile_path(shared_dir);
    if let Some(p) = dst.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = std::fs::write(&dst, raw.as_bytes());
}

/// Imports OpenOptimize settings from either `"__shared__"` or another instance ID into `target_instance_id`.
pub fn import_openoptimize_settings(
    instances_root: &Path,
    shared_dir: &Path,
    source_id: &str,
    target_instance_id: &str,
) -> Result<()> {
    let src_path = if source_id == "__shared__" {
        shared_profile_path(shared_dir)
    } else {
        instance_config_path(instances_root, source_id)
    };
    if !src_path.is_file() {
        bail!("Файл настроек OpenOptimize не найден: {}", src_path.display());
    }
    let raw = std::fs::read_to_string(&src_path)?;
    let mut val: serde_json::Value =
        serde_json::from_str(&raw).context("Повреждённый JSON настроек OpenOptimize")?;
    // Mark welcomed=true so the target instance doesn't re-prompt the first-run benchmark wizard.
    if let Some(obj) = val.as_object_mut() {
        obj.insert("welcomed".to_string(), serde_json::Value::Bool(true));
    }
    let serialized = serde_json::to_string_pretty(&val)?;
    let dst = instance_config_path(instances_root, target_instance_id);
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(&dst, serialized.as_bytes())?;

    // Also update shared profile so future builds inherit the latest imported preset.
    let shared_dst = shared_profile_path(shared_dir);
    if let Some(p) = shared_dst.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = std::fs::write(&shared_dst, serialized.as_bytes());
    Ok(())
}

// Embedded OpenOptimize client-side JARs (LGPL-3.0, based on ZakoOpt by Zako — see assets/openoptimize/NOTICE).
const JAR_1_21_1: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-1.21.1.jar");
const JAR_1_21_1_NEOFORGE: &[u8] =
    include_bytes!("../../../assets/openoptimize/openoptimize-1.21.1-neoforge.jar");
const JAR_1_21_4: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-1.21.4.jar");
const JAR_1_21_8: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-1.21.8.jar");
const JAR_1_21_10: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-1.21.10.jar");
const JAR_1_21_11: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-1.21.11.jar");
const JAR_26_1_2: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-26.1.2.jar");
const JAR_26_2: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-26.2.jar");
const JAR_26_3: &[u8] = include_bytes!("../../../assets/openoptimize/openoptimize-26.3.jar");

// Required dependencies for OpenOptimize (from fabric.mod.json / META-INF/neoforge.mods.toml).
const REQUIRED_DEPS_FABRIC: &[(&str, &str, &str)] = &[
    ("Fabric API", "P7dR8mSH", "fabric-api"),
    ("ImmediatelyFast", "5ZwdcRci", "immediatelyfast"),
];
const REQUIRED_DEPS_NEOFORGE: &[(&str, &str, &str)] = &[
    ("ImmediatelyFast", "5ZwdcRci", "immediatelyfast"),
];

pub fn jar_for_mc(loader: LoaderKind, mc_version: &str) -> Option<(&'static str, &'static [u8])> {
    match loader {
        LoaderKind::Fabric => match mc_version.trim() {
            "1.21.1" => Some(("openoptimize-1.21.1.jar", JAR_1_21_1)),
            "1.21.4" => Some(("openoptimize-1.21.4.jar", JAR_1_21_4)),
            "1.21.8" => Some(("openoptimize-1.21.8.jar", JAR_1_21_8)),
            "1.21.10" => Some(("openoptimize-1.21.10.jar", JAR_1_21_10)),
            "1.21.11" => Some(("openoptimize-1.21.11.jar", JAR_1_21_11)),
            "26.1.2" => Some(("openoptimize-26.1.2.jar", JAR_26_1_2)),
            "26.2" => Some(("openoptimize-26.2.jar", JAR_26_2)),
            "26.3" => Some(("openoptimize-26.3.jar", JAR_26_3)),
            _ => None,
        },
        LoaderKind::NeoForge => match mc_version.trim() {
            "1.21.1" => Some(("openoptimize-1.21.1-neoforge.jar", JAR_1_21_1_NEOFORGE)),
            _ => None,
        },
        _ => None,
    }
}

pub fn is_supported(loader: LoaderKind, mc_version: &str) -> bool {
    jar_for_mc(loader, mc_version).is_some()
}

/// Automatically installs OpenOptimize (and its required Fabric dependencies) into every supported Fabric instance before launch.
pub async fn ensure_bundled_openoptimize(
    client: &Client,
    instances_root: &Path,
    instance_id: &str,
    mc_version: &str,
    loader: LoaderKind,
    progress: ProgressSink,
) -> Result<bool> {
    let Some((file_name, bytes)) = jar_for_mc(loader, mc_version) else {
        return Ok(false);
    };

    let mods_dir = instance_dir(instances_root, instance_id).join("mods");
    std::fs::create_dir_all(&mods_dir)?;

    // Remove upstream zakoopt-*.jar or mismatched openoptimize-*.jar so Fabric doesn't crash on duplicate mod id.
    if let Ok(entries) = std::fs::read_dir(&mods_dir) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".jar")
                && (lower.starts_with("zakoopt-")
                    || (lower.starts_with("openoptimize-") && name != file_name))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    let target = mods_dir.join(file_name);
    let needs_write = std::fs::metadata(&target)
        .map(|m| m.len() != bytes.len() as u64)
        .unwrap_or(true);
    if needs_write {
        progress(ProgressEvent {
            task: "openoptimize".to_string(),
            message: format!("Встраивание {file_name}..."),
            done: 0,
            total: 3,
        });
        std::fs::write(&target, bytes)
            .with_context(|| format!("Не удалось записать {}", target.display()))?;
    }

    // Ensure required dependencies are present (Fabric API & ImmediatelyFast on Fabric; ImmediatelyFast on NeoForge).
    let deps = match loader {
        LoaderKind::NeoForge => REQUIRED_DEPS_NEOFORGE,
        _ => REQUIRED_DEPS_FABRIC,
    };
    let loader_str = loader.as_str();
    let existing_records = list_installed_projects(instances_root, instance_id);
    let existing_files: Vec<String> = std::fs::read_dir(&mods_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .collect();

    for (idx, (dep_name, project_id, file_prefix)) in deps.iter().enumerate() {
        let already = existing_records
            .iter()
            .any(|r| r.kind == "mod" && r.project_id == *project_id)
            || existing_files
                .iter()
                .any(|f| f.starts_with(file_prefix) && f.ends_with(".jar"));
        if already {
            continue;
        }
        progress(ProgressEvent {
            task: "openoptimize".to_string(),
            message: format!("OpenOptimize: загрузка {dep_name}..."),
            done: (idx + 1) as u64,
            total: (deps.len() + 1) as u64,
        });
        let versions = modrinth::get_versions(client, project_id, Some(mc_version), Some(loader_str))
            .await
            .with_context(|| format!("Не удалось проверить {dep_name} для MC {mc_version}"))?;
        let Some(first) = versions.into_iter().next() else {
            anyhow::bail!("OpenOptimize: не найдена {dep_name} для {} {mc_version}", loader.display());
        };
        let ir = modrinth::install_content(
            client,
            instances_root,
            instance_id,
            project_id,
            Some(&first.version_id),
            "mod",
            mc_version,
            loader_str,
            progress.clone(),
        )
        .await
        .with_context(|| format!("Не удалось скачать {dep_name} для OpenOptimize"))?;
        let _ = record_installed_project(
            instances_root,
            instance_id,
            InstalledProjectRecord {
                project_id: (*project_id).to_string(),
                version_id: Some(first.version_id),
                file_name: ir.file_name,
                kind: "mod".to_string(),
            },
        );
    }

    Ok(true)
}
