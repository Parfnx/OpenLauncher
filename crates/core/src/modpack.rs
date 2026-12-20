use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::Sha512;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

use crate::api::modrinth;
use crate::downloader::extract_zip_safe;
use crate::instances::{
    create_instance, instance_dir, list_installed_projects, load_instance, InstanceConfig,
    LoaderKind,
};
use crate::{ProgressEvent, ProgressSink};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportSummary {
    pub path: String,
    pub modrinth_refs: usize,
    pub embedded_files: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Serialize)]
struct MrPackIndexOut {
    #[serde(rename = "formatVersion")]
    format_version: u32,
    game: &'static str,
    #[serde(rename = "versionId")]
    version_id: &'static str,
    name: String,
    summary: String,
    files: Vec<MrPackFileOut>,
    dependencies: HashMap<String, String>,
}

#[derive(Debug, Serialize)]
struct MrPackFileOut {
    path: String,
    hashes: MrPackHashesOut,
    env: MrPackEnvOut,
    downloads: Vec<String>,
    #[serde(rename = "fileSize")]
    file_size: u64,
}

#[derive(Debug, Serialize)]
struct MrPackHashesOut {
    sha1: String,
    sha512: String,
}

#[derive(Debug, Serialize)]
struct MrPackEnvOut {
    client: &'static str,
    server: &'static str,
}

#[derive(Debug, Deserialize)]
struct MrApiVersionLookup {
    #[serde(default)]
    files: Vec<MrApiFileLookup>,
}

#[derive(Debug, Deserialize)]
struct MrApiFileLookup {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
}

/// Exports an instance as a standard Modrinth `.mrpack` archive compatible with
/// OpenLauncher, Modrinth App, and Prism Launcher.
/// Tracked/matched Modrinth files are referenced via download URL + SHA1/SHA512;
/// local/custom JARs and configs go into `overrides/`.
pub async fn export_instance_mrpack(
    client: &Client,
    instances_root: &Path,
    instance_id: &str,
    dest_path: &Path,
    include_configs: bool,
    include_saves: bool,
    progress: ProgressSink,
) -> Result<ExportSummary> {
    let inst = load_instance(instances_root, instance_id)?;
    let inst_dir = instance_dir(instances_root, instance_id);

    progress(ProgressEvent {
        task: "export".to_string(),
        message: "Подготовка списка модов и хешей...".to_string(),
        done: 0,
        total: 3,
    });

    // Collect candidate files in mods/ and resourcepacks/
    let mut content_files: Vec<(String, PathBuf)> = Vec::new();
    for sub in ["mods", "resourcepacks"] {
        let dir = inst_dir.join(sub);
        if !dir.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&dir)?.filter_map(Result::ok) {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().to_string();
            if fname.ends_with(".part") {
                continue;
            }
            content_files.push((format!("{sub}/{fname}"), p));
        }
    }

    // Build lookup of tracked version_ids by file name
    let tracked = list_installed_projects(instances_root, instance_id);
    let mut tracked_ver_by_rel: HashMap<String, String> = HashMap::new();
    for rec in tracked {
        if let Some(vid) = rec.version_id.filter(|s| !s.is_empty()) {
            let sub = if rec.kind == "resourcepack" {
                "resourcepacks"
            } else {
                "mods"
            };
            tracked_ver_by_rel.insert(format!("{sub}/{}", rec.file_name), vid);
        }
    }

    // Resolve SHA1 hashes + query Modrinth batch hash lookup for untracked files too
    let mut hash_map: HashMap<String, (String, String, u64)> = HashMap::new();
    let mut unknown_hashes: Vec<String> = Vec::new();
    for (rel, path) in &content_files {
        let bytes = std::fs::read(path)?;
        let sha1 = hex::encode(Sha1::digest(&bytes));
        let sha512 = hex::encode(Sha512::digest(&bytes));
        let size = bytes.len() as u64;
        if !tracked_ver_by_rel.contains_key(rel) {
            unknown_hashes.push(sha1.clone());
        }
        hash_map.insert(rel.clone(), (sha1, sha512, size));
    }

    // Batch lookup untracked files by SHA1 on Modrinth API v2
    let mut sha1_to_url: HashMap<String, String> = HashMap::new();
    if !unknown_hashes.is_empty() {
        let body = serde_json::json!({
            "hashes": unknown_hashes,
            "algorithm": "sha1"
        });
        if let Ok(resp) = client
            .post("https://api.modrinth.com/v2/version_files")
            .json(&body)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(map) = resp.json::<HashMap<String, MrApiVersionLookup>>().await {
                    for (sha1, ver) in map {
                        if let Some(f) = ver
                            .files
                            .iter()
                            .find(|f| f.primary)
                            .or_else(|| ver.files.first())
                        {
                            sha1_to_url.insert(sha1.to_ascii_lowercase(), f.url.clone());
                        }
                    }
                }
            }
        }
    }

    let mut mr_files: Vec<MrPackFileOut> = Vec::new();
    let mut embedded_rels: HashSet<String> = HashSet::new();

    for (rel, _path) in &content_files {
        let (sha1, sha512, size) = hash_map[rel].clone();
        let mut resolved_url = sha1_to_url.get(&sha1.to_ascii_lowercase()).cloned();

        if resolved_url.is_none() {
            if let Some(vid) = tracked_ver_by_rel.get(rel) {
                let url = format!("https://api.modrinth.com/v2/version/{vid}");
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        if let Ok(ver) = resp.json::<MrApiVersionLookup>().await {
                            let target_name = rel.rsplit('/').next().unwrap_or(rel);
                            resolved_url = ver
                                .files
                                .iter()
                                .find(|f| f.filename.eq_ignore_ascii_case(target_name))
                                .or_else(|| ver.files.iter().find(|f| f.primary))
                                .or_else(|| ver.files.first())
                                .map(|f| {
                                    let _ = f.size;
                                    f.url.clone()
                                });
                        }
                    }
                }
            }
        }

        if let Some(url) = resolved_url {
            mr_files.push(MrPackFileOut {
                path: rel.clone(),
                hashes: MrPackHashesOut { sha1, sha512 },
                env: MrPackEnvOut {
                    client: "required",
                    server: "optional",
                },
                downloads: vec![url],
                file_size: size,
            });
        } else {
            embedded_rels.insert(rel.clone());
        }
    }

    let mut dependencies = HashMap::new();
    dependencies.insert("minecraft".to_string(), inst.mc_version.clone());
    match inst.loader {
        LoaderKind::Fabric => {
            if let Some(lv) = inst.loader_version.clone().filter(|s| !s.is_empty()) {
                dependencies.insert("fabric-loader".to_string(), lv);
            }
        }
        LoaderKind::Forge => {
            if let Some(lv) = inst.loader_version.clone().filter(|s| !s.is_empty()) {
                dependencies.insert("forge".to_string(), lv);
            }
        }
        LoaderKind::NeoForge => {
            if let Some(lv) = inst.loader_version.clone().filter(|s| !s.is_empty()) {
                dependencies.insert("neoforge".to_string(), lv);
            }
        }
        LoaderKind::Vanilla => {}
    }

    let index = MrPackIndexOut {
        format_version: 1,
        game: "minecraft",
        version_id: "1.0.0",
        name: inst.name.clone(),
        summary: "Экспортировано через OpenLauncher".to_string(),
        files: mr_files,
        dependencies,
    };
    let index_json = serde_json::to_vec_pretty(&index)?;

    progress(ProgressEvent {
        task: "export".to_string(),
        message: "Упаковка архива .mrpack...".to_string(),
        done: 1,
        total: 3,
    });

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file = std::fs::File::create(dest_path)
        .with_context(|| format!("Не удалось создать {}", dest_path.display()))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zw.start_file("modrinth.index.json", opts)?;
    zw.write_all(&index_json)?;

    let mut embedded_count = 0usize;

    // Pack untracked/local mods & resourcepacks inside overrides/
    for (rel, path) in &content_files {
        if !embedded_rels.contains(rel) {
            continue;
        }
        let data = std::fs::read(path)?;
        zw.start_file(format!("overrides/{rel}"), opts)?;
        zw.write_all(&data)?;
        embedded_count += 1;
    }

    // Optional configs + options.txt
    if include_configs {
        let cfg_dir = inst_dir.join("config");
        if cfg_dir.is_dir() {
            embedded_count += add_dir_to_zip(&mut zw, &cfg_dir, "overrides/config", opts)?;
        }
        let options_txt = inst_dir.join("options.txt");
        if options_txt.is_file() {
            zw.start_file("overrides/options.txt", opts)?;
            zw.write_all(&std::fs::read(&options_txt)?)?;
            embedded_count += 1;
        }
    }

    // Optional saves/
    if include_saves {
        let saves_dir = inst_dir.join("saves");
        if saves_dir.is_dir() {
            embedded_count += add_dir_to_zip(&mut zw, &saves_dir, "overrides/saves", opts)?;
        }
    }

    zw.finish()?;
    let total_bytes = std::fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0);

    progress(ProgressEvent {
        task: "export".to_string(),
        message: "Экспорт завершён".to_string(),
        done: 3,
        total: 3,
    });

    Ok(ExportSummary {
        path: dest_path.to_string_lossy().to_string(),
        modrinth_refs: index.files.len(),
        embedded_files: embedded_count,
        total_bytes,
    })
}

fn add_dir_to_zip(
    zw: &mut zip::ZipWriter<std::fs::File>,
    src_dir: &Path,
    zip_prefix: &str,
    opts: SimpleFileOptions,
) -> Result<usize> {
    let mut count = 0usize;
    for entry in WalkDir::new(src_dir).into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(src_dir) else {
            continue;
        };
        let rel_posix = rel.to_string_lossy().replace('\\', "/");
        if rel_posix.is_empty() || rel_posix.ends_with(".lock") {
            continue;
        }
        let zip_entry = format!("{zip_prefix}/{rel_posix}");
        zw.start_file(zip_entry, opts)?;
        zw.write_all(&std::fs::read(entry.path())?)?;
        count += 1;
    }
    Ok(count)
}

/// Imports either a standard Modrinth `.mrpack` OR a raw instance `.zip` containing `instance.json` or `mods/`.
pub async fn import_instance_pack(
    client: &Client,
    instances_root: &Path,
    pack_path: &Path,
    progress: ProgressSink,
) -> Result<InstanceConfig> {
    if !pack_path.is_file() {
        bail!("Файл сборки не найден: {}", pack_path.display());
    }

    // Peek inside zip to detect format cleanly
    let kind = {
        let f = std::fs::File::open(pack_path)?;
        let mut archive = zip::ZipArchive::new(f).context("Некорректный ZIP/.mrpack архив")?;
        let mut has_mrpack_index = false;
        let mut has_instance_json = false;
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                let n = entry.name().replace('\\', "/");
                if n == "modrinth.index.json" {
                    has_mrpack_index = true;
                    break;
                }
                if n == "instance.json" || n == "overrides/instance.json" {
                    has_instance_json = true;
                }
            }
        }
        if has_mrpack_index {
            "mrpack"
        } else if has_instance_json {
            "instance_zip"
        } else {
            "unknown"
        }
    };

    if kind == "mrpack" {
        let new_id = modrinth::install_mrpack(client, instances_root, pack_path, progress).await?;
        return load_instance(instances_root, &new_id);
    }

    if kind == "instance_zip" {
        progress(ProgressEvent {
            task: "import".to_string(),
            message: "Распаковка ZIP-сборки...".to_string(),
            done: 1,
            total: 2,
        });
        let tmp_dir = instances_root
            .parent()
            .unwrap_or(instances_root)
            .join("shared")
            .join("cache")
            .join(format!("import-{}", chrono::Utc::now().timestamp_millis()));
        let pp = pack_path.to_path_buf();
        let td = tmp_dir.clone();
        tokio::task::spawn_blocking(move || extract_zip_safe(&pp, &td, None)).await??;

        let src_root = if tmp_dir.join("instance.json").is_file() {
            tmp_dir.clone()
        } else {
            tmp_dir.join("overrides")
        };
        let raw = std::fs::read_to_string(src_root.join("instance.json"))?;
        let parsed: InstanceConfig = serde_json::from_str(&raw)?;
        let inst = create_instance(
            instances_root,
            &parsed.name,
            &parsed.mc_version,
            parsed.loader,
            parsed.loader_version,
        )?;
        let target_dir = instance_dir(instances_root, &inst.id);
        for sub in ["mods", "resourcepacks", "config", "saves"] {
            let s = src_root.join(sub);
            if s.is_dir() {
                copy_tree(&s, &target_dir.join(sub))?;
            }
        }
        let opt = src_root.join("options.txt");
        if opt.is_file() {
            let _ = std::fs::copy(opt, target_dir.join("options.txt"));
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);
        progress(ProgressEvent {
            task: "import".to_string(),
            message: format!("Сборка «{}» импортирована", inst.name),
            done: 2,
            total: 2,
        });
        return Ok(inst);
    }

    bail!("Неподдерживаемый архив: ожидается Modrinth `.mrpack` (с modrinth.index.json) или ZIP-архив с instance.json");
}

/// Detects whether a `.zip` file is a modpack (`"pack"`), a Minecraft resource pack (`"resourcepack"`), or unknown.
pub fn classify_zip_file(zip_path: &Path) -> &'static str {
    let Ok(f) = std::fs::File::open(zip_path) else {
        return "unknown";
    };
    let Ok(mut archive) = zip::ZipArchive::new(f) else {
        return "unknown";
    };
    let mut has_pack_mcmeta = false;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            let n = entry.name().replace('\\', "/");
            if n == "modrinth.index.json" || n == "instance.json" || n == "overrides/instance.json" {
                return "pack";
            }
            if n == "pack.mcmeta" {
                has_pack_mcmeta = true;
            }
        }
    }
    if has_pack_mcmeta {
        "resourcepack"
    } else {
        "unknown"
    }
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    for entry in WalkDir::new(src).into_iter().filter_map(Result::ok) {
        let Ok(rel) = entry.path().strip_prefix(src) else {
            continue;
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
