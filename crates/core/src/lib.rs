pub mod api;
pub mod config;
pub mod discord_rpc;
pub mod downloader;
pub mod instances;
pub mod java;
pub mod launch;
pub mod meta;
pub mod modpack;
pub mod openoptimize_bundle;
pub mod skins;
pub mod visuals;

use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const APP_NAME: &str = "OpenLauncher";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const USER_AGENT: &str = concat!("OpenLauncher/", env!("CARGO_PKG_VERSION"));
pub const MAX_OFFLINE_ACCOUNTS: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub task: String,
    pub message: String,
    pub done: u64,
    pub total: u64,
}

pub type ProgressSink = Arc<dyn Fn(ProgressEvent) + Send + Sync>;

pub fn noop_progress() -> ProgressSink {
    Arc::new(|_| {})
}
