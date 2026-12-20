use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinLookupResult {
    pub name: String,
    pub found_custom: bool,
    pub is_slim: bool,
    pub data_url: Option<String>,
    pub source: String,
}

#[derive(Debug, Deserialize)]
struct MojangUuidResp {
    id: String,
}

#[derive(Debug, Deserialize)]
struct MojangProfileResp {
    #[serde(default)]
    properties: Vec<MojangProp>,
}

#[derive(Debug, Deserialize)]
struct MojangProp {
    name: String,
    value: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct SkinCacheMeta {
    found_custom: bool,
    is_slim: bool,
}

/// Fetches a player's Java Edition skin via the official Mojang API (same source NameMC indexes).
/// Returns `found_custom: false` with `data_url: None` when no licensed account/custom skin exists (UI uses Steve).
pub async fn fetch_player_skin(
    client: &Client,
    cache_dir: &Path,
    raw_name: &str,
) -> SkinLookupResult {
    let name = raw_name.trim().to_string();
    let slug: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .flat_map(|c| c.to_lowercase())
        .collect();
    if slug.len() < 3 || slug.len() > 16 {
        return steve_result(name, "invalid");
    }

    let skins_dir = cache_dir.join("skins");
    let png_path = skins_dir.join(format!("{slug}.png"));
    let meta_path = skins_dir.join(format!("{slug}.json"));

    // Serve fresh cache (6h positive, 10m negative)
    if let Ok(meta_raw) = std::fs::read_to_string(&meta_path) {
        if let Ok(meta) = serde_json::from_str::<SkinCacheMeta>(&meta_raw) {
            let fresh = std::fs::metadata(&meta_path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| {
                    if meta.found_custom {
                        age < Duration::from_secs(6 * 3600)
                    } else {
                        age < Duration::from_secs(600)
                    }
                });
            if fresh {
                if !meta.found_custom {
                    return steve_result(name, "cache-miss");
                }
                if let Ok(bytes) = std::fs::read(&png_path) {
                    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                        return SkinLookupResult {
                            name,
                            found_custom: true,
                            is_slim: meta.is_slim,
                            data_url: Some(format!("data:image/png;base64,{}", B64.encode(bytes))),
                            source: "cache".to_string(),
                        };
                    }
                }
            }
        }
    }

    let _ = std::fs::create_dir_all(&skins_dir);

    // 1. Resolve username -> UUID via Mojang API
    let uuid_url = format!("https://api.mojang.com/users/profiles/minecraft/{slug}");
    let uuid = match client.get(&uuid_url).send().await {
        Ok(resp) if resp.status().is_success() => match resp.json::<MojangUuidResp>().await {
            Ok(p) if !p.id.is_empty() => p.id,
            _ => {
                save_cache_meta(&meta_path, false, false);
                return steve_result(name, "steve");
            }
        },
        Ok(resp) if resp.status().as_u16() == 204 || resp.status().as_u16() == 404 => {
            save_cache_meta(&meta_path, false, false);
            return steve_result(name, "steve");
        }
        _ => return steve_result(name, "offline"),
    };

    // 2. Fetch profile properties (base64 textures payload)
    let prof_url = format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}");
    let Ok(resp) = client.get(&prof_url).send().await else {
        return steve_result(name, "offline");
    };
    if !resp.status().is_success() {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    }
    let Ok(profile) = resp.json::<MojangProfileResp>().await else {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    };

    let Some(tex_b64) = profile
        .properties
        .into_iter()
        .find(|p| p.name == "textures")
        .map(|p| p.value)
    else {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    };

    let Ok(decoded) = B64.decode(tex_b64.trim()) else {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    };
    let Ok(tex_json) = serde_json::from_slice::<Value>(&decoded) else {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    };

    let Some(raw_skin_url) = tex_json
        .pointer("/textures/SKIN/url")
        .and_then(Value::as_str)
    else {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    };

    let is_slim = tex_json
        .pointer("/textures/SKIN/metadata/model")
        .and_then(Value::as_str)
        .is_some_and(|m| m.eq_ignore_ascii_case("slim"));

    let skin_url = raw_skin_url.replacen("http://", "https://", 1);

    // 3. Download skin PNG bytes
    let Ok(img_resp) = client.get(&skin_url).send().await else {
        return steve_result(name, "offline");
    };
    if !img_resp.status().is_success() {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    }
    let Ok(bytes) = img_resp.bytes().await else {
        return steve_result(name, "offline");
    };
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G']) || bytes.len() > 256 * 1024 {
        save_cache_meta(&meta_path, false, false);
        return steve_result(name, "steve");
    }

    let _ = std::fs::write(&png_path, &bytes);
    save_cache_meta(&meta_path, true, is_slim);

    SkinLookupResult {
        name,
        found_custom: true,
        is_slim,
        data_url: Some(format!("data:image/png;base64,{}", B64.encode(&bytes))),
        source: "mojang".to_string(),
    }
}

fn steve_result(name: String, source: &str) -> SkinLookupResult {
    SkinLookupResult {
        name,
        found_custom: false,
        is_slim: false,
        data_url: None,
        source: source.to_string(),
    }
}

fn save_cache_meta(path: &Path, found_custom: bool, is_slim: bool) {
    if let Ok(json) = serde_json::to_string(&SkinCacheMeta {
        found_custom,
        is_slim,
    }) {
        let _ = std::fs::write(path, json);
    }
}
