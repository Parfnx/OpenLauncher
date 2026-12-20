use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::Deserialize;
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::api::{
    encode_uri_component, BatchUpdateResult, CatalogItem, CatalogProjectDetails,
    CatalogSearchResponse, CatalogVersionFile, InstallResult, ModUpdateItem, ResolvedDependency,
};
use crate::downloader::{download_batch, download_file_verified, extract_zip_safe, DownloadTask};
use crate::instances::{
    create_instance, instance_dir, record_installed_project, InstalledProjectRecord, LoaderKind,
};
use crate::{ProgressEvent, ProgressSink};

const BASE: &str = "https://api.modrinth.com/v2";

#[derive(Debug, Deserialize)]
struct MrSearchResp {
    hits: Vec<MrHit>,
    total_hits: u64,
}

#[derive(Debug, Deserialize)]
struct MrHit {
    project_id: String,
    slug: String,
    title: String,
    author: String,
    description: String,
    icon_url: Option<String>,
    downloads: u64,
    project_type: String,
    #[serde(default)]
    categories: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MrProject {
    id: String,
    slug: String,
    title: String,
    description: String,
    body: String,
    icon_url: Option<String>,
    downloads: u64,
    project_type: String,
    #[serde(default)]
    categories: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MrVersion {
    id: String,
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    version_number: String,
    name: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    date_published: String,
    #[serde(default)]
    files: Vec<MrFile>,
    #[serde(default)]
    dependencies: Vec<MrDependency>,
}

#[derive(Debug, Deserialize)]
struct MrFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    size: u64,
    hashes: MrHashes,
}

#[derive(Debug, Deserialize)]
struct MrHashes {
    sha1: Option<String>,
    sha512: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MrDependency {
    project_id: Option<String>,
    version_id: Option<String>,
    dependency_type: String,
}

#[derive(Debug, Deserialize)]
struct MrPackIndex {
    name: String,
    dependencies: std::collections::HashMap<String, String>,
    files: Vec<MrPackFile>,
}

#[derive(Debug, Deserialize)]
struct MrPackFile {
    path: String,
    hashes: MrHashes,
    downloads: Vec<String>,
    #[serde(default)]
    env: Option<MrPackEnv>,
}

#[derive(Debug, Deserialize)]
struct MrPackEnv {
    #[serde(default)]
    client: String,
}

pub async fn search(
    client: &Client,
    query: &str,
    project_type: &str, // "mod" | "resourcepack" | "modpack"
    mc_version: Option<&str>,
    loader: Option<&str>,
    sort: Option<&str>,
    offset: u32,
    limit: u32,
) -> Result<CatalogSearchResponse> {
    let mut facets: Vec<String> = vec![format!("[\"project_type:{project_type}\"]")];
    if let Some(ver) = mc_version.map(str::trim).filter(|s| !s.is_empty()) {
        facets.push(format!("[\"versions:{ver}\"]"));
    }
    if project_type == "mod" || project_type == "modpack" {
        if let Some(ld) = loader
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "vanilla" && s != "all")
        {
            facets.push(format!("[\"categories:{ld}\"]"));
        }
    }
    let facets_json = format!("[{}]", facets.join(","));
    let index = match sort.unwrap_or("relevance") {
        "downloads" => "downloads",
        "newest" => "newest",
        "updated" => "updated",
        _ => "relevance",
    };
    let url = format!(
        "{BASE}/search?query={}&facets={}&index={index}&offset={offset}&limit={}",
        encode_uri_component(query),
        encode_uri_component(&facets_json),
        limit.clamp(1, 50)
    );
    let resp = client.get(&url).send().await?.error_for_status()?;
    let data: MrSearchResp = resp.json().await?;
    let items = data
        .hits
        .into_iter()
        .map(|h| CatalogItem {
            provider: "modrinth".to_string(),
            web_url: format!("https://modrinth.com/{}/{}", h.project_type, h.slug),
            id: h.project_id,
            slug: h.slug,
            title: h.title,
            author: h.author,
            description: h.description,
            icon_url: h.icon_url,
            downloads: h.downloads,
            project_type: h.project_type,
            categories: h.categories,
            allow_distribution: true,
        })
        .collect();

    Ok(CatalogSearchResponse {
        items,
        total_hits: data.total_hits,
        provider: "modrinth".to_string(),
        requires_api_key: false,
    })
}

pub async fn get_project(client: &Client, id: &str) -> Result<CatalogProjectDetails> {
    let url = format!("{BASE}/project/{}", encode_uri_component(id));
    let p: MrProject = client.get(&url).send().await?.error_for_status()?.json().await?;
    Ok(CatalogProjectDetails {
        provider: "modrinth".to_string(),
        web_url: format!("https://modrinth.com/{}/{}", p.project_type, p.slug),
        id: p.id,
        title: p.title,
        author: "Modrinth".to_string(),
        summary: p.description,
        body: p.body,
        icon_url: p.icon_url,
        downloads: p.downloads,
        project_type: p.project_type,
        categories: p.categories,
        allow_distribution: true,
    })
}

pub async fn get_versions(
    client: &Client,
    project_id: &str,
    mc_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<CatalogVersionFile>> {
    let raw = fetch_raw_versions(client, project_id, mc_version, loader).await?;
    Ok(raw
        .into_iter()
        .filter_map(|v| {
            let f = v
                .files
                .iter()
                .find(|f| f.primary)
                .or_else(|| v.files.first())?;
            Some(CatalogVersionFile {
                version_id: v.id,
                name: v.name,
                file_name: f.filename.clone(),
                game_versions: v.game_versions,
                loaders: v.loaders,
                downloads: v.downloads,
                published_at: v.date_published,
                download_url: Some(f.url.clone()),
                sha1: f.hashes.sha1.clone(),
                sha512: f.hashes.sha512.clone(),
                size_bytes: f.size,
                distribution_allowed: true,
            })
        })
        .collect())
}

async fn fetch_raw_versions(
    client: &Client,
    project_id: &str,
    mc_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<MrVersion>> {
    let mut query_parts = Vec::new();
    if let Some(ver) = mc_version.map(str::trim).filter(|s| !s.is_empty()) {
        query_parts.push(format!(
            "game_versions={}",
            encode_uri_component(&format!("[\"{ver}\"]"))
        ));
    }
    if let Some(ld) = loader
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "vanilla" && s != "all")
    {
        query_parts.push(format!(
            "loaders={}",
            encode_uri_component(&format!("[\"{ld}\"]"))
        ));
    }
    let qs = if query_parts.is_empty() {
        String::new()
    } else {
        format!("?{}", query_parts.join("&"))
    };
    let url = format!("{BASE}/project/{}/version{qs}", encode_uri_component(project_id));
    let versions: Vec<MrVersion> = client.get(&url).send().await?.error_for_status()?.json().await?;
    Ok(versions)
}

pub async fn install_content(
    client: &Client,
    instances_root: &Path,
    instance_id: &str,
    project_id: &str,
    version_id: Option<&str>,
    project_type: &str,
    mc_version: &str,
    loader: &str,
    progress: ProgressSink,
) -> Result<InstallResult> {
    let mut versions = fetch_raw_versions(
        client,
        project_id,
        if project_type == "resourcepack" {
            None
        } else {
            Some(mc_version)
        },
        if project_type == "mod" || project_type == "modpack" {
            Some(loader)
        } else {
            None
        },
    )
    .await?;

    if versions.is_empty() {
        // Fallback without strict filters so user sees clear error or compatible pack
        versions = fetch_raw_versions(client, project_id, None, None).await?;
    }

    let selected = if let Some(vid) = version_id.filter(|s| !s.is_empty()) {
        versions
            .into_iter()
            .find(|v| v.id == vid)
            .with_context(|| format!("Версия Modrinth «{vid}» не найдена"))?
    } else {
        versions
            .into_iter()
            .next()
            .with_context(|| format!("Подходящая версия для {mc_version}/{loader} не найдена"))?
    };

    let primary = selected
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| selected.files.first())
        .context("В выбранной версии нет файлов")?;

    if project_type == "modpack" || primary.filename.ends_with(".mrpack") {
        let tmp_dir = instances_root.parent().unwrap_or(instances_root).join("shared").join("cache");
        std::fs::create_dir_all(&tmp_dir)?;
        let mrpack_path = tmp_dir.join(&primary.filename);
        download_file_verified(
            client,
            &primary.url,
            &mrpack_path,
            primary.hashes.sha1.as_deref(),
            primary.hashes.sha512.as_deref(),
        )
        .await?;
        let new_id = install_mrpack(client, instances_root, &mrpack_path, progress).await?;
        let _ = std::fs::remove_file(&mrpack_path);
        return Ok(InstallResult {
            file_name: primary.filename.clone(),
            installed_path: instance_dir(instances_root, &new_id).to_string_lossy().to_string(),
            dependencies: Vec::new(),
            distribution_blocked_url: None,
            created_instance_id: Some(new_id),
        });
    }

    let sub = if project_type == "resourcepack" {
        "resourcepacks"
    } else {
        "mods"
    };
    let dest_dir = instance_dir(instances_root, instance_id).join(sub);
    std::fs::create_dir_all(&dest_dir)?;
    let dest_file = dest_dir.join(&primary.filename);

    progress(ProgressEvent {
        task: "mod_install".to_string(),
        message: format!("Скачивание {}...", primary.filename),
        done: 0,
        total: 1,
    });
    download_file_verified(
        client,
        &primary.url,
        &dest_file,
        primary.hashes.sha1.as_deref(),
        primary.hashes.sha512.as_deref(),
    )
    .await?;

    // Resolve dependencies so UI displays them with per-item "Скачать" + "Скачать все"
    let installed_names: HashSet<String> = std::fs::read_dir(&dest_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .collect();

    let mut deps = Vec::new();
    for dep in selected.dependencies {
        if dep.dependency_type == "embedded" {
            continue;
        }
        let pid = match dep.project_id {
            Some(p) => p,
            None => continue,
        };
        let (dep_name, dep_slug, dep_type_str) = match get_project(client, &pid).await {
            Ok(p) => (p.title, p.project_type, p.web_url),
            Err(_) => (pid.clone(), "mod".to_string(), format!("https://modrinth.com/project/{pid}")),
        };
        let needle = dep_name
            .to_ascii_lowercase()
            .replace([' ', '-', '_'], "");
        let already = installed_names
            .iter()
            .any(|fnm| fnm.replace([' ', '-', '_'], "").contains(&needle) && !needle.is_empty());
        let _ = dep_slug;
        deps.push(ResolvedDependency {
            provider: "modrinth".to_string(),
            project_id: pid,
            version_id: dep.version_id,
            name: dep_name,
            dep_type: dep.dependency_type,
            already_installed: already,
            web_url: Some(dep_type_str),
            distribution_allowed: true,
        });
    }

    progress(ProgressEvent {
        task: "mod_install".to_string(),
        message: format!("Установлен {}", primary.filename),
        done: 1,
        total: 1,
    });

    Ok(InstallResult {
        file_name: primary.filename.clone(),
        installed_path: dest_file.to_string_lossy().to_string(),
        dependencies: deps,
        distribution_blocked_url: None,
        created_instance_id: None,
    })
}

pub async fn install_mrpack(
    client: &Client,
    instances_root: &Path,
    mrpack_path: &Path,
    progress: ProgressSink,
) -> Result<String> {
    let tmp_unpack = instances_root
        .parent()
        .unwrap_or(instances_root)
        .join("shared")
        .join("cache")
        .join(format!("mrpack-{}", chrono::Utc::now().timestamp_millis()));
    let mp_clone = mrpack_path.to_path_buf();
    let tu_clone = tmp_unpack.clone();
    tokio::task::spawn_blocking(move || extract_zip_safe(&mp_clone, &tu_clone, None)).await??;

    let index_raw = std::fs::read_to_string(tmp_unpack.join("modrinth.index.json"))
        .context("В архиве .mrpack нет modrinth.index.json")?;
    let index: MrPackIndex = serde_json::from_str(&index_raw)?;

    let mc_version = index
        .dependencies
        .get("minecraft")
        .cloned()
        .context("В modrinth.index.json не указана версия minecraft")?;
    let (loader, loader_version) = if let Some(v) = index.dependencies.get("fabric-loader") {
        (LoaderKind::Fabric, Some(v.clone()))
    } else if let Some(v) = index.dependencies.get("neoforge") {
        (LoaderKind::NeoForge, Some(v.clone()))
    } else if let Some(v) = index.dependencies.get("forge") {
        (LoaderKind::Forge, Some(v.clone()))
    } else if index.dependencies.contains_key("quilt-loader") {
        bail!("Сборки Quilt пока не поддерживаются (доступны Vanilla, Fabric, Forge, NeoForge)");
    } else {
        (LoaderKind::Vanilla, None)
    };

    let inst = create_instance(instances_root, &index.name, &mc_version, loader, loader_version)?;
    let inst_dir = instance_dir(instances_root, &inst.id);

    let mut tasks = Vec::new();
    for f in index.files {
        if let Some(env) = f.env {
            if env.client == "unsupported" {
                continue;
            }
        }
        let Some(url) = f.downloads.first().cloned() else {
            continue;
        };
        let norm = f.path.replace('\\', "/");
        if norm.contains("..") || norm.starts_with('/') {
            continue;
        }
        tasks.push(DownloadTask {
            url,
            dest: inst_dir.join(norm.replace('/', "\\")),
            sha1: f.hashes.sha1,
            sha512: f.hashes.sha512,
            label: norm.rsplit('/').next().unwrap_or(&norm).to_string(),
        });
    }

    download_batch(client, tasks, 8, "mrpack", progress).await?;

    // Copy overrides / client-overrides
    for ov in ["overrides", "client-overrides"] {
        let ov_dir = tmp_unpack.join(ov);
        if ov_dir.is_dir() {
            copy_dir_recursive(&ov_dir, &inst_dir)?;
        }
    }
    let _ = std::fs::remove_dir_all(&tmp_unpack);
    Ok(inst.id)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(src).into_iter().filter_map(Result::ok) {
        let rel = match entry.path().strip_prefix(src) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Checks all `.jar` / `.jar.disabled` mods in an instance for newer versions via Modrinth batch hash API.
pub async fn check_mod_updates(
    client: &Client,
    instances_root: &Path,
    instance_id: &str,
    mc_version: &str,
    loader: &str,
) -> Result<Vec<ModUpdateItem>> {
    if loader.eq_ignore_ascii_case("vanilla") {
        return Ok(Vec::new());
    }
    let mods_dir = instance_dir(instances_root, instance_id).join("mods");
    if !mods_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut hash_to_file: HashMap<String, (String, bool)> = HashMap::new();
    let mut hashes = Vec::new();
    for entry in std::fs::read_dir(&mods_dir)?.filter_map(Result::ok) {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        let lower = fname.to_ascii_lowercase();
        let enabled = if lower.ends_with(".jar") {
            true
        } else if lower.ends_with(".jar.disabled") {
            false
        } else {
            continue;
        };
        // Never overwrite bundled OpenOptimize fork or upstream ZakoOpt with Modrinth updates.
        if lower.starts_with("openoptimize-") || lower.starts_with("zakoopt-") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        let sha1 = hex::encode(Sha1::digest(&bytes));
        hash_to_file.insert(sha1.clone(), (fname, enabled));
        hashes.push(sha1);
    }

    if hashes.is_empty() {
        return Ok(Vec::new());
    }

    let body = serde_json::json!({
        "hashes": hashes,
        "algorithm": "sha1",
        "loaders": [loader.to_ascii_lowercase()],
        "game_versions": [mc_version],
    });
    let resp = client
        .post(format!("{BASE}/version_files/update"))
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    let map: HashMap<String, MrVersion> = resp.json().await?;

    let mut updates = Vec::new();
    for (local_sha1, latest) in map {
        let Some((local_file, enabled)) = hash_to_file.get(&local_sha1.to_ascii_lowercase()) else {
            continue;
        };
        let Some(f) = latest
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| latest.files.first())
        else {
            continue;
        };
        if let Some(ref remote_sha1) = f.hashes.sha1 {
            if remote_sha1.eq_ignore_ascii_case(&local_sha1) {
                continue;
            }
        }
        updates.push(ModUpdateItem {
            file_name: local_file.clone(),
            enabled: *enabled,
            project_id: latest.project_id,
            new_version_id: latest.id,
            new_version_number: latest.version_number,
            new_version_name: latest.name,
            new_file_name: f.filename.clone(),
            download_url: f.url.clone(),
            sha1: f.hashes.sha1.clone(),
            sha512: f.hashes.sha512.clone(),
            size_bytes: f.size,
        });
    }
    updates.sort_by(|a, b| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()));
    Ok(updates)
}

/// Downloads and swaps outdated mod JARs in place, preserving `.disabled` state.
pub async fn apply_mod_updates(
    client: &Client,
    instances_root: &Path,
    instance_id: &str,
    updates: Vec<ModUpdateItem>,
    progress: ProgressSink,
) -> Result<BatchUpdateResult> {
    let mods_dir = instance_dir(instances_root, instance_id).join("mods");
    std::fs::create_dir_all(&mods_dir)?;
    let total = updates.len() as u64;
    let mut result = BatchUpdateResult {
        updated: Vec::new(),
        failed: Vec::new(),
    };

    for (idx, item) in updates.into_iter().enumerate() {
        let target_name = if item.enabled {
            item.new_file_name.clone()
        } else if item.new_file_name.to_ascii_lowercase().ends_with(".disabled") {
            item.new_file_name.clone()
        } else {
            format!("{}.disabled", item.new_file_name)
        };
        progress(ProgressEvent {
            task: "mod_update".to_string(),
            message: format!("Обновление {} → {}...", item.file_name, target_name),
            done: idx as u64,
            total,
        });
        let tmp_dest = mods_dir.join(format!("{target_name}.ol-upd"));
        let final_dest = mods_dir.join(&target_name);
        let old_path = mods_dir.join(&item.file_name);

        match download_file_verified(
            client,
            &item.download_url,
            &tmp_dest,
            item.sha1.as_deref(),
            item.sha512.as_deref(),
        )
        .await
        {
            Ok(()) => {
                if old_path.is_file() && !item.file_name.eq_ignore_ascii_case(&target_name) {
                    let _ = std::fs::remove_file(&old_path);
                }
                if final_dest.is_file() {
                    let _ = std::fs::remove_file(&final_dest);
                }
                if let Err(e) = std::fs::rename(&tmp_dest, &final_dest) {
                    let _ = std::fs::remove_file(&tmp_dest);
                    result.failed.push((item.file_name, e.to_string()));
                    continue;
                }
                if !item.project_id.is_empty() {
                    let _ = record_installed_project(
                        instances_root,
                        instance_id,
                        InstalledProjectRecord {
                            project_id: item.project_id,
                            version_id: Some(item.new_version_id),
                            file_name: target_name.clone(),
                            kind: "mod".to_string(),
                        },
                    );
                }
                result.updated.push((item.file_name, target_name));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_dest);
                result.failed.push((item.file_name, format!("{e:#}")));
            }
        }
    }

    progress(ProgressEvent {
        task: "mod_update".to_string(),
        message: format!(
            "Обновлено модов: {} (ошибок: {})",
            result.updated.len(),
            result.failed.len()
        ),
        done: total,
        total,
    });
    Ok(result)
}
