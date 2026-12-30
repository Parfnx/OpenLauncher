use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OfflineAccount {
    pub name: String,
    pub uuid: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct JvmSettings {
    pub min_ram_mb: u32,
    pub max_ram_mb: u32,
    pub extra_args: String,
    pub window_width: u32,
    pub window_height: u32,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LauncherConfig {
    pub data_root: String,
    #[serde(default)]
    pub accounts: Vec<OfflineAccount>,
    #[serde(default)]
    pub active_account: Option<String>,
    #[serde(default)]
    pub last_instance_id: Option<String>,
    #[serde(default)]
    pub jvm: JvmSettings,
    #[serde(default)]
    pub custom_java_paths: Vec<String>,
    #[serde(default)]
    pub ambient_paused: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub show_mascot: bool,
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default = "default_true")]
    pub auto_apply_openoptimize: bool,
    #[serde(default = "default_true")]
    pub discord_rpc_enabled: bool,
    #[serde(default = "default_discord_app_id")]
    pub discord_app_id: String,
    #[serde(default = "default_rpc_image_url")]
    pub discord_rpc_image_url: String,
}

fn default_discord_app_id() -> String {
    "1584484259438141562".to_string()
}

fn default_rpc_image_url() -> String {
    "https://raw.githubusercontent.com/Parfnx/OpenLauncher/main/assets/rpc/openlauncher-spin.gif"
        .to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RpcSnapshot {
    pub status: String,
    pub detail: String,
}

fn default_lang() -> String {
    "ru".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct InstanceConfig {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: String,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub java_override: Option<String>,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GameStatus {
    pub running: bool,
    pub instance_id: Option<String>,
    pub pid: Option<u32>,
    #[serde(default)]
    pub recent_logs: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BootstrapState {
    pub config: LauncherConfig,
    pub setup_completed: bool,
    pub instances: Vec<InstanceConfig>,
    pub default_data_root: String,
    pub max_accounts: usize,
    pub game_status: GameStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaRuntime {
    pub path: String,
    pub console_exe: String,
    pub version_str: String,
    pub major: u32,
    pub vendor: String,
    pub arch: String,
    pub is_64bit: bool,
    pub is_jdk: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaCompatBucket {
    pub java_major: u32,
    pub mc_range_label: String,
    pub installed: bool,
    pub matched_runtime: Option<String>,
    pub sample_versions: Vec<String>,
    pub total_versions: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct JavaScanReport {
    pub runtimes: Vec<JavaRuntime>,
    pub installed_majors: Vec<u32>,
    pub buckets: Vec<JavaCompatBucket>,
    pub launchable_releases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InstalledContentItem {
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub kind: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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
    pub updated: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DropResultPayload {
    pub imported_instances: Vec<String>,
    pub installed_mods: Vec<String>,
    pub installed_packs: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InstalledProjectRecord {
    pub project_id: String,
    pub version_id: Option<String>,
    pub file_name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogItem {
    pub provider: String,
    pub id: String,
    pub slug: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub project_type: String,
    pub web_url: String,
    pub categories: Vec<String>,
    pub allow_distribution: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResolvedDependency {
    pub provider: String,
    pub project_id: String,
    pub version_id: Option<String>,
    pub name: String,
    pub dep_type: String,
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
pub struct BatchDepResult {
    pub installed: Vec<String>,
    pub blocked: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub task: String,
    pub message: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchOutcome {
    pub pid: u32,
    pub java_path: String,
    pub java_version: String,
    pub version_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinLookupResult {
    pub name: String,
    pub found_custom: bool,
    pub is_slim: bool,
    pub data_url: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExportSummary {
    pub path: String,
    pub modrinth_refs: usize,
    pub embedded_files: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OpenOptimizeProfileSource {
    pub id: String,
    pub label: String,
    pub path: String,
    pub has_welcomed: bool,
    pub modified_ts: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VisualEntry {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub project_id: String,
    pub slug: String,
    pub category: String,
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
    pub support: std::collections::HashMap<String, Vec<String>>,
}
