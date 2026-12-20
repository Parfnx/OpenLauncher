use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
pub use reqwest::Client as HttpClient;
use reqwest::Client;
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha512;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

use crate::{ProgressEvent, ProgressSink, USER_AGENT};

pub fn build_http_client() -> Result<Client> {
    Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(120))
        .build()
        .context("failed building HTTP client")
}

#[derive(Debug, Clone)]
pub struct DownloadTask {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub label: String,
}

pub fn verify_file_hash(path: &Path, sha1: Option<&str>, sha512: Option<&str>) -> bool {
    if !path.is_file() {
        return false;
    }
    if sha1.is_none() && sha512.is_none() {
        return true;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    if let Some(expected) = sha512 {
        let got = hex::encode(Sha512::digest(&bytes));
        return got.eq_ignore_ascii_case(expected);
    }
    if let Some(expected) = sha1 {
        let got = hex::encode(Sha1::digest(&bytes));
        return got.eq_ignore_ascii_case(expected);
    }
    true
}

pub async fn download_file_verified(
    client: &Client,
    url: &str,
    dest: &Path,
    sha1: Option<&str>,
    sha512: Option<&str>,
) -> Result<()> {
    if verify_file_hash(dest, sha1, sha512) {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("failed creating dir {}", parent.display()))?;
    }

    let mut last_err = None;
    for attempt in 0..3u32 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(500 * (attempt as u64 + 1))).await;
        }
        let resp = match client.get(url).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(e.into());
                continue;
            }
        };
        if !resp.status().is_success() {
            let status = resp.status();
            last_err = Some(anyhow::anyhow!("HTTP {status} for {url}"));
            if status.as_u16() == 404 || status.as_u16() == 403 {
                break;
            }
            continue;
        }

        let tmp = dest.with_extension(format!(
            "{}.part",
            dest.extension().and_then(|s| s.to_str()).unwrap_or("dl")
        ));
        let mut file = tokio::fs::File::create(&tmp).await?;
        let mut stream = resp.bytes_stream();
        let mut write_failed = None;
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(b) => {
                    if let Err(e) = file.write_all(&b).await {
                        write_failed = Some(e.into());
                        break;
                    }
                }
                Err(e) => {
                    write_failed = Some(e.into());
                    break;
                }
            }
        }
        let _ = file.flush().await;
        drop(file);

        if let Some(err) = write_failed {
            let _ = tokio::fs::remove_file(&tmp).await;
            last_err = Some(err);
            continue;
        }

        if !verify_file_hash(&tmp, sha1, sha512) {
            let _ = tokio::fs::remove_file(&tmp).await;
            last_err = Some(anyhow::anyhow!("Checksum mismatch for {url}"));
            continue;
        }

        if dest.exists() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        tokio::fs::rename(&tmp, dest).await?;
        return Ok(());
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Download failed for {url}")))
}

pub async fn download_batch(
    client: &Client,
    tasks: Vec<DownloadTask>,
    concurrency: usize,
    task_name: &str,
    progress: ProgressSink,
) -> Result<()> {
    let total = tasks.len() as u64;
    if total == 0 {
        return Ok(());
    }
    let done = Arc::new(AtomicU64::new(0));
    let sem = Arc::new(Semaphore::new(concurrency.max(1)));
    let mut handles = Vec::with_capacity(tasks.len());

    for item in tasks {
        let sem = sem.clone();
        let client = client.clone();
        let done = done.clone();
        let progress = progress.clone();
        let task_name = task_name.to_string();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.map_err(|e| anyhow::anyhow!("{e}"))?;
            download_file_verified(
                &client,
                &item.url,
                &item.dest,
                item.sha1.as_deref(),
                item.sha512.as_deref(),
            )
            .await
            .with_context(|| format!("failed downloading {}", item.label))?;
            let current = done.fetch_add(1, Ordering::Relaxed) + 1;
            progress(ProgressEvent {
                task: task_name,
                message: item.label,
                done: current,
                total,
            });
            Ok::<(), anyhow::Error>(())
        }));
    }

    for h in handles {
        h.await??;
    }
    Ok(())
}

/// Safe ZIP extraction that rejects zip-slip entries (`..` or absolute roots).
pub fn extract_zip_safe(zip_path: &Path, dest_dir: &Path, strip_prefix: Option<&str>) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dest_dir)?;
    let file = std::fs::File::open(zip_path)
        .with_context(|| format!("failed opening zip {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut extracted = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().replace('\\', "/");
        let rel_str = if let Some(prefix) = strip_prefix {
            match raw_name.strip_prefix(prefix) {
                Some(rest) if !rest.is_empty() => rest,
                _ => continue,
            }
        } else {
            &raw_name
        };

        let rel_path = Path::new(rel_str);
        if rel_path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            bail!("Unsafe zip entry rejected: {raw_name}");
        }
        let target = dest_dir.join(rel_path);
        if entry.is_dir() || raw_name.ends_with('/') {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
        extracted.push(target);
    }
    Ok(extracted)
}
