// language: Rust, file: crates/core/src/visuals.rs, target: OpenLauncher (ol-core)
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use crate::api::modrinth;
use crate::instances::{
    delete_content_file, instance_dir, list_installed_projects, record_installed_project,
    remove_installed_project_by_file, InstalledProjectRecord, LoaderKind,
};
use crate::{ProgressEvent, ProgressSink};

pub const VISUALS_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/Parfnx/OpenLauncher/main/visuals.json";

const BUNDLED_CATALOG_JSON: &str = include_str!("../../../visuals.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualCatalog {
    pub schema_version: u32,
    pub visuals: Vec<VisualEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VisualEntry {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub project_id: String,
    pub slug: String,
    pub category: String, // "suite" | "fx"
    pub license: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    pub web_url: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub open_source: bool,
    pub description_ru: String,
    pub description_en: String,
    #[serde(default)]
    pub conflicts_with_openoptimize: bool,
    #[serde(default)]
    pub support: HashMap<String, Vec<String>>,
}

impl VisualEntry {
    pub fn supports(&self, loader: LoaderKind, mc_version: &str) -> bool {
        if loader == LoaderKind::Vanilla {
            return false;
        }
        let target = mc_version.trim();
        self.support
            .get(loader.as_str())
            .is_some_and(|list| list.iter().any(|v| v == target))
    }
}

pub fn bundled_catalog() -> VisualCatalog {
    serde_json::from_str(BUNDLED_CATALOG_JSON).unwrap_or(VisualCatalog {
        schema_version: 1,
        visuals: Vec::new(),
    })
}

fn cache_file(cache_dir: &Path) -> std::path::PathBuf {
    cache_dir.join("visuals.json")
}

/// Fetches the latest remote visuals manifest, falling back to local cache and bundled metadata JSON.
/// Zero JAR binaries are stored inside the launcher executable.
pub async fn fetch_catalog(client: &Client, cache_dir: &Path) -> VisualCatalog {
    let remote = client
        .get(VISUALS_CATALOG_URL)
        .timeout(Duration::from_secs(6))
        .send()
        .await;

    if let Ok(resp) = remote {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                if let Ok(parsed) = serde_json::from_str::<VisualCatalog>(&text) {
                    if parsed.schema_version == 1 && !parsed.visuals.is_empty() {
                        let _ = std::fs::create_dir_all(cache_dir);
                        let _ = std::fs::write(cache_file(cache_dir), text.as_bytes());
                        return parsed;
                    }
                }
            }
        }
    }

    if let Ok(cached_raw) = std::fs::read_to_string(cache_file(cache_dir)) {
        if let Ok(parsed) = serde_json::from_str::<VisualCatalog>(&cached_raw) {
            if parsed.schema_version == 1 && !parsed.visuals.is_empty() {
                return parsed;
            }
        }
    }

    bundled_catalog()
}

pub fn filter_compatible(
    catalog: &VisualCatalog,
    loader: LoaderKind,
    mc_version: &str,
) -> Vec<VisualEntry> {
    let mut out: Vec<VisualEntry> = catalog
        .visuals
        .iter()
        .filter(|e| e.supports(loader, mc_version))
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

pub fn find_entry<'a>(catalog: &'a VisualCatalog, visual_id: &str) -> Option<&'a VisualEntry> {
    let needle = visual_id.trim();
    catalog.visuals.iter().find(|e| e.id == needle)
}

/// Ensures the selected visual mod (and its required Modrinth dependencies) are downloaded into `instances/<id>/mods/`.
pub async fn ensure_visual_installed(
    client: &Client,
    instances_root: &Path,
    cache_dir: &Path,
    instance_id: &str,
    visual_id: &str,
    mc_version: &str,
    loader: LoaderKind,
    progress: ProgressSink,
) -> Result<Option<String>> {
    let vid = visual_id.trim();
    if vid.is_empty() || loader == LoaderKind::Vanilla {
        return Ok(None);
    }

    let catalog = fetch_catalog(client, cache_dir).await;
    let entry = find_entry(&catalog, vid)
        .cloned()
        .or_else(|| find_entry(&bundled_catalog(), vid).cloned())
        .with_context(|| format!("Визуал «{vid}» не найден в каталоге"))?;

    let existing = list_installed_projects(instances_root, instance_id);
    if let Some(rec) = existing
        .iter()
        .find(|r| r.kind == "mod" && r.project_id == entry.project_id)
    {
        return Ok(Some(rec.file_name.clone()));
    }

    let loader_str = loader.as_str();
    progress(ProgressEvent {
        task: "visual".to_string(),
        message: format!("Visuals: поиск {} для {} {mc_version}…", entry.name, loader.display()),
        done: 0,
        total: 2,
    });

    // Strict check so we never fall back to an incompatible MC/loader version.
    let versions =
        modrinth::get_versions(client, &entry.project_id, Some(mc_version), Some(loader_str))
            .await
            .with_context(|| format!("Не удалось проверить {} на Modrinth", entry.name))?;
    let Some(primary_ver) = versions.into_iter().next() else {
        bail!(
            "Визуал «{}» не поддерживает {} {mc_version}",
            entry.name,
            loader.display()
        );
    };

    let ir = modrinth::install_content(
        client,
        instances_root,
        instance_id,
        &entry.project_id,
        Some(&primary_ver.version_id),
        "mod",
        mc_version,
        loader_str,
        progress.clone(),
    )
    .await
    .with_context(|| format!("Не удалось скачать визуал «{}»", entry.name))?;

    let _ = record_installed_project(
        instances_root,
        instance_id,
        InstalledProjectRecord {
            project_id: entry.project_id.clone(),
            version_id: Some(primary_ver.version_id),
            file_name: ir.file_name.clone(),
            kind: "mod".to_string(),
        },
    );

    let required_deps: Vec<_> = ir
        .dependencies
        .into_iter()
        .filter(|d| d.dep_type == "required" && !d.already_installed)
        .collect();
    let total_steps = (required_deps.len() + 1) as u64;
    let mods_dir = instance_dir(instances_root, instance_id).join("mods");

    for (idx, dep) in required_deps.into_iter().enumerate() {
        let already_tracked = list_installed_projects(instances_root, instance_id)
            .iter()
            .any(|r| r.kind == "mod" && r.project_id == dep.project_id);
        if already_tracked {
            continue;
        }
        // Check Modrinth for a compatible version matching the instance MC version and loader.
        let dep_versions = match modrinth::get_versions(
            client,
            &dep.project_id,
            Some(mc_version),
            Some(loader_str),
        )
        .await
        {
            Ok(v) if !v.is_empty() => v,
            _ => continue,
        };
        let chosen = dep
            .version_id
            .as_deref()
            .and_then(|wanted| dep_versions.iter().find(|v| v.version_id == wanted))
            .unwrap_or(&dep_versions[0]);
        if mods_dir.join(&chosen.file_name).is_file() {
            continue;
        }

        progress(ProgressEvent {
            task: "visual".to_string(),
            message: format!("Visuals: зависимость {}…", dep.name),
            done: (idx + 1) as u64,
            total: total_steps,
        });
        if let Ok(dep_res) = modrinth::install_content(
            client,
            instances_root,
            instance_id,
            &dep.project_id,
            Some(&chosen.version_id),
            "mod",
            mc_version,
            loader_str,
            progress.clone(),
        )
        .await
        {
            let _ = record_installed_project(
                instances_root,
                instance_id,
                InstalledProjectRecord {
                    project_id: dep.project_id,
                    version_id: Some(chosen.version_id.clone()),
                    file_name: dep_res.file_name,
                    kind: "mod".to_string(),
                },
            );
        }
    }

    progress(ProgressEvent {
        task: "visual".to_string(),
        message: format!("Визуал «{}» установлен", entry.name),
        done: total_steps,
        total: total_steps,
    });
    Ok(Some(ir.file_name))
}

/// Removes a previously tracked visual mod JAR when switching or clearing `visual_id`.
/// Shared dependencies (e.g. Fabric API, Cloth Config) and user-added mods are left untouched.
pub async fn remove_visual_file(
    client: &Client,
    instances_root: &Path,
    cache_dir: &Path,
    instance_id: &str,
    visual_id: &str,
) {
    let catalog = fetch_catalog(client, cache_dir).await;
    let Some(entry) = find_entry(&catalog, visual_id)
        .cloned()
        .or_else(|| find_entry(&bundled_catalog(), visual_id).cloned())
    else {
        return;
    };
    let records = list_installed_projects(instances_root, instance_id);
    for rec in records {
        if rec.kind == "mod" && rec.project_id == entry.project_id {
            let _ = delete_content_file(instances_root, instance_id, "mod", &rec.file_name);
            let toggled = if let Some(s) = rec.file_name.strip_suffix(".disabled") {
                s.to_string()
            } else {
                format!("{}.disabled", rec.file_name)
            };
            let _ = delete_content_file(instances_root, instance_id, "mod", &toggled);
            remove_installed_project_by_file(instances_root, instance_id, "mod", &rec.file_name);
        }
    }
}
