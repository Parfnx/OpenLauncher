use anyhow::{Context, Result};
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

const MOJANG_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC_META_URL: &str = "https://meta.fabricmc.net/v2";
const FORGE_MAVEN_META_URL: &str =
    "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
const NEOFORGE_MAVEN_META_URL: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub latest: LatestVersions,
    pub versions: Vec<ManifestVersionEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestVersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(rename = "releaseTime")]
    pub release_time: String,
    #[serde(default)]
    pub sha1: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricLoaderVersion {
    pub loader: FabricLoaderInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricLoaderInfo {
    pub version: String,
    #[serde(default)]
    pub stable: bool,
}

pub async fn fetch_version_manifest(
    client: &Client,
    cache_dir: &Path,
) -> Result<VersionManifest> {
    let cache_path = cache_dir.join("version_manifest_v2.json");
    match client.get(MOJANG_MANIFEST_URL).send().await {
        Ok(resp) if resp.status().is_success() => {
            let text = resp.text().await?;
            let parsed: VersionManifest = serde_json::from_str(&text)
                .context("invalid Mojang version_manifest_v2.json")?;
            let _ = std::fs::create_dir_all(cache_dir);
            let _ = std::fs::write(&cache_path, text.as_bytes());
            return Ok(parsed);
        }
        _ => {}
    }

    if cache_path.is_file() {
        let raw = std::fs::read_to_string(&cache_path)?;
        return Ok(serde_json::from_str(&raw)?);
    }

    anyhow::bail!("Не удалось загрузить manifest Mojang (нет сети и кеша)")
}

pub async fn fetch_vanilla_version_json(
    client: &Client,
    manifest: &VersionManifest,
    mc_version: &str,
    versions_dir: &Path,
) -> Result<Value> {
    let local_path = versions_dir
        .join(mc_version)
        .join(format!("{mc_version}.json"));
    if local_path.is_file() {
        if let Ok(raw) = std::fs::read_to_string(&local_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                return Ok(val);
            }
        }
    }

    let entry = manifest
        .versions
        .iter()
        .find(|v| v.id == mc_version)
        .with_context(|| format!("Версия Minecraft «{mc_version}» не найдена в манифесте"))?;
    let resp = client.get(&entry.url).send().await?.error_for_status()?;
    let text = resp.text().await?;
    let val: Value = serde_json::from_str(&text)?;
    if let Some(parent) = local_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&local_path, text.as_bytes())?;
    Ok(val)
}

pub async fn fetch_fabric_loader_versions(
    client: &Client,
    mc_version: &str,
) -> Result<Vec<String>> {
    let url = format!("{FABRIC_META_URL}/versions/loader/{mc_version}");
    let resp = client.get(&url).send().await?.error_for_status()?;
    let list: Vec<FabricLoaderVersion> = resp.json().await?;
    Ok(list.into_iter().map(|i| i.loader.version).collect())
}

pub async fn fetch_fabric_profile_json(
    client: &Client,
    mc_version: &str,
    loader_version: &str,
    versions_dir: &Path,
) -> Result<(String, Value)> {
    let id = format!("fabric-loader-{loader_version}-{mc_version}");
    let local_path = versions_dir.join(&id).join(format!("{id}.json"));
    if local_path.is_file() {
        if let Ok(raw) = std::fs::read_to_string(&local_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                return Ok((id, val));
            }
        }
    }
    let url = format!("{FABRIC_META_URL}/versions/loader/{mc_version}/{loader_version}/profile/json");
    let resp = client.get(&url).send().await?.error_for_status()?;
    let text = resp.text().await?;
    let val: Value = serde_json::from_str(&text)?;
    if let Some(parent) = local_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&local_path, text.as_bytes())?;
    Ok((id, val))
}

pub async fn fetch_forge_versions(
    client: &Client,
    mc_version: &str,
) -> Result<Vec<String>> {
    let resp = client
        .get(FORGE_MAVEN_META_URL)
        .send()
        .await?
        .error_for_status()?;
    let xml = resp.text().await?;
    let re = Regex::new(r"<version>([^<]+)</version>")?;
    let prefix = format!("{mc_version}-");
    let mut versions: Vec<String> = re
        .captures_iter(&xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .filter(|v| v.starts_with(&prefix))
        .map(|v| v.trim_start_matches(&prefix).to_string())
        .collect();
    // Deduplicate and newest-first
    versions.reverse();
    Ok(versions)
}

/// Maps Minecraft version to NeoForge Maven prefix (e.g. "1.21.1" -> "21.1.", "1.21" -> "21.0.", "26.2" -> "26.2.").
fn neoforge_prefix_for_mc(mc_version: &str) -> String {
    let trimmed = mc_version.trim();
    if let Some(rest) = trimmed.strip_prefix("1.") {
        if rest.contains('.') {
            format!("{rest}.")
        } else {
            format!("{rest}.0.")
        }
    } else {
        format!("{trimmed}.")
    }
}

pub async fn fetch_neoforge_versions(
    client: &Client,
    mc_version: &str,
) -> Result<Vec<String>> {
    let resp = client
        .get(NEOFORGE_MAVEN_META_URL)
        .send()
        .await?
        .error_for_status()?;
    let xml = resp.text().await?;
    let re = Regex::new(r"<version>([^<]+)</version>")?;
    let prefix = neoforge_prefix_for_mc(mc_version);
    let mut stable = Vec::new();
    let mut beta = Vec::new();
    for cap in re.captures_iter(&xml) {
        let Some(ver) = cap.get(1).map(|m| m.as_str().to_string()) else {
            continue;
        };
        if !ver.starts_with(&prefix) || ver.contains("alpha") || ver.contains("craftmine") {
            continue;
        }
        if ver.contains("-beta") {
            beta.push(ver);
        } else {
            stable.push(ver);
        }
    }
    stable.reverse();
    beta.reverse();
    stable.extend(beta);
    Ok(stable)
}

/// Merge a child profile JSON (Fabric/Forge) onto its parent vanilla JSON.
pub fn merge_version_json(parent: &Value, child: &Value) -> Value {
    let mut merged = parent.clone();
    let (Some(m_obj), Some(c_obj)) = (merged.as_object_mut(), child.as_object()) else {
        return child.clone();
    };

    for (k, v) in c_obj {
        match k.as_str() {
            "libraries" => {
                let mut combined = v.as_array().cloned().unwrap_or_default();
                if let Some(parent_libs) = m_obj.get("libraries").and_then(Value::as_array) {
                    combined.extend(parent_libs.iter().cloned());
                }
                m_obj.insert("libraries".to_string(), Value::Array(combined));
            }
            "arguments" => {
                let parent_args = m_obj
                    .entry("arguments".to_string())
                    .or_insert_with(|| serde_json::json!({}));
                if let (Some(p_args), Some(c_args)) =
                    (parent_args.as_object_mut(), v.as_object())
                {
                    for sub in ["game", "jvm"] {
                        if let Some(extra) = c_args.get(sub).and_then(Value::as_array) {
                            let arr = p_args
                                .entry(sub.to_string())
                                .or_insert_with(|| Value::Array(Vec::new()));
                            if let Some(target) = arr.as_array_mut() {
                                target.extend(extra.iter().cloned());
                            }
                        }
                    }
                }
            }
            "inheritsFrom" => {}
            _ => {
                m_obj.insert(k.clone(), v.clone());
            }
        }
    }
    merged
}
