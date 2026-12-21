use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::MAX_OFFLINE_ACCOUNTS;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineAccount {
    pub name: String,
    pub uuid: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JvmSettings {
    pub min_ram_mb: u32,
    pub max_ram_mb: u32,
    pub extra_args: String,
    pub window_width: u32,
    pub window_height: u32,
    pub fullscreen: bool,
}

impl Default for JvmSettings {
    fn default() -> Self {
        Self {
            min_ram_mb: 1024,
            max_ram_mb: 4096,
            extra_args: String::new(),
            window_width: 1280,
            window_height: 720,
            fullscreen: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapConfig {
    pub data_root: PathBuf,
    #[serde(default)]
    pub install_dir: Option<PathBuf>,
    #[serde(default)]
    pub setup_completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub data_root: PathBuf,
    #[serde(default)]
    pub accounts: Vec<OfflineAccount>,
    #[serde(default)]
    pub active_account: Option<String>,
    #[serde(default)]
    pub last_instance_id: Option<String>,
    #[serde(default)]
    pub jvm: JvmSettings,
    #[serde(default)]
    pub custom_java_paths: Vec<PathBuf>,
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

pub const DEFAULT_DISCORD_APP_ID: &str = "1584484259438141562";

pub const DEFAULT_DISCORD_RPC_IMAGE_URL: &str =
    "https://raw.githubusercontent.com/Parfnx/OpenLauncher/main/assets/rpc/openlauncher-spin.gif";

fn default_discord_app_id() -> String {
    DEFAULT_DISCORD_APP_ID.to_string()
}

fn default_rpc_image_url() -> String {
    DEFAULT_DISCORD_RPC_IMAGE_URL.to_string()
}

fn default_lang() -> String {
    "ru".to_string()
}

fn default_true() -> bool {
    true
}

impl LauncherConfig {
    pub fn default_with_root(data_root: PathBuf) -> Self {
        Self {
            data_root,
            accounts: Vec::new(),
            active_account: None,
            last_instance_id: None,
            jvm: JvmSettings::default(),
            custom_java_paths: Vec::new(),
            ambient_paused: false,
            close_to_tray: true,
            show_mascot: true,
            lang: default_lang(),
            auto_apply_openoptimize: true,
            discord_rpc_enabled: true,
            discord_app_id: default_discord_app_id(),
            discord_rpc_image_url: default_rpc_image_url(),
        }
    }

    pub fn shared_dir(&self) -> PathBuf {
        self.data_root.join("shared")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.data_root.join("instances")
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.shared_dir().join("assets")
    }

    pub fn libraries_dir(&self) -> PathBuf {
        self.shared_dir().join("libraries")
    }

    pub fn versions_dir(&self) -> PathBuf {
        self.shared_dir().join("versions")
    }

    pub fn runtimes_dir(&self) -> PathBuf {
        self.shared_dir().join("runtimes")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.shared_dir().join("cache")
    }

    pub fn ensure_layout(&self) -> Result<()> {
        for dir in [
            self.data_root.clone(),
            self.shared_dir(),
            self.assets_dir(),
            self.libraries_dir(),
            self.versions_dir(),
            self.runtimes_dir(),
            self.cache_dir(),
            self.instances_dir(),
        ] {
            std::fs::create_dir_all(&dir)
                .with_context(|| format!("failed creating dir {}", dir.display()))?;
        }
        Ok(())
    }

    pub fn add_account(&mut self, raw_name: &str) -> Result<OfflineAccount> {
        let name = validate_nickname(raw_name)?;
        if self.accounts.len() >= MAX_OFFLINE_ACCOUNTS {
            bail!("Достигнут лимит offline-аккаунтов (максимум {MAX_OFFLINE_ACCOUNTS})");
        }
        if self
            .accounts
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(&name))
        {
            bail!("Аккаунт «{name}» уже добавлен");
        }
        let account = OfflineAccount {
            uuid: offline_uuid_v3(&name),
            name: name.clone(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        self.accounts.push(account.clone());
        self.active_account = Some(name);
        Ok(account)
    }

    pub fn remove_account(&mut self, name: &str) -> Result<()> {
        let before = self.accounts.len();
        self.accounts.retain(|a| !a.name.eq_ignore_ascii_case(name));
        if self.accounts.len() == before {
            bail!("Аккаунт «{name}» не найден");
        }
        if self
            .active_account
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(name))
        {
            self.active_account = self.accounts.first().map(|a| a.name.clone());
        }
        Ok(())
    }

    pub fn set_active_account(&mut self, name: &str) -> Result<()> {
        let found = self
            .accounts
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .map(|a| a.name.clone())
            .with_context(|| format!("Аккаунт «{name}» не найден"))?;
        self.active_account = Some(found);
        Ok(())
    }

    pub fn current_account(&self) -> Option<&OfflineAccount> {
        if let Some(active) = self.active_account.as_deref() {
            if let Some(found) = self
                .accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(active))
            {
                return Some(found);
            }
        }
        self.accounts.first()
    }
}

pub fn bootstrap_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenLauncher")
}

pub fn bootstrap_path() -> PathBuf {
    bootstrap_dir().join("bootstrap.json")
}

pub fn default_data_root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| bootstrap_dir())
        .join("OpenLauncher")
}

pub fn load_bootstrap() -> Option<BootstrapConfig> {
    let path = bootstrap_path();
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_bootstrap(cfg: &BootstrapConfig) -> Result<()> {
    let path = bootstrap_path();
    write_json_atomic(&path, cfg)
}

pub fn config_path(data_root: &Path) -> PathBuf {
    data_root.join("config.json")
}

pub fn load_config() -> (LauncherConfig, bool) {
    if let Some(bs) = load_bootstrap() {
        let path = config_path(&bs.data_root);
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<LauncherConfig>(&raw) {
                cfg.data_root = bs.data_root;
                if cfg.discord_app_id.trim().is_empty() {
                    cfg.discord_app_id = default_discord_app_id();
                }
                if cfg.discord_rpc_image_url.trim().is_empty() {
                    cfg.discord_rpc_image_url = default_rpc_image_url();
                }
                return (cfg, bs.setup_completed);
            }
        }
        let cfg = LauncherConfig::default_with_root(bs.data_root);
        return (cfg, bs.setup_completed);
    }

    // Check portable marker next to exe
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local_cfg = dir.join("data").join("config.json");
            if local_cfg.exists() {
                if let Ok(raw) = std::fs::read_to_string(&local_cfg) {
                    if let Ok(mut cfg) = serde_json::from_str::<LauncherConfig>(&raw) {
                        cfg.data_root = dir.join("data");
                        return (cfg, true);
                    }
                }
            }
        }
    }

    (LauncherConfig::default_with_root(default_data_root()), false)
}

pub fn save_config(cfg: &LauncherConfig) -> Result<()> {
    cfg.ensure_layout()?;
    let path = config_path(&cfg.data_root);
    write_json_atomic(&path, cfg)?;
    let existing = load_bootstrap();
    save_bootstrap(&BootstrapConfig {
        data_root: cfg.data_root.clone(),
        install_dir: existing.and_then(|e| e.install_dir),
        setup_completed: true,
    })?;
    Ok(())
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed creating parent {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes())
        .with_context(|| format!("failed writing temp {}", tmp.display()))?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path)
        .with_context(|| format!("failed moving {} -> {}", tmp.display(), path.display()))?;
    Ok(())
}

pub fn validate_nickname(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.len() < 3 || name.len() > 16 {
        bail!("Никнейм должен быть от 3 до 16 символов");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        bail!("Допустимы только латинские буквы, цифры и _");
    }
    Ok(name.to_string())
}

/// Standard Minecraft offline UUID v3: MD5("OfflinePlayer:<name>") with RFC4122 v3 bits.
pub fn offline_uuid_v3(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{name}").as_bytes());
    let mut bytes: [u8; 16] = hasher.finalize().into();
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}
