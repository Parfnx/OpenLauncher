use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::write_json_atomic;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
}

impl LoaderKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            LoaderKind::Vanilla => "vanilla",
            LoaderKind::Fabric => "fabric",
            LoaderKind::Forge => "forge",
            LoaderKind::NeoForge => "neoforge",
        }
    }

    pub fn display(&self) -> &'static str {
        match self {
            LoaderKind::Vanilla => "Vanilla",
            LoaderKind::Fabric => "Fabric",
            LoaderKind::Forge => "Forge",
            LoaderKind::NeoForge => "NeoForge",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceConfig {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: LoaderKind,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub java_override: Option<PathBuf>,
    #[serde(default)]
    pub max_ram_mb_override: Option<u32>,
    #[serde(default)]
    pub extra_jvm_args_override: Option<String>,
    #[serde(default)]
    pub optimized: bool,
    #[serde(default)]
    pub visual_id: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_played: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledContentItem {
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub kind: String, // "mod" | "resourcepack"
    #[serde(default = "default_enabled_true")]
    pub enabled: bool,
}

fn default_enabled_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledProjectRecord {
    pub project_id: String,
    pub version_id: Option<String>,
    pub file_name: String,
    pub kind: String, // "mod" | "resourcepack"
}

fn installed_projects_path(instances_root: &Path, id: &str) -> PathBuf {
    instance_dir(instances_root, id).join("installed_projects.json")
}

/// Lists tracked Modrinth projects whose underlying file still exists on disk.
pub fn list_installed_projects(instances_root: &Path, id: &str) -> Vec<InstalledProjectRecord> {
    let path = installed_projects_path(instances_root, id);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(items) = serde_json::from_str::<Vec<InstalledProjectRecord>>(&raw) else {
        return Vec::new();
    };
    let base = instance_dir(instances_root, id);
    items
        .into_iter()
        .filter(|rec| {
            let sub = if rec.kind == "resourcepack" {
                "resourcepacks"
            } else {
                "mods"
            };
            let p = base.join(sub).join(&rec.file_name);
            if p.is_file() {
                return true;
            }
            if let Some(stripped) = rec.file_name.strip_suffix(".disabled") {
                base.join(sub).join(stripped).is_file()
            } else {
                base.join(sub).join(format!("{}.disabled", rec.file_name)).is_file()
            }
        })
        .collect()
}

pub fn record_installed_project(
    instances_root: &Path,
    id: &str,
    rec: InstalledProjectRecord,
) -> Result<()> {
    let mut list = list_installed_projects(instances_root, id);
    list.retain(|x| !(x.project_id == rec.project_id && x.kind == rec.kind));
    list.push(rec);
    write_json_atomic(&installed_projects_path(instances_root, id), &list)
}

pub fn remove_installed_project_by_file(
    instances_root: &Path,
    id: &str,
    kind: &str,
    file_name: &str,
) {
    let mut list = list_installed_projects(instances_root, id);
    let before = list.len();
    list.retain(|x| !(x.kind == kind && x.file_name.eq_ignore_ascii_case(file_name)));
    if list.len() != before {
        let _ = write_json_atomic(&installed_projects_path(instances_root, id), &list);
    }
}

pub fn sanitize_slug(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if (c == ' ' || c == '-' || c == '_' || c == '.') && !s.ends_with('-') {
            s.push('-');
        }
    }
    let trimmed = s.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "instance".to_string()
    } else {
        trimmed
    }
}

pub fn instance_dir(instances_root: &Path, id: &str) -> PathBuf {
    instances_root.join(id)
}

pub fn ensure_instance_dirs(dir: &Path) -> Result<()> {
    for sub in [
        "mods",
        "resourcepacks",
        "saves",
        "config",
        "logs",
        "crash-reports",
        "natives",
    ] {
        std::fs::create_dir_all(dir.join(sub))?;
    }
    Ok(())
}

pub fn list_instances(instances_root: &Path) -> Result<Vec<InstanceConfig>> {
    if !instances_root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(instances_root)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let cfg_file = path.join("instance.json");
        if !cfg_file.is_file() {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&cfg_file) {
            if let Ok(inst) = serde_json::from_str::<InstanceConfig>(&raw) {
                out.push(inst);
            }
        }
    }
    out.sort_by(|a, b| {
        b.last_played
            .as_deref()
            .unwrap_or("")
            .cmp(a.last_played.as_deref().unwrap_or(""))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

pub fn create_instance(
    instances_root: &Path,
    name: &str,
    mc_version: &str,
    loader: LoaderKind,
    loader_version: Option<String>,
) -> Result<InstanceConfig> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        bail!("Введите название сборки");
    }
    std::fs::create_dir_all(instances_root)?;
    let base = sanitize_slug(trimmed);
    let mut id = base.clone();
    let mut n = 2u32;
    while instances_root.join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }

    let dir = instances_root.join(&id);
    ensure_instance_dirs(&dir)?;

    let cfg = InstanceConfig {
        id,
        name: trimmed.to_string(),
        mc_version: mc_version.trim().to_string(),
        loader,
        loader_version: loader_version.filter(|s| !s.trim().is_empty()),
        java_override: None,
        max_ram_mb_override: None,
        extra_jvm_args_override: None,
        optimized: false,
        visual_id: None,
        created_at: chrono::Utc::now().to_rfc3339(),
        last_played: None,
    };
    save_instance(instances_root, &cfg)?;
    Ok(cfg)
}

pub fn load_instance(instances_root: &Path, id: &str) -> Result<InstanceConfig> {
    let path = instance_dir(instances_root, id).join("instance.json");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Сборка «{id}» не найдена"))?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn save_instance(instances_root: &Path, inst: &InstanceConfig) -> Result<()> {
    let dir = instance_dir(instances_root, &inst.id);
    ensure_instance_dirs(&dir)?;
    write_json_atomic(&dir.join("instance.json"), inst)
}

pub fn delete_instance(instances_root: &Path, id: &str) -> Result<()> {
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        bail!("Недопустимый ID сборки");
    }
    let dir = instance_dir(instances_root, id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

pub fn list_installed_content(
    instances_root: &Path,
    id: &str,
    kind: &str,
) -> Result<Vec<InstalledContentItem>> {
    let sub = match kind {
        "resourcepack" => "resourcepacks",
        _ => "mods",
    };
    let dir = instance_dir(instances_root, id).join(sub);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let enabled = !file_name.to_ascii_lowercase().ends_with(".disabled");
        let meta = entry.metadata()?;
        items.push(InstalledContentItem {
            file_name,
            path: path.to_string_lossy().to_string(),
            size_bytes: meta.len(),
            kind: if sub == "resourcepacks" {
                "resourcepack".to_string()
            } else {
                "mod".to_string()
            },
            enabled,
        });
    }
    items.sort_by(|a, b| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()));
    Ok(items)
}

pub fn delete_content_file(
    instances_root: &Path,
    id: &str,
    kind: &str,
    file_name: &str,
) -> Result<()> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        bail!("Недопустимое имя файла");
    }
    let sub = if kind == "resourcepack" {
        "resourcepacks"
    } else {
        "mods"
    };
    let target = instance_dir(instances_root, id).join(sub).join(file_name);
    if target.is_file() {
        std::fs::remove_file(target)?;
    }
    Ok(())
}

/// Toggles a mod/resourcepack file between `<name>` and `<name>.disabled`.
pub fn toggle_content_enabled(
    instances_root: &Path,
    id: &str,
    kind: &str,
    file_name: &str,
) -> Result<InstalledContentItem> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        bail!("Недопустимое имя файла");
    }
    let sub = if kind == "resourcepack" {
        "resourcepacks"
    } else {
        "mods"
    };
    let dir = instance_dir(instances_root, id).join(sub);
    let src = dir.join(file_name);
    if !src.is_file() {
        bail!("Файл не найден: {file_name}");
    }
    let lower = file_name.to_ascii_lowercase();
    let (new_name, enabled) = if lower.ends_with(".disabled") {
        let trimmed = &file_name[..file_name.len() - ".disabled".len()];
        (trimmed.to_string(), true)
    } else {
        (format!("{file_name}.disabled"), false)
    };
    let dst = dir.join(&new_name);
    if dst.exists() {
        bail!("Файл с именем {new_name} уже существует");
    }
    std::fs::rename(&src, &dst)?;
    let size_bytes = std::fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);

    // Keep installed_projects.json pointing at the toggled filename so updates/UI state stay in sync.
    let mut records = list_installed_projects(instances_root, id);
    let mut changed = false;
    for rec in &mut records {
        if rec.kind == kind && rec.file_name.eq_ignore_ascii_case(file_name) {
            rec.file_name = new_name.clone();
            changed = true;
        }
    }
    if changed {
        let _ = write_json_atomic(&installed_projects_path(instances_root, id), &records);
    }

    Ok(InstalledContentItem {
        file_name: new_name,
        path: dst.to_string_lossy().to_string(),
        size_bytes,
        kind: if sub == "resourcepacks" {
            "resourcepack".to_string()
        } else {
            "mod".to_string()
        },
        enabled,
    })
}

/// Copies a local `.jar` or resourcepack `.zip` file into an instance's `mods/` or `resourcepacks/`.
pub fn install_local_content_file(
    instances_root: &Path,
    id: &str,
    src_path: &Path,
    kind: &str,
) -> Result<InstalledContentItem> {
    if !src_path.is_file() {
        bail!("Файл не найден: {}", src_path.display());
    }
    let file_name = src_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .context("Некорректное имя файла")?;
    let sub = if kind == "resourcepack" {
        "resourcepacks"
    } else {
        "mods"
    };
    let dst_dir = instance_dir(instances_root, id).join(sub);
    std::fs::create_dir_all(&dst_dir)?;
    let dst = dst_dir.join(&file_name);
    std::fs::copy(src_path, &dst)?;
    let size_bytes = std::fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    let enabled = !file_name.to_ascii_lowercase().ends_with(".disabled");
    Ok(InstalledContentItem {
        file_name,
        path: dst.to_string_lossy().to_string(),
        size_bytes,
        kind: if sub == "resourcepacks" {
            "resourcepack".to_string()
        } else {
            "mod".to_string()
        },
        enabled,
    })
}
