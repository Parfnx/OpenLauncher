pub mod modrinth;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogItem {
    pub provider: String, // "modrinth"
    pub id: String,
    pub slug: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub project_type: String, // "mod" | "resourcepack" | "modpack"
    pub web_url: String,
    pub categories: Vec<String>,
    pub allow_distribution: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogSearchResponse {
    pub items: Vec<CatalogItem>,
    pub total_hits: u64,
    pub provider: String,
    pub requires_api_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogProjectDetails {
    pub provider: String,
    pub id: String,
    pub title: String,
    pub author: String,
    pub summary: String,
    pub body: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub web_url: String,
    pub project_type: String,
    pub categories: Vec<String>,
    pub allow_distribution: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogVersionFile {
    pub version_id: String,
    pub name: String,
    pub file_name: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub downloads: u64,
    pub published_at: String,
    pub download_url: Option<String>,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size_bytes: u64,
    pub distribution_allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedDependency {
    pub provider: String,
    pub project_id: String,
    pub version_id: Option<String>,
    pub name: String,
    pub dep_type: String, // "required" | "optional" | "incompatible"
    pub already_installed: bool,
    pub web_url: Option<String>,
    pub distribution_allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallResult {
    pub file_name: String,
    pub installed_path: String,
    pub dependencies: Vec<ResolvedDependency>,
    pub distribution_blocked_url: Option<String>,
    pub created_instance_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModUpdateItem {
    pub file_name: String,
    pub enabled: bool,
    pub project_id: String,
    pub new_version_id: String,
    pub new_version_number: String,
    pub new_version_name: String,
    pub new_file_name: String,
    pub download_url: String,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchUpdateResult {
    pub updated: Vec<(String, String)>, // (old_file, new_file)
    pub failed: Vec<(String, String)>,  // (file, error)
}

pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
